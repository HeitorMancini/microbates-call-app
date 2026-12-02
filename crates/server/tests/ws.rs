mod common;

use std::net::SocketAddr;
use std::time::Duration;

use base64::Engine;
use chat_store::keyring::Keyring;
use common::test_pool;
use futures_util::StreamExt;
use serde_json::{json, Value};
use server::{AppState, Config, Hub, Limiter};
use sqlx::PgPool;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::Message as WsMessage;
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

const JWT_SECRET: &str = "01234567890123456789012345678901";

/// Builds a test `Config`. `ws_session_poll_secs` lets a test shrink the revocation-poll
/// interval far below the real 30 s default, so `ws_closes_4002_after_logout` doesn't
/// have to wait half a minute.
fn test_config(ws_session_poll_secs: Option<&str>) -> Config {
    use std::collections::HashMap;

    let mut map = HashMap::new();
    map.insert("DATABASE_URL", "postgres://unused/unused");
    map.insert("JWT_SECRET", JWT_SECRET);
    map.insert("LIVEKIT_API_KEY", "devkey");
    map.insert("LIVEKIT_API_SECRET", "devsecretdevsecretdevsecretdevsecret");
    map.insert("LIVEKIT_URL", "ws://127.0.0.1:7880");
    map.insert("RESEND_API_KEY", common::TEST_RESEND_API_KEY);
    map.insert("PUBLIC_APP_URL", "https://chat.example.test");
    if let Some(secs) = ws_session_poll_secs {
        map.insert("WS_SESSION_POLL_SECS", secs);
    }
    Config::from_lookup(move |name| map.get(name).map(|v| (*v).to_owned()))
        .expect("config should load")
}

/// Spawns a real `server::serve` on an OS-assigned loopback port (so this test exercises
/// an actual WebSocket upgrade over TCP, which `tower::ServiceExt::oneshot` cannot do),
/// and returns its address plus the still-running server task (aborted by every test at
/// the end, since the shutdown future passed to `serve` never resolves on its own).
async fn spawn_server(
    pool: PgPool,
    ws_session_poll_secs: Option<&str>,
) -> (
    SocketAddr,
    tokio::task::JoinHandle<()>,
    std::sync::Arc<common::RecordingEmailSender>,
) {
    let mailer = std::sync::Arc::new(common::RecordingEmailSender::default());
    let state = AppState {
        pool,
        keyring: test_keyring(),
        verification_key: common::test_verification_key(),
        email_sender: mailer.clone(),
        config: test_config(ws_session_poll_secs),
        hub: Hub::default(),
        limiter: Limiter::new(),
        avatar_store: common::test_avatar_store(),
        presence: server::presence::PresenceCache::default(),
    };
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("failed to bind test listener");
    let addr = listener.local_addr().expect("failed to read local addr");
    let handle = tokio::spawn(async move {
        let _ = server::serve(listener, state, std::future::pending()).await;
    });
    (addr, handle, mailer)
}

/// Registers a fresh account against the real HTTP server and returns
/// `(access_token, user_id, session_id)`. `session_id` is recovered by decoding the
/// returned access token locally (the register response itself doesn't expose it).
async fn register(
    client: &reqwest::Client,
    base: &str,
    username: &str,
    mailer: &common::RecordingEmailSender,
) -> (String, Uuid, Uuid) {
    let resp = client
        .post(format!("{base}/auth/register"))
        .json(&json!({
            "username": username,
            "email": format!("{username}@example.com"),
            "password": "hunter222",
            "verificationFlow":"email-code-v1",
        }))
        .send()
        .await
        .expect("register request should succeed");
    assert_eq!(resp.status(), reqwest::StatusCode::ACCEPTED);
    let challenge: Value = resp.json().await.expect("register response should be json");
    let resp = client
        .post(format!("{base}/auth/email-verification/verify"))
        .json(&common::confirmation_body(mailer, &challenge))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let body: Value = resp.json().await.unwrap();
    let access_token = body["accessToken"].as_str().unwrap().to_owned();
    let user_id = Uuid::parse_str(body["user"]["id"].as_str().unwrap()).unwrap();
    let claims =
        server::jwt::verify(JWT_SECRET, &access_token).expect("minted token should verify");
    let session_id = Uuid::parse_str(&claims.sid).unwrap();
    (access_token, user_id, session_id)
}

async fn create_roda(pool: &PgPool, owner_id: Uuid, name: &str) -> chat_store::repo::rodas::Roda {
    chat_store::repo::rodas::create_roda(pool, owner_id, name)
        .await
        .expect("create_roda should succeed")
}

