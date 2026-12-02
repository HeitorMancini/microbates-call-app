//! Pending signup proofs. No account or session exists until atomic promotion.

use std::fmt;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hmac::{Hmac, Mac};
use rand::{rngs::OsRng, Rng, RngCore};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction};
use subtle::ConstantTimeEq;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    crypto::{aad_pending_registration_email, open, seal, CryptoError},
    keyring::{decode_key, Keyring, KeyringError},
    repo::{
        users::{self, NewUser, User},
        RepoError,
    },
    sessions::{self, NewSession},
};

const CODE_LIFETIME: Duration = Duration::minutes(10);
const REGISTRATION_LIFETIME: Duration = Duration::hours(24);
const COOLDOWN: Duration = Duration::seconds(60);
const BUDGET_WINDOW: Duration = Duration::hours(1);

#[derive(Clone)]
pub struct VerificationKey(Zeroizing<[u8; 32]>);

impl VerificationKey {
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, KeyringError> {
        let name = "APP_EMAIL_VERIFICATION_KEY";
        let raw = Zeroizing::new(lookup(name).ok_or(KeyringError::Missing(name))?);
        Ok(Self(decode_key(name, &raw)?))
    }

    pub fn from_env() -> Result<Self, KeyringError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    fn code_hmac(&self, id: Uuid, generation: i32, code: &str) -> [u8; 32] {
        let mut mac = Hmac::<Sha256>::new_from_slice(&*self.0).expect("HMAC key length");
        mac.update(b"email-verification:v1");
        mac.update(id.as_bytes());
        mac.update(&generation.to_be_bytes());
        mac.update(code.as_bytes());
        mac.finalize().into_bytes().into()
    }
}

impl fmt::Debug for VerificationKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("VerificationKey(<redacted>)")
    }
}

pub struct RegistrationInput<'a> {
    pub username: &'a str,
    pub email: &'a str,
    pub password_hash: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChallengeMeta {
    pub id: Uuid,
    pub generation: i32,
    pub expires_at: OffsetDateTime,
    pub resend_available_at: OffsetDateTime,
}

pub struct PendingDelivery {
    pub meta: ChallengeMeta,
    pub verification_token: Option<String>,
    pub recipient: String,
    pub code: String,
}

impl fmt::Debug for PendingDelivery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingDelivery")
            .field("meta", &self.meta)
            .field("verification_token", &"<redacted>")
            .field("recipient", &"<redacted>")
            .field("code", &"<redacted>")
            .finish()
    }
}

#[derive(Debug)]
pub struct VerifiedRegistration {
    pub user: User,
    pub session: NewSession,
}

#[derive(Debug, thiserror::Error)]
pub enum VerificationError {
    #[error("invalid verification")]
    Invalid,
    #[error("verification superseded")]
    Superseded(ChallengeMeta),
    #[error("verification consumed")]
    Consumed,
    #[error("code expired")]
    CodeExpired,
    #[error("registration expired")]
    RegistrationExpired,
    #[error("verification locked")]
    Locked,
    #[error("verification rate limited")]
    RateLimited { retry_after_seconds: u64 },
    #[error("email already in use")]
    DuplicateEmail,
    #[error("username already in use")]
    DuplicateUsername,
    #[error(transparent)]
    Repo(RepoError),
}

impl From<RepoError> for VerificationError {
    fn from(error: RepoError) -> Self {
        match error {
            RepoError::DuplicateEmail => Self::DuplicateEmail,
            RepoError::DuplicateUsername => Self::DuplicateUsername,
            other => Self::Repo(other),
        }
    }
}

impl From<sqlx::Error> for VerificationError {
    fn from(error: sqlx::Error) -> Self {
        Self::Repo(RepoError::Db(error))
    }
}

#[derive(sqlx::FromRow)]
struct PendingRow {
    id: Uuid,
    username: Option<String>,
    email_ciphertext: Option<Vec<u8>>,
    email_nonce: Option<Vec<u8>>,
    email_hmac: Option<Vec<u8>>,
    password_hash: Option<String>,
    key_version: i16,
    verification_token_hash: Vec<u8>,
    code_hmac: Option<Vec<u8>>,
    generation: i32,
    failed_attempts: i16,
    expires_at: OffsetDateTime,
    resend_available_at: OffsetDateTime,
    registration_expires_at: OffsetDateTime,
    consumed_at: Option<OffsetDateTime>,
}

impl PendingRow {
    fn meta(&self) -> ChallengeMeta {
        ChallengeMeta {
            id: self.id,
            generation: self.generation,
            expires_at: self.expires_at,
            resend_available_at: self.resend_available_at,
        }
    }

    fn authenticate(
        &self,
        token: &str,
        generation: i32,
        now: OffsetDateTime,
    ) -> Result<(), VerificationError> {
        let hash = Sha256::digest(token.as_bytes());
        if !bool::from(self.verification_token_hash.ct_eq(&hash[..])) {
            return Err(VerificationError::Invalid);
        }
        if now >= self.registration_expires_at {
            return Err(VerificationError::RegistrationExpired);
        }
        if self.consumed_at.is_some() {
            return Err(VerificationError::Consumed);
        }
        if self.failed_attempts >= 5 {
            return Err(VerificationError::Locked);
        }
        if generation != self.generation {
            return Err(VerificationError::Superseded(self.meta()));
        }
        Ok(())
    }

