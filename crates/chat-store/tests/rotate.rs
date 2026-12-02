mod common;

use chat_store::keyring::Keyring;
use chat_store::repo::{messages, users, RepoError};
use chat_store::rotate::{rotate_batch, RotateStats};
use common::test_pool;
use sqlx::PgPool;
use std::collections::HashMap;
use uuid::Uuid;

#[tokio::test]
async fn rotate_pending_email_and_ignore_consumed_receipt() {
    use chat_store::email_verification::*;
    let Some(pool) = test_pool().await else {
        return;
    };
    let key = VerificationKey::from_lookup(|_| Some(hex::encode([18; 32]))).unwrap();
    let now = time::OffsetDateTime::now_utc();
    let pending = begin_registration(
        &pool,
        &keyring_v1(),
        &key,
        RegistrationInput {
            username: "pending",
            email: "pending@example.com",
            password_hash: "fixture",
        },
        now,
    )
    .await
    .unwrap();
    let before: (Vec<u8>, Vec<u8>) = sqlx::query_as(
        "SELECT email_nonce,email_ciphertext FROM pending_registrations WHERE id=$1",
    )
    .bind(pending.meta.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let stats = rotate_batch(&pool, &keyring_v1_v2(), 10).await.unwrap();
    assert_eq!(stats.pending_registrations, 1);
    let (version, nonce, cipher): (i16, Vec<u8>, Vec<u8>) = sqlx::query_as(
        "SELECT key_version,email_nonce,email_ciphertext FROM pending_registrations WHERE id=$1",
    )
    .bind(pending.meta.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(version, 2);
    assert_ne!(before.0, nonce);
    assert_ne!(before.1, cipher);
    assert_eq!(
        chat_store::crypto::open(
            &keyring_v1_v2(),
            version,
            &nonce,
            &cipher,
            &chat_store::crypto::aad_pending_registration_email(pending.meta.id)
        )
        .unwrap(),
        b"pending@example.com"
    );
    verify_registration(
        &pool,
        &keyring_v1_v2(),
        &key,
        pending.meta.id,
        pending.verification_token.as_deref().unwrap(),
        1,
        &pending.code,
        now,
    )
    .await
    .unwrap();
    assert_eq!(
        rotate_batch(&pool, &keyring_v1_v2(), 10).await.unwrap(),
        RotateStats::default()
    );
}

#[tokio::test]
async fn corrupt_pending_email_rolls_back_its_entire_rotation_batch() {
    use chat_store::email_verification::*;
    let Some(pool) = test_pool().await else {
        return;
    };
    let key = VerificationKey::from_lookup(|_| Some(hex::encode([18; 32]))).unwrap();
    let now = time::OffsetDateTime::now_utc();
    for email in ["first@example.com", "second@example.com"] {
        begin_registration(
            &pool,
            &keyring_v1(),
            &key,
            RegistrationInput {
                username: "pending",
                email,
                password_hash: "fixture",
            },
            now,
        )
        .await
        .unwrap();
    }
    sqlx::query("UPDATE pending_registrations SET email_ciphertext=decode('00','hex') WHERE id=(SELECT id FROM pending_registrations ORDER BY id DESC LIMIT 1)")
        .execute(&pool).await.unwrap();
    assert!(rotate_batch(&pool, &keyring_v1_v2(), 10).await.is_err());
    let versions: Vec<i16> = sqlx::query_scalar("SELECT key_version FROM pending_registrations")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(versions, vec![1, 1]);
}

/// Keyring with only `APP_DATA_KEY_V1` set (current_version() == 1).
fn keyring_v1() -> Keyring {
    use base64::Engine;

    let mut map = HashMap::new();
    map.insert("APP_HMAC_KEY", hex::encode([5u8; 32]));
    map.insert(
        "APP_DATA_KEY_V1",
        base64::engine::general_purpose::STANDARD.encode([9u8; 32]),
    );
    Keyring::from_lookup(move |name| map.get(name).cloned()).expect("keyring should load")
}

/// Keyring with `APP_DATA_KEY_V1` (same key as `keyring_v1()`) and a new
/// `APP_DATA_KEY_V2` (current_version() == 2), as after a rotation.
fn keyring_v1_v2() -> Keyring {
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

async fn create_channel(pool: &PgPool) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO channels (id, type, name) VALUES ($1, 'group', 'test')")
        .bind(id)
        .execute(pool)
        .await
        .expect("failed to insert test channel");
    id
}

async fn key_version_of_user(pool: &PgPool, user_id: Uuid) -> i16 {
    sqlx::query_scalar("SELECT key_version FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(pool)
        .await
        .expect("failed to read user key_version")
}

async fn key_version_of_message(pool: &PgPool, message_id: Uuid) -> i16 {
    sqlx::query_scalar("SELECT key_version FROM messages WHERE id = $1")
        .bind(message_id)
        .fetch_one(pool)
        .await
        .expect("failed to read message key_version")
}

#[tokio::test]
async fn rotate_moves_v1_rows_to_v2_and_stays_readable() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let v1 = keyring_v1();
    let v1_v2 = keyring_v1_v2();

    let user = users::create_user(
        &pool,
        &v1,
        users::NewUser {
            username: "alice",
            email: "alice@example.com",
            password_hash: None,
        },
    )
    .await
    .expect("create_user should succeed");
    users::set_mfa_secret(&pool, &v1, user.id, b"totp-secret")
        .await
        .expect("set_mfa_secret should succeed");

    let channel_id = create_channel(&pool).await;
    let msg1 = messages::send_message(&pool, &v1, channel_id, user.id, Some("hello"), None, None)
        .await
        .expect("send_message should succeed");
    let msg2 = messages::send_message(
        &pool,
        &v1,
        channel_id,
        user.id,
        Some("world"),
        Some(b"[{\"url\":\"https://example.com/f.png\"}]"),
        None,
    )
    .await
    .expect("send_message should succeed");

    assert_eq!(key_version_of_user(&pool, user.id).await, 1);
    assert_eq!(key_version_of_message(&pool, msg1.id).await, 1);
    assert_eq!(key_version_of_message(&pool, msg2.id).await, 1);

    let stats = rotate_batch(&pool, &v1_v2, 100)
        .await
        .expect("rotate_batch should succeed");
    assert_eq!(
        stats,
        RotateStats {
            users: 1,
            messages: 2,
            ..RotateStats::default()
        }
    );

    assert_eq!(key_version_of_user(&pool, user.id).await, 2);
    assert_eq!(key_version_of_message(&pool, msg1.id).await, 2);
    assert_eq!(key_version_of_message(&pool, msg2.id).await, 2);

    // Still readable (and correct) after rotation.
    let found = users::find_by_email(&pool, &v1_v2, "alice@example.com")
        .await
        .expect("find_by_email should succeed")
        .expect("user should be found");
    assert_eq!(found.email, "alice@example.com");

    let (mfa_ciphertext, mfa_nonce): (Vec<u8>, Vec<u8>) =
        sqlx::query_as("SELECT mfa_secret_ciphertext, mfa_secret_nonce FROM users WHERE id = $1")
            .bind(user.id)
            .fetch_one(&pool)
            .await
            .expect("failed to read mfa columns");
    let opened_mfa = chat_store::crypto::open(
        &v1_v2,
        2,
        &mfa_nonce,
        &mfa_ciphertext,
        &chat_store::crypto::aad_mfa(user.id),
    )
    .expect("mfa secret should decrypt after rotation");
    assert_eq!(opened_mfa, b"totp-secret");

    let listed = messages::list_messages(&pool, &v1_v2, channel_id, None, 10)
        .await
        .expect("list_messages should succeed");
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].content.as_deref(), Some("world"));
    assert_eq!(
        listed[0].attachments.as_deref(),
        Some(&b"[{\"url\":\"https://example.com/f.png\"}]"[..])
    );
    assert_eq!(listed[1].content.as_deref(), Some("hello"));
}

