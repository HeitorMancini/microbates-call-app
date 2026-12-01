mod common;

use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use base64::Engine;
use chat_store::keyring::Keyring;
use common::test_pool;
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
    map.insert("PUBLIC_APP_URL", "https://chat.example.test");
    Config::from_lookup(move |name| map.get(name).map(|v| (*v).to_owned()))
        .expect("config should load")
}

fn app(pool: PgPool) -> Router {
    let state = AppState {
        pool,
        keyring: test_keyring(),
        verification_key: common::test_verification_key(),
        email_sender: std::sync::Arc::new(common::RecordingEmailSender::default()),
        config: test_config(),
        hub: Hub::default(),
        limiter: Limiter::new(),
        avatar_store: common::test_avatar_store(),
        presence: server::presence::PresenceCache::default(),
    };
    build_app(state).layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 0))))
}

async fn send(app: Router, req: Request<Body>) -> (StatusCode, Value) {
    let res = app.oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, body)
}

fn authed_req(method: Method, uri: &str, token: &str, body: Option<Value>) -> Request<Body> {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    }
}

fn authed_post(uri: &str, token: &str, body: Value) -> Request<Body> {
    authed_req(Method::POST, uri, token, Some(body))
}

fn authed_patch(uri: &str, token: &str, body: Value) -> Request<Body> {
    authed_req(Method::PATCH, uri, token, Some(body))
}

fn authed_get(uri: &str, token: &str) -> Request<Body> {
    authed_req(Method::GET, uri, token, None)
}

fn authed_delete(uri: &str, token: &str) -> Request<Body> {
    authed_req(Method::DELETE, uri, token, None)
}

