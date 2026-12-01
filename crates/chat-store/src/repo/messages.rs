//! Message repository: encrypted content/attachments over the `messages` table, with
//! `channels.last_message_id`/`last_message_at` kept in sync and cursor-based pagination
//! for channel history.

use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use super::RepoError;
use crate::crypto::{aad_attachments, aad_message, open, seal_with_version, CryptoError};
use crate::keyring::Keyring;

/// A message row with its content/attachments decrypted back to plaintext.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub id: Uuid,
    pub channel_id: Uuid,
    pub sender_id: Option<Uuid>,
    pub content: Option<String>,
    pub attachments: Option<Vec<u8>>,
    pub reply_to_id: Option<Uuid>,
    pub created_at: OffsetDateTime,
    pub edited_at: Option<OffsetDateTime>,
}

/// Raw row shape as stored, before content/attachments are decrypted.
#[derive(sqlx::FromRow)]
struct MessageRow {
    id: Uuid,
    channel_id: Uuid,
    sender_id: Option<Uuid>,
    content_ciphertext: Option<Vec<u8>>,
    content_nonce: Option<Vec<u8>>,
    attachments_ciphertext: Option<Vec<u8>>,
    attachments_nonce: Option<Vec<u8>>,
    key_version: i16,
    reply_to_id: Option<Uuid>,
    created_at: OffsetDateTime,
    edited_at: Option<OffsetDateTime>,
}

impl MessageRow {
    fn decrypt(self, keyring: &Keyring) -> Result<Message, RepoError> {
        let content = match (self.content_ciphertext, self.content_nonce) {
            (Some(ciphertext), Some(nonce)) => {
                let plaintext = open(
                    keyring,
                    self.key_version,
                    &nonce,
                    &ciphertext,
                    &aad_message(self.channel_id, self.id),
                )?;
                Some(String::from_utf8(plaintext).map_err(|_| CryptoError::Decrypt)?)
            }
            _ => None,
        };

        let attachments = match (self.attachments_ciphertext, self.attachments_nonce) {
            (Some(ciphertext), Some(nonce)) => Some(open(
                keyring,
                self.key_version,
                &nonce,
                &ciphertext,
                &aad_attachments(self.channel_id, self.id),
            )?),
            _ => None,
        };

        Ok(Message {
            id: self.id,
            channel_id: self.channel_id,
            sender_id: self.sender_id,
            content,
            attachments,
            reply_to_id: self.reply_to_id,
            created_at: self.created_at,
            edited_at: self.edited_at,
        })
    }
}

const MESSAGE_ROW_COLUMNS: &str = "id, channel_id, sender_id, content_ciphertext, \
     content_nonce, attachments_ciphertext, attachments_nonce, key_version, reply_to_id, \
     created_at, edited_at";

