mod common;

use chat_store::keyring::Keyring;
use chat_store::repo::{users, RepoError};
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

/// Keyring after a "rotation": same `APP_DATA_KEY_V1` as `test_keyring()` (so values sealed
/// under v1 still open), plus a new `APP_DATA_KEY_V2` (so `current_version() == 2`).
fn test_keyring_v1_v2() -> Keyring {
    use base64::Engine;

    let mut map = HashMap::new();
    map.insert("APP_HMAC_KEY", hex::encode([5u8; 32]));
    map.insert(
        "APP_DATA_KEY_V1",
        base64::engine::general_purpose::STANDARD.encode([9u8; 32]),
    );
    map.insert(
        "APP_DATA_KEY_V2",
        base64::engine::general_purpose::STANDARD.encode([13u8; 32]),
    );
    Keyring::from_lookup(move |name| map.get(name).cloned()).expect("keyring should load")
}

#[tokio::test]
async fn create_then_find_by_normalized_email() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();

    let created = users::create_user(
        &pool,
        &keyring,
        users::NewUser {
            username: "alice",
            email: "Foo@Bar.com",
            password_hash: None,
        },
    )
    .await
    .expect("create_user should succeed");
    assert_eq!(created.email, "foo@bar.com");

    let found = users::find_by_email(&pool, &keyring, "  foo@bar.com ")
        .await
        .expect("find_by_email should succeed")
        .expect("user should be found");

    assert_eq!(found.id, created.id);
    assert_eq!(found.email, "foo@bar.com");
    assert_eq!(found.username, "alice");
    assert_eq!(found.status, "active");
    assert_eq!(found.role, "user");
    assert!(!found.mfa_enabled);
}

#[tokio::test]
async fn duplicate_email_in_other_case_is_rejected() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();

    users::create_user(
        &pool,
        &keyring,
        users::NewUser {
            username: "bob",
            email: "same@example.com",
            password_hash: None,
        },
    )
    .await
    .expect("first create_user should succeed");

    let err = users::create_user(
        &pool,
        &keyring,
        users::NewUser {
            username: "bob2",
            email: "  SAME@Example.com ",
            password_hash: None,
        },
    )
    .await
    .expect_err("second create_user with same email (different case) should fail");

    assert!(matches!(err, RepoError::DuplicateEmail));
}

#[tokio::test]
async fn email_not_stored_in_plaintext() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();

    let created = users::create_user(
        &pool,
        &keyring,
        users::NewUser {
            username: "carol",
            email: "foo@bar.com",
            password_hash: None,
        },
    )
    .await
    .expect("create_user should succeed");

    let ciphertext: Vec<u8> =
        sqlx::query_scalar("SELECT email_ciphertext FROM users WHERE id = $1")
            .bind(created.id)
            .fetch_one(&pool)
            .await
            .expect("failed to read raw email_ciphertext");

    let haystack = String::from_utf8_lossy(&ciphertext);
    assert!(
        !haystack.contains("foo@bar.com"),
        "ciphertext must not contain the plaintext email bytes"
    );
}

#[tokio::test]
async fn row_with_unknown_key_version_errors() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();

    let created = users::create_user(
        &pool,
        &keyring,
        users::NewUser {
            username: "dave",
            email: "dave@example.com",
            password_hash: None,
        },
    )
    .await
    .expect("create_user should succeed");

    sqlx::query("UPDATE users SET key_version = 99 WHERE id = $1")
        .bind(created.id)
        .execute(&pool)
        .await
        .expect("failed to corrupt key_version");

    let err = users::find_by_email(&pool, &keyring, "dave@example.com")
        .await
        .expect_err("find_by_email should fail for an unknown key version");

    match err {
        RepoError::Crypto(chat_store::crypto::CryptoError::UnknownKeyVersion(99)) => {}
        other => panic!("expected Crypto(UnknownKeyVersion(99)), got {other:?}"),
    }
}

#[tokio::test]
async fn re_register_after_soft_delete_succeeds() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();

    let first = users::create_user(
        &pool,
        &keyring,
        users::NewUser {
            username: "erin",
            email: "erin@example.com",
            password_hash: None,
        },
    )
    .await
    .expect("first create_user should succeed");

    users::soft_delete_user(&pool, first.id)
        .await
        .expect("soft_delete_user should succeed");

    // Same username and email should now be free to re-register.
    let second = users::create_user(
        &pool,
        &keyring,
        users::NewUser {
            username: "erin",
            email: "erin@example.com",
            password_hash: None,
        },
    )
    .await
    .expect("re-registering after soft delete should succeed");

    assert_ne!(first.id, second.id);

    // Lookup only finds the new, non-deleted user.
    let found = users::find_by_email(&pool, &keyring, "erin@example.com")
        .await
        .expect("find_by_email should succeed")
        .expect("the new user should be found");
    assert_eq!(found.id, second.id);
}

