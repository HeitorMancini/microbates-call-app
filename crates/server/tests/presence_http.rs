//! `GET /rodas/{id}/presence` and `GET /presence`: the server peeks who is already in a
//! roda's calls via LiveKit's `RoomService::ListParticipants`, using a local fake LiveKit
//! that speaks the real Twirp-over-JSON wire format and records every request it
//! receives, so these tests can assert the server never calls anything else (never
//! issues a join/token request) while peeking.

mod common;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex as StdMutex};

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::extract::State as AxumState;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::routing::{any, post};
use axum::{Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chat_store::keyring::Keyring;
use common::test_pool;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use server::presence::{LiveKitSource, PresenceCache};
use server::{build_app, AppState, Config, Hub, Limiter};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

fn test_keyring() -> Keyring {
    use std::collections::HashMap as StdHashMap;

    let mut map = StdHashMap::new();
    map.insert("APP_HMAC_KEY", hex::encode([5u8; 32]));
    map.insert(
        "APP_DATA_KEY_V1",
        base64::engine::general_purpose::STANDARD.encode([9u8; 32]),
    );
    Keyring::from_lookup(move |name| map.get(name).cloned()).expect("keyring should load")
}

fn test_config(livekit_api_url: &str) -> Config {
    let mut map = HashMap::new();
    map.insert("DATABASE_URL", "postgres://unused/unused".to_owned());
    map.insert("JWT_SECRET", "01234567890123456789012345678901".to_owned());
    map.insert("LIVEKIT_API_KEY", "devkey".to_owned());
    map.insert(
        "LIVEKIT_API_SECRET",
        "devsecretdevsecretdevsecretdevsecret".to_owned(),
    );
    map.insert("LIVEKIT_URL", "ws://127.0.0.1:7880".to_owned());
    map.insert("RESEND_API_KEY", common::TEST_RESEND_API_KEY.to_owned());
    map.insert("LIVEKIT_API_URL", livekit_api_url.to_owned());
    Config::from_lookup(move |name| map.get(name).cloned()).expect("config should load")
}

/// One `ListParticipants` (or any other) request the fake LiveKit received.
#[derive(Debug, Clone)]
struct RecordedRequest {
    path: String,
    /// Decoded (unverified) JWT claims from the `Authorization: Bearer <jwt>` header,
    /// if present and well-formed.
    claims: Option<Value>,
    body: Value,
}

/// What the fake should answer for a given room.
#[derive(Debug, Clone)]
enum RoomReply {
    Participants(Vec<String>),
    /// Simulates LiveKit being unreachable/erroring: any non-`not_found` Twirp error.
    Down,
}

#[derive(Clone)]
struct FakeLiveKit {
    log: Arc<StdMutex<Vec<RecordedRequest>>>,
    rooms: Arc<StdMutex<HashMap<String, RoomReply>>>,
}

impl FakeLiveKit {
    fn new() -> Self {
        Self {
            log: Arc::new(StdMutex::new(Vec::new())),
            rooms: Arc::new(StdMutex::new(HashMap::new())),
        }
    }

    fn set_participants(&self, room: &str, identities: Vec<String>) {
        self.rooms
            .lock()
            .unwrap()
            .insert(room.to_owned(), RoomReply::Participants(identities));
    }

    fn set_down(&self, room: &str) {
        self.rooms
            .lock()
            .unwrap()
            .insert(room.to_owned(), RoomReply::Down);
    }

    fn requests(&self) -> Vec<RecordedRequest> {
        self.log.lock().unwrap().clone()
    }

    fn request_count(&self) -> usize {
        self.log.lock().unwrap().len()
    }
}

/// Decodes a JWT's payload without verifying it (test-only; these tokens were just
/// issued by the server process under test, in this same test).
fn decode_claims(headers: &HeaderMap) -> Option<Value> {
    let header_value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let token = header_value.strip_prefix("Bearer ")?;
    let payload = token.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload).ok()?;
    serde_json::from_slice(&bytes).ok()
}

const LIST_PARTICIPANTS_PATH: &str = "/twirp/livekit.RoomService/ListParticipants";

