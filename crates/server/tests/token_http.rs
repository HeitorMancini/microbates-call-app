mod common;

use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{header, Method, Request, StatusCode};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chat_store::keyring::Keyring;
use common::test_pool;
use common::TestApp;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use server::{build_app, AppState, Config, Hub, Limiter};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

fn test_keyring() -> Keyring {
    use std::collections::HashMap;

    let mut map = HashMap::new();
    map.insert("APP_HMAC_KEY", hex::encode([5u8; 32]));
    map.insert(
        "APP_DATA_KEY_V1",
        base64::engine::general_purpose::STANDARD.encode([9u8; 32]),
    );
    Keyring::from_lookup(move |name| map.get(name).cloned()).expect("keyring should load")
}

fn test_config() -> Config {
    use std::collections::HashMap;

    let mut map = HashMap::new();
    map.insert("DATABASE_URL", "postgres://unused/unused");
    map.insert("JWT_SECRET", "01234567890123456789012345678901");
    map.insert("LIVEKIT_API_KEY", "devkey");
    map.insert("LIVEKIT_API_SECRET", "devsecretdevsecretdevsecretdevsecret");
    map.insert("LIVEKIT_URL", "ws://127.0.0.1:7880");
    map.insert("RESEND_API_KEY", common::TEST_RESEND_API_KEY);
    Config::from_lookup(move |name| map.get(name).map(|v| (*v).to_owned()))
        .expect("config should load")
}

fn app(pool: PgPool) -> TestApp {
    let mailer = std::sync::Arc::new(common::RecordingEmailSender::default());
    let state = AppState {
        pool,
        keyring: test_keyring(),
        verification_key: common::test_verification_key(),
        email_sender: mailer.clone(),
        config: test_config(),
        hub: Hub::default(),
        limiter: Limiter::new(),
        avatar_store: common::test_avatar_store(),
        presence: server::presence::PresenceCache::default(),
    };
    (
        build_app(state).layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 0)))),
        mailer,
    )
}

async fn send(app: TestApp, req: Request<Body>) -> (StatusCode, Value) {
    let res = app.0.oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, body)
}

fn authed_post(uri: &str, token: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn post(uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

/// Decodes a LiveKit JWT's payload without verifying it (test-only; the token was just
/// issued by this same process in this same test).
fn decode_claims(token: &str) -> Value {
    let payload = token.split('.').nth(1).expect("jwt has 3 parts");
    let bytes = URL_SAFE_NO_PAD.decode(payload).expect("valid base64url");
    serde_json::from_slice(&bytes).expect("valid json")
}

/// Registers a fresh account and returns `(access_token, user_id)`.
async fn register(app: TestApp, username: &str) -> (String, Uuid) {
    let resp = common::register_verified(
        &app.0,
        &app.1,
        username,
        &format!("{username}@example.com"),
        "hunter222",
    )
    .await;
    let access_token = resp["accessToken"].as_str().unwrap().to_owned();
    let user_id = Uuid::parse_str(resp["user"]["id"].as_str().unwrap()).unwrap();
    (access_token, user_id)
}

#[tokio::test]
async fn member_gets_token_with_call_room_and_display_name() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (access_token, user_id) = register(app(pool.clone()), "ana").await;

    let roda = chat_store::repo::rodas::create_roda(&pool, user_id, "Minha Roda")
        .await
        .unwrap();
    let call = roda.calls[0].clone();

    let (status, body) = send(
        app(pool),
        authed_post(
            "/token",
            &access_token,
            json!({ "room": call.id, "viewer": false }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "token: {body}");
    assert_eq!(body["url"], "ws://127.0.0.1:7880");

    let claims = decode_claims(body["token"].as_str().unwrap());
    assert_eq!(claims["video"]["room"], format!("call-{}", call.id));
    assert_eq!(claims["sub"], user_id.to_string());
    assert_eq!(claims["name"], "ana");
    assert_eq!(claims["video"]["canPublish"], true);
    assert_eq!(claims["video"]["canSubscribe"], true);
}

#[tokio::test]
async fn two_calls_of_same_roda_get_different_rooms() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (access_token, user_id) = register(app(pool.clone()), "bea").await;

    let roda = chat_store::repo::rodas::create_roda(&pool, user_id, "Roda B")
        .await
        .unwrap();
    let second_call = chat_store::repo::rodas::add_call(&pool, roda.id, user_id, "Segunda")
        .await
        .unwrap();

    let (status1, body1) = send(
        app(pool.clone()),
        authed_post(
            "/token",
            &access_token,
            json!({ "room": roda.calls[0].id, "viewer": false }),
        ),
    )
    .await;
    assert_eq!(status1, StatusCode::OK, "{body1}");

    let (status2, body2) = send(
        app(pool),
        authed_post(
            "/token",
            &access_token,
            json!({ "room": second_call.id, "viewer": false }),
        ),
    )
    .await;
    assert_eq!(status2, StatusCode::OK, "{body2}");

    let claims1 = decode_claims(body1["token"].as_str().unwrap());
    let claims2 = decode_claims(body2["token"].as_str().unwrap());
    assert_ne!(claims1["video"]["room"], claims2["video"]["room"]);
    assert_eq!(
        claims1["video"]["room"],
        format!("call-{}", roda.calls[0].id)
    );
    assert_eq!(claims2["video"]["room"], format!("call-{}", second_call.id));
}

#[tokio::test]
async fn viewer_token_is_subscribe_only_with_viewer_prefix() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (access_token, user_id) = register(app(pool.clone()), "carla").await;

    let roda = chat_store::repo::rodas::create_roda(&pool, user_id, "Roda C")
        .await
        .unwrap();
    let call = roda.calls[0].clone();

    let (status, body) = send(
        app(pool),
        authed_post(
            "/token",
            &access_token,
            json!({ "room": call.id, "viewer": true }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let claims = decode_claims(body["token"].as_str().unwrap());
    assert_eq!(claims["sub"], format!("viewer~{user_id}"));
    assert_eq!(claims["name"], "carla");
    assert_eq!(claims["video"]["canPublish"], false);
    assert_eq!(claims["video"]["canSubscribe"], true);
    assert_eq!(claims["video"]["canPublishData"], false);
}

#[tokio::test]
async fn camera_tokens_are_scoped_and_do_not_replace_voice_or_screen_viewers() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let app = app(pool.clone());
    let (access_token, user_id) = register(app.clone(), "camila").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, user_id, "Roda da câmera")
        .await
        .unwrap();
    let call_id = roda.calls[0].id;
    let issue = |mode| {
        send(
            app.clone(),
            authed_post(
                "/token",
                &access_token,
                json!({ "room": call_id, "viewer": true, "camera": mode }),
            ),
        )
    };

    let (status, body) = issue("publish").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["camera"], "publish");
    let publisher = decode_claims(body["token"].as_str().unwrap());
    assert_eq!(publisher["sub"], format!("viewer~camera~{user_id}"));
    assert_eq!(publisher["video"]["room"], format!("call-{call_id}"));
    assert_eq!(publisher["video"]["canPublish"], true);
    assert_eq!(publisher["video"]["canPublishSources"], json!(["camera"]));
    assert_eq!(publisher["video"]["canSubscribe"], false);
    assert_eq!(publisher["video"]["canPublishData"], false);

    let (status, body) = issue("watch").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["camera"], "watch");
    let viewer = decode_claims(body["token"].as_str().unwrap());
    assert!(viewer["sub"].as_str().unwrap().starts_with("viewer~watch~"));
    assert_eq!(viewer["video"]["canPublish"], false);
    assert_eq!(viewer["video"]["canSubscribe"], true);
    let (status, body) = issue("watch").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let other_window = decode_claims(body["token"].as_str().unwrap());
    assert_ne!(other_window["sub"], viewer["sub"]);
}