#[tokio::test]
async fn mfa_secret_roundtrip_and_not_swappable_with_email() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();

    let created = users::create_user(
        &pool,
        &keyring,
        users::NewUser {
            username: "frank",
            email: "frank@example.com",
            password_hash: None,
        },
    )
    .await
    .expect("create_user should succeed");

    let secret = b"totp-secret-bytes";
    users::set_mfa_secret(&pool, &keyring, created.id, secret)
        .await
        .expect("set_mfa_secret should succeed");

    let (ciphertext, nonce, key_version, mfa_enabled): (Vec<u8>, Vec<u8>, i16, bool) = sqlx::query_as(
        "SELECT mfa_secret_ciphertext, mfa_secret_nonce, key_version, mfa_enabled FROM users WHERE id = $1",
    )
    .bind(created.id)
    .fetch_one(&pool)
    .await
    .expect("failed to read raw mfa secret columns");

    assert!(mfa_enabled);

    let opened = chat_store::crypto::open(
        &keyring,
        key_version,
        &nonce,
        &ciphertext,
        &chat_store::crypto::aad_mfa(created.id),
    )
    .expect("mfa secret should decrypt with its own AAD");
    assert_eq!(opened, secret);

    // Swap the email ciphertext/nonce into the mfa columns: same user id, but sealed under
    // the email AAD, not the mfa AAD, so opening it as an mfa secret must fail.
    sqlx::query(
        "UPDATE users SET mfa_secret_ciphertext = email_ciphertext, mfa_secret_nonce = email_nonce \
         WHERE id = $1",
    )
    .bind(created.id)
    .execute(&pool)
    .await
    .expect("failed to swap columns");

    let (swapped_ciphertext, swapped_nonce): (Vec<u8>, Vec<u8>) =
        sqlx::query_as("SELECT mfa_secret_ciphertext, mfa_secret_nonce FROM users WHERE id = $1")
            .bind(created.id)
            .fetch_one(&pool)
            .await
            .expect("failed to read swapped columns");

    let err = chat_store::crypto::open(
        &keyring,
        key_version,
        &swapped_nonce,
        &swapped_ciphertext,
        &chat_store::crypto::aad_mfa(created.id),
    )
    .expect_err("email ciphertext must not decrypt as an mfa secret (AAD mismatch)");
    assert_eq!(err, chat_store::crypto::CryptoError::Decrypt);
}

#[tokio::test]
async fn set_mfa_secret_does_not_change_the_row_key_version() {
    let Some(pool) = test_pool().await else {
        return;
    };

    // Create the user while only V1 exists, so the email is sealed (and key_version
    // recorded) under version 1.
    let v1_keyring = test_keyring();
    let created = users::create_user(
        &pool,
        &v1_keyring,
        users::NewUser {
            username: "grace",
            email: "grace@example.com",
            password_hash: None,
        },
    )
    .await
    .expect("create_user should succeed");
    assert_eq!(created.key_version, 1);

    // Set the mfa secret using a "post-rotation" keyring that still has V1 (so the old
    // email can still be opened) but whose current_version() is 2. If set_mfa_secret
    // resealed under current_version(), it would bump the shared key_version column to 2
    // even though the email ciphertext is still sealed under V1.
    let v1_v2_keyring = test_keyring_v1_v2();
    assert_eq!(v1_v2_keyring.current_version(), 2);

    let secret = b"totp-secret-after-rotation";
    users::set_mfa_secret(&pool, &v1_v2_keyring, created.id, secret)
        .await
        .expect("set_mfa_secret should succeed");

    let key_version: i16 = sqlx::query_scalar("SELECT key_version FROM users WHERE id = $1")
        .bind(created.id)
        .fetch_one(&pool)
        .await
        .expect("failed to read key_version");
    assert_eq!(
        key_version, 1,
        "key_version must stay pinned to the version the email was sealed under"
    );

    // The email (sealed under V1) must still decrypt correctly via the post-rotation
    // keyring, since set_mfa_secret did not move the row to version 2.
    let found = users::find_by_email(&pool, &v1_v2_keyring, "grace@example.com")
        .await
        .expect("find_by_email should succeed")
        .expect("user should be found");
    assert_eq!(found.email, "grace@example.com");
    assert_eq!(found.key_version, 1);

    // The mfa secret (sealed under V1, per the row's pinned key_version) must round-trip
    // too.
    let (ciphertext, nonce): (Vec<u8>, Vec<u8>) =
        sqlx::query_as("SELECT mfa_secret_ciphertext, mfa_secret_nonce FROM users WHERE id = $1")
            .bind(created.id)
            .fetch_one(&pool)
            .await
            .expect("failed to read raw mfa secret columns");

    let opened = chat_store::crypto::open(
        &v1_v2_keyring,
        key_version,
        &nonce,
        &ciphertext,
        &chat_store::crypto::aad_mfa(created.id),
    )
    .expect("mfa secret should decrypt under the pinned key_version");
    assert_eq!(opened, secret);
}
