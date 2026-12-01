//! `GET/POST /rodas/{id}/messages`, `PATCH/DELETE /messages/{id}` and
//! `POST /rodas/{id}/read`: the roda's single text channel.
//!
//! Content is never trimmed before storage (so what a member sent is exactly what is
//! stored/shown), but is rejected (400) when it is empty or all whitespace, or when it
//! is over 4000 **characters** (not bytes -- multi-byte UTF-8 content must not be
//! penalized). Every successful send/edit/delete publishes a [`crate::hub::Event`] to
//! the roda's current members (looked up at publish time, never cached), and message
//! content is never written to the tracing log (handlers only log ids/roda ids, never
//! `req.content`).

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chat_store::repo::messages::{self, MessageWithSender};
use chat_store::repo::rodas;
use chat_store::repo::RepoError;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::auth_routes::AuthUser;
use crate::hub::Event;
use crate::limiter::Rule;
use crate::roda_routes::{error, member_ids, parse_uuid, require_member};
use crate::AppState;

/// Max message length, in **characters** (not bytes).
const MAX_CONTENT_CHARS: usize = 4000;
const DEFAULT_HISTORY_LIMIT: i64 = 50;
const MIN_HISTORY_LIMIT: i64 = 1;
const MAX_HISTORY_LIMIT: i64 = 100;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MessageDto {
    id: Uuid,
    roda_id: Uuid,
    sender_id: Option<Uuid>,
    sender_name: Option<String>,
    content: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    edited_at: Option<OffsetDateTime>,
}

/// Builds the response DTO for a message sent/edited by `roda_id`'s caller, using the
/// caller's own (just-looked-up) display name as the sender name -- cheaper than a join
/// for the single-row case `send`/`edit` need.
fn message_dto(
    roda_id: Uuid,
    sender_name: Option<String>,
    message: messages::Message,
) -> MessageDto {
    MessageDto {
        id: message.id,
        roda_id,
        sender_id: message.sender_id,
        sender_name,
        content: message.content,
        created_at: message.created_at,
        edited_at: message.edited_at,
    }
}

fn message_with_sender_dto(roda_id: Uuid, m: MessageWithSender) -> MessageDto {
    MessageDto {
        id: m.message.id,
        roda_id,
        sender_id: m.message.sender_id,
        sender_name: m.sender_display_name,
        content: m.message.content,
        created_at: m.message.created_at,
        edited_at: m.message.edited_at,
    }
}

/// Validates message content per the plan: not empty/whitespace-only, and at most
/// [`MAX_CONTENT_CHARS`] **characters** (counted on the raw, untrimmed content, which is
/// also what gets stored -- content is never trimmed before persisting).
fn validate_content(raw: &str) -> Result<&str, Box<Response>> {
    if raw.trim().is_empty() {
        return Err(Box::new(error(
            StatusCode::BAD_REQUEST,
            "a mensagem não pode ficar vazia",
        )));
    }
    if raw.chars().count() > MAX_CONTENT_CHARS {
        return Err(Box::new(error(
            StatusCode::BAD_REQUEST,
            format!("a mensagem deve ter no máximo {MAX_CONTENT_CHARS} caracteres"),
        )));
    }
    Ok(raw)
}

