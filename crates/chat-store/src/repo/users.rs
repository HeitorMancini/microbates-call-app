//! User repository: encrypted email + blind index lookups over the `users` table.

use std::fmt;

use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{map_insert_error, RepoError};
use crate::crypto::{aad_email, aad_mfa, open, seal, seal_with_version, CryptoError};
use crate::keyring::Keyring;

/// Fields required to create a new user. `email` is normalized (trimmed, lowercased)
/// before being sealed and blind-indexed, so lookups are case/whitespace-insensitive.
pub struct NewUser<'a> {
    pub username: &'a str,
    pub email: &'a str,
    pub password_hash: Option<&'a str>,
}

/// A user row with its email decrypted back to plaintext.
///
/// `password_hash` is stored as plaintext (an Argon2id PHC string, not itself secret
/// material in the same sense as an encryption key) and is `None` for OAuth-only
/// accounts, so it is carried through unchanged rather than sealed/opened like `email`.
/// Its `Debug` impl is hand-written (rather than derived) so that `password_hash` is
/// never printed in full -- only whether it is present -- since the derived impl would
/// otherwise leak the Argon2id PHC string (salt + hash) into logs via `{:?}`.
#[derive(Clone, PartialEq, Eq)]
pub struct User {
    pub id: Uuid,
    pub username: String,
    pub email: String,
    pub status: String,
    pub role: String,
    pub mfa_enabled: bool,
    pub key_version: i16,
    pub password_hash: Option<String>,
    pub email_verified_at: Option<OffsetDateTime>,
    pub email_verification_required: bool,
}

