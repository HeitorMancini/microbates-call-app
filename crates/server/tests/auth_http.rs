mod common;

use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{header, Method, Request, StatusCode};
use chat_store::keyring::Keyring;
use common::test_pool;
use common::TestApp;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use server::{build_app, AppState, Config, Hub, Limiter};
use sqlx::PgPool;

/// A fixed test keyring: one HMAC key and one data key (version 1). Mirrors
/// `chat-store/tests/auth.rs`'s `test_keyring`.
fn test_keyring() -> Keyring {
    use base64::Engine;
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

/// Builds the app for `pool`, with a `MockConnectInfo` layer so `ConnectInfo<SocketAddr>`
/// is available to handlers under `tower::ServiceExt::oneshot` the same way it would be
/// under a real listener bound with `into_make_service_with_connect_info`.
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

fn post(uri: &str, value: Value) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(value.to_string()))
        .unwrap()
}

fn authed_post(uri: &str, token: &str) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap()
}

fn authed_get(uri: &str, token: &str) -> Request<Body> {
    Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap()
}

use tower::ServiceExt;

#[tokio::test]
async fn health_returns_ok() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let req = Request::get("/health").body(Body::empty()).unwrap();
    let (status, body) = send(app(pool), req).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "status": "ok" }));
}

#[tokio::test]
async fn register_login_refresh_logout_flow() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let app = app(pool);

    let body =
        common::register_verified(&app.0, &app.1, "heidi", "heidi@example.com", "hunter222").await;
    let access_token = body["accessToken"].as_str().unwrap().to_owned();
    let refresh_token = body["refreshToken"].as_str().unwrap().to_owned();
    assert_eq!(body["user"]["username"], "heidi");
    assert!(body["user"]["id"].is_string());

    // GET /me with the fresh access token.
    let (status, me_body) = send(app.clone(), authed_get("/me", &access_token)).await;
    assert_eq!(status, StatusCode::OK, "me: {me_body}");
    assert_eq!(me_body["username"], "heidi");
    assert_eq!(me_body["displayName"], "heidi");
    assert_eq!(me_body["hasAvatar"], false);
    assert!(me_body["accentColor"].is_null());
    let user_id = me_body["id"].as_str().unwrap().to_owned();

    // Login with the same credentials works independently of the register session.
    let login = json!({ "email": "heidi@example.com", "password": "hunter222" });
    let (status, login_body) = send(app.clone(), post("/auth/login", login)).await;
    assert_eq!(status, StatusCode::OK, "login: {login_body}");
    assert_eq!(login_body["user"]["id"], user_id);

    // Refresh rotates the token and keeps working.
    let refresh =
        json!({ "sessionId": extract_session_id(&access_token), "refreshToken": refresh_token });
    let (status, refreshed) = send(app.clone(), post("/auth/refresh", refresh)).await;
    assert_eq!(status, StatusCode::OK, "refresh: {refreshed}");
    assert!(refreshed["user"].is_null());
    let new_access_token = refreshed["accessToken"].as_str().unwrap().to_owned();
    let new_refresh_token = refreshed["refreshToken"].as_str().unwrap().to_owned();
    assert_ne!(new_refresh_token, "");

    // The new access token authenticates.
    let (status, _) = send(app.clone(), authed_get("/me", &new_access_token)).await;
    assert_eq!(status, StatusCode::OK);

    // Logout revokes the session.
    let (status, _) = send(app.clone(), authed_post("/auth/logout", &new_access_token)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // The access token is still cryptographically valid (15 min TTL) but its session is
    // revoked, so it must now be rejected.
    let (status, _) = send(app.clone(), authed_get("/me", &new_access_token)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// Decodes the `sid` claim out of an access token without verifying it (test-only helper;
/// the token was just issued by this same process in this same test).
fn extract_session_id(token: &str) -> String {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;

    let payload = token.split('.').nth(1).expect("jwt has 3 parts");
    let bytes = URL_SAFE_NO_PAD.decode(payload).expect("valid base64url");
    let claims: Value = serde_json::from_slice(&bytes).expect("valid json");
    claims["sid"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn register_has_no_group_password_requirement() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let app = app(pool);

    // No `groupPassword`/`password` field for a shared room password anywhere in the
    // request: only the account's own `username`/`email`/`password`.
    let register = json!({ "username": "nopass", "email": "nopass@example.com", "password": "goodpass1", "verificationFlow":"email-code-v1" });
    let (status, body) = send(app, post("/auth/register", register)).await;
    assert_eq!(status, StatusCode::ACCEPTED, "register: {body}");
}

#[tokio::test]
async fn login_failures_identical_body() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let app = app(pool);

    common::register_verified(&app.0, &app.1, "bob", "bob@example.com", "correct-horse").await;

    let wrong_password = json!({ "email": "bob@example.com", "password": "totally-wrong" });
    let (status_a, body_a) = send(app.clone(), post("/auth/login", wrong_password)).await;

    let unknown_email = json!({ "email": "nobody@example.com", "password": "whatever1" });
    let (status_b, body_b) = send(app.clone(), post("/auth/login", unknown_email)).await;

    assert_eq!(status_a, StatusCode::UNAUTHORIZED);
    assert_eq!(status_a, status_b);
    assert_eq!(body_a, body_b);
}

#[tokio::test]
async fn eleventh_login_failure_and_sixth_register_in_an_hour_are_429() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let app = app(pool);

    common::register_verified(
        &app.0,
        &app.1,
        "carol",
        "carol@example.com",
        "correct-horse",
    )
    .await;

    for i in 0..10 {
        let wrong = json!({ "email": "carol@example.com", "password": "wrong" });
        let (status, _) = send(app.clone(), post("/auth/login", wrong)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "attempt {i}");
    }
    let eleventh = json!({ "email": "carol@example.com", "password": "wrong" });
    let (status, _) = send(app.clone(), post("/auth/login", eleventh)).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);

    // Once blocked, even the correct password is refused (no success oracle).
    let correct = json!({ "email": "carol@example.com", "password": "correct-horse" });
    let (status, _) = send(app.clone(), post("/auth/login", correct)).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn sixth_register_in_an_hour_is_429() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let app = app(pool);

    let register = json!({ "username": "carol2", "email": "carol2@example.com", "password": "correct-horse", "verificationFlow":"email-code-v1" });
    send(app.clone(), post("/auth/register", register)).await;

    // A sixth registration attempt in the same hour (from the same client
    // key) is blocked even though each one is otherwise valid. `carol2`'s register above
    // already counts as the first of the five allowed per hour.
    for i in 0..4 {
        let register = json!({
            "username": format!("reguser{i}"),
            "email": format!("reguser{i}@example.com"),
            "password": "goodpass1",
            "verificationFlow":"email-code-v1",
        });
        let (status, body) = send(app.clone(), post("/auth/register", register)).await;
        assert_eq!(status, StatusCode::ACCEPTED, "register {i}: {body}");
    }
    let sixth = json!({ "username": "reguser5", "email": "reguser5@example.com", "password": "goodpass1", "verificationFlow":"email-code-v1" });
    let (status, _) = send(app.clone(), post("/auth/register", sixth)).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn expired_or_revoked_jwt_is_401() {
    let Some(pool) = test_pool().await else {
        return;
    };

    let keyring = test_keyring();
    let config = test_config();
    let user = chat_store::auth::register(&pool, &keyring, "dave", "dave@example.com", "goodpass1")
        .await
        .expect("register should succeed");
    sqlx::query("UPDATE users SET email_verified_at=now() WHERE id=$1")
        .bind(user.id)
        .execute(&pool)
        .await
        .unwrap();
    let session = chat_store::sessions::create_session(&pool, user.id, None, None)
        .await
        .expect("create_session should succeed");

    // Expired: a token minted with a TTL in the past.
    let expired_token = server::jwt::issue_with_ttl(
        &config.jwt_secret,
        user.id,
        session.session_id,
        std::time::Duration::from_secs(0),
    )
    .unwrap();
    std::thread::sleep(std::time::Duration::from_secs(1));

    let app_state_pool = pool.clone();
    let app1 = app(app_state_pool);
    // `app()` builds a fresh `Config` with the same fixed JWT_SECRET, so a token signed
    // with `config.jwt_secret` above verifies against any instance built here.
    let (status, _) = send(app1, authed_get("/me", &expired_token)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Revoked: a live session that gets revoked out from under a still-unexpired token.
    let valid_token = server::jwt::issue(&config.jwt_secret, user.id, session.session_id).unwrap();
    chat_store::sessions::revoke_session(&pool, session.session_id)
        .await
        .unwrap();
    let app2 = app(pool);
    let (status, _) = send(app2, authed_get("/me", &valid_token)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn oversized_login_body_is_413_but_normal_body_still_works() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let app = app(pool);

    // A 64 KiB body is well past the 16 KiB auth body limit and must be rejected with
    // 413 before the handler (and the JSON parser) ever see it.
    let oversized = Request::builder()
        .method(Method::POST)
        .uri("/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(vec![b'a'; 64 * 1024]))
        .unwrap();
    let res = app.0.clone().oneshot(oversized).await.unwrap();
    assert_eq!(res.status(), StatusCode::PAYLOAD_TOO_LARGE);

    // A normal, well-under-the-limit login body is unaffected by the new limit (still
    // reaches the handler and gets the usual "unauthorized" treatment for a
    // non-existent account, not a body-size error).
    let normal = json!({ "email": "nobody@example.com", "password": "whatever1" });
    let (status, _) = send(app, post("/auth/login", normal)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