/// Sends a message: seals `content` and/or `attachments` (at least conceptually one of
/// them should be present, though neither is enforced here) under a single key version,
/// inserts the row, and updates the channel's `last_message_id`/`last_message_at` in the
/// same transaction. The message id is generated as a UUIDv7 before sealing, since it is
/// part of both fields' AAD.
pub async fn send_message(
    pool: &PgPool,
    keyring: &Keyring,
    channel_id: Uuid,
    sender_id: Uuid,
    content: Option<&str>,
    attachments: Option<&[u8]>,
    reply_to: Option<Uuid>,
) -> Result<Message, RepoError> {
    let id = Uuid::now_v7();
    let key_version = keyring.current_version();

    let sealed_content = content
        .map(|c| {
            seal_with_version(
                keyring,
                key_version,
                c.as_bytes(),
                &aad_message(channel_id, id),
            )
        })
        .transpose()?;
    let sealed_attachments = attachments
        .map(|a| seal_with_version(keyring, key_version, a, &aad_attachments(channel_id, id)))
        .transpose()?;

    let mut tx = pool.begin().await?;

    sqlx::query(
        "INSERT INTO messages (id, channel_id, sender_id, content_ciphertext, content_nonce, \
         attachments_ciphertext, attachments_nonce, key_version, reply_to_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(id)
    .bind(channel_id)
    .bind(sender_id)
    .bind(sealed_content.as_ref().map(|s| s.ciphertext.as_slice()))
    .bind(sealed_content.as_ref().map(|s| s.nonce.as_slice()))
    .bind(sealed_attachments.as_ref().map(|s| s.ciphertext.as_slice()))
    .bind(sealed_attachments.as_ref().map(|s| s.nonce.as_slice()))
    .bind(key_version)
    .bind(reply_to)
    .execute(&mut *tx)
    .await?;

    sqlx::query("UPDATE channels SET last_message_id = $1, last_message_at = now() WHERE id = $2")
        .bind(id)
        .bind(channel_id)
        .execute(&mut *tx)
        .await?;

    let row: MessageRow = sqlx::query_as(&format!(
        "SELECT {MESSAGE_ROW_COLUMNS} FROM messages WHERE id = $1",
    ))
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    row.decrypt(keyring)
}

/// Edits a message's content in place: only the original sender may edit, a fresh nonce
/// is used, and `edited_at` is set. The content is resealed under the row's existing
/// `key_version` (not necessarily the keyring's current version), so a row whose
/// attachments were sealed under an older version is never left with mixed versions
/// across its encrypted fields.
pub async fn edit_message(
    pool: &PgPool,
    keyring: &Keyring,
    message_id: Uuid,
    editor_id: Uuid,
    content: &str,
) -> Result<Message, RepoError> {
    let mut tx = pool.begin().await?;

    let existing: Option<(Uuid, i16)> = sqlx::query_as(
        "SELECT channel_id, key_version FROM messages WHERE id = $1 AND sender_id = $2 \
         AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(message_id)
    .bind(editor_id)
    .fetch_optional(&mut *tx)
    .await?;

    let Some((channel_id, key_version)) = existing else {
        return Err(RepoError::NotFound);
    };

    let sealed = seal_with_version(
        keyring,
        key_version,
        content.as_bytes(),
        &aad_message(channel_id, message_id),
    )?;

    sqlx::query(
        "UPDATE messages SET content_ciphertext = $1, content_nonce = $2, edited_at = now() \
         WHERE id = $3",
    )
    .bind(sealed.ciphertext.as_slice())
    .bind(sealed.nonce.as_slice())
    .bind(message_id)
    .execute(&mut *tx)
    .await?;

    let row: MessageRow = sqlx::query_as(&format!(
        "SELECT {MESSAGE_ROW_COLUMNS} FROM messages WHERE id = $1",
    ))
    .bind(message_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    row.decrypt(keyring)
}

/// Lists messages in a channel, newest first, excluding soft-deleted rows. `before`, when
/// set, acts as a cursor: only messages with `id < before` are returned (i.e. the page
/// strictly older than that message).
pub async fn list_messages(
    pool: &PgPool,
    keyring: &Keyring,
    channel_id: Uuid,
    before: Option<Uuid>,
    limit: i64,
) -> Result<Vec<Message>, RepoError> {
    let rows: Vec<MessageRow> = match before {
        Some(before) => {
            sqlx::query_as(&format!(
                "SELECT {MESSAGE_ROW_COLUMNS} FROM messages WHERE channel_id = $1 AND id < $2 \
                 AND deleted_at IS NULL ORDER BY id DESC LIMIT $3",
            ))
            .bind(channel_id)
            .bind(before)
            .bind(limit)
            .fetch_all(pool)
            .await?
        }
        None => {
            sqlx::query_as(&format!(
                "SELECT {MESSAGE_ROW_COLUMNS} FROM messages WHERE channel_id = $1 \
                 AND deleted_at IS NULL ORDER BY id DESC LIMIT $2",
            ))
            .bind(channel_id)
            .bind(limit)
            .fetch_all(pool)
            .await?
        }
    };

    rows.into_iter().map(|row| row.decrypt(keyring)).collect()
}

/// Soft-deletes a message (sets `deleted_at`), excluding it from future `list_messages`
/// calls without removing its (still-encrypted) data.
pub async fn delete_message(pool: &PgPool, message_id: Uuid) -> Result<(), RepoError> {
    sqlx::query("UPDATE messages SET deleted_at = now() WHERE id = $1 AND deleted_at IS NULL")
        .bind(message_id)
        .execute(pool)
        .await?;

    Ok(())
}

/// Returns `(channel_id, sender_id)` for a live (non-deleted) message, or `None` if it
/// doesn't exist or is already deleted. Used by the API layer to resolve a message's
/// owner/channel before an edit/delete, so authorship and membership can be checked
/// (and, on failure, a single uniform response given) without exposing whether a message
/// exists to a caller who isn't its author.
pub async fn message_owner(
    pool: &PgPool,
    message_id: Uuid,
) -> Result<Option<(Uuid, Option<Uuid>)>, RepoError> {
    let row: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT channel_id, sender_id FROM messages WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(message_id)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// A decrypted message plus its sender's current display name (as of this read, not as
/// of when it was sent). `None` when the sender row is missing (e.g. a soft-deleted
/// user with no profile left) or the message has no sender.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageWithSender {
    pub message: Message,
    pub sender_display_name: Option<String>,
}

const MESSAGE_WITH_SENDER_COLUMNS: &str = "m.id, m.channel_id, m.sender_id, \
     m.content_ciphertext, m.content_nonce, m.attachments_ciphertext, m.attachments_nonce, \
     m.key_version, m.reply_to_id, m.created_at, m.edited_at, p.display_name AS sender_display_name";

#[derive(sqlx::FromRow)]
struct MessageWithSenderRow {
    id: Uuid,
    channel_id: Uuid,
    sender_id: Option<Uuid>,
    content_ciphertext: Option<Vec<u8>>,
    content_nonce: Option<Vec<u8>>,
    attachments_ciphertext: Option<Vec<u8>>,
    attachments_nonce: Option<Vec<u8>>,
    key_version: i16,
    reply_to_id: Option<Uuid>,
    created_at: OffsetDateTime,
    edited_at: Option<OffsetDateTime>,
    sender_display_name: Option<String>,
}

impl MessageWithSenderRow {
    fn decrypt(self, keyring: &Keyring) -> Result<MessageWithSender, RepoError> {
        let sender_display_name = self.sender_display_name;
        let row = MessageRow {
            id: self.id,
            channel_id: self.channel_id,
            sender_id: self.sender_id,
            content_ciphertext: self.content_ciphertext,
            content_nonce: self.content_nonce,
            attachments_ciphertext: self.attachments_ciphertext,
            attachments_nonce: self.attachments_nonce,
            key_version: self.key_version,
            reply_to_id: self.reply_to_id,
            created_at: self.created_at,
            edited_at: self.edited_at,
        };
        Ok(MessageWithSender {
            message: row.decrypt(keyring)?,
            sender_display_name,
        })
    }
}

/// Same pagination/ordering as [`list_messages`], but each message is paired with its
/// sender's current display name (`LEFT JOIN`s `user_profiles`, so a message from a
/// since-deleted user still comes back, just with `sender_display_name: None`).
pub async fn list_with_senders(
    pool: &PgPool,
    keyring: &Keyring,
    channel_id: Uuid,
    before: Option<Uuid>,
    limit: i64,
) -> Result<Vec<MessageWithSender>, RepoError> {
    let rows: Vec<MessageWithSenderRow> = match before {
        Some(before) => {
            sqlx::query_as(&format!(
                "SELECT {MESSAGE_WITH_SENDER_COLUMNS} FROM messages m \
                 LEFT JOIN user_profiles p ON p.user_id = m.sender_id \
                 WHERE m.channel_id = $1 AND m.id < $2 AND m.deleted_at IS NULL \
                 ORDER BY m.id DESC LIMIT $3",
            ))
            .bind(channel_id)
            .bind(before)
            .bind(limit)
            .fetch_all(pool)
            .await?
        }
        None => {
            sqlx::query_as(&format!(
                "SELECT {MESSAGE_WITH_SENDER_COLUMNS} FROM messages m \
                 LEFT JOIN user_profiles p ON p.user_id = m.sender_id \
                 WHERE m.channel_id = $1 AND m.deleted_at IS NULL \
                 ORDER BY m.id DESC LIMIT $2",
            ))
            .bind(channel_id)
            .bind(limit)
            .fetch_all(pool)
            .await?
        }
    };

    rows.into_iter().map(|row| row.decrypt(keyring)).collect()
}