fn repo_error(err: RepoError) -> Response {
    match err {
        RepoError::NotFound => error(StatusCode::NOT_FOUND, "não encontrado"),
        RepoError::Forbidden => error(StatusCode::FORBIDDEN, "proibido"),
        _ => error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    }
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

#[derive(Debug, Deserialize)]
struct HistoryQuery {
    before: Option<String>,
    limit: Option<String>,
}

fn parse_before(raw: Option<&str>) -> Result<Option<Uuid>, Box<Response>> {
    match raw {
        None => Ok(None),
        Some(raw) => Uuid::parse_str(raw)
            .map(Some)
            .map_err(|_| Box::new(error(StatusCode::BAD_REQUEST, "before inválido"))),
    }
}

/// Parses `limit`: an unparsable value is a 400 ("invalid limit"); any parsable integer
/// is clamped into `[1, 100]` rather than rejected (so e.g. `0`/`1000` just saturate
/// instead of erroring).
fn parse_limit(raw: Option<&str>) -> Result<i64, Box<Response>> {
    match raw {
        None => Ok(DEFAULT_HISTORY_LIMIT),
        Some(raw) => {
            let parsed: i64 = raw
                .parse()
                .map_err(|_| Box::new(error(StatusCode::BAD_REQUEST, "limit inválido")))?;
            Ok(parsed.clamp(MIN_HISTORY_LIMIT, MAX_HISTORY_LIMIT))
        }
    }
}

async fn list_history(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    Path(roda_id): Path<String>,
    Query(query): Query<HistoryQuery>,
) -> Response {
    let roda_id = match parse_uuid(&roda_id) {
        Ok(id) => id,
        Err(resp) => return *resp,
    };
    if let Err(resp) = require_member(&state.pool, roda_id, user.user_id).await {
        return *resp;
    }
    let before = match parse_before(query.before.as_deref()) {
        Ok(before) => before,
        Err(resp) => return *resp,
    };
    let limit = match parse_limit(query.limit.as_deref()) {
        Ok(limit) => limit,
        Err(resp) => return *resp,
    };

    let channel_id = match rodas::channel_id_for_roda(&state.pool, roda_id).await {
        Ok(Some(channel_id)) => channel_id,
        Ok(None) => return error(StatusCode::NOT_FOUND, "não encontrado"),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    };

    match messages::list_with_senders(&state.pool, &state.keyring, channel_id, before, limit).await
    {
        Ok(list) => Json(
            list.into_iter()
                .map(|m| message_with_sender_dto(roda_id, m))
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(err) => repo_error(err),
    }
}

#[derive(Debug, Deserialize)]
struct SendMessageRequest {
    content: String,
}

async fn send(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    Path(roda_id): Path<String>,
    body: Result<Json<SendMessageRequest>, JsonRejection>,
) -> Response {
    let roda_id = match parse_uuid(&roda_id) {
        Ok(id) => id,
        Err(resp) => return *resp,
    };
    if let Err(resp) = require_member(&state.pool, roda_id, user.user_id).await {
        return *resp;
    }
    if !state
        .limiter
        .check(&user.user_id.to_string(), Rule::SendMessage)
    {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "muitas tentativas, tente novamente mais tarde",
        );
    }

    let Json(req) = match body {
        Ok(body) => body,
        Err(rejection) => return error(rejection.status(), rejection.body_text()),
    };
    let content = match validate_content(&req.content) {
        Ok(content) => content,
        Err(resp) => return *resp,
    };

    let channel_id = match rodas::channel_id_for_roda(&state.pool, roda_id).await {
        Ok(Some(channel_id)) => channel_id,
        Ok(None) => return error(StatusCode::NOT_FOUND, "não encontrado"),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    };

    let message = match messages::send_message(
        &state.pool,
        &state.keyring,
        channel_id,
        user.user_id,
        Some(content),
        None,
        None,
    )
    .await
    {
        Ok(message) => message,
        Err(err) => return repo_error(err),
    };

    let sender_name = display_name_of(&state.pool, user.user_id)
        .await
        .ok()
        .flatten();
    let dto = message_dto(roda_id, sender_name.clone(), message.clone());

    let recipients = member_ids(&state.pool, roda_id).await;
    state.hub.publish_to(
        &recipients,
        Event::Message {
            roda_id,
            id: message.id,
            sender_id: user.user_id,
            sender_name: sender_name.unwrap_or_default(),
            content: message.content.clone().unwrap_or_default(),
            created_at: message.created_at,
        },
    );

    (StatusCode::CREATED, Json(dto)).into_response()
}

/// Resolves a message's owner/roda for an edit/delete, and maps every failure case --
/// unknown message, not the caller's own message, or the caller no longer a member of
/// its roda -- to the *same* 403, so a non-author can never tell these apart from the
/// response (hiding whether the message even exists).
async fn authorize_message_write(
    pool: &sqlx::PgPool,
    message_id: Uuid,
    user_id: Uuid,
) -> Result<(Uuid, Uuid), Box<Response>> {
    let forbidden = || Box::new(error(StatusCode::FORBIDDEN, "proibido"));

    let Some((channel_id, sender_id)) = messages::message_owner(pool, message_id)
        .await
        .map_err(|_| Box::new(error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno")))?
    else {
        return Err(forbidden());
    };
    if sender_id != Some(user_id) {
        return Err(forbidden());
    }

    let Some(roda_id) = rodas::roda_id_for_channel(pool, channel_id)
        .await
        .map_err(|_| Box::new(error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno")))?
    else {
        return Err(forbidden());
    };

    match rodas::get_member_role(pool, roda_id, user_id).await {
        Ok(Some(_)) => Ok((channel_id, roda_id)),
        Ok(None) => Err(forbidden()),
        Err(_) => Err(Box::new(error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "erro interno",
        ))),
    }
}

#[derive(Debug, Deserialize)]
struct EditMessageRequest {
    content: String,
}

async fn edit(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    Path(message_id): Path<String>,
    body: Result<Json<EditMessageRequest>, JsonRejection>,
) -> Response {
    let message_id = match parse_uuid(&message_id) {
        Ok(id) => id,
        Err(resp) => return *resp,
    };
    let Json(req) = match body {
        Ok(body) => body,
        Err(rejection) => return error(rejection.status(), rejection.body_text()),
    };
    let content = match validate_content(&req.content) {
        Ok(content) => content,
        Err(resp) => return *resp,
    };

    let (_channel_id, roda_id) =
        match authorize_message_write(&state.pool, message_id, user.user_id).await {
            Ok(ids) => ids,
            Err(resp) => return *resp,
        };

    let message = match messages::edit_message(
        &state.pool,
        &state.keyring,
        message_id,
        user.user_id,
        content,
    )
    .await
    {
        Ok(message) => message,
        Err(RepoError::NotFound) => return error(StatusCode::FORBIDDEN, "proibido"),
        Err(err) => return repo_error(err),
    };

    let sender_name = display_name_of(&state.pool, user.user_id)
        .await
        .ok()
        .flatten();
    let dto = message_dto(roda_id, sender_name, message.clone());

    let recipients = member_ids(&state.pool, roda_id).await;
    state.hub.publish_to(
        &recipients,
        Event::Edited {
            roda_id,
            id: message.id,
            content: message.content.clone().unwrap_or_default(),
            edited_at: message.edited_at.unwrap_or(message.created_at),
        },
    );

    Json(dto).into_response()
}

async fn delete(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    Path(message_id): Path<String>,
) -> Response {
    let message_id = match parse_uuid(&message_id) {
        Ok(id) => id,
        Err(resp) => return *resp,
    };

    let (_channel_id, roda_id) =
        match authorize_message_write(&state.pool, message_id, user.user_id).await {
            Ok(ids) => ids,
            Err(resp) => return *resp,
        };

    if let Err(err) = messages::delete_message(&state.pool, message_id).await {
        return repo_error(err);
    }

    let recipients = member_ids(&state.pool, roda_id).await;
    state.hub.publish_to(
        &recipients,
        Event::Deleted {
            roda_id,
            id: message_id,
        },
    );

    StatusCode::NO_CONTENT.into_response()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MarkReadRequest {
    message_id: Uuid,
}

async fn mark_read(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    Path(roda_id): Path<String>,
    body: Result<Json<MarkReadRequest>, JsonRejection>,
) -> Response {
    let roda_id = match parse_uuid(&roda_id) {
        Ok(id) => id,
        Err(resp) => return *resp,
    };
    if let Err(resp) = require_member(&state.pool, roda_id, user.user_id).await {
        return *resp;
    }
    let Json(req) = match body {
        Ok(body) => body,
        Err(rejection) => return error(rejection.status(), rejection.body_text()),
    };

    let channel_id = match rodas::channel_id_for_roda(&state.pool, roda_id).await {
        Ok(Some(channel_id)) => channel_id,
        Ok(None) => return error(StatusCode::NOT_FOUND, "não encontrado"),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    };

    match messages::message_owner(&state.pool, req.message_id).await {
        Ok(Some((message_channel_id, _))) if message_channel_id == channel_id => {}
        Ok(_) => return error(StatusCode::BAD_REQUEST, "mensagem não pertence a essa roda"),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    }

    match rodas::mark_read(&state.pool, channel_id, user.user_id, req.message_id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => repo_error(err),
    }
}

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/rodas/{roda_id}/messages", get(list_history).post(send))
        .route("/messages/{message_id}", patch(edit).delete(delete))
        .route("/rodas/{roda_id}/read", post(mark_read))
}
