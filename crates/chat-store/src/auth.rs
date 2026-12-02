//! Password hashing and account registration/login.
//!
//! Passwords are hashed with Argon2id (OWASP-recommended parameters) and verified via
//! `password-hash`'s constant-time comparison. `login` always performs exactly one
//! `verify_password` call regardless of whether the email is unknown, the account is not
//! `active`, or the account is OAuth-only (no `password_hash`), comparing against a fixed
//! dummy hash in every one of those cases, so no branch is measurably faster than the
//! "wrong password" case and none of these states leaks via timing.

use std::sync::OnceLock;

use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use sqlx::PgPool;

use crate::keyring::Keyring;
use crate::repo::users::{self, NewUser, User};
use crate::repo::RepoError;

/// Errors from registration, login, and session operations. Never carries plaintext
/// passwords or tokens.
#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("invalid credentials")]
    InvalidCredentials,
    #[error("invalid: {0}")]
    Invalid(String),
    #[error("email already in use")]
    DuplicateEmail,
    #[error("username already in use")]
    DuplicateUsername,
    #[error("session expired")]
    Expired,
    #[error("refresh token reuse detected")]
    Reuse,
    #[error("repo error: {0}")]
    Repo(#[from] RepoError),
}

impl From<sqlx::Error> for AuthError {
    fn from(err: sqlx::Error) -> Self {
        AuthError::Repo(RepoError::from(err))
    }
}

/// OWASP-recommended Argon2id parameters: 19 MiB of memory, 2 iterations, 1 degree of
/// parallelism (OWASP Password Storage Cheat Sheet, first recommended option).
fn argon2() -> Argon2<'static> {
    let params = Params::new(19_456, 2, 1, None).expect("fixed argon2 params are always valid");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

/// Hashes `password` with Argon2id, returning a self-describing PHC string (algorithm,
/// version, parameters, salt, and hash all encoded together) suitable for `password_hash`.
pub fn hash_password(password: &str) -> String {
    let salt = SaltString::generate(&mut OsRng);
    argon2()
        .hash_password(password.as_bytes(), &salt)
        .expect("argon2 hashing with valid parameters cannot fail")
        .to_string()
}

/// Verifies `password` against a PHC hash string previously produced by [`hash_password`],
/// in constant time. Returns `false` (rather than panicking) if `hash` is not a valid PHC
/// string.
pub fn verify_password(password: &str, hash: &str) -> bool {
    let Ok(parsed_hash) = PasswordHash::new(hash) else {
        return false;
    };
    argon2()
        .verify_password(password.as_bytes(), &parsed_hash)
        .is_ok()
}

/// A fixed Argon2id hash with no corresponding real password, used to give `login` a
/// verification to perform (and therefore a comparable cost to pay) when there is no real
/// password hash to check against.
fn dummy_hash() -> &'static str {
    static DUMMY: OnceLock<String> = OnceLock::new();
    DUMMY.get_or_init(|| hash_password("correct horse battery staple dummy"))
}

/// `true` if `username` is 3-32 characters of ASCII letters, digits, `_`, `.`, or `-`.
fn username_is_valid(username: &str) -> bool {
    let len = username.chars().count();
    (3..=32).contains(&len)
        && username
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// Validates registration input without hashing or writing an account.
pub fn validate_registration(username: &str, email: &str, password: &str) -> Result<(), AuthError> {
    if !username_is_valid(username) {
        return Err(AuthError::Invalid(
            "o nome de usuário deve ter de 3 a 32 caracteres: letras, números, '_', '.' ou '-'"
                .to_string(),
        ));
    }
    if password.len() < 8 {
        return Err(AuthError::Invalid(
            "a senha deve ter pelo menos 8 caracteres".to_string(),
        ));
    }
    if !email.contains('@') {
        return Err(AuthError::Invalid("o e-mail deve conter '@'".to_string()));
    }

    Ok(())
}

/// Creates a low-level account; mandatory email proof still gates session eligibility.
pub async fn register(
    pool: &PgPool,
    keyring: &Keyring,
    username: &str,
    email: &str,
    password: &str,
) -> Result<User, AuthError> {
    validate_registration(username, email, password)?;
    let owned = password.to_owned();
    let password_hash = tokio::task::spawn_blocking(move || hash_password(&owned))
        .await
        .map_err(|_| AuthError::Invalid("falha interna ao processar a senha".to_string()))?;

    users::create_user(
        pool,
        keyring,
        NewUser {
            username,
            email,
            password_hash: Some(&password_hash),
        },
    )
    .await
    .map_err(|err| match err {
        RepoError::DuplicateEmail => AuthError::DuplicateEmail,
        RepoError::DuplicateUsername => AuthError::DuplicateUsername,
        other => AuthError::Repo(other),
    })
}

/// Logs a user in by email + password. Returns `InvalidCredentials` for an unknown email,
/// an ineligible account (inactive or missing required email proof), an OAuth-only account (no
/// `password_hash`), or a wrong password -- all indistinguishably, so the caller cannot
/// learn which of those applies to a given email.
pub async fn login(
    pool: &PgPool,
    keyring: &Keyring,
    email: &str,
    password: &str,
) -> Result<User, AuthError> {
    let found = users::find_by_email(pool, keyring, email).await?;

    let real_hash: Option<String> = found
        .as_ref()
        .filter(|user| {
            user.status == "active"
                && (!user.email_verification_required || user.email_verified_at.is_some())
        })
        .and_then(|user| user.password_hash.clone());

    let owned = password.to_owned();
    let hash_to_check = real_hash.clone().unwrap_or_else(|| dummy_hash().to_owned());
    let verified = tokio::task::spawn_blocking(move || verify_password(&owned, &hash_to_check))
        .await
        .unwrap_or(false);

    match found {
        Some(user) if verified && real_hash.is_some() => Ok(user),
        _ => Err(AuthError::InvalidCredentials),
    }
}