fn ws_url(base: &str, token: &str) -> String {
    format!("{}/ws?token={token}", base.replacen("http", "ws", 1))
}

async fn expect_close(
    stream: &mut (impl StreamExt<Item = Result<WsMessage, tokio_tungstenite::tungstenite::Error>>
              + Unpin),
) -> CloseFrame {
    loop {
        match tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .expect("expected the server to close the socket in time")
        {
            Some(Ok(WsMessage::Close(Some(frame)))) => return frame,
            Some(Ok(_)) => continue,
            Some(Err(err)) => panic!("unexpected websocket error waiting for close: {err}"),
            None => panic!("stream ended without a close frame"),
        }
    }
}

async fn expect_event(
    stream: &mut (impl StreamExt<Item = Result<WsMessage, tokio_tungstenite::tungstenite::Error>>
              + Unpin),
) -> Value {
    loop {
        match tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .expect("expected an event in time")
        {
            Some(Ok(WsMessage::Text(text))) => {
                return serde_json::from_str(&text).expect("event should be json")
            }
            Some(Ok(_)) => continue,
            Some(Err(err)) => panic!("unexpected websocket error waiting for event: {err}"),
            None => panic!("stream ended without an event"),
        }
    }
}

// ---------------------------------------------------------------------------------
// ws_requires_valid_token
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn ws_requires_valid_token() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (addr, server_handle, _mailer) = spawn_server(pool, None).await;
    let base = format!("http://{addr}");

    let err = tokio_tungstenite::connect_async(ws_url(&base, "not-a-real-token"))
        .await
        .expect_err("an invalid token must be rejected before the upgrade");
    match err {
        tokio_tungstenite::tungstenite::Error::Http(response) => {
            assert_eq!(response.status(), 401);
        }
        other => panic!("expected an HTTP 401 rejection, got {other:?}"),
    }

    server_handle.abort();
}

// ---------------------------------------------------------------------------------
// member_receives_message_event_from_rest_post
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn member_receives_message_event_from_rest_post() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (addr, server_handle, mailer) = spawn_server(pool.clone(), None).await;
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    let (owner_token, owner_id, _owner_session) = register(&client, &base, "ozzy", &mailer).await;
    let (member_token, member_id, _member_session) =
        register(&client, &base, "paula", &mailer).await;
    let roda = create_roda(&pool, owner_id, "Turma").await;
    chat_store::repo::rodas::add_member(&pool, roda.id, member_id)
        .await
        .expect("add_member should succeed");

    let (mut ws, _) = tokio_tungstenite::connect_async(ws_url(&base, &member_token))
        .await
        .expect("member should be able to connect");

    client
        .post(format!("{base}/rodas/{}/messages", roda.id))
        .header("Authorization", format!("Bearer {owner_token}"))
        .json(&json!({ "content": "oi pessoal" }))
        .send()
        .await
        .expect("send message request should succeed");

    let event = expect_event(&mut ws).await;
    assert_eq!(event["type"], "message");
    assert_eq!(event["rodaId"], roda.id.to_string());
    assert_eq!(event["content"], "oi pessoal");
    assert_eq!(event["senderId"], owner_id.to_string());

    server_handle.abort();
}

// ---------------------------------------------------------------------------------
// no_events_for_other_rodas
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn no_events_for_other_rodas() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (addr, server_handle, mailer) = spawn_server(pool.clone(), None).await;
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    let (owner_token, owner_id, _owner_session) = register(&client, &base, "quinn", &mailer).await;
    let (bystander_token, bystander_id, _bystander_session) =
        register(&client, &base, "rosa", &mailer).await;
    let roda = create_roda(&pool, owner_id, "Turma").await;
    // The bystander is a member of their own, unrelated roda, not `roda`.
    create_roda(&pool, bystander_id, "Outra Turma").await;

    let (mut ws, _) = tokio_tungstenite::connect_async(ws_url(&base, &bystander_token))
        .await
        .expect("bystander should be able to connect");

    client
        .post(format!("{base}/rodas/{}/messages", roda.id))
        .header("Authorization", format!("Bearer {owner_token}"))
        .json(&json!({ "content": "oi pessoal" }))
        .send()
        .await
        .expect("send message request should succeed");

    // The bystander must receive nothing for a roda they are not in.
    let outcome = tokio::time::timeout(Duration::from_millis(500), ws.next()).await;
    assert!(
        outcome.is_err(),
        "a non-member must not receive any event for someone else's roda"
    );

    server_handle.abort();
}

