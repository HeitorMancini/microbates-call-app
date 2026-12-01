mod common;

use std::net::SocketAddr;
use std::path::PathBuf;

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use base64::Engine;
use chat_store::keyring::Keyring;
use chat_store::repo::rodas;
use common::test_pool;
use http_body_util::BodyExt;
use image::{ImageFormat, RgbImage};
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

/// Returns a fresh (not-yet-created) temp directory path for an `AvatarStore`, so a test
/// can inspect the files an upload wrote without going through the HTTP layer.
fn fresh_avatar_dir() -> PathBuf {
    std::env::temp_dir().join(format!("profile-http-avatars-{}", Uuid::new_v4()))
}

fn app_with_avatar_dir(pool: PgPool, dir: PathBuf) -> Router {
    let state = AppState {
        pool,
        keyring: test_keyring(),
        verification_key: common::test_verification_key(),
        email_sender: std::sync::Arc::new(common::RecordingEmailSender::default()),
        config: test_config(),
        hub: Hub::default(),
        limiter: Limiter::new(),
        avatar_store: server::avatar::AvatarStore::new(dir).expect("avatar dir should open"),
        presence: server::presence::PresenceCache::default(),
    };
    build_app(state).layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 0))))
}

fn app(pool: PgPool) -> Router {
    app_with_avatar_dir(pool, fresh_avatar_dir())
}

async fn send(app: Router, req: Request<Body>) -> (StatusCode, Value) {
    let res = app.oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, body)
}

/// Like `send`, but keeps the raw response (status, headers, bytes) instead of parsing
/// JSON, for the avatar-fetch endpoint.
async fn send_raw(app: Router, req: Request<Body>) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let res = app.oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (status, headers, bytes.to_vec())
}

