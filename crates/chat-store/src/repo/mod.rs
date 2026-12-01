//! Typed repository layer built on sqlx (runtime-checked queries) against the
//! `chat-store` schema.

pub mod messages;
pub mod profiles;
pub mod rodas;
pub mod users;

use crate::crypto::CryptoError;
use crate::keyring::KeyringError;

/// Errors from repository operations. Never carries plaintext or key material.
#[derive(Debug, thiserror::Error)]
pub enum RepoError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("crypto error: {0}")]
    Crypto(#[from] CryptoError),
    #[error("keyring error: {0}")]
    Keyring(#[from] KeyringError),
    #[error("email already in use")]
    DuplicateEmail,
    #[error("username already in use")]
    DuplicateUsername,
    #[error("not found")]
    NotFound,
    #[error("forbidden")]
    Forbidden,
    #[error("a call with this name already exists")]
    DuplicateCallName,
    #[error("cannot remove the last remaining call")]
    LastCall,
    #[error("the owner cannot leave their own roda")]
    OwnerCannotLeave,
    /// A profile field failed validation (`displayName` 1-64 chars, `accentColor` either
    /// absent/null or `#rrggbb`). The payload is the field name, for the API layer's error
    /// message; never carries the (potentially attacker-controlled) value itself.
    #[error("invalid {0}")]
    Invalid(&'static str),
}

/// Maps a unique-violation (SQLSTATE 23505) on one of the `users` table's partial unique
/// indexes to a typed duplicate error; anything else becomes `RepoError::Db`.
fn map_insert_error(err: sqlx::Error) -> RepoError {
    if let sqlx::Error::Database(ref db_err) = err {
        if db_err.code().as_deref() == Some("23505") {
            match db_err.constraint() {
                Some("idx_users_email_hmac") => return RepoError::DuplicateEmail,
                Some("idx_users_username_lower") => return RepoError::DuplicateUsername,
                _ => {}
            }
        }
    }
    RepoError::Db(err)
}
