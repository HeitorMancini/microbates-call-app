//! `/auth/*` and `/me` handlers: registration, login, refresh-token rotation, logout, and
//! the current-user profile summary.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, DefaultBodyLimit, FromRequestParts, State};
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use chat_store::auth::{self, AuthError};
use chat_store::sessions;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::limiter::Rule;
use crate::AppState;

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

/// Generic message for any invalid/expired/revoked bearer token or session.
const UNAUTHORIZED_MESSAGE: &str = "não autorizado";
/// Shared by both "wrong password" and "unknown email" on `/auth/login`, so the two
/// cannot be told apart from the response.
const INVALID_CREDENTIALS_MESSAGE: &str = "credenciais inválidas";

/// Client key for rate limiting: the TCP peer address by default. Only trusts the last
/// `X-Forwarded-For` entry when `Config.trust_forwarded_for` is explicitly enabled (see
/// its doc comment for why this is not the default).
pub(crate) fn client_key(
    headers: &HeaderMap,
    peer: Option<SocketAddr>,
    trust_forwarded_for: bool,
) -> String {
    if trust_forwarded_for {
        if let Some(value) = headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit(',').next())
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
        {
            return value;
        }
    }
    peer.map(|p| p.ip().to_string())
        .unwrap_or_else(|| "unknown".to_owned())
}

#[derive(Debug, Deserialize)]
struct RegisterRequest {
    username: String,
    email: String,
    password: String,
}

#[derive(Debug, Deserialize)]
struct LoginRequest {
    email: String,
    password: String,
}

