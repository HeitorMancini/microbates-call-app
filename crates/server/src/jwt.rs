//! Access-token (not LiveKit) JWTs: HS256, 15-minute expiry, `{sub, sid, exp}` claims.
//!
//! See `livekit.rs` for the unrelated LiveKit grant tokens, which have their own claim
//! shape and a much longer (6 h) TTL.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// How long an access token remains valid after issuance.
pub const ACCESS_TOKEN_TTL: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AccessClaims {
    /// User id, as a string (JWT `sub` is conventionally a string).
    pub sub: String,
    /// Session id.
    pub sid: String,
    pub exp: u64,
}

#[derive(Debug, Error)]
pub enum JwtError {
    #[error("invalid or expired token")]
    Invalid,
}

impl From<jsonwebtoken::errors::Error> for JwtError {
    fn from(_: jsonwebtoken::errors::Error) -> Self {
        JwtError::Invalid
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// Issues an access token for `(user_id, session_id)`, expiring after [`ACCESS_TOKEN_TTL`].
pub fn issue(secret: &str, user_id: Uuid, session_id: Uuid) -> Result<String, JwtError> {
    issue_with_ttl(secret, user_id, session_id, ACCESS_TOKEN_TTL)
}

/// Same as [`issue`] but with an explicit TTL, so tests can mint already-expired or
/// about-to-expire tokens.
pub fn issue_with_ttl(
    secret: &str,
    user_id: Uuid,
    session_id: Uuid,
    ttl: Duration,
) -> Result<String, JwtError> {
    let claims = AccessClaims {
        sub: user_id.to_string(),
        sid: session_id.to_string(),
        exp: unix_now() + ttl.as_secs(),
    };
    Ok(jsonwebtoken::encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )?)
}

/// Verifies `token`'s signature (HS256 only) and expiry, returning its claims.
pub fn verify(secret: &str, token: &str) -> Result<AccessClaims, JwtError> {
    let mut validation = Validation::new(Algorithm::HS256);
    // `exp` is required and checked by default; being explicit documents the intent and
    // protects against a future jsonwebtoken default change. `leeway` is zeroed: `exp` is
    // only ever compared against this same process's clock, so there is no clock-skew to
    // tolerate, and the default 60s leeway would let an expired token remain usable.
    validation.required_spec_claims = ["exp"].into_iter().map(str::to_owned).collect();
    validation.validate_exp = true;
    validation.leeway = 0;

    let data = jsonwebtoken::decode::<AccessClaims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &validation,
    )?;
    Ok(data.claims)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_sub_and_sid() {
        let user_id = Uuid::now_v7();
        let session_id = Uuid::now_v7();
        let token = issue("01234567890123456789012345678901", user_id, session_id).unwrap();
        let claims = verify("01234567890123456789012345678901", &token).unwrap();
        assert_eq!(claims.sub, user_id.to_string());
        assert_eq!(claims.sid, session_id.to_string());
    }

    #[test]
    fn wrong_secret_is_rejected() {
        let token = issue(
            "01234567890123456789012345678901",
            Uuid::now_v7(),
            Uuid::now_v7(),
        )
        .unwrap();
        assert!(verify("different-secret-aaaaaaaaaaaaaaaa", &token).is_err());
    }

    #[test]
    fn expired_token_is_rejected() {
        let token = issue_with_ttl(
            "01234567890123456789012345678901",
            Uuid::now_v7(),
            Uuid::now_v7(),
            Duration::from_secs(0),
        )
        .unwrap();
        // `exp` equal to `now` is already not "in the future" once any time passes.
        std::thread::sleep(Duration::from_secs(1));
        assert!(verify("01234567890123456789012345678901", &token).is_err());
    }

    #[test]
    fn none_algorithm_is_rejected() {
        // Hand-craft an `alg: none` token with the right claims payload and confirm it is
        // rejected rather than accepted as unsigned.
        use base64::engine::general_purpose::URL_SAFE_NO_PAD;
        use base64::Engine;

        let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"none","typ":"JWT"}"#);
        let claims = AccessClaims {
            sub: Uuid::now_v7().to_string(),
            sid: Uuid::now_v7().to_string(),
            exp: unix_now() + 3600,
        };
        let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims).unwrap());
        let token = format!("{header}.{payload}.");
        assert!(verify("01234567890123456789012345678901", &token).is_err());
    }
}