async fn list_participants(
    AxumState(fake): AxumState<FakeLiveKit>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> axum::response::Response {
    use axum::response::IntoResponse;

    fake.log.lock().unwrap().push(RecordedRequest {
        path: LIST_PARTICIPANTS_PATH.to_owned(),
        claims: decode_claims(&headers),
        body: body.clone(),
    });

    let room = body["room"].as_str().unwrap_or_default().to_owned();
    let reply = fake.rooms.lock().unwrap().get(&room).cloned();
    match reply {
        Some(RoomReply::Participants(identities)) => Json(json!({
            "participants": identities
                .into_iter()
                .map(|identity| json!({ "identity": identity }))
                .collect::<Vec<_>>()
        }))
        .into_response(),
        Some(RoomReply::Down) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "code": "internal", "msg": "boom" })),
        )
            .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "code": "not_found", "msg": "room not found" })),
        )
            .into_response(),
    }
}

async fn fallback(
    AxumState(fake): AxumState<FakeLiveKit>,
    req: Request<Body>,
) -> axum::http::StatusCode {
    let path = req.uri().path().to_owned();
    let headers = req.headers().clone();
    let bytes = req
        .into_body()
        .collect()
        .await
        .map(|b| b.to_bytes())
        .unwrap_or_default();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    fake.log.lock().unwrap().push(RecordedRequest {
        path,
        claims: decode_claims(&headers),
        body,
    });
    StatusCode::NOT_FOUND
}

/// Starts the fake LiveKit on an OS-assigned port and returns its base URL (e.g.
/// `http://127.0.0.1:54321`) plus the handle used to script replies and inspect the
/// request log.
async fn start_fake_livekit() -> (String, FakeLiveKit) {
    let fake = FakeLiveKit::new();
    let router = Router::new()
        .route(LIST_PARTICIPANTS_PATH, post(list_participants))
        .fallback(any(fallback))
        .with_state(fake.clone());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    (format!("http://{addr}"), fake)
}

