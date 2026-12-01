//! `/me` (PATCH) and avatar handlers: profile editing and avatar upload/fetch.
//!
//! Avatar bytes are only ever read from the body (never trusted by their claimed
//! `Content-Type`); [`crate::avatar::normalize`] does the real validation. The decode/
//! re-encode is pure CPU work, so it runs in `spawn_blocking` rather than blocking the
//! async runtime.

use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, put};
use axum::{Json, Router};
use chat_store::repo::rodas;
use chat_store::repo::{profiles, RepoError};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::auth_routes::{build_me_response, AuthUser};
use crate::avatar::{self, AvatarError};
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

/// Max JSON body for `PATCH /me`: at most a display name and an accent color, nowhere
/// near axum's default 2 MiB `Json` cap.
const PATCH_ME_BODY_LIMIT_BYTES: usize = 4 * 1024;
/// Scoped body limit for `PUT /me/avatar`: [`avatar::MAX_UPLOAD_BYTES`] plus a little
/// slack, so an over-the-cap body is read far enough for `normalize` to return its own
/// `TooLarge` (413) rather than being rejected earlier by a generic body-limit error.
const AVATAR_BODY_LIMIT_BYTES: usize = avatar::MAX_UPLOAD_BYTES + 64 * 1024;

/// Deserializes a present-but-possibly-null JSON field as `Some(value)`, distinguishing
/// it (at the `Option<Option<T>>` level, combined with `#[serde(default)]` for the
/// "field absent" case) from a field that was never sent at all.
fn deserialize_some<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PatchMeRequest {
    #[serde(default)]
    display_name: Option<String>,
    /// `None` = field absent (leave unchanged); `Some(None)` = explicit `null` (reset to
    /// automatic); `Some(Some(color))` = set to `color`.
    #[serde(default, deserialize_with = "deserialize_some")]
    accent_color: Option<Option<String>>,
}

async fn patch_me(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    body: Result<Json<PatchMeRequest>, JsonRejection>,
) -> Response {
    let Json(req) = match body {
        Ok(body) => body,
        Err(rejection) => return error(rejection.status(), rejection.body_text()),
    };

    match profiles::update_profile(
        &state.pool,
        user.user_id,
        req.display_name.as_deref(),
        req.accent_color.as_ref().map(|c| c.as_deref()),
    )
    .await
    {
        Ok(_) => build_me_response(&state.pool, user.user_id).await,
        Err(RepoError::Invalid(field)) => {
            error(StatusCode::BAD_REQUEST, format!("{field} inválido"))
        }
        Err(RepoError::NotFound) => error(StatusCode::NOT_FOUND, "não encontrado"),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    }
}

fn avatar_error_response(err: AvatarError) -> Response {
    match err {
        AvatarError::TooLarge => error(StatusCode::PAYLOAD_TOO_LARGE, "arquivo muito grande"),
        AvatarError::UnsupportedType => error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "tipo de imagem não suportado",
        ),
        AvatarError::TooManyPixels | AvatarError::Corrupt => {
            error(StatusCode::BAD_REQUEST, "imagem inválida")
        }
    }
}

async fn put_avatar(State(state): State<Arc<AppState>>, user: AuthUser, body: Bytes) -> Response {
    if !state
        .limiter
        .check(&user.user_id.to_string(), Rule::AvatarUpload)
    {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "muitas tentativas, tente novamente mais tarde",
        );
    }

    // Belt-and-suspenders: `normalize` enforces this cap too, but checking it before
    // handing the bytes to `spawn_blocking` avoids spending a blocking-pool thread on an
    // upload that is already known to be oversized.
    if body.len() > avatar::MAX_UPLOAD_BYTES {
        return avatar_error_response(AvatarError::TooLarge);
    }

    let normalized = match tokio::task::spawn_blocking(move || avatar::normalize(&body)).await {
        Ok(Ok(normalized)) => normalized,
        Ok(Err(err)) => return avatar_error_response(err),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    };

    let new_key = match state.avatar_store.save(&normalized) {
        Ok(key) => key,
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    };

    match profiles::set_avatar_key(&state.pool, user.user_id, Some(&new_key)).await {
        Ok(previous) => {
            // Only delete the old file once the DB has committed to the new key, so a
            // crash between save() and here never leaves the user with no file at all.
            if let Some(previous_key) = previous {
                let _ = state.avatar_store.delete(&previous_key);
            }
            build_me_response(&state.pool, user.user_id).await
        }
        Err(_) => {
            // The DB update failed: remove the just-written new file and leave the
            // previous avatar (if any) untouched.
            let _ = state.avatar_store.delete(&new_key);
            error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno")
        }
    }
}

async fn delete_avatar(State(state): State<Arc<AppState>>, user: AuthUser) -> Response {
    match profiles::set_avatar_key(&state.pool, user.user_id, None).await {
        Ok(previous) => {
            if let Some(previous_key) = previous {
                let _ = state.avatar_store.delete(&previous_key);
            }
            StatusCode::NO_CONTENT.into_response()
        }
        Err(RepoError::NotFound) => StatusCode::NO_CONTENT.into_response(),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    }
}

/// Serves a user's avatar image, but only to the owner or a roda-mate (anyone else gets a
/// plain 404, same as "no avatar" or "no such user", so the response never discloses
/// which of those is actually true).
async fn get_avatar(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    Path(target_id): Path<String>,
) -> Response {
    let not_found = || error(StatusCode::NOT_FOUND, "não encontrado");

    let Ok(target_id) = Uuid::parse_str(&target_id) else {
        return not_found();
    };

    if target_id != user.user_id {
        match rodas::shares_roda(&state.pool, user.user_id, target_id).await {
            Ok(true) => {}
            Ok(false) => return not_found(),
            Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
        }
    }

    let profile = match profiles::get_profile(&state.pool, target_id).await {
        Ok(profile) => profile,
        Err(RepoError::NotFound) => return not_found(),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    };
    let Some(key) = profile.avatar_key else {
        return not_found();
    };

    let bytes = match state.avatar_store.read(&key) {
        Ok(bytes) => bytes,
        Err(_) => return not_found(),
    };

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "image/webp")
        .header(header::CACHE_CONTROL, "private, max-age=300")
        .header("x-content-type-options", "nosniff")
        .body(Body::from(bytes))
        .expect("static headers and a byte body always build a valid response")
}

pub fn router() -> Router<Arc<AppState>> {
    let avatar_upload = Router::new()
        .route("/me/avatar", put(put_avatar))
        .layer(DefaultBodyLimit::max(AVATAR_BODY_LIMIT_BYTES));

    Router::new()
        .route("/me", patch(patch_me))
        .route("/me/avatar", delete(delete_avatar))
        .route("/users/{id}/avatar", get(get_avatar))
        .layer(DefaultBodyLimit::max(PATCH_ME_BODY_LIMIT_BYTES))
        .merge(avatar_upload)
}
