mod common;

use chat_store::keyring::Keyring;
use chat_store::repo::{messages, RepoError};
use common::test_pool;
use sqlx::PgPool;
use std::collections::HashMap;
use uuid::Uuid;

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

/// Inserts a bare `channels` row (no members needed for these repo-level tests) and
/// returns its id.
async fn create_channel(pool: &PgPool) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO channels (id, type, name) VALUES ($1, 'group', 'test')")
        .bind(id)
        .execute(pool)
        .await
        .expect("failed to insert test channel");
    id
}

/// Inserts a bare `users` row directly (bypassing the users repo's email encryption,
/// which isn't relevant to message repo tests) and returns its id.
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
    id
}

#[tokio::test]
async fn send_and_list_roundtrip_newest_first() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();
    let channel_id = create_channel(&pool).await;
    let sender_id = create_user(&pool, "alice").await;

    let first = messages::send_message(
        &pool,
        &keyring,
        channel_id,
        sender_id,
        Some("hello"),
        None,
        None,
    )
    .await
    .expect("send_message should succeed");
    let second = messages::send_message(
        &pool,
        &keyring,
        channel_id,
        sender_id,
        Some("world"),
        None,
        None,
    )
    .await
    .expect("send_message should succeed");

    let listed = messages::list_messages(&pool, &keyring, channel_id, None, 10)
        .await
        .expect("list_messages should succeed");

    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].id, second.id);
    assert_eq!(listed[0].content.as_deref(), Some("world"));
    assert_eq!(listed[1].id, first.id);
    assert_eq!(listed[1].content.as_deref(), Some("hello"));
}

#[tokio::test]
async fn pagination_cursor_returns_older_page() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();
    let channel_id = create_channel(&pool).await;
    let sender_id = create_user(&pool, "bob").await;

    let mut sent = Vec::new();
    for i in 0..5 {
        let msg = messages::send_message(
            &pool,
            &keyring,
            channel_id,
            sender_id,
            Some(&format!("msg {i}")),
            None,
            None,
        )
        .await
        .expect("send_message should succeed");
        sent.push(msg);
    }

    let first_page = messages::list_messages(&pool, &keyring, channel_id, None, 2)
        .await
        .expect("list_messages should succeed");
    assert_eq!(first_page.len(), 2);
    assert_eq!(first_page[0].id, sent[4].id);
    assert_eq!(first_page[1].id, sent[3].id);

    let second_page =
        messages::list_messages(&pool, &keyring, channel_id, Some(first_page[1].id), 2)
            .await
            .expect("list_messages should succeed");
    assert_eq!(second_page.len(), 2);
    assert_eq!(second_page[0].id, sent[2].id);
    assert_eq!(second_page[1].id, sent[1].id);
}

#[tokio::test]
async fn edit_changes_nonce_and_sets_edited_at() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();
    let channel_id = create_channel(&pool).await;
    let sender_id = create_user(&pool, "carol").await;

    let sent = messages::send_message(
        &pool,
        &keyring,
        channel_id,
        sender_id,
        Some("original"),
        None,
        None,
    )
    .await
    .expect("send_message should succeed");

    let nonce_before: Vec<u8> =
        sqlx::query_scalar("SELECT content_nonce FROM messages WHERE id = $1")
            .bind(sent.id)
            .fetch_one(&pool)
            .await
            .expect("failed to read nonce before edit");
    assert!(sent.edited_at.is_none());

    let edited = messages::edit_message(&pool, &keyring, sent.id, sender_id, "updated")
        .await
        .expect("edit_message should succeed");

    assert_eq!(edited.content.as_deref(), Some("updated"));
    assert!(edited.edited_at.is_some());

    let nonce_after: Vec<u8> =
        sqlx::query_scalar("SELECT content_nonce FROM messages WHERE id = $1")
            .bind(sent.id)
            .fetch_one(&pool)
            .await
            .expect("failed to read nonce after edit");

    assert_ne!(
        nonce_before, nonce_after,
        "edit must use a fresh nonce, never reuse the send nonce"
    );
}

#[tokio::test]
async fn edit_by_non_sender_is_not_found() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();
    let channel_id = create_channel(&pool).await;
    let sender_id = create_user(&pool, "dave").await;
    let other_id = create_user(&pool, "eve").await;

    let sent = messages::send_message(
        &pool,
        &keyring,
        channel_id,
        sender_id,
        Some("original"),
        None,
        None,
    )
    .await
    .expect("send_message should succeed");

    let err = messages::edit_message(&pool, &keyring, sent.id, other_id, "hijacked")
        .await
        .expect_err("edit by a non-sender should fail");

    assert!(matches!(err, RepoError::NotFound));
}

#[tokio::test]
async fn attachment_only_message_has_null_content() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();
    let channel_id = create_channel(&pool).await;
    let sender_id = create_user(&pool, "frank").await;

    let sent = messages::send_message(
        &pool,
        &keyring,
        channel_id,
        sender_id,
        None,
        Some(b"[{\"url\":\"https://example.com/f.png\"}]"),
        None,
    )
    .await
    .expect("send_message should succeed");

    assert!(sent.content.is_none());
    assert_eq!(
        sent.attachments.as_deref(),
        Some(&b"[{\"url\":\"https://example.com/f.png\"}]"[..])
    );

    let listed = messages::list_messages(&pool, &keyring, channel_id, None, 10)
        .await
        .expect("list_messages should succeed");
    assert_eq!(listed.len(), 1);
    assert!(listed[0].content.is_none());
    assert_eq!(
        listed[0].attachments.as_deref(),
        Some(&b"[{\"url\":\"https://example.com/f.png\"}]"[..])
    );
}

