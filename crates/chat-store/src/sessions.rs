//! Refresh-token sessions: issuance, rotation (with reuse detection), and revocation.
//!
//! The plaintext refresh token is only ever returned to the caller once, at issuance or
//! rotation time; only its SHA-256 hash is persisted (`user_sessions.refresh_token_hash`).
//! Rotation compares the presented token's hash to the stored one in constant time:
//! presenting a token that doesn't match a *live* (non-revoked, non-expired) session's
//! current hash revokes that session and reports it as a reuse, since that scenario (an
//! old, already-rotated token resurfacing) is the refresh-token-theft detection signal
//! this scheme exists to catch.

use std::fmt;
use std::net::IpAddr;

use rand::rngs::OsRng;
use rand::RngCore;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use subtle::ConstantTimeEq;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::auth::AuthError;
use crate::repo::RepoError;

/// How long a session's refresh token remains valid after it is issued or last rotated.
const SESSION_LIFETIME: Duration = Duration::days(30);

/// A freshly issued (or rotated) session: the session id plus the *plaintext* refresh
/// token to hand to the client. This is the only place the plaintext token ever appears;
/// `Debug` redacts it so it can never end up in a log line via `{:?}`.
pub struct NewSession {
    pub session_id: Uuid,
    pub refresh_token: String,
}

impl fmt::Debug for NewSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewSession")
            .field("session_id", &self.session_id)
            .field("refresh_token", &"<redacted>")
            .finish()
    }
}

/// Generates a fresh refresh token: 32 bytes from the OS CSPRNG, base64url (no padding)
/// encoded for safe transport as a string.
fn generate_refresh_token() -> String {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;

    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// SHA-256 of a refresh token, as stored in `refresh_token_hash`.
fn hash_refresh_token(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// Creates a new session for `user_id`: generates a fresh refresh token, stores only its
/// SHA-256 hash, and returns the plaintext token to hand to the client.
pub async fn create_session(
    pool: &PgPool,
    user_id: Uuid,
    user_agent: Option<&str>,
    ip: Option<IpAddr>,
) -> Result<NewSession, RepoError> {
    let mut tx = pool.begin().await?;
    let session = create_session_in_tx(&mut tx, user_id, user_agent, ip).await?;
    tx.commit().await?;
    Ok(session)
}

pub(crate) async fn create_session_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    user_agent: Option<&str>,
    ip: Option<IpAddr>,
) -> Result<NewSession, RepoError> {
    let eligible: Option<bool> = sqlx::query_scalar(
        "SELECT status='active' AND deleted_at IS NULL AND \
         (NOT email_verification_required OR email_verified_at IS NOT NULL) \
         FROM users WHERE id=$1 FOR SHARE",
    )
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await?;
    if eligible != Some(true) {
        return Err(RepoError::Forbidden);
    }
    let session_id = Uuid::now_v7();
    let refresh_token = generate_refresh_token();
    let token_hash = hash_refresh_token(&refresh_token);
    let expires_at = OffsetDateTime::now_utc() + SESSION_LIFETIME;

    sqlx::query(
        "INSERT INTO user_sessions (id, user_id, refresh_token_hash, user_agent, ip_address, \
         expires_at) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(session_id)
    .bind(user_id)
    .bind(token_hash.as_slice())
    .bind(user_agent)
    .bind(ip)
    .bind(expires_at)
    .execute(&mut **tx)
    .await?;

    Ok(NewSession {
        session_id,
        refresh_token,
    })
}

/// Raw session state needed to decide whether a presented refresh token is valid.
#[derive(sqlx::FromRow)]
struct SessionRow {
    refresh_token_hash: Vec<u8>,
    expires_at: OffsetDateTime,
    revoked_at: Option<OffsetDateTime>,
    eligible: bool,
}

/// Validates `presented_refresh` against `session_id` and, if it matches that session's
/// current (live) token, issues and stores a new one in its place within a single
/// transaction (the row is locked `FOR UPDATE` throughout).
///
/// - Unknown, revoked, or expired sessions: `AuthError::Expired`.
/// - A live session but a token that doesn't match its current hash: the session is
///   revoked (so it can no longer be rotated or treated as active) and this returns
///   `AuthError::Reuse`.
/// - A live session with a matching token: a new token is generated, its hash replaces
///   the stored one, and the new `NewSession` is returned.
pub async fn rotate_session(
    pool: &PgPool,
    session_id: Uuid,
    presented_refresh: &str,
) -> Result<NewSession, AuthError> {
    let mut tx = pool.begin().await?;

    let row: Option<SessionRow> = sqlx::query_as(
        "SELECT s.refresh_token_hash, s.expires_at, s.revoked_at, \
         (u.status='active' AND u.deleted_at IS NULL AND \
         (NOT u.email_verification_required OR u.email_verified_at IS NOT NULL)) AS eligible \
         FROM user_sessions s JOIN users u ON u.id=s.user_id WHERE s.id=$1 \
         FOR UPDATE OF s FOR SHARE OF u",
    )
    .bind(session_id)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(row) = row else {
        return Err(AuthError::Expired);
    };

    if !row.eligible || row.revoked_at.is_some() || row.expires_at <= OffsetDateTime::now_utc() {
        return Err(AuthError::Expired);
    }

    let presented_hash = hash_refresh_token(presented_refresh);
    let token_matches: bool = presented_hash.ct_eq(&row.refresh_token_hash).into();

    if !token_matches {
        sqlx::query("UPDATE user_sessions SET revoked_at = now() WHERE id = $1")
            .bind(session_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Err(AuthError::Reuse);
    }

    let new_token = generate_refresh_token();
    let new_hash = hash_refresh_token(&new_token);

    sqlx::query("UPDATE user_sessions SET refresh_token_hash = $1 WHERE id = $2")
        .bind(new_hash.as_slice())
        .bind(session_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(NewSession {
        session_id,
        refresh_token: new_token,
    })
}

/// `true` for a live session whose owner remains eligible to authenticate.
pub async fn session_is_active(pool: &PgPool, session_id: Uuid) -> Result<bool, RepoError> {
    let row: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM user_sessions s JOIN users u ON u.id=s.user_id \
            WHERE s.id=$1 AND s.revoked_at IS NULL AND s.expires_at>now() \
            AND u.status='active' AND u.deleted_at IS NULL \
            AND (NOT u.email_verification_required OR u.email_verified_at IS NOT NULL))",
    )
    .bind(session_id)
    .fetch_one(pool)
    .await?;

    Ok(row)
}

/// Revokes a session (idempotent: revoking an already-revoked or unknown session is a
/// no-op, not an error).
pub async fn revoke_session(pool: &PgPool, session_id: Uuid) -> Result<(), RepoError> {
    sqlx::query("UPDATE user_sessions SET revoked_at = now() WHERE id = $1 AND revoked_at IS NULL")
        .bind(session_id)
        .execute(pool)
        .await?;

    Ok(())
}