fn post(uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

/// Registers a fresh account and returns `(access_token, user_id)`.
async fn register(app: Router, username: &str) -> (String, Uuid) {
    let body = json!({
        "username": username,
        "email": format!("{username}@example.com"),
        "password": "hunter222",
    });
    let (status, resp) = send(app, post("/auth/register", body)).await;
    assert_eq!(status, StatusCode::OK, "register {username}: {resp}");
    let access_token = resp["accessToken"].as_str().unwrap().to_owned();
    let user_id = Uuid::parse_str(resp["user"]["id"].as_str().unwrap()).unwrap();
    (access_token, user_id)
}

/// Creates a roda owned by `owner_id` directly through the repo (bypassing HTTP, as
/// most of these tests only care about the messages endpoints).
async fn create_roda(pool: &PgPool, owner_id: Uuid, name: &str) -> chat_store::repo::rodas::Roda {
    chat_store::repo::rodas::create_roda(pool, owner_id, name)
        .await
        .expect("create_roda should succeed")
}

// ---------------------------------------------------------------------------------
// non_member_403_on_history_send_read
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn non_member_403_on_history_send_read() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (owner_token, owner_id) = register(shared.clone(), "ana").await;
    let roda = create_roda(&pool, owner_id, "Turma").await;
    let (stranger_token, _stranger_id) = register(shared, "bea").await;

    let (status, body) = send(
        app(pool.clone()),
        authed_get(&format!("/rodas/{}/messages", roda.id), &stranger_token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/messages", roda.id),
            &stranger_token,
            json!({ "content": "oi" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/read", roda.id),
            &stranger_token,
            json!({ "messageId": Uuid::now_v7() }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // A deleted/unknown roda is 404, even for the owner.
    let (status, body) = send(
        app(pool.clone()),
        authed_get(&format!("/rodas/{}/messages", Uuid::now_v7()), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

// ---------------------------------------------------------------------------------
// send_history_cursor_roundtrip
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn send_history_cursor_roundtrip() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (owner_token, owner_id) = register(shared, "carl").await;
    let roda = create_roda(&pool, owner_id, "Turma").await;

    let mut sent_ids = Vec::new();
    for i in 0..3 {
        let (status, body) = send(
            app(pool.clone()),
            authed_post(
                &format!("/rodas/{}/messages", roda.id),
                &owner_token,
                json!({ "content": format!("msg {i}") }),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(body["content"], format!("msg {i}"));
        assert_eq!(body["senderId"], owner_id.to_string());
        sent_ids.push(body["id"].as_str().unwrap().to_owned());
    }

    let (status, body) = send(
        app(pool.clone()),
        authed_get(
            &format!("/rodas/{}/messages?limit=2", roda.id),
            &owner_token,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let page = body.as_array().unwrap();
    assert_eq!(page.len(), 2);
    assert_eq!(page[0]["id"], sent_ids[2]);
    assert_eq!(page[1]["id"], sent_ids[1]);

    let (status, body) = send(
        app(pool),
        authed_get(
            &format!("/rodas/{}/messages?before={}&limit=2", roda.id, sent_ids[1]),
            &owner_token,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let page = body.as_array().unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0]["id"], sent_ids[0]);
}

// ---------------------------------------------------------------------------------
// content_validation_counts_chars_not_bytes
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn content_validation_counts_chars_not_bytes() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (owner_token, owner_id) = register(shared, "dina").await;
    let roda = create_roda(&pool, owner_id, "Turma").await;

    // Blank/whitespace-only is rejected.
    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/messages", roda.id),
            &owner_token,
            json!({ "content": "   " }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    // 4000 multi-byte characters (each 3 bytes in UTF-8, well over 4000 bytes) must
    // still be accepted: the limit counts chars, not bytes.
    let exactly_4000_chars: String = "é".repeat(4000);
    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/messages", roda.id),
            &owner_token,
            json!({ "content": exactly_4000_chars }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // One character over the limit is rejected.
    let over_limit: String = "a".repeat(4001);
    let (status, body) = send(
        app(pool),
        authed_post(
            &format!("/rodas/{}/messages", roda.id),
            &owner_token,
            json!({ "content": over_limit }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

// ---------------------------------------------------------------------------------
// edit_delete_author_only
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn edit_delete_author_only() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (owner_token, owner_id) = register(shared.clone(), "erik").await;
    let roda = create_roda(&pool, owner_id, "Turma").await;
    let (other_token, other_id) = register(shared, "fred").await;
    chat_store::repo::rodas::add_member(&pool, roda.id, other_id)
        .await
        .expect("add_member should succeed");

    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/messages", roda.id),
            &owner_token,
            json!({ "content": "original" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let message_id = body["id"].as_str().unwrap().to_owned();

    // A non-author cannot edit or delete -- 403, hiding whether the message exists.
    let (status, body) = send(
        app(pool.clone()),
        authed_patch(
            &format!("/messages/{message_id}"),
            &other_token,
            json!({ "content": "hijacked" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    let (status, body) = send(
        app(pool.clone()),
        authed_delete(&format!("/messages/{message_id}"), &other_token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // An unknown message id gets the exact same 403, so existence isn't leaked.
    let (status, body) = send(
        app(pool.clone()),
        authed_patch(
            &format!("/messages/{}", Uuid::now_v7()),
            &other_token,
            json!({ "content": "hijacked" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // The author can edit.
    let (status, body) = send(
        app(pool.clone()),
        authed_patch(
            &format!("/messages/{message_id}"),
            &owner_token,
            json!({ "content": "updated" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["content"], "updated");
    assert!(!body["editedAt"].is_null());

    // The author can delete.
    let (status, _body) = send(
        app(pool),
        authed_delete(&format!("/messages/{message_id}"), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

// ---------------------------------------------------------------------------------
// unread_in_roda_list
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn unread_in_roda_list() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (owner_token, owner_id) = register(shared.clone(), "gwen").await;
    let roda = create_roda(&pool, owner_id, "Turma").await;
    let (reader_token, reader_id) = register(shared, "hank").await;
    chat_store::repo::rodas::add_member(&pool, roda.id, reader_id)
        .await
        .expect("add_member should succeed");

    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/messages", roda.id),
            &owner_token,
            json!({ "content": "oi" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let message_id = body["id"].as_str().unwrap().to_owned();

    let (status, body) = send(app(pool.clone()), authed_get("/rodas", &reader_token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body[0]["unread"], 1);

    // The sender's own list is never incremented by their own message.
    let (status, body) = send(app(pool.clone()), authed_get("/rodas", &owner_token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body[0]["unread"], 0);

    let (status, _body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/read", roda.id),
            &reader_token,
            json!({ "messageId": message_id }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = send(app(pool), authed_get("/rodas", &reader_token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body[0]["unread"], 0);
}