#[tokio::test]
async fn ciphertext_moved_to_other_channel_fails_to_decrypt() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();
    let channel_a = create_channel(&pool).await;
    let channel_b = create_channel(&pool).await;
    let sender_id = create_user(&pool, "grace").await;

    let sent = messages::send_message(
        &pool,
        &keyring,
        channel_a,
        sender_id,
        Some("secret in channel a"),
        None,
        None,
    )
    .await
    .expect("send_message should succeed");

    sqlx::query("UPDATE messages SET channel_id = $1 WHERE id = $2")
        .bind(channel_b)
        .bind(sent.id)
        .execute(&pool)
        .await
        .expect("failed to move message to another channel");

    let err = messages::list_messages(&pool, &keyring, channel_b, None, 10)
        .await
        .expect_err("message moved to another channel must fail to decrypt (AAD mismatch)");

    match err {
        RepoError::Crypto(chat_store::crypto::CryptoError::Decrypt) => {}
        other => panic!("expected Crypto(Decrypt), got {other:?}"),
    }
}

#[tokio::test]
async fn soft_deleted_excluded_from_list() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();
    let channel_id = create_channel(&pool).await;
    let sender_id = create_user(&pool, "heidi").await;

    let kept = messages::send_message(
        &pool,
        &keyring,
        channel_id,
        sender_id,
        Some("kept"),
        None,
        None,
    )
    .await
    .expect("send_message should succeed");
    let removed = messages::send_message(
        &pool,
        &keyring,
        channel_id,
        sender_id,
        Some("removed"),
        None,
        None,
    )
    .await
    .expect("send_message should succeed");

    messages::delete_message(&pool, removed.id)
        .await
        .expect("delete_message should succeed");

    let listed = messages::list_messages(&pool, &keyring, channel_id, None, 10)
        .await
        .expect("list_messages should succeed");

    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, kept.id);
}

#[tokio::test]
async fn send_updates_channel_last_message() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();
    let channel_id = create_channel(&pool).await;
    let sender_id = create_user(&pool, "ivan").await;

    let sent = messages::send_message(
        &pool,
        &keyring,
        channel_id,
        sender_id,
        Some("hi"),
        None,
        None,
    )
    .await
    .expect("send_message should succeed");

    let (last_message_id, last_message_at): (Option<Uuid>, Option<time::OffsetDateTime>) =
        sqlx::query_as("SELECT last_message_id, last_message_at FROM channels WHERE id = $1")
            .bind(channel_id)
            .fetch_one(&pool)
            .await
            .expect("failed to read channel row");

    assert_eq!(last_message_id, Some(sent.id));
    assert!(last_message_at.is_some());
}

#[tokio::test]
async fn list_with_senders_carries_display_name_and_excludes_deleted() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();
    let channel_id = create_channel(&pool).await;
    let sender_id = create_user(&pool, "judy").await;
    sqlx::query("INSERT INTO user_profiles (user_id, display_name) VALUES ($1, $2)")
        .bind(sender_id)
        .bind("Judy J.")
        .execute(&pool)
        .await
        .expect("failed to insert test user profile");

    let kept = messages::send_message(
        &pool,
        &keyring,
        channel_id,
        sender_id,
        Some("hello"),
        None,
        None,
    )
    .await
    .expect("send_message should succeed");
    let removed = messages::send_message(
        &pool,
        &keyring,
        channel_id,
        sender_id,
        Some("gone"),
        None,
        None,
    )
    .await
    .expect("send_message should succeed");
    messages::delete_message(&pool, removed.id)
        .await
        .expect("delete_message should succeed");

    let listed = messages::list_with_senders(&pool, &keyring, channel_id, None, 10)
        .await
        .expect("list_with_senders should succeed");

    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].message.id, kept.id);
    assert_eq!(listed[0].sender_display_name.as_deref(), Some("Judy J."));
}

#[tokio::test]
async fn message_owner_hides_deleted_and_unknown_messages() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let keyring = test_keyring();
    let channel_id = create_channel(&pool).await;
    let sender_id = create_user(&pool, "karl").await;

    let sent = messages::send_message(
        &pool,
        &keyring,
        channel_id,
        sender_id,
        Some("hi"),
        None,
        None,
    )
    .await
    .expect("send_message should succeed");

    let owner = messages::message_owner(&pool, sent.id)
        .await
        .expect("message_owner should succeed")
        .expect("message should be found");
    assert_eq!(owner, (channel_id, Some(sender_id)));

    assert_eq!(
        messages::message_owner(&pool, Uuid::now_v7())
            .await
            .expect("message_owner should succeed"),
        None,
        "an unknown message id must look identical to a deleted one"
    );

    messages::delete_message(&pool, sent.id)
        .await
        .expect("delete_message should succeed");
    assert_eq!(
        messages::message_owner(&pool, sent.id)
            .await
            .expect("message_owner should succeed"),
        None,
        "a soft-deleted message must no longer be resolvable by message_owner"
    );
}
