mod common;

use axum::{
    body::Body,
    extract::connect_info::MockConnectInfo,
    http::{HeaderMap, Request, StatusCode},
    Router,
};
use chat_store::{email_verification as proof, keyring::Keyring};
use common::{RecordingEmailSender, TestApp};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use server::{AppState, Config, Hub, Limiter};
use sqlx::PgPool;
use std::{net::SocketAddr, sync::Arc};
use time::{Duration, OffsetDateTime};
use tower::ServiceExt;
use uuid::Uuid;

fn ring() -> Keyring {
    Keyring::from_lookup(|name| match name {
        "APP_HMAC_KEY" => Some(hex::encode([5u8; 32])),
        "APP_DATA_KEY_V1" => Some(hex::encode([9u8; 32])),
        _ => None,
    })
    .unwrap()
}

fn state(pool: PgPool, mailer: Arc<RecordingEmailSender>) -> AppState {
    let config = Config::from_lookup(|name| match name {
        "DATABASE_URL" => Some("postgres://unused/unused".into()),
        "JWT_SECRET" => Some("01234567890123456789012345678901".into()),
        "LIVEKIT_API_KEY" => Some("devkey".into()),
        "LIVEKIT_API_SECRET" => Some("devsecretdevsecretdevsecretdevsecret".into()),
        "LIVEKIT_URL" => Some("ws://127.0.0.1:7880".into()),
        "RESEND_API_KEY" => Some(common::TEST_RESEND_API_KEY.into()),
        _ => None,
    })
    .unwrap();
    AppState {
        pool,
        keyring: ring(),
        verification_key: common::test_verification_key(),
        email_sender: mailer,
        config,
        hub: Hub::default(),
        limiter: Limiter::new(),
        avatar_store: common::test_avatar_store(),
        presence: server::presence::PresenceCache::default(),
    }
}

fn app(pool: &PgPool) -> TestApp {
    let mailer = Arc::new(RecordingEmailSender::default());
    let app = server::build_app(state(pool.clone(), mailer.clone()))
        .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 0))));
    (app, mailer)
}

