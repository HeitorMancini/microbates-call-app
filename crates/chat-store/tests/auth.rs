mod common;

use chat_store::auth::{self, AuthError};
use chat_store::keyring::Keyring;
use chat_store::repo::users;
use common::test_pool;
use std::collections::HashMap;

/// Fixed test keyring: one HMAC key and one data key (version 1).
fn test_keyring() -> Keyring {
    use base64::Engine;

    let mut map = HashMap::new();
    map.insert("APP_HMAC_KEY", hex::encode([5u8; 32]));
    map.insert(
        "APP_DATA_KEY_V1",
        base64::engine::general_purpose::STANDARD.encode([9u8; 32]),
    );
    Keyring::from_lookup(move |name| map.get(name).cloned()).expect("keyring should load")
}

#[test]
fn hash_and_verify_roundtrip() {
    let hash = auth::hash_password("correct horse battery staple");

    assert!(auth::verify_password("correct horse battery staple", &hash));
    assert!(!auth::verify_password("wrong password", &hash));
}

#[tokio::test]
async fn user_debug_redacts_password_hash() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();

    let hash = auth::hash_password("super-secret-password1");
    let user = users::create_user(
        &pool,
        &keyring,
        users::NewUser {
            username: "heidi",
            email: "heidi@example.com",
            password_hash: Some(&hash),
        },
    )
    .await
    .expect("create_user should succeed");

    let debug_output = format!("{user:?}");

    assert!(
        !debug_output.contains(&hash),
        "Debug output must not contain the full password hash: {debug_output}"
    );
    assert!(debug_output.contains("<redacted>"));
}

#[tokio::test]
async fn register_then_login() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();

    let registered = auth::register(&pool, &keyring, "alice", "Alice@Example.com", "hunter222")
        .await
        .expect("register should succeed");
    assert_eq!(registered.username, "alice");
    assert_eq!(registered.email, "alice@example.com");

    assert!(matches!(
        auth::login(&pool, &keyring, "alice@example.com", "hunter222").await,
        Err(AuthError::InvalidCredentials)
    ));
    sqlx::query("UPDATE users SET email_verified_at=now() WHERE id=$1")
        .bind(registered.id)
        .execute(&pool)
        .await
        .unwrap();

    let logged_in = auth::login(&pool, &keyring, "  ALICE@example.com ", "hunter222")
        .await
        .expect("login should succeed");
    assert_eq!(logged_in.id, registered.id);
}

#[tokio::test]
async fn legacy_account_can_login_without_fabricated_verification_date() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let ring = test_keyring();
    let user = auth::register(&pool, &ring, "legacy", "legacy@example.com", "goodpass1")
        .await
        .unwrap();
    sqlx::query("UPDATE users SET email_verification_required=false WHERE id=$1")
        .bind(user.id)
        .execute(&pool)
        .await
        .unwrap();
    let logged_in = auth::login(&pool, &ring, "legacy@example.com", "goodpass1")
        .await
        .unwrap();
    assert!(logged_in.email_verified_at.is_none());
    assert!(!logged_in.email_verification_required);
}

#[tokio::test]
async fn login_wrong_password_and_unknown_email_same_error() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();

    auth::register(&pool, &keyring, "bob", "bob@example.com", "correct-horse")
        .await
        .expect("register should succeed");
    sqlx::query("UPDATE users SET email_verified_at=now() WHERE username='bob'")
        .execute(&pool)
        .await
        .unwrap();

    let wrong_password = auth::login(&pool, &keyring, "bob@example.com", "totally-wrong")
        .await
        .expect_err("wrong password should fail");
    let unknown_email = auth::login(&pool, &keyring, "nobody@example.com", "whatever1")
        .await
        .expect_err("unknown email should fail");

    assert!(matches!(wrong_password, AuthError::InvalidCredentials));
    assert!(matches!(unknown_email, AuthError::InvalidCredentials));
}

#[tokio::test]
async fn register_validates_username_password_email() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();

    let bad_username = auth::register(&pool, &keyring, "a", "ok@example.com", "goodpass1")
        .await
        .expect_err("too-short username should be rejected");
    assert!(matches!(bad_username, AuthError::Invalid(_)));

    let bad_chars = auth::register(&pool, &keyring, "bad user!", "ok2@example.com", "goodpass1")
        .await
        .expect_err("username with invalid characters should be rejected");
    assert!(matches!(bad_chars, AuthError::Invalid(_)));

    let bad_password = auth::register(&pool, &keyring, "okuser", "ok3@example.com", "short")
        .await
        .expect_err("too-short password should be rejected");
    assert!(matches!(bad_password, AuthError::Invalid(_)));

    let bad_email = auth::register(&pool, &keyring, "okuser2", "not-an-email", "goodpass1")
        .await
        .expect_err("email without @ should be rejected");
    assert!(matches!(bad_email, AuthError::Invalid(_)));
}

#[tokio::test]
async fn suspended_user_cannot_login() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();

    let user = auth::register(&pool, &keyring, "carol", "carol@example.com", "goodpass1")
        .await
        .expect("register should succeed");

    sqlx::query("UPDATE users SET status = 'suspended', email_verified_at=now() WHERE id = $1")
        .bind(user.id)
        .execute(&pool)
        .await
        .expect("failed to suspend user");

    let err = auth::login(&pool, &keyring, "carol@example.com", "goodpass1")
        .await
        .expect_err("suspended user should not be able to log in");

    assert!(matches!(err, AuthError::InvalidCredentials));
}

#[tokio::test]
async fn duplicate_registration_errors() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();

    auth::register(&pool, &keyring, "dave", "dave@example.com", "goodpass1")
        .await
        .expect("first register should succeed");

    let dup_email = auth::register(&pool, &keyring, "dave2", "dave@example.com", "goodpass1")
        .await
        .expect_err("duplicate email should be rejected");
    assert!(matches!(dup_email, AuthError::DuplicateEmail));

    let dup_username = auth::register(&pool, &keyring, "dave", "dave3@example.com", "goodpass1")
        .await
        .expect_err("duplicate username should be rejected");
    assert!(matches!(dup_username, AuthError::DuplicateUsername));
}

#[tokio::test]
async fn oauth_only_user_cannot_password_login() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();

    users::create_user(
        &pool,
        &keyring,
        users::NewUser {
            username: "erin",
            email: "erin@example.com",
            password_hash: None,
        },
    )
    .await
    .expect("create_user should succeed");
    sqlx::query("UPDATE users SET email_verified_at=now() WHERE username='erin'")
        .execute(&pool)
        .await
        .unwrap();

    let err = auth::login(&pool, &keyring, "erin@example.com", "whatever1")
        .await
        .expect_err("oauth-only user cannot password-login");

    assert!(matches!(err, AuthError::InvalidCredentials));
}
