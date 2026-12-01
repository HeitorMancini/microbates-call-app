//! `/rodas`, `/calls`, `/invites` and `/invitations` handlers: roda CRUD, voice calls,
//! the member list, invite links and username invitations.
//!
//! Every handler derives the caller from [`AuthUser`] (never from the request body), and
//! path ids are parsed as UUIDs before touching the repository (bad ids are a plain 400,
//! not a 404/500 that would leak query shape).

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use chat_store::repo::rodas::{self, Call, InviteError, Member, Roda};
use chat_store::repo::RepoError;
use serde::{Deserialize, Serialize};
use time::Duration;
use uuid::Uuid;

use crate::auth_routes::{client_key, AuthUser};
use crate::hub::{CallEventPayload, Event};
use crate::limiter::Rule;
use crate::AppState;

#[derive(Debug, Serialize)]
struct ErrorBody {
    error: String,
}

pub(crate) fn error(status: StatusCode, message: impl Into<String>) -> Response {
    (
        status,
        Json(ErrorBody {
            error: message.into(),
        }),
    )
        .into_response()
}

/// Default invite-link lifetime (7 days) and max uses (unlimited) when creating one.
const DEFAULT_INVITE_TTL: Duration = Duration::days(7);

/// Max JSON body accepted by these routes: at most a roda/call name or a username,
/// nowhere near axum's default 2 MiB `Json` cap.
const BODY_LIMIT_BYTES: usize = 4 * 1024;

/// Parses a path segment as a UUID, or a 400 response.
pub(crate) fn parse_uuid(raw: &str) -> Result<Uuid, Box<Response>> {
    Uuid::parse_str(raw).map_err(|_| Box::new(error(StatusCode::BAD_REQUEST, "id inválido")))
}

/// Validates a roda/call/display name: trimmed, 1-64 **characters** (not bytes).
fn validate_name(raw: &str) -> Result<&str, Box<Response>> {
    let trimmed = raw.trim();
    let len = trimmed.chars().count();
    if len == 0 || len > 64 {
        return Err(Box::new(error(
            StatusCode::BAD_REQUEST,
            "nome deve ter entre 1 e 64 caracteres",
        )));
    }
    Ok(trimmed)
}

/// Maps a generic `RepoError` to a response. Only used by handlers where every variant
/// the repo function can actually return is handled here.
fn repo_error(err: RepoError) -> Response {
    match err {
        RepoError::NotFound => error(StatusCode::NOT_FOUND, "não encontrado"),
        RepoError::Forbidden => error(StatusCode::FORBIDDEN, "proibido"),
        RepoError::DuplicateCallName => {
            error(StatusCode::CONFLICT, "já existe uma call com esse nome")
        }
        RepoError::LastCall => error(StatusCode::CONFLICT, "não é possível remover a última call"),
        RepoError::OwnerCannotLeave => error(
            StatusCode::CONFLICT,
            "o dono precisa excluir a roda em vez de sair",
        ),
        RepoError::Db(_) | RepoError::Crypto(_) | RepoError::Keyring(_) => {
            error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno")
        }
        RepoError::DuplicateEmail | RepoError::DuplicateUsername => {
            error(StatusCode::CONFLICT, "conflito")
        }
        RepoError::Invalid(field) => error(StatusCode::BAD_REQUEST, format!("{field} inválido")),
    }
}

