use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const MAX_FIELD_LEN: usize = 64;

/// How long a `/token` grant remains valid, matching the old server's
/// `DEFAULT_TOKEN_TTL`.
pub const TOKEN_TTL: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ValidationError {
    #[error("`{0}` must not be empty")]
    Empty(&'static str),
    #[error("`{0}` must be at most {MAX_FIELD_LEN} characters")]
    TooLong(&'static str),
}

/// LiveKit `video` grant (subset used by Sheeshcord).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoGrant {
    pub room_join: bool,
    pub room: String,
    pub can_publish: bool,
    pub can_subscribe: bool,
    pub can_publish_data: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub can_publish_sources: Vec<String>,
    /// Grants `RoomService` admin calls (e.g. `ListParticipants`). Only ever set by
    /// [`build_admin_claims`]; omitted from the JWT entirely for every regular
    /// join/viewer grant so old LiveKit servers that reject unknown fields are
    /// unaffected.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub room_admin: bool,
    /// Grants listing rooms (required alongside `room_admin` for `ListParticipants`).
    /// Same admin-only caveat as `room_admin`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub room_list: bool,
}

/// Claims of a LiveKit access token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claims {
    pub iss: String,
    pub sub: String,
    pub name: String,
    pub nbf: u64,
    pub exp: u64,
    pub jti: String,
    pub video: VideoGrant,
}

pub fn validate_field(field: &'static str, value: &str) -> Result<(), ValidationError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(ValidationError::Empty(field));
    }
    if value.chars().count() > MAX_FIELD_LEN {
        return Err(ValidationError::TooLong(field));
    }
    Ok(())
}

/// Identity is `name` plus a random suffix so two people using the same nickname never collide.
pub fn unique_identity(name: &str) -> String {
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    format!("{}-{}", name.trim(), &suffix[..8])
}

/// Auxiliary video connections use this prefix so they are excluded from the roster.
pub const VIEWER_IDENTITY_PREFIX: &str = "viewer~";
const CAMERA_IDENTITY_PREFIX: &str = "viewer~camera~";

pub fn build_claims(api_key: &str, room: &str, name: &str, ttl: Duration, now: u64) -> Claims {
    build_claims_for(api_key, room, name, ttl, now, false)
}

pub fn build_claims_for(
    api_key: &str,
    room: &str,
    name: &str,
    ttl: Duration,
    now: u64,
    viewer: bool,
) -> Claims {
    let identity = if viewer {
        format!("{VIEWER_IDENTITY_PREFIX}{}", unique_identity(name))
    } else {
        unique_identity(name)
    };
    Claims {
        iss: api_key.to_owned(),
        jti: identity.clone(),
        sub: identity,
        name: name.trim().to_owned(),
        nbf: now,
        exp: now + ttl.as_secs(),
        video: VideoGrant {
            room_join: true,
            room: room.trim().to_owned(),
            can_publish: !viewer,
            can_subscribe: true,
            can_publish_data: !viewer,
            can_publish_sources: vec![],
            room_admin: false,
            room_list: false,
        },
    }
}

