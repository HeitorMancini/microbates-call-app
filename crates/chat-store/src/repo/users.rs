//! User repository: encrypted email + blind index lookups over the `users` table.

use sqlx::PgPool;
use uuid::Uuid;

use super::{map_insert_error, RepoError};
use crate::crypto::{aad_email, aad_mfa, open, seal, CryptoError};
use crate::keyring::Keyring;

/// Fields required to create a new user. `email` is normalized (trimmed, lowercased)
/// before being sealed and blind-indexed, so lookups are case/whitespace-insensitive.
pub struct NewUser<'a> {
    pub username: &'a str,
    pub email: &'a str,
    pub password_hash: Option<&'a str>,
}

/// A user row with its email decrypted back to plaintext.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub id: Uuid,
    pub username: String,
    pub email: String,
    pub status: String,
    pub role: String,
    pub mfa_enabled: bool,
    pub key_version: i16,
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
    let id = Uuid::now_v7();
    let normalized_email = u.email.trim().to_lowercase();
    let email_hmac = keyring.email_blind_index(u.email);
    let sealed = seal(keyring, normalized_email.as_bytes(), &aad_email(id));

    let mut tx = pool.begin().await?;

    sqlx::query(
        "INSERT INTO users (id, username, email_ciphertext, email_nonce, email_hmac, \
         password_hash, key_version) VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(id)
    .bind(u.username)
    .bind(sealed.ciphertext.as_slice())
    .bind(sealed.nonce.as_slice())
    .bind(email_hmac.as_slice())
    .bind(u.password_hash)
    .bind(sealed.key_version)
    .execute(&mut *tx)
    .await
    .map_err(map_insert_error)?;

    sqlx::query("INSERT INTO user_profiles (user_id, display_name) VALUES ($1, $2)")
        .bind(id)
        .bind(u.username)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(User {
        id,
        username: u.username.to_string(),
        email: normalized_email,
        status: "active".to_string(),
        role: "user".to_string(),
        mfa_enabled: false,
        key_version: sealed.key_version,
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
         mfa_enabled FROM users WHERE email_hmac = $1 AND deleted_at IS NULL",
    )
    .bind(email_hmac.as_slice())
    .fetch_optional(pool)
    .await?;

    row.map(|row| row.decrypt(keyring)).transpose()
}

/// Seals `secret` under the keyring's current data key (AAD-bound to the user id and the
/// `"mfa"` domain, distinct from the email's AAD) and stores it, enabling MFA.
pub async fn set_mfa_secret(
    pool: &PgPool,
    keyring: &Keyring,
    user_id: Uuid,
    secret: &[u8],
) -> Result<(), RepoError> {
    let sealed = seal(keyring, secret, &aad_mfa(user_id));

    sqlx::query(
        "UPDATE users SET mfa_secret_ciphertext = $1, mfa_secret_nonce = $2, \
         mfa_enabled = true, key_version = $3 WHERE id = $4 AND deleted_at IS NULL",
    )
    .bind(sealed.ciphertext.as_slice())
    .bind(sealed.nonce.as_slice())
    .bind(sealed.key_version)
    .bind(user_id)
    .execute(pool)
    .await?;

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