fn app(pool: PgPool, fake_url: &str) -> Router {
    let config = test_config(fake_url);
    let presence = PresenceCache::new(Arc::new(LiveKitSource::new(
        config.livekit_api_url.clone(),
        config.livekit_api_key.clone(),
        config.livekit_api_secret.clone(),
    )));
    let state = AppState {
        pool,
        keyring: test_keyring(),
        verification_key: common::test_verification_key(),
        email_sender: std::sync::Arc::new(common::RecordingEmailSender::default()),
        config,
        hub: Hub::default(),
        limiter: Limiter::new(),
        avatar_store: common::test_avatar_store(),
        presence,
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

fn authed_get(uri: &str, token: &str) -> Request<Body> {
    Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap()
}

/// Registers a fresh account and returns `(access_token, user_id)`.
async fn register(app: Router, username: &str) -> (String, Uuid) {
    let body = json!({
        "username": username,
        "email": format!("{username}@example.com"),
        "password": "hunter222",
    });
    let req = Request::builder()
        .method(Method::POST)
        .uri("/auth/register")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let (status, resp) = send(app, req).await;
    assert_eq!(status, StatusCode::OK, "register {username}: {resp}");
    let access_token = resp["accessToken"].as_str().unwrap().to_owned();
    let user_id = Uuid::parse_str(resp["user"]["id"].as_str().unwrap()).unwrap();
    (access_token, user_id)
}

#[tokio::test]
async fn member_sees_participants_per_call_with_display_names_and_avatar_key() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (fake_url, fake) = start_fake_livekit().await;

    let (owner_token, owner_id) = register(app(pool.clone(), &fake_url), "ana").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda Presenca")
        .await
        .unwrap();
    let call = roda.calls[0].clone();

    let invite = chat_store::repo::rodas::create_invite_link(
        &pool,
        roda.id,
        owner_id,
        time::Duration::days(1),
        None,
    )
    .await
    .unwrap();
    let (_bea_token, bea_id) = register(app(pool.clone(), &fake_url), "bea").await;
    chat_store::repo::rodas::redeem_invite(&pool, &invite.code, bea_id)
        .await
        .unwrap();

    let room = format!("call-{}", call.id);
    fake.set_participants(&room, vec![owner_id.to_string(), bea_id.to_string()]);

    let (status, body) = send(
        app(pool, &fake_url),
        authed_get(&format!("/rodas/{}/presence", roda.id), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let calls = body["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0]["callId"], call.id.to_string());
    let participants = calls[0]["participants"].as_array().unwrap();
    assert_eq!(participants.len(), 2);
    let owner_entry = participants
        .iter()
        .find(|p| p["userId"] == owner_id.to_string())
        .unwrap();
    assert_eq!(owner_entry["displayName"], "ana");
    assert!(owner_entry["avatarKey"].is_null());
    let bea_entry = participants
        .iter()
        .find(|p| p["userId"] == bea_id.to_string())
        .unwrap();
    assert_eq!(bea_entry["displayName"], "bea");
}

#[tokio::test]
async fn non_member_403_and_deleted_404() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (fake_url, _fake) = start_fake_livekit().await;

    let shared_app = app(pool.clone(), &fake_url);
    let (owner_token, owner_id) = register(shared_app.clone(), "dono").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda D")
        .await
        .unwrap();

    let (outsider_token, _outsider_id) = register(shared_app, "forasteiro").await;
    let (status, body) = send(
        app(pool.clone(), &fake_url),
        authed_get(&format!("/rodas/{}/presence", roda.id), &outsider_token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    chat_store::repo::rodas::delete_roda(&pool, roda.id, owner_id)
        .await
        .unwrap();
    let (status, body) = send(
        app(pool, &fake_url),
        authed_get(&format!("/rodas/{}/presence", roda.id), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn peek_never_creates_a_livekit_participant_or_token() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (fake_url, fake) = start_fake_livekit().await;

    let (owner_token, owner_id) = register(app(pool.clone(), &fake_url), "carla").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda C")
        .await
        .unwrap();
    let call = roda.calls[0].clone();
    fake.set_participants(&format!("call-{}", call.id), vec![owner_id.to_string()]);

    let (status, body) = send(
        app(pool, &fake_url),
        authed_get(&format!("/rodas/{}/presence", roda.id), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let requests = fake.requests();
    assert!(!requests.is_empty(), "fake should have been called");
    for req in requests {
        assert_eq!(
            req.path, LIST_PARTICIPANTS_PATH,
            "peeking must never call anything but ListParticipants"
        );
        assert_eq!(req.body["room"], format!("call-{}", call.id));
        let claims = req.claims.expect("request must carry an admin token");
        assert_eq!(claims["video"]["roomAdmin"], true);
        assert_eq!(claims["video"]["roomList"], true);
        assert_eq!(claims["video"]["roomJoin"], false);
        let ttl = claims["exp"].as_u64().unwrap() - claims["nbf"].as_u64().unwrap();
        assert!(ttl <= 60, "admin token ttl should be short, got {ttl}");
    }
}

#[tokio::test]
async fn unknown_identity_is_skipped_not_leaked() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (fake_url, fake) = start_fake_livekit().await;

    let (owner_token, owner_id) = register(app(pool.clone(), &fake_url), "duda").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda E")
        .await
        .unwrap();
    let call = roda.calls[0].clone();
    let stranger_id = Uuid::new_v4();
    fake.set_participants(
        &format!("call-{}", call.id),
        vec![
            owner_id.to_string(),
            "not-a-uuid-at-all".to_owned(),
            stranger_id.to_string(),
        ],
    );

    let (status, body) = send(
        app(pool, &fake_url),
        authed_get(&format!("/rodas/{}/presence", roda.id), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let participants = body["calls"][0]["participants"].as_array().unwrap();
    assert_eq!(participants.len(), 1);
    assert_eq!(participants[0]["userId"], owner_id.to_string());
}

#[tokio::test]
async fn viewer_identity_is_excluded_when_the_same_user_is_also_a_real_participant() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (fake_url, fake) = start_fake_livekit().await;

    let (owner_token, owner_id) = register(app(pool.clone(), &fake_url), "edu").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda F")
        .await
        .unwrap();
    let call = roda.calls[0].clone();
    fake.set_participants(
        &format!("call-{}", call.id),
        vec![format!("viewer~{owner_id}"), owner_id.to_string()],
    );

    let (status, body) = send(
        app(pool, &fake_url),
        authed_get(&format!("/rodas/{}/presence", roda.id), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // The `viewer~<id>` identity itself must never be listed (it's the subscribe-only
    // WebView viewer, not a person in the call); only the real `<id>` participant shows,
    // and exactly once.
    let participants = body["calls"][0]["participants"].as_array().unwrap();
    assert_eq!(participants.len(), 1);
    assert_eq!(participants[0]["userId"], owner_id.to_string());
}

#[tokio::test]
async fn viewer_only_identity_is_not_listed_as_a_participant() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (fake_url, fake) = start_fake_livekit().await;

    let (owner_token, owner_id) = register(app(pool.clone(), &fake_url), "fifi").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda F2")
        .await
        .unwrap();
    let call = roda.calls[0].clone();
    // Only the viewer identity is present (e.g. the owner opened the WebView viewer but
    // hasn't actually joined the call as a native participant).
    fake.set_participants(
        &format!("call-{}", call.id),
        vec![format!("viewer~{owner_id}")],
    );

    let (status, body) = send(
        app(pool, &fake_url),
        authed_get(&format!("/rodas/{}/presence", roda.id), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let participants = body["calls"][0]["participants"].as_array().unwrap();
    assert!(
        participants.is_empty(),
        "a viewer-only identity must not surface as a participant: {participants:?}"
    );
}

#[tokio::test]
async fn livekit_down_is_502_not_empty() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (fake_url, fake) = start_fake_livekit().await;

    let (owner_token, owner_id) = register(app(pool.clone(), &fake_url), "felipe").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda G")
        .await
        .unwrap();
    let call = roda.calls[0].clone();
    fake.set_down(&format!("call-{}", call.id));

    let (status, body) = send(
        app(pool, &fake_url),
        authed_get(&format!("/rodas/{}/presence", roda.id), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    assert_eq!(
        body,
        json!({ "error": "Não foi possível ver a roda agora." })
    );
}

#[tokio::test]
async fn aggregate_only_includes_my_rodas() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (fake_url, fake) = start_fake_livekit().await;

    let shared_app = app(pool.clone(), &fake_url);
    let (my_token, my_id) = register(shared_app.clone(), "gui").await;
    let my_roda = chat_store::repo::rodas::create_roda(&pool, my_id, "Minha Roda")
        .await
        .unwrap();
    fake.set_participants(
        &format!("call-{}", my_roda.calls[0].id),
        vec![my_id.to_string()],
    );

    let (_other_token, other_id) = register(shared_app, "helo").await;
    let other_roda = chat_store::repo::rodas::create_roda(&pool, other_id, "Roda Alheia")
        .await
        .unwrap();
    fake.set_participants(
        &format!("call-{}", other_roda.calls[0].id),
        vec![other_id.to_string()],
    );

    let (status, body) = send(app(pool, &fake_url), authed_get("/presence", &my_token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let obj = body.as_object().unwrap();
    assert!(obj.contains_key(&my_roda.id.to_string()));
    assert!(!obj.contains_key(&other_roda.id.to_string()));
}

#[tokio::test]
async fn cache_serves_second_call_within_2s() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (fake_url, fake) = start_fake_livekit().await;

    let (owner_token, owner_id) = register(app(pool.clone(), &fake_url), "ines").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda H")
        .await
        .unwrap();
    let call = roda.calls[0].clone();
    fake.set_participants(&format!("call-{}", call.id), vec![owner_id.to_string()]);

    let shared_app = app(pool, &fake_url);
    let uri = format!("/rodas/{}/presence", roda.id);
    let (status1, body1) = send(shared_app.clone(), authed_get(&uri, &owner_token)).await;
    assert_eq!(status1, StatusCode::OK, "{body1}");
    let (status2, body2) = send(shared_app, authed_get(&uri, &owner_token)).await;
    assert_eq!(status2, StatusCode::OK, "{body2}");

    assert_eq!(
        fake.request_count(),
        1,
        "second call within the cache TTL must not hit LiveKit again"
    );
}

#[tokio::test]
async fn rate_limited_61st_is_429() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (fake_url, _fake) = start_fake_livekit().await;

    let (token, user_id) = register(app(pool.clone(), &fake_url), "joao").await;
    chat_store::repo::rodas::create_roda(&pool, user_id, "Roda I")
        .await
        .unwrap();

    let shared_app = app(pool, &fake_url);
    for i in 0..60 {
        let (status, body) = send(shared_app.clone(), authed_get("/presence", &token)).await;
        assert_eq!(status, StatusCode::OK, "request {i}: {body}");
    }
    let (status, body) = send(shared_app, authed_get("/presence", &token)).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
}