impl fmt::Debug for User {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("User")
            .field("id", &self.id)
            .field("username", &self.username)
            .field("email", &self.email)
            .field("status", &self.status)
            .field("role", &self.role)
            .field("mfa_enabled", &self.mfa_enabled)
            .field("key_version", &self.key_version)
            .field(
                "password_hash",
                &self.password_hash.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

/// Raw row shape as stored, before the email is decrypted.
#[derive(sqlx::FromRow)]
struct UserRow {
    id: Uuid,
    username: String,
    email_ciphertext: Vec<u8>,
    email_nonce: Vec<u8>,
    key_version: i16,
    status: String,
    role: String,
    mfa_enabled: bool,
    password_hash: Option<String>,
    email_verified_at: Option<OffsetDateTime>,
    email_verification_required: bool,
}

impl UserRow {
    fn decrypt(self, keyring: &Keyring) -> Result<User, RepoError> {
        let plaintext = open(
            keyring,
            self.key_version,
            &self.email_nonce,
            &self.email_ciphertext,
            &aad_email(self.id),
        )?;
        let email = String::from_utf8(plaintext).map_err(|_| CryptoError::Decrypt)?;

        Ok(User {
            id: self.id,
            username: self.username,
            email,
            status: self.status,
            role: self.role,
            mfa_enabled: self.mfa_enabled,
            key_version: self.key_version,
            password_hash: self.password_hash,
            email_verified_at: self.email_verified_at,
            email_verification_required: self.email_verification_required,
        })
    }
}

/// Creates a new user and its (1:1) `user_profiles` row (with `display_name = username`)
/// in a single transaction. The email is normalized, sealed under the keyring's current
/// data key, and blind-indexed for later lookup.
pub async fn create_user(
    pool: &PgPool,
    keyring: &Keyring,
    u: NewUser<'_>,
) -> Result<User, RepoError> {
    let mut tx = pool.begin().await?;
    let user = create_user_in_tx(&mut tx, keyring, u, None).await?;
    tx.commit().await?;
    Ok(user)
}

pub(crate) async fn create_user_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    keyring: &Keyring,
    u: NewUser<'_>,
    verified_at: Option<OffsetDateTime>,
) -> Result<User, RepoError> {
    let id = Uuid::now_v7();
    let normalized_email = u.email.trim().to_lowercase();
    let email_hmac = keyring.email_blind_index(u.email);
    let sealed = seal(keyring, normalized_email.as_bytes(), &aad_email(id));

    sqlx::query(
        "INSERT INTO users (id, username, email_ciphertext, email_nonce, email_hmac, \
         password_hash, key_version, email_verified_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(id)
    .bind(u.username)
    .bind(sealed.ciphertext.as_slice())
    .bind(sealed.nonce.as_slice())
    .bind(email_hmac.as_slice())
    .bind(u.password_hash)
    .bind(sealed.key_version)
    .bind(verified_at)
    .execute(&mut **tx)
    .await
    .map_err(map_insert_error)?;

    sqlx::query("INSERT INTO user_profiles (user_id, display_name) VALUES ($1, $2)")
        .bind(id)
        .bind(u.username)
        .execute(&mut **tx)
        .await?;

    Ok(User {
        id,
        username: u.username.to_string(),
        email: normalized_email,
        status: "active".to_string(),
        role: "user".to_string(),
        mfa_enabled: false,
        key_version: sealed.key_version,
        password_hash: u.password_hash.map(|p| p.to_string()),
        email_verified_at: verified_at,
        email_verification_required: true,
    })
}

/// Looks up a user by (normalized) email via the blind index, excluding soft-deleted
/// users. Returns `None` if no match; returns `Err` if the row's email fails to decrypt
/// (e.g. an unknown `key_version`).
pub async fn find_by_email(
    pool: &PgPool,
    keyring: &Keyring,
    email: &str,
) -> Result<Option<User>, RepoError> {
    let email_hmac = keyring.email_blind_index(email);

    let row = sqlx::query_as::<_, UserRow>(
        "SELECT id, username, email_ciphertext, email_nonce, key_version, status, role, \
         mfa_enabled, password_hash, email_verified_at, email_verification_required \
         FROM users WHERE email_hmac = $1 AND deleted_at IS NULL",
    )
    .bind(email_hmac.as_slice())
    .fetch_optional(pool)
    .await?;

    row.map(|row| row.decrypt(keyring)).transpose()
}

/// Seals `secret` (AAD-bound to the user id and the `"mfa"` domain, distinct from the
/// email's AAD) and stores it, enabling MFA.
///
/// `key_version` is a single column shared by both the email and the mfa secret, so this
/// must *not* reseal under `keyring.current_version()`: if the email was sealed under an
/// older version (e.g. before a rotation) and this used the current version instead, the
/// row's one `key_version` could no longer describe both fields correctly, and
/// `find_by_email` would try to open the still-old-version email ciphertext with the
/// wrong key. Instead, this reads the row's existing `key_version` (locking it within the
/// same transaction) and seals the mfa secret under that same version, leaving the column
/// untouched.
pub async fn set_mfa_secret(
    pool: &PgPool,
    keyring: &Keyring,
    user_id: Uuid,
    secret: &[u8],
) -> Result<(), RepoError> {
    let mut tx = pool.begin().await?;

    let key_version: Option<i16> = sqlx::query_scalar(
        "SELECT key_version FROM users WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(key_version) = key_version else {
        // No active user with this id; nothing to update (mirrors the prior no-op
        // behavior of an UPDATE that matches zero rows).
        return Ok(());
    };

    let sealed = seal_with_version(keyring, key_version, secret, &aad_mfa(user_id))?;

    sqlx::query(
        "UPDATE users SET mfa_secret_ciphertext = $1, mfa_secret_nonce = $2, \
         mfa_enabled = true WHERE id = $3 AND deleted_at IS NULL",
    )
    .bind(sealed.ciphertext.as_slice())
    .bind(sealed.nonce.as_slice())
    .bind(user_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(())
}

/// Soft-deletes a user (sets `deleted_at`), freeing its username/email for re-registration.
pub async fn soft_delete_user(pool: &PgPool, user_id: Uuid) -> Result<(), RepoError> {
    sqlx::query("UPDATE users SET deleted_at = now() WHERE id = $1 AND deleted_at IS NULL")
        .bind(user_id)
        .execute(pool)
        .await?;

    Ok(())
}
