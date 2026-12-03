//! `POST /token`: issues a LiveKit grant for a call, gated on roda membership.
//!
//! Unlike every other authenticated route, a missing/invalid `Authorization` header here
//! must return a specific message telling old (pre-accounts) clients to update, since
//! their request bodies (`{"room","name","password"}`, no Bearer token) would otherwise
//! be silently rejected with the generic "não autorizado". That is the only reason this
//! file has its own `TokenAuthUser` extractor instead of reusing `auth_routes::AuthUser`.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, FromRequestParts, State};
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use chat_store::repo::rodas;
use chat_store::sessions;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::AppState;

/// Shown for any `/token` request that lacks a valid account bearer token, including the
/// old shared-password body shape (`{"room","name","password"}`) that pre-accounts
/// clients still send.
const ACCOUNT_REQUIRED_MESSAGE: &str = "Entre com sua conta (atualize o app).";

/// Shown when the caller has a valid account but isn't a member of the roda that owns
/// this call. Surfaced verbatim by the client (`media::TokenError::NotMember`), so it
/// must be Portuguese like every other user-facing message, unlike the generic English
/// `"not a member"`/`"proibido"` used internally elsewhere in this crate.
const NOT_MEMBER_MESSAGE: &str = "Você não faz parte desta roda.";

/// Max JSON body accepted by `/token`: a room uuid plus a boolean, nowhere near axum's
/// default 2 MiB `Json` cap.
const TOKEN_BODY_LIMIT_BYTES: usize = 4 * 1024;

#[derive(Debug, Serialize)]
struct ErrorBody {
    error: String,
}

fn error(status: StatusCode, message: impl Into<String>) -> Response {
    (
        status,
        Json(ErrorBody {
            error: message.into(),
        }),
    )
        .into_response()
}

/// `/token`-specific authenticated-user extractor. Same verification as
/// `auth_routes::AuthUser` (HS256 access token + active-session check), but every
/// rejection uses [`ACCOUNT_REQUIRED_MESSAGE`] instead of the generic "não autorizado".
struct TokenAuthUser {
    user_id: Uuid,
}

impl FromRequestParts<Arc<AppState>> for TokenAuthUser {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let unauthorized = || error(StatusCode::UNAUTHORIZED, ACCOUNT_REQUIRED_MESSAGE);

        let header_value = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(unauthorized)?;
        let token = header_value
            .strip_prefix("Bearer ")
            .ok_or_else(unauthorized)?;

        let claims =
            crate::jwt::verify(&state.config.jwt_secret, token).map_err(|_| unauthorized())?;
        let user_id = Uuid::parse_str(&claims.sub).map_err(|_| unauthorized())?;
        let session_id = Uuid::parse_str(&claims.sid).map_err(|_| unauthorized())?;

        let active = sessions::session_is_active(&state.pool, session_id)
            .await
            .map_err(|_| unauthorized())?;
        if !active {
            return Err(unauthorized());
        }

        Ok(TokenAuthUser { user_id })
    }
}

#[derive(Debug, Deserialize)]
struct TokenRequest {
    room: String,
    #[serde(default)]
    viewer: bool,
    camera: Option<crate::livekit::CameraMode>,
}

#[derive(Debug, Serialize)]
struct TokenResponse {
    token: String,
    url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    camera: Option<crate::livekit::CameraMode>,
}

/// `call.roda_id`'s roda must exist and not be soft-deleted. `get_call`/`get_member_role`
/// both filter on `roda_calls.deleted_at`/membership but not on the roda's own
/// `deleted_at` in a way that lets this route tell "not a member" (403) apart from
/// "roda was deleted" (404), so this checks it directly.
async fn roda_is_alive(pool: &sqlx::PgPool, roda_id: Uuid) -> Result<bool, sqlx::Error> {
    let id: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM rodas WHERE id = $1 AND deleted_at IS NULL")
            .bind(roda_id)
            .fetch_optional(pool)
            .await?;
    Ok(id.is_some())
}

async fn display_name_of(
    pool: &sqlx::PgPool,
    user_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT display_name FROM user_profiles WHERE user_id = $1")
        .bind(user_id)
        .fetch_optional(pool)
        .await
}

async fn issue_token(
    State(state): State<Arc<AppState>>,
    user: TokenAuthUser,
    body: Result<Json<TokenRequest>, JsonRejection>,
) -> Response {
    let Json(req) = match body {
        Ok(body) => body,
        Err(rejection) => return error(rejection.status(), rejection.body_text()),
    };

    let Ok(call_id) = Uuid::parse_str(req.room.trim()) else {
        return error(StatusCode::BAD_REQUEST, "id de sala inválido");
    };

    let call = match rodas::get_call(&state.pool, call_id).await {
        Ok(Some(call)) => call,
        Ok(None) => return error(StatusCode::NOT_FOUND, "não encontrado"),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    };

    match roda_is_alive(&state.pool, call.roda_id).await {
        Ok(true) => {}
        Ok(false) => return error(StatusCode::NOT_FOUND, "não encontrado"),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    }

    match rodas::get_member_role(&state.pool, call.roda_id, user.user_id).await {
        Ok(Some(_)) => {}
        Ok(None) => return error(StatusCode::FORBIDDEN, NOT_MEMBER_MESSAGE),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    }

    let display_name = match display_name_of(&state.pool, user.user_id).await {
        Ok(Some(name)) => name,
        Ok(None) => return error(StatusCode::NOT_FOUND, "não encontrado"),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    };

    let room = format!("call-{}", call.id);
    let claims = crate::livekit::build_account_claims(
        &state.config.livekit_api_key,
        &room,
        user.user_id,
        &display_name,
        crate::livekit::TOKEN_TTL,
        crate::livekit::unix_now(),
        req.viewer || req.camera.is_some(),
    );
    let claims = match req.camera {
        Some(mode) => claims.for_camera(user.user_id, mode),
        None => claims,
    };
    let token = match crate::livekit::encode(&claims, &state.config.livekit_api_secret) {
        Ok(token) => token,
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    };

    Json(TokenResponse {
        token,
        url: state.config.livekit_url.clone(),
        camera: req.camera,
    })
    .into_response()
}

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/token", post(issue_token))
        .layer(DefaultBodyLimit::max(TOKEN_BODY_LIMIT_BYTES))
}