    fn email(&self, keyring: &Keyring) -> Result<String, VerificationError> {
        let plaintext = open(
            keyring,
            self.key_version,
            payload(self.email_nonce.as_deref())?,
            payload(self.email_ciphertext.as_deref())?,
            &aad_pending_registration_email(self.id),
        )
        .map_err(RepoError::from)?;
        String::from_utf8(plaintext).map_err(|_| RepoError::Crypto(CryptoError::Decrypt).into())
    }
}

fn payload<T>(value: Option<T>) -> Result<T, VerificationError> {
    value.ok_or_else(|| RepoError::Crypto(CryptoError::Decrypt).into())
}

fn retry_at(until: OffsetDateTime, now: OffsetDateTime) -> VerificationError {
    let nanos = (until - now).whole_nanoseconds();
    VerificationError::RateLimited {
        retry_after_seconds: ((nanos.max(1) + 999_999_999) / 1_000_000_000) as u64,
    }
}

async fn reserve_send(
    tx: &mut Transaction<'_, Postgres>,
    email_hmac: &[u8],
    now: OffsetDateTime,
) -> Result<(), VerificationError> {
    sqlx::query(
        "INSERT INTO email_verification_budgets (email_hmac,window_started_at,send_count,next_send_at) \
         VALUES ($1,$2,0,$2) ON CONFLICT (email_hmac) DO NOTHING",
    ).bind(email_hmac).bind(now).execute(&mut **tx).await?;
    let (mut started, mut count, next): (OffsetDateTime, i32, OffsetDateTime) = sqlx::query_as(
        "SELECT window_started_at,send_count,next_send_at FROM email_verification_budgets \
             WHERE email_hmac=$1 FOR UPDATE",
    )
    .bind(email_hmac)
    .fetch_one(&mut **tx)
    .await?;
    if now >= started + BUDGET_WINDOW {
        started = now;
        count = 0;
    }
    if count >= 5 {
        return Err(retry_at(started + BUDGET_WINDOW, now));
    }
    if now < next {
        return Err(retry_at(next, now));
    }
    sqlx::query(
        "UPDATE email_verification_budgets SET window_started_at=$2,send_count=$3,next_send_at=$4 \
         WHERE email_hmac=$1",
    )
    .bind(email_hmac)
    .bind(started)
    .bind(count + 1)
    .bind(now + COOLDOWN)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn lock_pending(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<PendingRow, VerificationError> {
    sqlx::query_as("SELECT * FROM pending_registrations WHERE id=$1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(VerificationError::Invalid)
}

fn generate_code() -> String {
    format!("{:06}", OsRng.gen_range(0..1_000_000u32))
}

pub async fn begin_registration(
    pool: &PgPool,
    keyring: &Keyring,
    key: &VerificationKey,
    input: RegistrationInput<'_>,
    now: OffsetDateTime,
) -> Result<PendingDelivery, VerificationError> {
    let email_hmac = keyring.email_blind_index(input.email);
    let mut tx = pool.begin().await?;
    let (duplicate_email, duplicate_username): (bool, bool) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM users WHERE email_hmac=$1 AND deleted_at IS NULL), \
         EXISTS(SELECT 1 FROM users WHERE lower(username)=lower($2) AND deleted_at IS NULL)",
    )
    .bind(email_hmac.as_slice())
    .bind(input.username)
    .fetch_one(&mut *tx)
    .await?;
    if duplicate_email {
        return Err(VerificationError::DuplicateEmail);
    }
    if duplicate_username {
        return Err(VerificationError::DuplicateUsername);
    }
    reserve_send(&mut tx, &email_hmac, now).await?;

    let id = Uuid::now_v7();
    let mut token_bytes = Zeroizing::new([0u8; 32]);
    OsRng.fill_bytes(&mut *token_bytes);
    let token = URL_SAFE_NO_PAD.encode(*token_bytes);
    let code = generate_code();
    let recipient = input.email.trim().to_lowercase();
    let sealed = seal(
        keyring,
        recipient.as_bytes(),
        &aad_pending_registration_email(id),
    );
    let mut meta = ChallengeMeta {
        id,
        generation: 1,
        expires_at: now + CODE_LIFETIME,
        resend_available_at: now + COOLDOWN,
    };
    (meta.expires_at, meta.resend_available_at) =
        sqlx::query_as::<_, (OffsetDateTime, OffsetDateTime)>(
            "INSERT INTO pending_registrations \
         (id,username,email_ciphertext,email_nonce,email_hmac,password_hash,key_version, \
         verification_token_hash,code_hmac,generation,created_at,expires_at, \
         resend_available_at,registration_expires_at) VALUES \
         ($1,$2,$3,$4,$5,$6,$7,$8,$9,1,$10,$11,$12,$13) RETURNING expires_at,resend_available_at",
        )
        .bind(id)
        .bind(input.username)
        .bind(sealed.ciphertext)
        .bind(sealed.nonce.to_vec())
        .bind(email_hmac.to_vec())
        .bind(input.password_hash)
        .bind(sealed.key_version)
        .bind(Sha256::digest(token.as_bytes()).to_vec())
        .bind(key.code_hmac(id, 1, &code).to_vec())
        .bind(now)
        .bind(meta.expires_at)
        .bind(meta.resend_available_at)
        .bind(now + REGISTRATION_LIFETIME)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(PendingDelivery {
        meta,
        verification_token: Some(token),
        recipient,
        code,
    })
}

pub async fn resend_registration(
    pool: &PgPool,
    keyring: &Keyring,
    key: &VerificationKey,
    id: Uuid,
    token: &str,
    generation: i32,
    now: OffsetDateTime,
) -> Result<PendingDelivery, VerificationError> {
    let mut tx = pool.begin().await?;
    let row = lock_pending(&mut tx, id).await?;
    row.authenticate(token, generation, now)?;
    if now < row.resend_available_at {
        return Err(retry_at(row.resend_available_at, now));
    }
    reserve_send(&mut tx, payload(row.email_hmac.as_deref())?, now).await?;
    let recipient = row.email(keyring)?;
    let generation = row
        .generation
        .checked_add(1)
        .ok_or(VerificationError::Locked)?;
    let old_hash = payload(row.code_hmac.as_deref())?;
    let code = loop {
        let candidate = generate_code();
        if !bool::from(old_hash.ct_eq(&key.code_hmac(id, row.generation, &candidate))) {
            break candidate;
        }
    };
    let mut meta = ChallengeMeta {
        id,
        generation,
        expires_at: (now + CODE_LIFETIME).min(row.registration_expires_at),
        resend_available_at: now + COOLDOWN,
    };
    (meta.expires_at, meta.resend_available_at) =
        sqlx::query_as::<_, (OffsetDateTime, OffsetDateTime)>(
            "UPDATE pending_registrations SET generation=$2,code_hmac=$3,expires_at=$4, \
         resend_available_at=$5 WHERE id=$1 RETURNING expires_at,resend_available_at",
        )
        .bind(id)
        .bind(generation)
        .bind(key.code_hmac(id, generation, &code).to_vec())
        .bind(meta.expires_at)
        .bind(meta.resend_available_at)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(PendingDelivery {
        meta,
        verification_token: None,
        recipient,
        code,
    })
}

#[allow(clippy::too_many_arguments)]
pub async fn verify_registration(
    pool: &PgPool,
    keyring: &Keyring,
    key: &VerificationKey,
    id: Uuid,
    token: &str,
    generation: i32,
    code: &str,
    now: OffsetDateTime,
) -> Result<VerifiedRegistration, VerificationError> {
    let mut tx = pool.begin().await?;
    let row = lock_pending(&mut tx, id).await?;
    row.authenticate(token, generation, now)?;
    if now >= row.expires_at {
        return Err(VerificationError::CodeExpired);
    }
    if code.len() != 6 || !code.bytes().all(|digit| digit.is_ascii_digit()) {
        return Err(VerificationError::Invalid);
    }
    if !bool::from(payload(row.code_hmac.as_deref())?.ct_eq(&key.code_hmac(id, generation, code))) {
        sqlx::query(
            "UPDATE pending_registrations SET failed_attempts=failed_attempts+1 WHERE id=$1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Err(if row.failed_attempts == 4 {
            VerificationError::Locked
        } else {
            VerificationError::Invalid
        });
    }
    let recipient = row.email(keyring)?;
    let user = users::create_user_in_tx(
        &mut tx,
        keyring,
        NewUser {
            username: payload(row.username.as_deref())?,
            email: &recipient,
            password_hash: Some(payload(row.password_hash.as_deref())?),
        },
        Some(now),
    )
    .await?;
    let session = sessions::create_session_in_tx(&mut tx, user.id, None, None).await?;
    sqlx::query(
        "UPDATE pending_registrations SET consumed_at=$2,username=NULL,email_ciphertext=NULL, \
         email_nonce=NULL,email_hmac=NULL,password_hash=NULL,code_hmac=NULL WHERE id=$1",
    )
    .bind(id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(VerifiedRegistration { user, session })
}

pub async fn cleanup_expired(pool: &PgPool, now: OffsetDateTime) -> Result<u64, RepoError> {
    let mut tx = pool.begin().await?;
    let pending =
        sqlx::query("DELETE FROM pending_registrations WHERE registration_expires_at <= $1")
            .bind(now)
            .execute(&mut *tx)
            .await?
            .rows_affected();
    let budgets = sqlx::query("DELETE FROM email_verification_budgets WHERE next_send_at <= $1")
        .bind(now - REGISTRATION_LIFETIME + COOLDOWN)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    tx.commit().await?;
    Ok(pending + budgets)
}
