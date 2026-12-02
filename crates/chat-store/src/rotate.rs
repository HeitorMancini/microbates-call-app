//! Background key-rotation job: rewraps rows whose `key_version` is behind the
//! keyring's current version, in small resumable batches.

use sqlx::PgPool;
use uuid::Uuid;

use crate::crypto::{
    aad_attachments, aad_email, aad_message, aad_mfa, aad_pending_registration_email, open,
    seal_with_version,
};
use crate::keyring::Keyring;
use crate::repo::RepoError;

/// Counts of rows actually rewrapped by one `rotate_batch` call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RotateStats {
    pub users: u64,
    pub messages: u64,
    pub pending_registrations: u64,
}

/// Rewraps up to `batch` stale rows per table (`users`, `messages`, and pending
/// registrations) under the keyring's current version.
///
/// Each table is processed in its own transaction: the stale rows are selected with
/// `ORDER BY id ... FOR UPDATE SKIP LOCKED`, so concurrent writers (which lock the row
/// they're editing) and concurrent rotation runs never contend for the same row, and
/// already-locked rows are simply left for a later batch. For every selected row, every
/// encrypted field sharing that row's single `key_version` column is opened under the
/// row's current version and resealed (with a fresh nonce) under the target version in
/// the same statement that bumps `key_version`, so a row is never left with some fields
/// under the old version and others under the new one.
///
/// This is safe to call repeatedly: once nothing is left to rotate it returns
/// `RotateStats::default()` (all three counters zero). If a row in a table's batch fails to open
/// (corrupted ciphertext, an unexpected key version, etc.), that table's whole batch is
/// rolled back untouched for a future run and this returns an error; rows already
/// committed by prior calls are unaffected.
pub async fn rotate_batch(
    pool: &PgPool,
    keyring: &Keyring,
    batch: i64,
) -> Result<RotateStats, RepoError> {
    let users = rotate_users_batch(pool, keyring, batch).await?;
    let messages = rotate_messages_batch(pool, keyring, batch).await?;
    let pending_registrations = rotate_pending_batch(pool, keyring, batch).await?;
    Ok(RotateStats {
        users,
        messages,
        pending_registrations,
    })
}

#[derive(sqlx::FromRow)]
struct StalePendingRow {
    id: Uuid,
    email_ciphertext: Vec<u8>,
    email_nonce: Vec<u8>,
    key_version: i16,
}