#[tokio::test]
async fn non_member_403() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared_app = app(pool.clone());
    let (_owner_token, owner_id) = register(shared_app.clone(), "dono").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda D")
        .await
        .unwrap();
    let call = roda.calls[0].clone();

    let (outsider_token, _outsider_id) = register(shared_app, "forasteiro").await;

    let (status, body) = send(
        app(pool),
        authed_post(
            "/token",
            &outsider_token,
            json!({ "room": call.id, "viewer": false }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

#[tokio::test]
async fn removed_call_404() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (access_token, user_id) = register(app(pool.clone()), "edu").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, user_id, "Roda E")
        .await
        .unwrap();
    // `create_roda` already makes one call; add a second so removing one still leaves a
    // live call (`remove_call` refuses to remove the last one).
    let second_call = chat_store::repo::rodas::add_call(&pool, roda.id, user_id, "Segunda")
        .await
        .unwrap();
    chat_store::repo::rodas::remove_call(&pool, second_call.id, user_id)
        .await
        .unwrap();

    let (status, body) = send(
        app(pool),
        authed_post(
            "/token",
            &access_token,
            json!({ "room": second_call.id, "viewer": false }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn unknown_call_404() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (access_token, _user_id) = register(app(pool.clone()), "felipe").await;

    let (status, body) = send(
        app(pool),
        authed_post(
            "/token",
            &access_token,
            json!({ "room": Uuid::new_v4(), "viewer": false }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn deleted_roda_404() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (access_token, user_id) = register(app(pool.clone()), "gui").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, user_id, "Roda G")
        .await
        .unwrap();
    let call = roda.calls[0].clone();
    chat_store::repo::rodas::delete_roda(&pool, roda.id, user_id)
        .await
        .unwrap();

    let (status, body) = send(
        app(pool),
        authed_post(
            "/token",
            &access_token,
            json!({ "room": call.id, "viewer": false }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn bad_uuid_400() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (access_token, _user_id) = register(app(pool.clone()), "helo").await;

    let (status, body) = send(
        app(pool),
        authed_post(
            "/token",
            &access_token,
            json!({ "room": "not-a-uuid", "viewer": false }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn no_bearer_401() {
    let Some(pool) = test_pool().await else {
        return;
    };

    let (status, body) = send(
        app(pool),
        post("/token", json!({ "room": Uuid::new_v4(), "viewer": false })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        body,
        json!({ "error": "Entre com sua conta (atualize o app)." })
    );
}

#[tokio::test]
async fn old_password_body_without_bearer_is_401_with_update_message() {
    let Some(pool) = test_pool().await else {
        return;
    };

    // The pre-accounts request shape: `room`/`name`/`password`, no `Authorization` header
    // at all. Must not be confused with a malformed-but-authenticated request: it is a
    // 401 telling the (old) client to update, not a 400/422 on the body.
    let (status, body) = send(
        app(pool),
        post(
            "/token",
            json!({ "room": "Call 1", "name": "Ana", "password": "x" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        body,
        json!({ "error": "Entre com sua conta (atualize o app)." })
    );
}
