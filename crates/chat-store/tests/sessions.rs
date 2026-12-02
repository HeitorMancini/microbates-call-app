mod common;

use chat_store::auth::{self, AuthError};
use chat_store::keyring::Keyring;
use chat_store::sessions;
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

async fn registered_user(pool: &sqlx::PgPool, keyring: &Keyring) -> chat_store::repo::users::User {
    let user = auth::register(pool, keyring, "frank", "frank@example.com", "goodpass1")
        .await
        .expect("register should succeed");
    sqlx::query("UPDATE users SET email_verified_at=now() WHERE id=$1")
        .bind(user.id)
        .execute(pool)
        .await
        .unwrap();
    user
}

#[tokio::test]
async fn unverified_account_cannot_create_session() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let ring = test_keyring();
    let user = auth::register(&pool, &ring, "pending", "pending@example.com", "goodpass1")
        .await
        .unwrap();
    assert!(matches!(
        sessions::create_session(&pool, user.id, None, None).await,
        Err(chat_store::repo::RepoError::Forbidden)
    ));
}

#[tokio::test]
async fn eligibility_changes_gate_existing_sessions_and_preserve_legacy_accounts() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let ring = test_keyring();
    let user = registered_user(&pool, &ring).await;
    let session = sessions::create_session(&pool, user.id, None, None)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE users SET email_verified_at=NULL,email_verification_required=true WHERE id=$1",
    )
    .bind(user.id)
    .execute(&pool)
    .await
    .unwrap();
    assert!(!sessions::session_is_active(&pool, session.session_id)
        .await
        .unwrap());
    assert!(matches!(
        sessions::rotate_session(&pool, session.session_id, &session.refresh_token).await,
        Err(AuthError::Expired)
    ));
    sqlx::query("UPDATE users SET email_verification_required=false WHERE id=$1")
        .bind(user.id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(sessions::session_is_active(&pool, session.session_id)
        .await
        .unwrap());
    let rotated = sessions::rotate_session(&pool, session.session_id, &session.refresh_token)
        .await
        .unwrap();
    assert_ne!(rotated.refresh_token, session.refresh_token);
}

#[test]
fn new_session_debug_redacts_token() {
    let session = sessions::NewSession {
        session_id: uuid::Uuid::nil(),
        refresh_token: "super-secret-token".to_string(),
    };

    let debug_output = format!("{session:?}");

    assert!(!debug_output.contains("super-secret-token"));
    assert!(debug_output.contains("<redacted>"));
}

#[tokio::test]
async fn rotate_returns_new_token_and_old_one_is_rejected_as_reuse() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();
    let user = registered_user(&pool, &keyring).await;

    let session = sessions::create_session(&pool, user.id, Some("test-agent"), None)
        .await
        .expect("create_session should succeed");

    let rotated = sessions::rotate_session(&pool, session.session_id, &session.refresh_token)
        .await
        .expect("rotating with the valid token should succeed");
    assert_ne!(rotated.refresh_token, session.refresh_token);
    assert_eq!(rotated.session_id, session.session_id);

    let err = sessions::rotate_session(&pool, session.session_id, &session.refresh_token)
        .await
        .expect_err("reusing the old (already-rotated) token should fail");
    assert!(matches!(err, AuthError::Reuse));
}

#[tokio::test]
async fn reuse_revokes_session() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();
    let user = registered_user(&pool, &keyring).await;

    let session = sessions::create_session(&pool, user.id, None, None)
        .await
        .expect("create_session should succeed");

    sessions::rotate_session(&pool, session.session_id, &session.refresh_token)
        .await
        .expect("first rotation should succeed");

    // Replay the now-stale original token: this should be treated as reuse and revoke
    // the session.
    let _ = sessions::rotate_session(&pool, session.session_id, &session.refresh_token).await;

    let active = sessions::session_is_active(&pool, session.session_id)
        .await
        .expect("session_is_active should succeed");
    assert!(!active, "session should be revoked after a reuse attempt");
}

#[tokio::test]
async fn expired_session_rejected() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();
    let user = registered_user(&pool, &keyring).await;

    let session = sessions::create_session(&pool, user.id, None, None)
        .await
        .expect("create_session should succeed");

    sqlx::query("UPDATE user_sessions SET expires_at = now() - interval '1 second' WHERE id = $1")
        .bind(session.session_id)
        .execute(&pool)
        .await
        .expect("failed to expire session");

    let err = sessions::rotate_session(&pool, session.session_id, &session.refresh_token)
        .await
        .expect_err("expired session should be rejected");
    assert!(matches!(err, AuthError::Expired));

    let active = sessions::session_is_active(&pool, session.session_id)
        .await
        .expect("session_is_active should succeed");
    assert!(!active);
}

#[tokio::test]
async fn unknown_session_rotate_is_expired() {
    let Some(pool) = test_pool().await else {
        return;
    };

    let err = sessions::rotate_session(&pool, uuid::Uuid::now_v7(), "bogus-token")
        .await
        .expect_err("unknown session should fail");
    assert!(matches!(err, AuthError::Expired));
}

#[tokio::test]
async fn refresh_token_not_stored_in_plaintext() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();
    let user = registered_user(&pool, &keyring).await;

    let session = sessions::create_session(&pool, user.id, None, None)
        .await
        .expect("create_session should succeed");

    let stored_hash: Vec<u8> =
        sqlx::query_scalar("SELECT refresh_token_hash FROM user_sessions WHERE id = $1")
            .bind(session.session_id)
            .fetch_one(&pool)
            .await
            .expect("failed to read raw refresh_token_hash");

    assert_ne!(stored_hash, session.refresh_token.as_bytes());
    let haystack = String::from_utf8_lossy(&stored_hash);
    assert!(!haystack.contains(&session.refresh_token));
}

#[tokio::test]
async fn revoke_session_makes_it_inactive() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();
    let user = registered_user(&pool, &keyring).await;

    let session = sessions::create_session(&pool, user.id, None, None)
        .await
        .expect("create_session should succeed");

    sessions::revoke_session(&pool, session.session_id)
        .await
        .expect("revoke_session should succeed");

    let active = sessions::session_is_active(&pool, session.session_id)
        .await
        .expect("session_is_active should succeed");
    assert!(!active);
}