#[derive(Debug, Deserialize)]
struct RefreshRequest {
    #[serde(rename = "sessionId")]
    session_id: Uuid,
    #[serde(rename = "refreshToken")]
    refresh_token: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct UserSummary {
    id: Uuid,
    username: String,
    display_name: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AuthResponse {
    access_token: String,
    refresh_token: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    user: Option<UserSummary>,
}

/// Issues a session + access token pair for `user_id`/`username`/`display_name` and maps
/// any downstream error to a `500`.
async fn issue_tokens(
    state: &AppState,
    user_id: Uuid,
    username: &str,
    display_name: &str,
) -> Result<AuthResponse, Box<Response>> {
    let session = sessions::create_session(&state.pool, user_id, None, None)
        .await
        .map_err(|_| Box::new(error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno")))?;
    let access_token = crate::jwt::issue(&state.config.jwt_secret, user_id, session.session_id)
        .map_err(|_| Box::new(error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno")))?;
    Ok(AuthResponse {
        access_token,
        refresh_token: session.refresh_token,
        user: Some(UserSummary {
            id: user_id,
            username: username.to_owned(),
            display_name: display_name.to_owned(),
        }),
    })
}

async fn register(
    State(state): State<Arc<AppState>>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    body: Result<Json<RegisterRequest>, JsonRejection>,
) -> Response {
    let key = client_key(
        &headers,
        peer.map(|Extension(ConnectInfo(addr))| addr),
        state.config.trust_forwarded_for,
    );

    if !state.limiter.check(&key, Rule::RegisterAttempt) {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "muitas tentativas, tente novamente mais tarde",
        );
    }

    if state.limiter.is_blocked(&key, Rule::LoginOrRegisterFailure) {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "muitas tentativas, tente novamente mais tarde",
        );
    }

    let Json(req) = match body {
        Ok(body) => body,
        Err(rejection) => return error(rejection.status(), rejection.body_text()),
    };

    match auth::register(
        &state.pool,
        &state.keyring,
        &req.username,
        &req.email,
        &req.password,
    )
    .await
    {
        Ok(user) => match issue_tokens(&state, user.id, &user.username, &user.username).await {
            Ok(response) => Json(response).into_response(),
            Err(resp) => *resp,
        },
        Err(err) => {
            let failed_within_limit = state.limiter.check(&key, Rule::LoginOrRegisterFailure);
            if !failed_within_limit {
                return error(
                    StatusCode::TOO_MANY_REQUESTS,
                    "muitas tentativas, tente novamente mais tarde",
                );
            }
            match err {
                AuthError::Invalid(message) => error(StatusCode::BAD_REQUEST, message),
                AuthError::DuplicateEmail => error(StatusCode::CONFLICT, "e-mail já em uso"),
                AuthError::DuplicateUsername => {
                    error(StatusCode::CONFLICT, "nome de usuário já em uso")
                }
                _ => error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
            }
        }
    }
}

async fn login(
    State(state): State<Arc<AppState>>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    body: Result<Json<LoginRequest>, JsonRejection>,
) -> Response {
    let key = client_key(
        &headers,
        peer.map(|Extension(ConnectInfo(addr))| addr),
        state.config.trust_forwarded_for,
    );

    if state.limiter.is_blocked(&key, Rule::LoginOrRegisterFailure) {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "muitas tentativas, tente novamente mais tarde",
        );
    }

    let Json(req) = match body {
        Ok(body) => body,
        Err(rejection) => return error(rejection.status(), rejection.body_text()),
    };

    match auth::login(&state.pool, &state.keyring, &req.email, &req.password).await {
        Ok(user) => match issue_tokens(&state, user.id, &user.username, &user.username).await {
            Ok(response) => Json(response).into_response(),
            Err(resp) => *resp,
        },
        Err(AuthError::InvalidCredentials) => {
            if !state.limiter.check(&key, Rule::LoginOrRegisterFailure) {
                return error(
                    StatusCode::TOO_MANY_REQUESTS,
                    "muitas tentativas, tente novamente mais tarde",
                );
            }
            error(StatusCode::UNAUTHORIZED, INVALID_CREDENTIALS_MESSAGE)
        }
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    }
}

async fn refresh(
    State(state): State<Arc<AppState>>,
    body: Result<Json<RefreshRequest>, JsonRejection>,
) -> Response {
    let Json(req) = match body {
        Ok(body) => body,
        Err(rejection) => return error(rejection.status(), rejection.body_text()),
    };

    match sessions::rotate_session(&state.pool, req.session_id, &req.refresh_token).await {
        Ok(new_session) => {
            // `rotate_session` only rotates the refresh token; the user id for the access
            // token comes from the session's owner.
            let Ok(Some(user_id)) =
                sqlx::query_scalar::<_, Uuid>("SELECT user_id FROM user_sessions WHERE id = $1")
                    .bind(new_session.session_id)
                    .fetch_optional(&state.pool)
                    .await
            else {
                return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno");
            };
            let Ok(access_token) =
                crate::jwt::issue(&state.config.jwt_secret, user_id, new_session.session_id)
            else {
                return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno");
            };
            Json(AuthResponse {
                access_token,
                refresh_token: new_session.refresh_token,
                user: None,
            })
            .into_response()
        }
        Err(AuthError::Expired) | Err(AuthError::Reuse) => {
            error(StatusCode::UNAUTHORIZED, UNAUTHORIZED_MESSAGE)
        }
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    }
}

async fn logout(State(state): State<Arc<AppState>>, user: AuthUser) -> Response {
    match sessions::revoke_session(&state.pool, user.session_id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MeResponse {
    id: Uuid,
    username: String,
    display_name: String,
    accent_color: Option<String>,
    has_avatar: bool,
}

/// Builds the `GET /me` response shape for `user_id`, reading the username from `users`
/// and the rest from [`chat_store::repo::profiles`] (centralizing that query rather than
/// duplicating it here and in `profile_routes`). Shared with `profile_routes` so every
/// handler that mutates the profile (`PATCH /me`, avatar upload/delete) returns exactly
/// this same shape afterwards.
pub(crate) async fn build_me_response(pool: &sqlx::PgPool, user_id: Uuid) -> Response {
    let username: Result<Option<String>, sqlx::Error> =
        sqlx::query_scalar("SELECT username FROM users WHERE id = $1 AND deleted_at IS NULL")
            .bind(user_id)
            .fetch_optional(pool)
            .await;
    let username = match username {
        Ok(Some(username)) => username,
        Ok(None) => return error(StatusCode::NOT_FOUND, "não encontrado"),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    };

    match chat_store::repo::profiles::get_profile(pool, user_id).await {
        Ok(profile) => Json(MeResponse {
            id: user_id,
            username,
            display_name: profile.display_name,
            accent_color: profile.accent_color,
            has_avatar: profile.avatar_key.is_some(),
        })
        .into_response(),
        Err(chat_store::repo::RepoError::NotFound) => {
            error(StatusCode::NOT_FOUND, "não encontrado")
        }
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    }
}

async fn me(State(state): State<Arc<AppState>>, user: AuthUser) -> Response {
    build_me_response(&state.pool, user.user_id).await
}

/// Authenticated-user extractor: parses the `Authorization: Bearer <jwt>` header, verifies
/// the access token (HS256-only, expiry required), and checks that its session is still
/// active (not revoked, not expired) via `session_is_active`.
pub struct AuthUser {
    pub user_id: Uuid,
    pub session_id: Uuid,
}

impl FromRequestParts<Arc<AppState>> for AuthUser {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let unauthorized = || error(StatusCode::UNAUTHORIZED, UNAUTHORIZED_MESSAGE);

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

        Ok(AuthUser {
            user_id,
            session_id,
        })
    }
}

/// Max JSON body accepted by the body-taking auth endpoints (register/login/refresh).
/// Tight and explicit rather than relying on axum's default 2 MiB `Json` cap, since
/// these are public, unauthenticated endpoints: a well-formed request body here is at
/// most a username/email/password/refresh-token tuple, nowhere near this size. Scoped
/// to just this sub-router (not applied globally) so later routes with legitimately
/// larger bodies, e.g. Task 4A's avatar upload, can set their own limit.
const AUTH_BODY_LIMIT_BYTES: usize = 16 * 1024;

pub fn router() -> Router<Arc<AppState>> {
    let body_limited = Router::new()
        .route("/auth/register", post(register))
        .route("/auth/login", post(login))
        .route("/auth/refresh", post(refresh))
        .layer(DefaultBodyLimit::max(AUTH_BODY_LIMIT_BYTES));

    Router::new()
        .merge(body_limited)
        .route("/auth/logout", post(logout))
        .route("/me", get(me))
}