async fn rotate_pending_batch(
    pool: &PgPool,
    keyring: &Keyring,
    batch: i64,
) -> Result<u64, RepoError> {
    let target = keyring.current_version();
    let mut tx = pool.begin().await?;
    let rows: Vec<StalePendingRow> = sqlx::query_as(
        "SELECT id,email_ciphertext,email_nonce,key_version FROM pending_registrations \
         WHERE key_version < $1 AND email_ciphertext IS NOT NULL \
         ORDER BY id LIMIT $2 FOR UPDATE SKIP LOCKED",
    )
    .bind(target)
    .bind(batch)
    .fetch_all(&mut *tx)
    .await?;
    let count = rows.len() as u64;
    for row in rows {
        let aad = aad_pending_registration_email(row.id);
        let plaintext = open(
            keyring,
            row.key_version,
            &row.email_nonce,
            &row.email_ciphertext,
            &aad,
        )?;
        let sealed = seal_with_version(keyring, target, &plaintext, &aad)?;
        sqlx::query("UPDATE pending_registrations SET email_ciphertext=$2,email_nonce=$3,key_version=$4 WHERE id=$1")
            .bind(row.id).bind(sealed.ciphertext).bind(sealed.nonce.to_vec()).bind(target)
            .execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(count)
}

/// Raw shape of a `users` row whose `key_version` is behind the keyring's current
/// version, as needed to re-encrypt every field sharing that version column.
#[derive(sqlx::FromRow)]
struct StaleUserRow {
    id: Uuid,
    email_ciphertext: Vec<u8>,
    email_nonce: Vec<u8>,
    mfa_secret_ciphertext: Option<Vec<u8>>,
    mfa_secret_nonce: Option<Vec<u8>>,
    key_version: i16,
}

async fn rotate_users_batch(
    pool: &PgPool,
    keyring: &Keyring,
    batch: i64,
) -> Result<u64, RepoError> {
    let target = keyring.current_version();
    let mut tx = pool.begin().await?;

    let rows: Vec<StaleUserRow> = sqlx::query_as(
        "SELECT id, email_ciphertext, email_nonce, mfa_secret_ciphertext, mfa_secret_nonce, \
         key_version FROM users WHERE key_version < $1 ORDER BY id LIMIT $2 \
         FOR UPDATE SKIP LOCKED",
    )
    .bind(target)
    .bind(batch)
    .fetch_all(&mut *tx)
    .await?;

    let count = rows.len() as u64;

    for row in rows {
        let email_plain = open(
            keyring,
            row.key_version,
            &row.email_nonce,
            &row.email_ciphertext,
            &aad_email(row.id),
        )?;
        let sealed_email = seal_with_version(keyring, target, &email_plain, &aad_email(row.id))?;

        let sealed_mfa = match (row.mfa_secret_ciphertext, row.mfa_secret_nonce) {
            (Some(ciphertext), Some(nonce)) => {
                let plain = open(
                    keyring,
                    row.key_version,
                    &nonce,
                    &ciphertext,
                    &aad_mfa(row.id),
                )?;
                Some(seal_with_version(
                    keyring,
                    target,
                    &plain,
                    &aad_mfa(row.id),
                )?)
            }
            _ => None,
        };

        sqlx::query(
            "UPDATE users SET email_ciphertext = $1, email_nonce = $2, \
             mfa_secret_ciphertext = $3, mfa_secret_nonce = $4, key_version = $5 \
             WHERE id = $6",
        )
        .bind(sealed_email.ciphertext.as_slice())
        .bind(sealed_email.nonce.as_slice())
        .bind(sealed_mfa.as_ref().map(|s| s.ciphertext.as_slice()))
        .bind(sealed_mfa.as_ref().map(|s| s.nonce.as_slice()))
        .bind(target)
        .bind(row.id)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(count)
}

/// Raw shape of a `messages` row whose `key_version` is behind the keyring's current
/// version, as needed to re-encrypt every field sharing that version column.
#[derive(sqlx::FromRow)]
struct StaleMessageRow {
    id: Uuid,
    channel_id: Uuid,
    content_ciphertext: Option<Vec<u8>>,
    content_nonce: Option<Vec<u8>>,
    attachments_ciphertext: Option<Vec<u8>>,
    attachments_nonce: Option<Vec<u8>>,
    key_version: i16,
}

async fn rotate_messages_batch(
    pool: &PgPool,
    keyring: &Keyring,
    batch: i64,
) -> Result<u64, RepoError> {
    let target = keyring.current_version();
    let mut tx = pool.begin().await?;

    let rows: Vec<StaleMessageRow> = sqlx::query_as(
        "SELECT id, channel_id, content_ciphertext, content_nonce, attachments_ciphertext, \
         attachments_nonce, key_version FROM messages WHERE key_version < $1 ORDER BY id \
         LIMIT $2 FOR UPDATE SKIP LOCKED",
    )
    .bind(target)
    .bind(batch)
    .fetch_all(&mut *tx)
    .await?;

    let count = rows.len() as u64;

    for row in rows {
        let sealed_content = match (row.content_ciphertext, row.content_nonce) {
            (Some(ciphertext), Some(nonce)) => {
                let plain = open(
                    keyring,
                    row.key_version,
                    &nonce,
                    &ciphertext,
                    &aad_message(row.channel_id, row.id),
                )?;
                Some(seal_with_version(
                    keyring,
                    target,
                    &plain,
                    &aad_message(row.channel_id, row.id),
                )?)
            }
            _ => None,
        };

        let sealed_attachments = match (row.attachments_ciphertext, row.attachments_nonce) {
            (Some(ciphertext), Some(nonce)) => {
                let plain = open(
                    keyring,
                    row.key_version,
                    &nonce,
                    &ciphertext,
                    &aad_attachments(row.channel_id, row.id),
                )?;
                Some(seal_with_version(
                    keyring,
                    target,
                    &plain,
                    &aad_attachments(row.channel_id, row.id),
                )?)
            }
            _ => None,
        };

        sqlx::query(
            "UPDATE messages SET content_ciphertext = $1, content_nonce = $2, \
             attachments_ciphertext = $3, attachments_nonce = $4, key_version = $5 \
             WHERE id = $6",
        )
        .bind(sealed_content.as_ref().map(|s| s.ciphertext.as_slice()))
        .bind(sealed_content.as_ref().map(|s| s.nonce.as_slice()))
        .bind(sealed_attachments.as_ref().map(|s| s.ciphertext.as_slice()))
        .bind(sealed_attachments.as_ref().map(|s| s.nonce.as_slice()))
        .bind(target)
        .bind(row.id)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(count)
}