// ---------------------------------------------------------------------------------
// left_user_stops_receiving
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn left_user_stops_receiving() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (addr, server_handle, mailer) = spawn_server(pool.clone(), None).await;
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    let (owner_token, owner_id, _owner_session) = register(&client, &base, "sven", &mailer).await;
    let (member_token, member_id, _member_session) =
        register(&client, &base, "tara", &mailer).await;
    let roda = create_roda(&pool, owner_id, "Turma").await;
    chat_store::repo::rodas::add_member(&pool, roda.id, member_id)
        .await
        .expect("add_member should succeed");

    let (mut ws, _) = tokio_tungstenite::connect_async(ws_url(&base, &member_token))
        .await
        .expect("member should be able to connect");

    client
        .post(format!("{base}/rodas/{}/leave", roda.id))
        .header("Authorization", format!("Bearer {member_token}"))
        .send()
        .await
        .expect("leave request should succeed");

    // The leaver themselves still gets `memberLeft` (so their own UI can close the
    // roda), but after that, nothing from this roda should reach them anymore.
    let event = expect_event(&mut ws).await;
    assert_eq!(event["type"], "memberLeft");

    client
        .post(format!("{base}/rodas/{}/messages", roda.id))
        .header("Authorization", format!("Bearer {owner_token}"))
        .json(&json!({ "content": "você não vê isso" }))
        .send()
        .await
        .expect("send message request should succeed");

    let outcome = tokio::time::timeout(Duration::from_millis(500), ws.next()).await;
    assert!(
        outcome.is_err(),
        "a user who left the roda must stop receiving its events immediately"
    );

    server_handle.abort();
}

// ---------------------------------------------------------------------------------
// invitee_receives_invitation_event
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn invitee_receives_invitation_event() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (addr, server_handle, mailer) = spawn_server(pool.clone(), None).await;
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    let (owner_token, owner_id, _owner_session) = register(&client, &base, "uli", &mailer).await;
    let (invitee_token, _invitee_id, _invitee_session) =
        register(&client, &base, "vera", &mailer).await;
    let roda = create_roda(&pool, owner_id, "Turma").await;

    let (mut ws, _) = tokio_tungstenite::connect_async(ws_url(&base, &invitee_token))
        .await
        .expect("invitee should be able to connect");

    client
        .post(format!("{base}/rodas/{}/invitations", roda.id))
        .header("Authorization", format!("Bearer {owner_token}"))
        .json(&json!({ "username": "vera" }))
        .send()
        .await
        .expect("invite request should succeed");

    let event = expect_event(&mut ws).await;
    assert_eq!(event["type"], "invitationReceived");
    assert_eq!(event["rodaId"], roda.id.to_string());
    assert_eq!(event["rodaName"], "Turma");

    server_handle.abort();
}

// ---------------------------------------------------------------------------------
// ws_closes_4001_after_jwt_expiry
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn ws_closes_4001_after_jwt_expiry() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (addr, server_handle, mailer) = spawn_server(pool.clone(), None).await;
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    let (_token, owner_id, session_id) = register(&client, &base, "will", &mailer).await;
    let short_lived_token =
        server::jwt::issue_with_ttl(JWT_SECRET, owner_id, session_id, Duration::from_secs(1))
            .expect("issue_with_ttl should succeed");

    let (mut ws, _) = tokio_tungstenite::connect_async(ws_url(&base, &short_lived_token))
        .await
        .expect("a not-yet-expired token should be accepted");

    let frame = expect_close(&mut ws).await;
    assert_eq!(
        frame.code,
        tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode::from(4001u16)
    );
    assert_eq!(frame.reason, "token_expired");

    server_handle.abort();
}

// ---------------------------------------------------------------------------------
// ws_closes_4002_after_logout
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn ws_closes_4002_after_logout() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (addr, server_handle, mailer) = spawn_server(pool.clone(), Some("0.2")).await;
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    let (token, _owner_id, _session_id) = register(&client, &base, "xena", &mailer).await;

    let (mut ws, _) = tokio_tungstenite::connect_async(ws_url(&base, &token))
        .await
        .expect("a valid token should be accepted");

    client
        .post(format!("{base}/auth/logout"))
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .await
        .expect("logout request should succeed");

    let frame = expect_close(&mut ws).await;
    assert_eq!(
        frame.code,
        tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode::from(4002u16)
    );
    assert_eq!(frame.reason, "session_revoked");

    server_handle.abort();
}
