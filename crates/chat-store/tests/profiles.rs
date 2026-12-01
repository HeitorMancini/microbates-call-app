mod common;

use std::sync::Arc;

use chat_store::repo::profiles;
use chat_store::repo::RepoError;
use common::test_pool;
use sqlx::PgPool;
use uuid::Uuid;

/// Inserts a bare `users` row plus its `user_profiles` row directly (bypassing the users
/// repo's email encryption, which isn't relevant to profile repo tests) and returns its id.
async fn create_user(pool: &PgPool, username: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO users (id, username, email_ciphertext, email_nonce, email_hmac) \
         VALUES ($1, $2, '\\x00', '\\x00', $3)",
    )
    .bind(id)
    .bind(username)
    .bind(format!("hmac-{username}").into_bytes())
    .execute(pool)
    .await
    .expect("failed to insert test user");

    sqlx::query("INSERT INTO user_profiles (user_id, display_name) VALUES ($1, $2)")
        .bind(id)
        .bind(username)
        .execute(pool)
        .await
        .expect("failed to insert test profile");

    id
}

#[tokio::test]
async fn update_profile_validates_name_and_accent() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let user = create_user(&pool, "alice").await;

    // Empty display name is rejected.
    let err = profiles::update_profile(&pool, user, Some("   "), None)
        .await
        .unwrap_err();
    assert!(matches!(err, RepoError::Invalid("displayName")));

    // Over 64 characters is rejected.
    let too_long = "a".repeat(65);
    let err = profiles::update_profile(&pool, user, Some(&too_long), None)
        .await
        .unwrap_err();
    assert!(matches!(err, RepoError::Invalid("displayName")));

    // A malformed accent color is rejected.
    let err = profiles::update_profile(&pool, user, None, Some(Some("blue")))
        .await
        .unwrap_err();
    assert!(matches!(err, RepoError::Invalid("accentColor")));
    let err = profiles::update_profile(&pool, user, None, Some(Some("#zzzzzz")))
        .await
        .unwrap_err();
    assert!(matches!(err, RepoError::Invalid("accentColor")));
    let err = profiles::update_profile(&pool, user, None, Some(Some("#abcd")))
        .await
        .unwrap_err();
    assert!(matches!(err, RepoError::Invalid("accentColor")));

    // A valid, trimmed name and a valid accent color both apply.
    let profile = profiles::update_profile(&pool, user, Some("  Alice  "), Some(Some("#ff00aa")))
        .await
        .expect("valid update should succeed");
    assert_eq!(profile.display_name, "Alice");
    assert_eq!(profile.accent_color.as_deref(), Some("#ff00aa"));

    // Hex digits are accepted in either case.
    let profile = profiles::update_profile(&pool, user, None, Some(Some("#ABCDEF")))
        .await
        .expect("uppercase hex accent color should be accepted");
    assert_eq!(profile.accent_color.as_deref(), Some("#ABCDEF"));
}

#[tokio::test]
async fn accent_null_resets_to_automatic() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let user = create_user(&pool, "bob").await;

    profiles::update_profile(&pool, user, None, Some(Some("#112233")))
        .await
        .expect("setting accent should succeed");

    // Leaving `accent` unspecified (`None`) does not touch the stored value.
    let profile = profiles::update_profile(&pool, user, Some("Bob"), None)
        .await
        .expect("name-only update should succeed");
    assert_eq!(profile.accent_color.as_deref(), Some("#112233"));

    // `Some(None)` resets it to automatic (NULL).
    let profile = profiles::update_profile(&pool, user, None, Some(None))
        .await
        .expect("resetting accent should succeed");
    assert_eq!(profile.accent_color, None);
}

#[tokio::test]
async fn set_avatar_key_returns_previous() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let user = create_user(&pool, "carol").await;

    let previous = profiles::set_avatar_key(
        &pool,
        user,
        Some("11111111-1111-7111-8111-111111111111.webp"),
    )
    .await
    .expect("first set should succeed");
    assert_eq!(previous, None);

    let previous = profiles::set_avatar_key(
        &pool,
        user,
        Some("22222222-2222-7222-8222-222222222222.webp"),
    )
    .await
    .expect("second set should succeed");
    assert_eq!(
        previous.as_deref(),
        Some("11111111-1111-7111-8111-111111111111.webp")
    );

    let previous = profiles::set_avatar_key(&pool, user, None)
        .await
        .expect("clearing should succeed");
    assert_eq!(
        previous.as_deref(),
        Some("22222222-2222-7222-8222-222222222222.webp")
    );

    let profile = profiles::get_profile(&pool, user)
        .await
        .expect("profile should still exist");
    assert_eq!(profile.avatar_key, None);
}

/// Two concurrent `set_avatar_key` calls for the same user must never both report the
/// original value as `previous` (which would orphan whichever key actually lost the
/// race, since no caller would ever be told to delete it). With the row locked via an
/// explicit `SELECT ... FOR UPDATE` before the `UPDATE`, exactly one call sees the
/// original value and the other sees the first call's committed key.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_set_avatar_key_never_orphans_a_key() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let pool = Arc::new(pool);
    let user = create_user(&pool, "dana").await;

    let key_a = "aaaaaaaa-aaaa-7aaa-8aaa-aaaaaaaaaaaa.webp";
    let key_b = "bbbbbbbb-bbbb-7bbb-8bbb-bbbbbbbbbbbb.webp";

    // A two-party barrier releases both writes at the same instant (rather than a fixed
    // sleep), so they genuinely contend for the profile row's `FOR UPDATE` lock on
    // separate OS threads (`flavor = "multi_thread"`).
    let barrier = Arc::new(tokio::sync::Barrier::new(2));

    let pool_a = pool.clone();
    let barrier_a = barrier.clone();
    let handle_a = tokio::spawn(async move {
        barrier_a.wait().await;
        profiles::set_avatar_key(&pool_a, user, Some(key_a)).await
    });

    let pool_b = pool.clone();
    let barrier_b = barrier.clone();
    let handle_b = tokio::spawn(async move {
        barrier_b.wait().await;
        profiles::set_avatar_key(&pool_b, user, Some(key_b)).await
    });

    let previous_a = handle_a
        .await
        .expect("task a should not panic")
        .expect("set_avatar_key a should succeed");
    let previous_b = handle_b
        .await
        .expect("task b should not panic")
        .expect("set_avatar_key b should succeed");

    // Whichever write actually lands last wins the row; its own key is what's now
    // current, so it can never be the *other* write's `previous` without being orphaned.
    let profile = profiles::get_profile(&pool, user)
        .await
        .expect("profile should still exist");
    let current = profile.avatar_key.expect("an avatar key should be set");
    assert!(current == key_a || current == key_b);

    // Every key that is no longer current (the loser's key, and the original `None`)
    // must appear as exactly one call's `previous` -- i.e. the two `previous` values,
    // together with `current`, must be `{None, key_a, key_b}` with no duplicates and no
    // key missing (which would mean it was silently orphaned).
    let mut seen = vec![
        previous_a.clone(),
        previous_b.clone(),
        Some(current.clone()),
    ];
    seen.sort();
    let mut expected = vec![None, Some(key_a.to_string()), Some(key_b.to_string())];
    expected.sort();
    assert_eq!(
        seen, expected,
        "previous_a={previous_a:?} previous_b={previous_b:?} current={current:?}: \
         every key must be reported as a previous exactly once, with none orphaned"
    );
}
