use std::{net::SocketAddr, sync::Arc};

use axum::{
    extract::{rejection::JsonRejection, ConnectInfo, DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Extension, Json, Router,
};
use chat_store::{
    auth,
    email_verification::{self as proof, ChallengeMeta, PendingDelivery, VerificationError},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    auth_routes::{client_key, response_for_session},
    email::{EmailSendError, VerificationEmail},
    limiter::Rule,
    AppState,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegisterRequest {
    username: String,
    email: String,
    password: String,
    verification_flow: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProofRequest {
    verification_id: Uuid,
    verification_token: String,
    generation: i32,
}

#[derive(Deserialize)]
struct VerifyRequest {
    #[serde(flatten)]
    proof: ProofRequest,
    code: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Challenge {
    status: &'static str,
    verification_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    verification_token: Option<String>,
    generation: i32,
    code_length: u8,
    #[serde(with = "time::serde::rfc3339")]
    expires_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    resend_available_at: OffsetDateTime,
    delivery: &'static str,
}

impl Challenge {
    fn new(meta: ChallengeMeta, token: Option<String>, delivery: &'static str) -> Self {
        Self {
            status: "verification_required",
            verification_id: meta.id,
            verification_token: token,
            generation: meta.generation,
            code_length: 6,
            expires_at: meta.expires_at,
            resend_available_at: meta.resend_available_at,
            delivery,
        }
    }
}

fn error(status: StatusCode, code: &'static str, message: &'static str) -> Response {
    (status, Json(json!({"error":message,"code":code}))).into_response()
}

fn rate_limited(seconds: u64) -> Response {
    let mut response = (
        StatusCode::TOO_MANY_REQUESTS,
        Json(json!({
            "error":"Muitas tentativas. Tente novamente mais tarde.",
            "code":"verification_rate_limited","retryAfterSeconds":seconds,
        })),
    )
        .into_response();
    response.headers_mut().insert(
        "retry-after",
        seconds.to_string().parse().expect("integer header"),
    );
    response
}

fn proof_error(err: VerificationError) -> Response {
    use VerificationError::*;
    match err {
        Invalid => error(
            StatusCode::BAD_REQUEST,
            "verification_invalid",
            "Verificacao invalida.",
        ),
        Superseded(meta) => (
            StatusCode::CONFLICT,
            Json(json!({
                "error":"Use o codigo mais recente.","code":"verification_superseded",
                "challenge":Challenge::new(meta,None,"unknown"),
            })),
        )
            .into_response(),
        Consumed => error(
            StatusCode::CONFLICT,
            "verification_consumed",
            "Cadastro concluido. Entre na sua conta.",
        ),
        CodeExpired => error(
            StatusCode::GONE,
            "verification_expired",
            "Codigo expirado. Solicite outro.",
        ),
        RegistrationExpired => error(
            StatusCode::GONE,
            "registration_expired",
            "Cadastro expirado. Comece novamente.",
        ),
        Locked => error(
            StatusCode::GONE,
            "verification_locked",
            "Limite de tentativas atingido. Comece novamente.",
        ),
        RateLimited {
            retry_after_seconds,
        } => rate_limited(retry_after_seconds),
        DuplicateEmail => error(StatusCode::CONFLICT, "email_in_use", "E-mail ja em uso."),
        DuplicateUsername => error(
            StatusCode::CONFLICT,
            "username_in_use",
            "Nome de usuario ja em uso.",
        ),
        Repo(_) => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "Erro interno.",
        ),
    }
}

fn parse<T>(body: Result<Json<T>, JsonRejection>) -> Result<T, Box<Response>> {
    body.map(|Json(body)| body).map_err(|rejection| {
        Box::new(error(
            match rejection.status() {
                StatusCode::UNPROCESSABLE_ENTITY => StatusCode::BAD_REQUEST,
                status => status,
            },
            "verification_invalid",
            "Requisicao invalida.",
        ))
    })
}

fn key(
    state: &AppState,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: &HeaderMap,
) -> String {
    client_key(
        headers,
        peer.map(|Extension(ConnectInfo(addr))| addr),
        state.config.trust_forwarded_for,
    )
}

async fn deliver(state: &AppState, pending: PendingDelivery) -> Response {
    let delivery = state
        .email_sender
        .send(&VerificationEmail {
            verification_id: pending.meta.id,
            generation: pending.meta.generation,
            to: pending.recipient,
            code: pending.code,
        })
        .await;
    let delivery = match delivery {
        Ok(()) => "sent",
        Err(EmailSendError::Rejected) => "failed",
        Err(EmailSendError::Unknown) => "unknown",
    };
    (
        StatusCode::ACCEPTED,
        Json(Challenge::new(
            pending.meta,
            pending.verification_token,
            delivery,
        )),
    )
        .into_response()
}

async fn register(
    State(state): State<Arc<AppState>>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    body: Result<Json<RegisterRequest>, JsonRejection>,
) -> Response {
    let request = match parse(body) {
        Ok(body) => body,
        Err(response) => return *response,
    };
    if request.verification_flow.as_deref() != Some("email-code-v1") {
        return error(
            StatusCode::BAD_REQUEST,
            "client_upgrade_required",
            "Atualize o aplicativo para criar uma conta.",
        );
    }
    let key = key(&state, peer, &headers);
    if !state.limiter.check(&key, Rule::RegisterAttempt) {
        return rate_limited(3600);
    }
    if state.limiter.is_blocked(&key, Rule::LoginOrRegisterFailure) {
        return rate_limited(900);
    }
    if auth::validate_registration(&request.username, &request.email, &request.password).is_err() {
        state.limiter.check(&key, Rule::LoginOrRegisterFailure);
        return error(
            StatusCode::BAD_REQUEST,
            "registration_invalid",
            "Dados de cadastro invalidos.",
        );
    }
    if !state.limiter.check(&key, Rule::EmailVerificationSend) {
        return rate_limited(3600);
    }
    let password = request.password;
    let password_hash =
        match tokio::task::spawn_blocking(move || auth::hash_password(&password)).await {
            Ok(hash) => hash,
            Err(_) => {
                return error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    "Erro interno.",
                )
            }
        };
    match proof::begin_registration(
        &state.pool,
        &state.keyring,
        &state.verification_key,
        proof::RegistrationInput {
            username: &request.username,
            email: &request.email,
            password_hash: &password_hash,
        },
        OffsetDateTime::now_utc(),
    )
    .await
    {
        Ok(pending) => deliver(&state, pending).await,
        Err(err) => proof_error(err),
    }
}

async fn resend(
    State(state): State<Arc<AppState>>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    body: Result<Json<ProofRequest>, JsonRejection>,
) -> Response {
    let request = match parse(body) {
        Ok(body) => body,
        Err(response) => return *response,
    };
    if !state
        .limiter
        .check(&key(&state, peer, &headers), Rule::EmailVerificationSend)
    {
        return rate_limited(3600);
    }
    match proof::resend_registration(
        &state.pool,
        &state.keyring,
        &state.verification_key,
        request.verification_id,
        &request.verification_token,
        request.generation,
        OffsetDateTime::now_utc(),
    )
    .await
    {
        Ok(pending) => deliver(&state, pending).await,
        Err(err) => proof_error(err),
    }
}

async fn verify(
    State(state): State<Arc<AppState>>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    body: Result<Json<VerifyRequest>, JsonRejection>,
) -> Response {
    let request = match parse(body) {
        Ok(body) => body,
        Err(response) => return *response,
    };
    if !state
        .limiter
        .check(&key(&state, peer, &headers), Rule::EmailVerificationAttempt)
    {
        return rate_limited(60);
    }
    match proof::verify_registration(
        &state.pool,
        &state.keyring,
        &state.verification_key,
        request.proof.verification_id,
        &request.proof.verification_token,
        request.proof.generation,
        &request.code,
        OffsetDateTime::now_utc(),
    )
    .await
    {
        Ok(verified) => match response_for_session(&state, &verified.user, verified.session) {
            Ok(response) => Json(response).into_response(),
            Err(response) => *response,
        },
        Err(err) => proof_error(err),
    }
}

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/auth/register", post(register))
        .route("/auth/email-verification/resend", post(resend))
        .route("/auth/email-verification/verify", post(verify))
        .layer(DefaultBodyLimit::max(16 * 1024))
}