fn post(path: &str, body: Value) -> Request<Body> {
    Request::post(path)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn begin(app: &TestApp, username: &str, email: &str) -> Value {
    let (status, _, body) = send(&app.0, post("/auth/register", json!({
        "username":username,"email":email,"password":"goodpass1","verificationFlow":"email-code-v1",
    }))).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    body
}

async fn counts(pool: &PgPool) -> (i64, i64, i64) {
    sqlx::query_as("SELECT (SELECT count(*) FROM users),(SELECT count(*) FROM user_profiles),(SELECT count(*) FROM user_sessions)")
        .fetch_one(pool).await.unwrap()
}

async fn allow_resend(pool: &PgPool) {
    sqlx::query("UPDATE pending_registrations SET resend_available_at=now()-interval '1 second'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE email_verification_budgets SET next_send_at=now()-interval '1 second'")
        .execute(pool)
        .await
        .unwrap();
}

fn resend_body(challenge: &Value) -> Value {
    json!({"verificationId":challenge["verificationId"],"verificationToken":challenge["verificationToken"],"generation":challenge["generation"]})
}

#[tokio::test]
async fn register_202_sem_tokens_nem_conta() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let app = app(&pool);
    let challenge = begin(&app, "amigo", " AMIGO@EXAMPLE.TEST ").await;
    assert_eq!(challenge["status"], "verification_required");
    assert_eq!(challenge["codeLength"], 6);
    for field in ["accessToken", "refreshToken", "code"] {
        assert!(challenge.get(field).is_none());
    }
    assert_eq!(challenge["delivery"], "sent");
    assert_eq!(counts(&pool).await, (0, 0, 0));
    assert_eq!(app.1.emails.lock().unwrap()[0].to, "amigo@example.test");
    let (status, _, _) = send(
        &app.0,
        post(
            "/auth/login",
            json!({"email":"amigo@example.test","password":"goodpass1"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn codigo_correto_cria_e_autentica() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let app = app(&pool);
    let challenge = begin(&app, "amigo", "amigo@example.test").await;
    let payload = common::confirmation_body(&app.1, &challenge);
    let (status, _, body) = send(&app.0, post("/auth/email-verification/verify", payload)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(counts(&pool).await, (1, 1, 1));
    let request = Request::get("/me")
        .header(
            "authorization",
            format!("Bearer {}", body["accessToken"].as_str().unwrap()),
        )
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&app.0, request).await.0, StatusCode::OK);
    let verified: bool = sqlx::query_scalar(
        "SELECT email_verification_required AND email_verified_at IS NOT NULL FROM users",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(verified);
}

#[tokio::test]
async fn codigo_errado_expirado_reenviado_repetido() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let app = app(&pool);
    let mut challenge = begin(&app, "amigo", "amigo@example.test").await;
    let mut payload = common::confirmation_body(&app.1, &challenge);
    payload["code"] = json!(if payload["code"] == "000000" {
        "000001"
    } else {
        "000000"
    });
    let (status, _, body) = send(&app.0, post("/auth/email-verification/verify", payload)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "verification_invalid");
    sqlx::query("UPDATE pending_registrations SET expires_at=now()-interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    let (status, _, body) = send(
        &app.0,
        post(
            "/auth/email-verification/verify",
            common::confirmation_body(&app.1, &challenge),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::GONE);
    assert_eq!(body["code"], "verification_expired");
    allow_resend(&pool).await;
    let (status, _, next) = send(
        &app.0,
        post("/auth/email-verification/resend", resend_body(&challenge)),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert!(next.get("verificationToken").is_none());
    challenge["generation"] = next["generation"].clone();
    let payload = common::confirmation_body(&app.1, &challenge);
    assert_eq!(
        send(
            &app.0,
            post("/auth/email-verification/verify", payload.clone())
        )
        .await
        .0,
        StatusCode::OK
    );
    let (status, _, body) = send(&app.0, post("/auth/email-verification/verify", payload)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "verification_consumed");
    assert_eq!(counts(&pool).await, (1, 1, 1));
}

#[tokio::test]
async fn provider_indisponivel_nao_autentica() {
    for (failure, delivery) in [
        (server::email::EmailSendError::Rejected, "failed"),
        (server::email::EmailSendError::Unknown, "unknown"),
    ] {
        let Some(pool) = common::test_pool().await else {
            return;
        };
        let app = app(&pool);
        *app.1.failure.lock().unwrap() = Some(failure);
        let challenge = begin(&app, "amigo", "amigo@example.test").await;
        assert_eq!(challenge["delivery"], delivery);
        assert_eq!(counts(&pool).await, (0, 0, 0));
    }
}

#[tokio::test]
async fn cliente_antigo_recebe_upgrade_sem_envio() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let app = app(&pool);
    let (status, _, body) = send(
        &app.0,
        post(
            "/auth/register",
            json!({"username":"amigo","email":"amigo@example.test","password":"goodpass1"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "client_upgrade_required");
    assert!(app.1.emails.lock().unwrap().is_empty());
    let pending: i64 = sqlx::query_scalar("SELECT count(*) FROM pending_registrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(pending, 0);
    assert_eq!(counts(&pool).await, (0, 0, 0));
}

#[tokio::test]
async fn ip_falso_nao_fura_limite() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let app = app(&pool);
    for i in 0..6 {
        let mut request = post(
            "/auth/register",
            json!({
                "username":format!("amigo{i}"),"email":format!("amigo{i}@example.test"),
                "password":"goodpass1","verificationFlow":"email-code-v1",
            }),
        );
        request.headers_mut().insert(
            "x-forwarded-for",
            format!("203.0.113.{}", i + 1).parse().unwrap(),
        );
        let (status, headers, _) = send(&app.0, request).await;
        assert_eq!(
            status,
            if i < 5 {
                StatusCode::ACCEPTED
            } else {
                StatusCode::TOO_MANY_REQUESTS
            }
        );
        if i == 5 {
            assert!(headers.get("retry-after").is_some());
        }
    }
    assert_eq!(app.1.emails.lock().unwrap().len(), 5);
}

#[tokio::test]
async fn orcamento_persiste_entre_apps() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    for i in 0..6 {
        let app = app(&pool);
        let (status,headers,body) = send(&app.0,post("/auth/register",json!({
            "username":"amigo","email":"amigo@example.test","password":"goodpass1","verificationFlow":"email-code-v1",
        }))).await;
        assert_eq!(
            status,
            if i < 5 {
                StatusCode::ACCEPTED
            } else {
                StatusCode::TOO_MANY_REQUESTS
            }
        );
        if i == 5 {
            assert_eq!(body["code"], "verification_rate_limited");
            assert!(body["retryAfterSeconds"].as_u64().unwrap() > 0);
            assert!(headers.get("retry-after").is_some());
        }
        allow_resend(&pool).await;
    }
}

#[tokio::test]
async fn confirmacao_concorrente_e_resposta_perdida() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let app = app(&pool);
    let challenge = begin(&app, "amigo", "amigo@example.test").await;
    let payload = common::confirmation_body(&app.1, &challenge);
    let (a, b) = tokio::join!(
        send(
            &app.0,
            post("/auth/email-verification/verify", payload.clone())
        ),
        send(
            &app.0,
            post("/auth/email-verification/verify", payload.clone())
        ),
    );
    assert!(matches!(
        (a.0, b.0),
        (StatusCode::OK, StatusCode::CONFLICT) | (StatusCode::CONFLICT, StatusCode::OK)
    ));
    assert_eq!(counts(&pool).await, (1, 1, 1));
    let (status, _, body) = send(&app.0, post("/auth/email-verification/verify", payload)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "verification_consumed");
    assert_eq!(counts(&pool).await, (1, 1, 1));
    assert_eq!(
        send(
            &app.0,
            post(
                "/auth/login",
                json!({"email":"amigo@example.test","password":"goodpass1"})
            )
        )
        .await
        .0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn reenvio_com_resposta_perdida_recupera_geracao_sem_token_nem_novo_envio() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let app = app(&pool);
    let challenge = begin(&app, "amigo", "amigo@example.test").await;
    allow_resend(&pool).await;
    assert_eq!(
        send(
            &app.0,
            post("/auth/email-verification/resend", resend_body(&challenge))
        )
        .await
        .0,
        StatusCode::ACCEPTED
    );
    let (status, _, body) = send(
        &app.0,
        post("/auth/email-verification/resend", resend_body(&challenge)),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "verification_superseded");
    assert_eq!(body["challenge"]["generation"], 2);
    assert_eq!(body["challenge"]["delivery"], "unknown");
    for field in ["verificationToken", "code", "accessToken"] {
        assert!(body["challenge"].get(field).is_none());
    }
    assert_eq!(app.1.emails.lock().unwrap().len(), 2);
    let mut recovered = body["challenge"].clone();
    recovered["verificationToken"] = challenge["verificationToken"].clone();
    assert_eq!(
        send(
            &app.0,
            post(
                "/auth/email-verification/verify",
                common::confirmation_body(&app.1, &recovered)
            )
        )
        .await
        .0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn new_unverified_account_is_blocked_everywhere_but_legacy_remains_eligible() {
    for legacy in [false, true] {
        let Some(pool) = common::test_pool().await else {
            return;
        };
        let user =
            chat_store::auth::register(&pool, &ring(), "amigo", "amigo@example.test", "goodpass1")
                .await
                .unwrap();
        sqlx::query("UPDATE users SET email_verification_required=false WHERE id=$1")
            .bind(user.id)
            .execute(&pool)
            .await
            .unwrap();
        let session = chat_store::sessions::create_session(&pool, user.id, None, None)
            .await
            .unwrap();
        sqlx::query("UPDATE users SET email_verification_required=$2 WHERE id=$1")
            .bind(user.id)
            .bind(!legacy)
            .execute(&pool)
            .await
            .unwrap();
        let app = app(&pool);
        let token = server::jwt::issue(
            "01234567890123456789012345678901",
            user.id,
            session.session_id,
        )
        .unwrap();
        let auth_request = |path, body: Option<Value>| {
            let mut request = match body {
                Some(body) => post(path, body),
                None => Request::get(path).body(Body::empty()).unwrap(),
            };
            request
                .headers_mut()
                .insert("authorization", format!("Bearer {token}").parse().unwrap());
            request
        };
        assert_eq!(
            send(
                &app.0,
                post(
                    "/auth/login",
                    json!({"email":"amigo@example.test","password":"goodpass1"})
                )
            )
            .await
            .0,
            if legacy {
                StatusCode::OK
            } else {
                StatusCode::UNAUTHORIZED
            }
        );
        assert_eq!(
            send(&app.0, auth_request("/me", None)).await.0,
            if legacy {
                StatusCode::OK
            } else {
                StatusCode::UNAUTHORIZED
            }
        );
        assert_eq!(
            send(
                &app.0,
                auth_request("/token", Some(json!({"room":Uuid::now_v7().to_string()})))
            )
            .await
            .0,
            if legacy {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::UNAUTHORIZED
            }
        );
        assert_eq!(
            send(
                &app.0,
                post(
                    "/auth/refresh",
                    json!({"sessionId":session.session_id,"refreshToken":session.refresh_token})
                )
            )
            .await
            .0,
            if legacy {
                StatusCode::OK
            } else {
                StatusCode::UNAUTHORIZED
            }
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let state = state(pool.clone(), app.1.clone());
        let handle = tokio::spawn(server::serve(listener, state, std::future::pending()));
        let connected =
            tokio_tungstenite::connect_async(format!("ws://{address}/ws?token={token}")).await;
        if let Ok((mut socket, _)) = connected {
            let _ = socket.close(None).await;
            handle.abort();
            assert!(legacy);
        } else {
            handle.abort();
            let error = connected.unwrap_err();
            assert!(
                matches!(error,tokio_tungstenite::tungstenite::Error::Http(response) if response.status()==StatusCode::UNAUTHORIZED)
            );
            assert!(!legacy);
        }
        let verified: Option<OffsetDateTime> =
            sqlx::query_scalar("SELECT email_verified_at FROM users WHERE id=$1")
                .bind(user.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(verified.is_none());
    }
}

#[tokio::test]
async fn verification_attempts_are_limited_and_payloads_never_echo_codes() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let app = app(&pool);
    for i in 0..31 {
        let (status,_,body) = send(&app.0,post("/auth/email-verification/verify",json!({
            "verificationId":Uuid::now_v7(),"verificationToken":"invalid","generation":1,"code":"123456",
        }))).await;
        assert_eq!(
            status,
            if i < 30 {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::TOO_MANY_REQUESTS
            }
        );
        assert!(!body.to_string().contains("123456"));
    }
}

#[tokio::test]
async fn send_limit_is_ten_per_ip_even_with_forged_forwarded_headers() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let app = app(&pool);
    for i in 0..11 {
        let email = format!("amigo{i}@example.test");
        let pending = proof::begin_registration(
            &pool,
            &ring(),
            &common::test_verification_key(),
            proof::RegistrationInput {
                username: "amigo",
                email: &email,
                password_hash: "fixture",
            },
            OffsetDateTime::now_utc() - Duration::minutes(2),
        )
        .await
        .unwrap();
        let mut request = post(
            "/auth/email-verification/resend",
            json!({
                "verificationId":pending.meta.id,"verificationToken":pending.verification_token,"generation":1,
            }),
        );
        request.headers_mut().insert(
            "x-forwarded-for",
            format!("203.0.113.{}", i + 1).parse().unwrap(),
        );
        let (status, _, _) = send(&app.0, request).await;
        assert_eq!(
            status,
            if i < 10 {
                StatusCode::ACCEPTED
            } else {
                StatusCode::TOO_MANY_REQUESTS
            }
        );
    }
    assert_eq!(app.1.emails.lock().unwrap().len(), 10);
}

#[tokio::test]
async fn public_verification_routes_keep_16k_body_limits() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let app = app(&pool);
    for path in [
        "/auth/register",
        "/auth/email-verification/verify",
        "/auth/email-verification/resend",
    ] {
        assert_eq!(
            send(&app.0, post(path, json!({"padding":"x".repeat(17*1024)})))
                .await
                .0,
            StatusCode::PAYLOAD_TOO_LARGE
        );
    }
}

#[tokio::test]
async fn malformed_proofs_return_safe_400_without_echoing_submitted_data() {
    let Some(pool) = common::test_pool().await else {
        return;
    };
    let app = app(&pool);
    for path in [
        "/auth/email-verification/verify",
        "/auth/email-verification/resend",
    ] {
        let (status, _, body) = send(
            &app.0,
            post(
                path,
                json!({
                    "verificationId":"123456-private-input", "verificationToken":"private-token",
                    "generation":1, "code":"123456",
                }),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(!body.to_string().contains("123456"));
        assert!(!body.to_string().contains("private"));
    }
}