fn post(uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn authed_json(method: Method, uri: &str, token: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn authed_empty(method: Method, uri: &str, token: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap()
}

fn authed_get(uri: &str, token: &str) -> Request<Body> {
    authed_empty(Method::GET, uri, token)
}

fn authed_patch(uri: &str, token: &str, body: Value) -> Request<Body> {
    authed_json(Method::PATCH, uri, token, body)
}

fn authed_delete(uri: &str, token: &str) -> Request<Body> {
    authed_empty(Method::DELETE, uri, token)
}

fn authed_put_bytes(uri: &str, token: &str, bytes: Vec<u8>) -> Request<Body> {
    Request::builder()
        .method(Method::PUT)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::from(bytes))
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

/// A tiny (8x8) valid PNG, suitable as an avatar upload body.
fn tiny_png() -> Vec<u8> {
    let image = RgbImage::from_fn(8, 8, |x, y| {
        image::Rgb([(x * 17) as u8, (y * 23) as u8, 128])
    });
    let mut out = Vec::new();
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut std::io::Cursor::new(&mut out), ImageFormat::Png)
        .unwrap();
    out
}

fn avatar_dir_file_count(dir: &PathBuf) -> usize {
    std::fs::read_dir(dir)
        .map(|entries| entries.count())
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------------
// patch_me_updates_display_name_and_accent
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn patch_me_updates_display_name_and_accent() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (token, _user_id) = register(shared.clone(), "paty").await;

    let (status, body) = send(
        shared.clone(),
        authed_patch(
            "/me",
            &token,
            json!({ "displayName": "Patricia", "accentColor": "#ff00aa" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["displayName"], "Patricia");
    assert_eq!(body["accentColor"], "#ff00aa");

    // Invalid accent color is rejected with 400, and leaves the stored value untouched.
    let (status, body) = send(
        shared.clone(),
        authed_patch("/me", &token, json!({ "accentColor": "not-a-color" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    let (status, body) = send(shared.clone(), authed_get("/me", &token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["accentColor"], "#ff00aa");

    // Explicit `null` resets the accent color to automatic.
    let (status, body) = send(
        shared,
        authed_patch("/me", &token, json!({ "accentColor": Value::Null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["accentColor"], Value::Null);
}

// ---------------------------------------------------------------------------------
// put_avatar_then_get_me_has_avatar_true
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn put_avatar_then_get_me_has_avatar_true() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (token, _user_id) = register(shared.clone(), "quinn").await;

    let (status, body) = send(shared.clone(), authed_get("/me", &token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["hasAvatar"], false);

    let (status, body) = send(
        shared.clone(),
        authed_put_bytes("/me/avatar", &token, tiny_png()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["hasAvatar"], true);

    let (status, body) = send(shared, authed_get("/me", &token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["hasAvatar"], true);
}

// ---------------------------------------------------------------------------------
// delete_avatar_is_idempotent
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn delete_avatar_is_idempotent() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (token, _user_id) = register(shared.clone(), "ruth").await;

    send(
        shared.clone(),
        authed_put_bytes("/me/avatar", &token, tiny_png()),
    )
    .await;

    let (status, _) = send(shared.clone(), authed_delete("/me/avatar", &token)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // Deleting again (no avatar left) is still a 204, not an error.
    let (status, _) = send(shared.clone(), authed_delete("/me/avatar", &token)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = send(shared, authed_get("/me", &token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["hasAvatar"], false);
}

// ---------------------------------------------------------------------------------
// avatar_visible_only_to_self_and_roda_mates
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn avatar_visible_only_to_self_and_roda_mates() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (owner_token, owner_id) = register(shared.clone(), "sofia").await;
    let (mate_token, mate_id) = register(shared.clone(), "tomas").await;
    let (stranger_token, _stranger_id) = register(shared.clone(), "ulises").await;

    let roda = rodas::create_roda(&pool, owner_id, "Roda Sofia")
        .await
        .expect("create_roda should succeed");
    rodas::add_member(&pool, roda.id, mate_id)
        .await
        .expect("add_member should succeed");

    // No avatar yet: even the owner gets 404.
    let (status, _, _) = send_raw(
        shared.clone(),
        authed_get(&format!("/users/{owner_id}/avatar"), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    send(
        shared.clone(),
        authed_put_bytes("/me/avatar", &owner_token, tiny_png()),
    )
    .await;

    // The owner can fetch their own avatar, with the right headers.
    let (status, headers, bytes) = send_raw(
        shared.clone(),
        authed_get(&format!("/users/{owner_id}/avatar"), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers.get(header::CONTENT_TYPE).unwrap(), "image/webp");
    assert_eq!(
        headers.get(header::CACHE_CONTROL).unwrap(),
        "private, max-age=300"
    );
    assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
    assert_eq!(image::guess_format(&bytes).unwrap(), ImageFormat::WebP);

    // A roda-mate can fetch it too.
    let (status, _, _) = send_raw(
        shared.clone(),
        authed_get(&format!("/users/{owner_id}/avatar"), &mate_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // A stranger (no shared roda) gets 404, not 403 -- the response never discloses
    // whether the user or the avatar even exists.
    let (status, _, _) = send_raw(
        shared,
        authed_get(&format!("/users/{owner_id}/avatar"), &stranger_token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// ---------------------------------------------------------------------------------
// second_upload_replaces_file_and_removes_old_one
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn second_upload_replaces_file_and_removes_old_one() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let dir = fresh_avatar_dir();
    let shared = app_with_avatar_dir(pool, dir.clone());
    let (token, _user_id) = register(shared.clone(), "vera").await;

    send(
        shared.clone(),
        authed_put_bytes("/me/avatar", &token, tiny_png()),
    )
    .await;
    assert_eq!(
        avatar_dir_file_count(&dir),
        1,
        "exactly one file after upload 1"
    );

    let (status, body) = send(shared, authed_put_bytes("/me/avatar", &token, tiny_png())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        avatar_dir_file_count(&dir),
        1,
        "the old file must be removed once the new one is in place"
    );
}

// ---------------------------------------------------------------------------------
// failed_db_update_keeps_old_avatar_file
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn failed_db_update_keeps_old_avatar_file() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let dir = fresh_avatar_dir();
    let shared = app_with_avatar_dir(pool.clone(), dir.clone());
    let (token, user_id) = register(shared.clone(), "walter").await;

    let (status, body) = send(
        shared.clone(),
        authed_put_bytes("/me/avatar", &token, tiny_png()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(avatar_dir_file_count(&dir), 1);

    // Simulate the DB update half of a second upload failing (e.g. a concurrent account
    // deletion) by removing the `user_profiles` row the `UPDATE` targets, out from under
    // the otherwise-still-valid session.
    sqlx::query("DELETE FROM user_profiles WHERE user_id = $1")
        .bind(user_id)
        .execute(&pool)
        .await
        .expect("deleting the profile row directly should succeed");

    let (status, _) = send(shared, authed_put_bytes("/me/avatar", &token, tiny_png())).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);

    // The newly-written (but now-orphaned) file must have been cleaned up, leaving only
    // the original avatar file behind.
    assert_eq!(
        avatar_dir_file_count(&dir),
        1,
        "the new file must be deleted when the DB update fails"
    );
}

// ---------------------------------------------------------------------------------
// upload_rate_limited
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn upload_rate_limited() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool);
    let (token, _user_id) = register(shared.clone(), "xena").await;

    for i in 0..10 {
        let (status, body) = send(
            shared.clone(),
            authed_put_bytes("/me/avatar", &token, tiny_png()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "upload {i}: {body}");
    }

    let (status, _) = send(shared, authed_put_bytes("/me/avatar", &token, tiny_png())).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}