#[tokio::test]
async fn rotate_is_idempotent() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let v1 = keyring_v1();
    let v1_v2 = keyring_v1_v2();

    users::create_user(
        &pool,
        &v1,
        users::NewUser {
            username: "bob",
            email: "bob@example.com",
            password_hash: None,
        },
    )
    .await
    .expect("create_user should succeed");

    let first = rotate_batch(&pool, &v1_v2, 100)
        .await
        .expect("first rotate_batch should succeed");
    assert_eq!(
        first,
        RotateStats {
            users: 1,
            messages: 0,
            ..RotateStats::default()
        }
    );

    let second = rotate_batch(&pool, &v1_v2, 100)
        .await
        .expect("second rotate_batch should succeed");
    assert_eq!(
        second,
        RotateStats {
            users: 0,
            messages: 0,
            ..RotateStats::default()
        }
    );
}

#[tokio::test]
async fn rotate_respects_batch_size() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let v1 = keyring_v1();
    let v1_v2 = keyring_v1_v2();

    for name in ["carol", "dave", "erin"] {
        users::create_user(
            &pool,
            &v1,
            users::NewUser {
                username: name,
                email: &format!("{name}@example.com"),
                password_hash: None,
            },
        )
        .await
        .expect("create_user should succeed");
    }

    let mut total = RotateStats::default();
    for _ in 0..3 {
        let stats = rotate_batch(&pool, &v1_v2, 1)
            .await
            .expect("rotate_batch should succeed");
        assert_eq!(
            stats,
            RotateStats {
                users: 1,
                messages: 0,
                ..RotateStats::default()
            },
            "each call with batch=1 should rotate exactly one stale user row"
        );
        total.users += stats.users;
    }
    assert_eq!(total.users, 3);

    let done = rotate_batch(&pool, &v1_v2, 1)
        .await
        .expect("rotate_batch should succeed");
    assert_eq!(
        done,
        RotateStats {
            users: 0,
            messages: 0,
            ..RotateStats::default()
        }
    );
}