/// Maps an `InviteError` to a response per the plan's error table: 404
/// NotFound/UserNotFound, 409 AlreadyMember/AlreadyInvited/SelfInvite, 410
/// Expired/Revoked/Exhausted/RodaDeleted, 403 Forbidden.
fn invite_error(err: InviteError) -> Response {
    match err {
        InviteError::NotFound => error(StatusCode::NOT_FOUND, "convite não encontrado"),
        InviteError::UserNotFound => error(StatusCode::NOT_FOUND, "usuário não encontrado"),
        InviteError::AlreadyMember => error(StatusCode::CONFLICT, "já é membro dessa roda"),
        InviteError::AlreadyInvited => error(StatusCode::CONFLICT, "já existe um convite pendente"),
        InviteError::SelfInvite => {
            error(StatusCode::CONFLICT, "não é possível convidar a si mesmo")
        }
        InviteError::Expired => error(StatusCode::GONE, "convite expirado"),
        InviteError::Revoked => error(StatusCode::GONE, "convite revogado"),
        InviteError::Exhausted => error(StatusCode::GONE, "convite esgotado"),
        InviteError::RodaDeleted => error(StatusCode::GONE, "roda excluída"),
        InviteError::Forbidden => error(StatusCode::FORBIDDEN, "proibido"),
        InviteError::Db(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CallDto {
    id: Uuid,
    roda_id: Uuid,
    name: String,
    position: i32,
}

impl From<Call> for CallDto {
    fn from(c: Call) -> Self {
        Self {
            id: c.id,
            roda_id: c.roda_id,
            name: c.name,
            position: c.position,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RodaDto {
    id: Uuid,
    name: String,
    owner_id: Uuid,
    channel_id: Uuid,
    member_count: i64,
    role: String,
    calls: Vec<CallDto>,
    /// Messages in this roda newer than the caller's read pointer, sent by someone else.
    /// `0` for a roda the caller just created (no history exists yet) and, for now, for
    /// every conversion that doesn't go through [`roda_dto_with_unread`] (documented
    /// deviation; see the task report).
    unread: i64,
}

impl From<Roda> for RodaDto {
    fn from(r: Roda) -> Self {
        Self {
            id: r.id,
            name: r.name,
            owner_id: r.owner_id,
            channel_id: r.channel_id,
            member_count: r.member_count,
            role: r.role,
            calls: r.calls.into_iter().map(CallDto::from).collect(),
            unread: 0,
        }
    }
}

/// Builds a [`RodaDto`] with its real `unread` count for `user_id`, per the plan's "`GET
/// /rodas` now also carries `unread`" requirement.
async fn roda_dto_with_unread(
    pool: &sqlx::PgPool,
    roda: Roda,
    user_id: Uuid,
) -> Result<RodaDto, RepoError> {
    let channel_id = roda.channel_id;
    let unread = rodas::unread_count(pool, channel_id, user_id).await?;
    let mut dto = RodaDto::from(roda);
    dto.unread = unread;
    Ok(dto)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MemberDto {
    user_id: Uuid,
    username: String,
    display_name: String,
    role: String,
    avatar_key: Option<String>,
}

impl From<Member> for MemberDto {
    fn from(m: Member) -> Self {
        Self {
            user_id: m.user_id,
            username: m.username,
            display_name: m.display_name,
            role: m.role,
            avatar_key: m.avatar_key,
        }
    }
}

/// Member user ids of a (live) roda, for publishing an [`Event`] to its current
/// members. Returns an empty list (rather than an error) on a lookup failure, since a
/// failed fan-out must never fail an HTTP response that otherwise already succeeded.
pub(crate) async fn member_ids(pool: &sqlx::PgPool, roda_id: Uuid) -> Vec<Uuid> {
    rodas::list_members(pool, roda_id)
        .await
        .map(|members| members.into_iter().map(|m| m.user_id).collect())
        .unwrap_or_default()
}

/// `true` when `roda` exists and is not soft-deleted. Lets handlers tell "not a member"
/// (403) apart from "roda was deleted/never existed" (404), mirroring `token_route`'s
/// `roda_is_alive`.
async fn roda_is_alive(pool: &sqlx::PgPool, roda: Uuid) -> Result<bool, sqlx::Error> {
    let id: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM rodas WHERE id = $1 AND deleted_at IS NULL")
            .bind(roda)
            .fetch_optional(pool)
            .await?;
    Ok(id.is_some())
}

/// Pre-check shared by every handler that must split "stranger" (403) from
/// "roda deleted/unknown" (404) *before* delegating to a repo function whose own error
/// mapping can't always tell the two apart (several of them collapse both cases into a
/// single `NotFound`/`Forbidden` because their SQL already filters on `deleted_at IS
/// NULL` in the same query that checks membership). Owner-only checks (e.g. "member but
/// not owner") are still left to the repo call that follows.
pub(crate) async fn require_member(
    pool: &sqlx::PgPool,
    roda_id: Uuid,
    user_id: Uuid,
) -> Result<(), Box<Response>> {
    match roda_is_alive(pool, roda_id).await {
        Ok(true) => {}
        Ok(false) => return Err(Box::new(error(StatusCode::NOT_FOUND, "não encontrado"))),
        Err(_) => {
            return Err(Box::new(error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "erro interno",
            )))
        }
    }

    match rodas::get_member_role(pool, roda_id, user_id).await {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(Box::new(error(StatusCode::FORBIDDEN, "proibido"))),
        Err(_) => Err(Box::new(error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "erro interno",
        ))),
    }
}

#[derive(Debug, Deserialize)]
struct CreateRodaRequest {
    name: String,
}

async fn create_roda(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    body: Result<Json<CreateRodaRequest>, JsonRejection>,
) -> Response {
    let Json(req) = match body {
        Ok(body) => body,
        Err(rejection) => return error(rejection.status(), rejection.body_text()),
    };
    let name = match validate_name(&req.name) {
        Ok(name) => name,
        Err(resp) => return *resp,
    };

    match rodas::create_roda(&state.pool, user.user_id, name).await {
        Ok(roda) => (StatusCode::CREATED, Json(RodaDto::from(roda))).into_response(),
        Err(err) => repo_error(err),
    }
}

async fn list_rodas(State(state): State<Arc<AppState>>, user: AuthUser) -> Response {
    match rodas::list_rodas(&state.pool, user.user_id).await {
        Ok(list) => {
            let mut dtos = Vec::with_capacity(list.len());
            for roda in list {
                match roda_dto_with_unread(&state.pool, roda, user.user_id).await {
                    Ok(dto) => dtos.push(dto),
                    Err(err) => return repo_error(err),
                }
            }
            Json(dtos).into_response()
        }
        Err(err) => repo_error(err),
    }
}

#[derive(Debug, Deserialize)]
struct CreateCallRequest {
    name: String,
}

async fn add_call(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    Path(roda_id): Path<String>,
    body: Result<Json<CreateCallRequest>, JsonRejection>,
) -> Response {
    let roda_id = match parse_uuid(&roda_id) {
        Ok(id) => id,
        Err(resp) => return *resp,
    };
    let Json(req) = match body {
        Ok(body) => body,
        Err(rejection) => return error(rejection.status(), rejection.body_text()),
    };
    let name = match validate_name(&req.name) {
        Ok(name) => name,
        Err(resp) => return *resp,
    };
    if let Err(resp) = require_member(&state.pool, roda_id, user.user_id).await {
        return *resp;
    }

    match rodas::add_call(&state.pool, roda_id, user.user_id, name).await {
        Ok(call) => {
            let recipients = member_ids(&state.pool, roda_id).await;
            state.hub.publish_to(
                &recipients,
                Event::CallAdded {
                    roda_id,
                    call: CallEventPayload::from(call.clone()),
                },
            );
            (StatusCode::CREATED, Json(CallDto::from(call))).into_response()
        }
        Err(err) => repo_error(err),
    }
}

async fn remove_call(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    Path(call_id): Path<String>,
) -> Response {
    let call_id = match parse_uuid(&call_id) {
        Ok(id) => id,
        Err(resp) => return *resp,
    };

    match rodas::remove_call(&state.pool, call_id, user.user_id).await {
        Ok(roda_id) => {
            let recipients = member_ids(&state.pool, roda_id).await;
            state
                .hub
                .publish_to(&recipients, Event::CallRemoved { roda_id, call_id });
            StatusCode::NO_CONTENT.into_response()
        }
        Err(err) => repo_error(err),
    }
}

async fn list_members(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    Path(roda_id): Path<String>,
) -> Response {
    let roda_id = match parse_uuid(&roda_id) {
        Ok(id) => id,
        Err(resp) => return *resp,
    };

    if let Err(resp) = require_member(&state.pool, roda_id, user.user_id).await {
        return *resp;
    }

    match rodas::list_members(&state.pool, roda_id).await {
        Ok(members) => {
            Json(members.into_iter().map(MemberDto::from).collect::<Vec<_>>()).into_response()
        }
        Err(err) => repo_error(err),
    }
}

async fn delete_roda(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    Path(roda_id): Path<String>,
) -> Response {
    let roda_id = match parse_uuid(&roda_id) {
        Ok(id) => id,
        Err(resp) => return *resp,
    };
    if let Err(resp) = require_member(&state.pool, roda_id, user.user_id).await {
        return *resp;
    }

    // Captured before the delete so the event still reaches every member who was in the
    // roda the instant before it stopped existing.
    let recipients = member_ids(&state.pool, roda_id).await;

    match rodas::delete_roda(&state.pool, roda_id, user.user_id).await {
        Ok(()) => {
            state
                .hub
                .publish_to(&recipients, Event::RodaDeleted { roda_id });
            StatusCode::NO_CONTENT.into_response()
        }
        Err(err) => repo_error(err),
    }
}

async fn leave_roda(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    Path(roda_id): Path<String>,
) -> Response {
    let roda_id = match parse_uuid(&roda_id) {
        Ok(id) => id,
        Err(resp) => return *resp,
    };
    if let Err(resp) = require_member(&state.pool, roda_id, user.user_id).await {
        return *resp;
    }

    // Captured before leaving so the leaver themselves is still included: per the plan,
    // `MemberLeft` must also reach the leaving user's own other sessions so their UI
    // closes the roda view (the alternative -- excluding them -- would require a second,
    // leaver-only notification instead).
    let recipients = member_ids(&state.pool, roda_id).await;

    match rodas::leave_roda(&state.pool, roda_id, user.user_id).await {
        Ok(()) => {
            state.hub.publish_to(
                &recipients,
                Event::MemberLeft {
                    roda_id,
                    user_id: user.user_id,
                },
            );
            StatusCode::NO_CONTENT.into_response()
        }
        Err(err) => repo_error(err),
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InviteLinkResponse {
    code: String,
    link: String,
    #[serde(with = "time::serde::rfc3339")]
    expires_at: time::OffsetDateTime,
}

async fn create_invite_link(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    Path(roda_id): Path<String>,
) -> Response {
    let roda_id = match parse_uuid(&roda_id) {
        Ok(id) => id,
        Err(resp) => return *resp,
    };
    if let Err(resp) = require_member(&state.pool, roda_id, user.user_id).await {
        return *resp;
    }

    match rodas::create_invite_link(&state.pool, roda_id, user.user_id, DEFAULT_INVITE_TTL, None)
        .await
    {
        Ok(invite) => {
            let link = format!("{}/#/convite/{}", state.config.public_app_url, invite.code);
            (
                StatusCode::CREATED,
                Json(InviteLinkResponse {
                    code: invite.code,
                    link,
                    expires_at: invite.expires_at,
                }),
            )
                .into_response()
        }
        Err(err) => repo_error(err),
    }
}

async fn revoke_invite(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    Path(code): Path<String>,
) -> Response {
    match rodas::revoke_invite(&state.pool, &code, user.user_id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => repo_error(err),
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InvitePreviewResponse {
    roda_name: String,
    member_count: i64,
}

async fn preview_invite(
    State(state): State<Arc<AppState>>,
    // Any authenticated user may preview an invite; the extractor just requires a valid
    // bearer token.
    _user: AuthUser,
    Path(code): Path<String>,
) -> Response {
    match rodas::preview_invite(&state.pool, &code).await {
        Ok(preview) => Json(InvitePreviewResponse {
            roda_name: preview.roda_name,
            member_count: preview.member_count,
        })
        .into_response(),
        Err(err) => invite_error(err),
    }
}

async fn redeem_invite(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    Path(code): Path<String>,
) -> Response {
    match rodas::redeem_invite(&state.pool, &code, user.user_id).await {
        Ok(roda) => {
            // Looked up post-join so the event carries the username, which `AuthUser`
            // doesn't itself hold; also serves to list the recipients.
            let members = rodas::list_members(&state.pool, roda.id)
                .await
                .unwrap_or_default();
            if let Some(joined) = members.iter().find(|m| m.user_id == user.user_id) {
                let recipients: Vec<Uuid> = members
                    .iter()
                    .map(|m| m.user_id)
                    .filter(|&id| id != user.user_id)
                    .collect();
                state.hub.publish_to(
                    &recipients,
                    Event::MemberJoined {
                        roda_id: roda.id,
                        user_id: user.user_id,
                        username: joined.username.clone(),
                    },
                );
            }
            match roda_dto_with_unread(&state.pool, roda, user.user_id).await {
                Ok(dto) => Json(dto).into_response(),
                Err(err) => repo_error(err),
            }
        }
        Err(err) => invite_error(err),
    }
}

#[derive(Debug, Deserialize)]
struct InviteUserRequest {
    username: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InvitationDto {
    id: Uuid,
    roda_id: Uuid,
    roda_name: String,
    invitee_id: Uuid,
    invited_by: Uuid,
    invited_by_name: String,
    status: String,
}

impl From<rodas::Invitation> for InvitationDto {
    fn from(i: rodas::Invitation) -> Self {
        Self {
            id: i.id,
            roda_id: i.roda_id,
            roda_name: i.roda_name,
            invitee_id: i.invitee_id,
            invited_by: i.invited_by,
            invited_by_name: i.invited_by_name,
            status: i.status,
        }
    }
}

async fn invite_user(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    Path(roda_id): Path<String>,
    body: Result<Json<InviteUserRequest>, JsonRejection>,
) -> Response {
    let roda_id = match parse_uuid(&roda_id) {
        Ok(id) => id,
        Err(resp) => return *resp,
    };
    let Json(req) = match body {
        Ok(body) => body,
        Err(rejection) => return error(rejection.status(), rejection.body_text()),
    };
    let username = req.username.trim();
    if let Err(resp) = require_member(&state.pool, roda_id, user.user_id).await {
        return *resp;
    }

    let key = client_key(
        &headers,
        peer.map(|Extension(ConnectInfo(addr))| addr),
        state.config.trust_forwarded_for,
    );
    if !state.limiter.check(&key, Rule::UsernameLookup) {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "muitas tentativas, tente novamente mais tarde",
        );
    }

    match rodas::invite_user(&state.pool, roda_id, user.user_id, username).await {
        Ok(invitation) => {
            state.hub.publish_to(
                &[invitation.invitee_id],
                Event::InvitationReceived {
                    id: invitation.id,
                    roda_id: invitation.roda_id,
                    roda_name: invitation.roda_name.clone(),
                    invited_by: invitation.invited_by,
                    invited_by_name: invitation.invited_by_name.clone(),
                },
            );
            (StatusCode::CREATED, Json(InvitationDto::from(invitation))).into_response()
        }
        Err(err) => invite_error(err),
    }
}

async fn list_invitations(State(state): State<Arc<AppState>>, user: AuthUser) -> Response {
    match rodas::list_invitations(&state.pool, user.user_id).await {
        Ok(list) => Json(
            list.into_iter()
                .map(InvitationDto::from)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(err) => repo_error(err),
    }
}

async fn respond_invitation(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    Path(id): Path<String>,
    accept: bool,
) -> Response {
    let id = match parse_uuid(&id) {
        Ok(id) => id,
        Err(resp) => return *resp,
    };

    match rodas::respond_invitation(&state.pool, id, user.user_id, accept).await {
        Ok(Some(roda)) => {
            if accept {
                // Looked up post-join, same rationale as `redeem_invite`: `AuthUser`
                // doesn't carry the username, and this call also gives the recipient list.
                let members = rodas::list_members(&state.pool, roda.id)
                    .await
                    .unwrap_or_default();
                if let Some(joined) = members.iter().find(|m| m.user_id == user.user_id) {
                    let recipients: Vec<Uuid> = members
                        .iter()
                        .map(|m| m.user_id)
                        .filter(|&id| id != user.user_id)
                        .collect();
                    state.hub.publish_to(
                        &recipients,
                        Event::MemberJoined {
                            roda_id: roda.id,
                            user_id: user.user_id,
                            username: joined.username.clone(),
                        },
                    );
                }
            }
            match roda_dto_with_unread(&state.pool, roda, user.user_id).await {
                Ok(dto) => Json(dto).into_response(),
                Err(err) => repo_error(err),
            }
        }
        Ok(None) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => invite_error(err),
    }
}

async fn accept_invitation(
    state: State<Arc<AppState>>,
    user: AuthUser,
    path: Path<String>,
) -> Response {
    respond_invitation(state, user, path, true).await
}

async fn decline_invitation(
    state: State<Arc<AppState>>,
    user: AuthUser,
    path: Path<String>,
) -> Response {
    respond_invitation(state, user, path, false).await
}

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/rodas", post(create_roda).get(list_rodas))
        .route("/rodas/{roda_id}/calls", post(add_call))
        .route("/calls/{call_id}", delete(remove_call))
        .route("/rodas/{roda_id}/members", get(list_members))
        .route("/rodas/{roda_id}", delete(delete_roda))
        .route("/rodas/{roda_id}/leave", post(leave_roda))
        .route("/rodas/{roda_id}/invites", post(create_invite_link))
        .route("/invites/{code}", delete(revoke_invite).get(preview_invite))
        .route("/invites/{code}/redeem", post(redeem_invite))
        .route("/rodas/{roda_id}/invitations", post(invite_user))
        .route("/invitations", get(list_invitations))
        .route("/invitations/{id}/accept", post(accept_invitation))
        .route("/invitations/{id}/decline", post(decline_invitation))
        .layer(DefaultBodyLimit::max(BODY_LIMIT_BYTES))
}