/// Builds claims for an account-based `/token` grant: identity is the caller's `user_id`
/// (or `viewer~<user_id>` for the subscribe-only viewer, keeping the convention
/// `crates/media` still relies on to hide it from the roster), and `name` is
/// the account's display name, shown by the LiveKit SDK (see `crates/media`'s
/// `describe()`, which reads `Participant::name()` and falls back to identity only when
/// it is empty). Unlike [`build_claims_for`], identity does *not* embed a random suffix:
/// it must be stable so `crates/core`/`crates/media` can recognize the same account
/// across reconnects. `jti` still gets a fresh random value per issued token.
pub fn build_account_claims(
    api_key: &str,
    room: &str,
    user_id: uuid::Uuid,
    display_name: &str,
    ttl: Duration,
    now: u64,
    viewer: bool,
) -> Claims {
    let identity = if viewer {
        format!("{VIEWER_IDENTITY_PREFIX}{user_id}")
    } else {
        user_id.to_string()
    };
    Claims {
        iss: api_key.to_owned(),
        jti: uuid::Uuid::new_v4().to_string(),
        sub: identity,
        name: display_name.trim().to_owned(),
        nbf: now,
        exp: now + ttl.as_secs(),
        video: VideoGrant {
            room_join: true,
            room: room.trim().to_owned(),
            can_publish: !viewer,
            can_subscribe: true,
            can_publish_data: !viewer,
            can_publish_sources: vec![],
            room_admin: false,
            room_list: false,
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CameraMode {
    Watch,
    Publish,
}

impl Claims {
    /// Changes a regular viewer grant into an auxiliary camera connection. A stable
    /// publisher identity keeps one camera per account; viewers can coexist per window.
    pub fn for_camera(mut self, user_id: uuid::Uuid, mode: CameraMode) -> Self {
        match mode {
            CameraMode::Watch => {
                self.sub = format!("{VIEWER_IDENTITY_PREFIX}watch~{}", self.jti);
            }
            CameraMode::Publish => {
                self.sub = format!("{CAMERA_IDENTITY_PREFIX}{user_id}");
                self.video.can_publish = true;
                self.video.can_publish_sources = vec!["camera".into()];
                self.video.can_subscribe = false;
            }
        }
        self
    }
}

/// TTL for an admin token used to peek `RoomService::ListParticipants`: just long
/// enough for one request, never handed to any client (unlike every other `Claims` this
/// module builds, which end up inside a token a client receives).
pub const ADMIN_TOKEN_TTL: Duration = Duration::from_secs(60);

/// Builds the admin claims for a single `RoomService::ListParticipants` call, scoped to
/// exactly one room via `roomAdmin`+`roomList` (not a blanket admin grant).
fn build_admin_claims(api_key: &str, room: &str, ttl: Duration, now: u64) -> Claims {
    Claims {
        iss: api_key.to_owned(),
        sub: api_key.to_owned(),
        name: String::new(),
        nbf: now,
        exp: now + ttl.as_secs(),
        jti: uuid::Uuid::new_v4().to_string(),
        video: VideoGrant {
            room_join: false,
            room: room.trim().to_owned(),
            can_publish: false,
            can_subscribe: false,
            can_publish_data: false,
            can_publish_sources: vec![],
            room_admin: true,
            room_list: true,
        },
    }
}

/// Signs a 60-second admin token scoped to `room`, for `presence`'s `LiveKitSource` to
/// call `RoomService::ListParticipants` with. Never returned to any client.
pub fn sign_admin(
    api_key: &str,
    api_secret: &str,
    room: &str,
) -> Result<String, jsonwebtoken::errors::Error> {
    let claims = build_admin_claims(api_key, room, ADMIN_TOKEN_TTL, unix_now());
    encode(&claims, api_secret)
}

pub fn encode(claims: &Claims, api_secret: &str) -> Result<String, jsonwebtoken::errors::Error> {
    jsonwebtoken::encode(
        &Header::new(Algorithm::HS256),
        claims,
        &EncodingKey::from_secret(api_secret.as_bytes()),
    )
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use jsonwebtoken::{DecodingKey, Validation};

    use super::*;

    #[test]
    fn rejects_empty_and_whitespace() {
        assert_eq!(
            validate_field("room", ""),
            Err(ValidationError::Empty("room"))
        );
        assert_eq!(
            validate_field("room", "   "),
            Err(ValidationError::Empty("room"))
        );
    }

    #[test]
    fn length_limit_counts_chars_not_bytes() {
        let ok = "é".repeat(MAX_FIELD_LEN);
        assert!(validate_field("name", &ok).is_ok());
        let too_long = "a".repeat(MAX_FIELD_LEN + 1);
        assert_eq!(
            validate_field("name", &too_long),
            Err(ValidationError::TooLong("name"))
        );
    }

    #[test]
    fn identities_are_unique_and_prefixed_with_name() {
        let a = unique_identity("heitor");
        let b = unique_identity("heitor");
        assert_ne!(a, b);
        assert!(a.starts_with("heitor-"));
    }

    #[test]
    fn viewer_tokens_are_subscribe_only_with_prefixed_identity() {
        let c = build_claims_for("key", "sala", "ana", Duration::from_secs(60), 0, true);
        assert!(c.sub.starts_with(VIEWER_IDENTITY_PREFIX));
        assert!(c.video.can_subscribe && !c.video.can_publish && !c.video.can_publish_data);
        let c = build_claims("key", "sala", "ana", Duration::from_secs(60), 0);
        assert!(!c.sub.starts_with(VIEWER_IDENTITY_PREFIX) && c.video.can_publish);
    }

    #[test]
    fn account_claims_use_stable_user_id_identity_and_display_name() {
        let user_id = uuid::Uuid::new_v4();
        let c = build_account_claims(
            "key",
            "call-abc",
            user_id,
            "Ana Maria",
            Duration::from_secs(60),
            0,
            false,
        );
        assert_eq!(c.sub, user_id.to_string());
        assert_eq!(c.name, "Ana Maria");
        assert!(c.video.can_publish && c.video.can_subscribe && c.video.can_publish_data);

        let viewer = build_account_claims(
            "key",
            "call-abc",
            user_id,
            "Ana Maria",
            Duration::from_secs(60),
            0,
            true,
        );
        assert_eq!(viewer.sub, format!("{VIEWER_IDENTITY_PREFIX}{user_id}"));
        assert_eq!(viewer.name, "Ana Maria");
        assert!(
            viewer.video.can_subscribe
                && !viewer.video.can_publish
                && !viewer.video.can_publish_data
        );
    }

    #[test]
    fn admin_claims_grant_room_admin_and_room_list_scoped_to_one_room_with_short_ttl() {
        let c = build_admin_claims("key", "call-abc", ADMIN_TOKEN_TTL, 1_000);
        assert!(c.video.room_admin && c.video.room_list);
        assert_eq!(c.video.room, "call-abc");
        assert!(!c.video.room_join && !c.video.can_publish && !c.video.can_subscribe);
        assert_eq!(c.exp - c.nbf, 60);
    }

    #[test]
    fn admin_grant_fields_are_omitted_from_regular_tokens() {
        let claims = build_claims("key", "sala", "ana", Duration::from_secs(60), 0);
        let json = serde_json::to_string(&claims).unwrap();
        assert!(!json.contains("roomAdmin"));
        assert!(!json.contains("roomList"));
    }

    #[test]
    fn sign_admin_produces_a_verifiable_token() {
        let token = sign_admin("key", "secret", "call-xyz").unwrap();
        let mut validation = Validation::new(Algorithm::HS256);
        validation.set_issuer(&["key"]);
        let decoded = jsonwebtoken::decode::<Claims>(
            &token,
            &DecodingKey::from_secret(b"secret"),
            &validation,
        )
        .unwrap();
        assert!(decoded.claims.video.room_admin && decoded.claims.video.room_list);
        assert_eq!(decoded.claims.video.room, "call-xyz");
    }

    #[test]
    fn encoded_token_roundtrips_with_hs256() {
        let claims = build_claims("key", "sala", "ana", Duration::from_secs(60), unix_now());
        let token = encode(&claims, "secret").unwrap();

        let mut validation = Validation::new(Algorithm::HS256);
        validation.set_issuer(&["key"]);
        let decoded = jsonwebtoken::decode::<Claims>(
            &token,
            &DecodingKey::from_secret(b"secret"),
            &validation,
        )
        .unwrap();
        assert_eq!(decoded.claims, claims);
        assert_eq!(decoded.header.alg, Algorithm::HS256);
    }
}