#[tokio::test]
async fn rotate_aborts_row_on_tamper() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let v1 = keyring_v1();
    let v1_v2 = keyring_v1_v2();

    let first = users::create_user(
        &pool,
        &v1,
        users::NewUser {
            username: "frank",
            email: "frank@example.com",
            password_hash: None,
        },
    )
    .await
    .expect("create_user should succeed");
    let second = users::create_user(
        &pool,
        &v1,
        users::NewUser {
            username: "grace",
            email: "grace@example.com",
            password_hash: None,
        },
    )
    .await
    .expect("create_user should succeed");

    // Rotate just the first (lower-uuid, so selected first by `ORDER BY id`) row, leaving
    // it committed under v2 before the tamper below.
    let first_batch = rotate_batch(&pool, &v1_v2, 1)
        .await
        .expect("rotating the first row should succeed");
    assert_eq!(
        first_batch,
        RotateStats {
            users: 1,
            messages: 0,
            ..RotateStats::default()
        }
    );
    assert_eq!(key_version_of_user(&pool, first.id).await, 2);

    // Corrupt the second (still-stale) row's email ciphertext.
    sqlx::query("UPDATE users SET email_ciphertext = '\\xdeadbeef' WHERE id = $1")
        .bind(second.id)
        .execute(&pool)
        .await
        .expect("failed to corrupt ciphertext");

    let err = rotate_batch(&pool, &v1_v2, 10)
        .await
        .expect_err("rotate_batch should fail on a tampered row");
    match err {
        RepoError::Crypto(chat_store::crypto::CryptoError::Decrypt) => {}
        other => panic!("expected Crypto(Decrypt), got {other:?}"),
    }

    // The tampered row is unchanged (still stale, still corrupted).
    assert_eq!(key_version_of_user(&pool, second.id).await, 1);
    // The previously-rotated row is unaffected by the later failing batch.
    assert_eq!(key_version_of_user(&pool, first.id).await, 2);
}
