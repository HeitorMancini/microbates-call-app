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

fn authed_post_empty(uri: &str, token: &str) -> Request<Body> {
    authed_req(Method::POST, uri, token, None)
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

// ---------------------------------------------------------------------------------
// create_list_delete_roda_ownership
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn create_list_delete_roda_ownership() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (owner_token, _owner_id) = register(shared.clone(), "ana").await;

    let (status, body) = send(
        app(pool.clone()),
        authed_post("/rodas", &owner_token, json!({ "name": "Minha Roda" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["name"], "Minha Roda");
    assert_eq!(body["role"], "owner");
    assert_eq!(body["memberCount"], 1);
    assert_eq!(body["calls"][0]["name"], "Geral");
    let roda_id = body["id"].as_str().unwrap().to_owned();

    let (status, body) = send(app(pool.clone()), authed_get("/rodas", &owner_token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body.as_array().unwrap().len(), 1);

    // A non-member (stranger) cannot delete: 403, not 404 -- the roda itself is alive.
    let (outsider_token, _outsider_id) = register(shared, "bea").await;
    let (status, body) = send(
        app(pool.clone()),
        authed_delete(&format!("/rodas/{roda_id}"), &outsider_token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // An unknown/deleted roda id is 404, even for an authenticated caller.
    let (status, body) = send(
        app(pool.clone()),
        authed_delete(&format!("/rodas/{}", Uuid::now_v7()), &outsider_token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    // The owner can.
    let (status, _body) = send(
        app(pool.clone()),
        authed_delete(&format!("/rodas/{roda_id}"), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = send(app(pool), authed_get("/rodas", &owner_token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body.as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn name_validation_64_chars_trimmed() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (token, _user_id) = register(app(pool.clone()), "carla").await;

    // Empty / whitespace-only is rejected.
    let (status, body) = send(
        app(pool.clone()),
        authed_post("/rodas", &token, json!({ "name": "   " })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    // Exactly 64 chars (after trim) is accepted.
    let name64 = "a".repeat(64);
    let (status, body) = send(
        app(pool.clone()),
        authed_post("/rodas", &token, json!({ "name": format!("  {name64}  ") })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["name"], name64);

    // 65 chars is rejected.
    let name65 = "a".repeat(65);
    let (status, body) = send(
        app(pool.clone()),
        authed_post("/rodas", &token, json!({ "name": name65 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    // Multibyte chars are counted as chars, not bytes: 64 é's (2 bytes each in UTF-8) is
    // still accepted.
    let accented64 = "é".repeat(64);
    let (status, body) = send(
        app(pool),
        authed_post("/rodas", &token, json!({ "name": accented64.clone() })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["name"], accented64);
}

// ---------------------------------------------------------------------------------
// add_call_owner_only_and_chat_unchanged / delete_last_call_409
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn add_call_owner_only_and_chat_unchanged() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (owner_token, owner_id) = register(shared.clone(), "dan").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda Dan")
        .await
        .unwrap();
    let channel_id_before = roda.channel_id;

    // A complete stranger (not a member at all) gets 403: the roda itself is alive,
    // it's the caller who lacks membership.
    let (stranger_token, _stranger_id) = register(shared.clone(), "edu").await;
    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/calls", roda.id),
            &stranger_token,
            json!({ "name": "Segunda" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // An unknown/deleted roda id is 404, even for a valid name and an authenticated
    // caller.
    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/calls", Uuid::now_v7()),
            &stranger_token,
            json!({ "name": "Segunda" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    // A plain (non-owner) member gets 403.
    let (member_token, member_id) = register(shared, "fil").await;
    chat_store::repo::rodas::add_member(&pool, roda.id, member_id)
        .await
        .unwrap();
    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/calls", roda.id),
            &member_token,
            json!({ "name": "Segunda" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/calls", roda.id),
            &owner_token,
            json!({ "name": "Segunda" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["name"], "Segunda");

    // Adding a call never touches the roda's single text channel.
    let (status, body) = send(app(pool), authed_get("/rodas", &owner_token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let listed = body
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == roda.id.to_string())
        .unwrap();
    assert_eq!(listed["channelId"], channel_id_before.to_string());
    assert_eq!(listed["calls"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn delete_last_call_409() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (owner_token, owner_id) = register(app(pool.clone()), "fer").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda Fer")
        .await
        .unwrap();
    let only_call = roda.calls[0].clone();

    let (status, body) = send(
        app(pool),
        authed_delete(&format!("/calls/{}", only_call.id), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
}

// ---------------------------------------------------------------------------------
// members_list_forbidden_for_outsider
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn members_list_forbidden_for_outsider() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (owner_token, owner_id) = register(shared.clone(), "gui").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda Gui")
        .await
        .unwrap();

    let (status, body) = send(
        app(pool.clone()),
        authed_get(&format!("/rodas/{}/members", roda.id), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let members = body.as_array().unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(members[0]["username"], "gui");
    assert_eq!(members[0]["role"], "owner");
    assert!(members[0]["avatarKey"].is_null());

    let (outsider_token, _outsider_id) = register(shared, "hel").await;
    let (status, body) = send(
        app(pool.clone()),
        authed_get(&format!("/rodas/{}/members", roda.id), &outsider_token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // Unknown / deleted roda id is 404, not 403.
    let (status, body) = send(
        app(pool),
        authed_get(&format!("/rodas/{}/members", Uuid::new_v4()), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn member_removed_by_leaving_can_no_longer_read_members() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (_owner_token, owner_id) = register(shared.clone(), "ivo").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda Ivo")
        .await
        .unwrap();

    let (member_token, member_id) = register(shared, "jon").await;
    chat_store::repo::rodas::add_member(&pool, roda.id, member_id)
        .await
        .unwrap();

    let (status, _body) = send(
        app(pool.clone()),
        authed_get(&format!("/rodas/{}/members", roda.id), &member_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = send(
        app(pool.clone()),
        authed_post_empty(&format!("/rodas/{}/leave", roda.id), &member_token),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");

    let (status, body) = send(
        app(pool),
        authed_get(&format!("/rodas/{}/members", roda.id), &member_token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

#[tokio::test]
async fn owner_cannot_leave_409() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (owner_token, owner_id) = register(app(pool.clone()), "ken").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda Ken")
        .await
        .unwrap();

    let (status, body) = send(
        app(pool),
        authed_post_empty(&format!("/rodas/{}/leave", roda.id), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
}

// ---------------------------------------------------------------------------------
// invite_link_roundtrip_preview_then_redeem (+ double redeem / expired / revoked /
// exhausted / deleted-roda)
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn invite_link_roundtrip_preview_then_redeem() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (owner_token, owner_id) = register(shared.clone(), "leo").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda Leo")
        .await
        .unwrap();

    // A stranger cannot create an invite link for a live roda they don't belong to: 403.
    let (stranger_token, _stranger_id) = register(shared.clone(), "leostranger").await;
    let (status, body) = send(
        app(pool.clone()),
        authed_post_empty(&format!("/rodas/{}/invites", roda.id), &stranger_token),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // An unknown/deleted roda id is 404.
    let (status, body) = send(
        app(pool.clone()),
        authed_post_empty(
            &format!("/rodas/{}/invites", Uuid::now_v7()),
            &stranger_token,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    let (status, body) = send(
        app(pool.clone()),
        authed_post_empty(&format!("/rodas/{}/invites", roda.id), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let code = body["code"].as_str().unwrap().to_owned();
    assert_eq!(
        body["link"],
        format!("https://chat.example.test/#/convite/{code}")
    );
    assert!(body["expiresAt"].is_string());

    let (invitee_token, _invitee_id) = register(shared, "mia").await;

    // Preview requires auth but does not redeem.
    let (status, body) = send(
        app(pool.clone()),
        authed_get(&format!("/invites/{code}"), &invitee_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["rodaName"], "Roda Leo");
    assert_eq!(body["memberCount"], 1);

    let (status, body) = send(
        app(pool.clone()),
        authed_post_empty(&format!("/invites/{code}/redeem"), &invitee_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["id"], roda.id.to_string());
    assert_eq!(body["memberCount"], 2);

    // Redeeming the same link again (now already a member) is a distinct 409.
    let (status, body) = send(
        app(pool),
        authed_post_empty(&format!("/invites/{code}/redeem"), &invitee_token),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "já é membro dessa roda");
}

#[tokio::test]
async fn invite_link_revoked_expired_exhausted_deleted_roda_give_distinct_410() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (_owner_token, owner_id) = register(shared.clone(), "nat").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda Nat")
        .await
        .unwrap();

    // Revoked.
    let revoked = chat_store::repo::rodas::create_invite_link(
        &pool,
        roda.id,
        owner_id,
        time::Duration::days(7),
        None,
    )
    .await
    .unwrap();
    chat_store::repo::rodas::revoke_invite(&pool, &revoked.code, owner_id)
        .await
        .unwrap();
    let (other_token, _other_id) = register(shared.clone(), "oto").await;
    let (status, body) = send(
        app(pool.clone()),
        authed_post_empty(&format!("/invites/{}/redeem", revoked.code), &other_token),
    )
    .await;
    assert_eq!(status, StatusCode::GONE, "{body}");
    assert_eq!(body["error"], "convite revogado");

    // Expired.
    let expired = chat_store::repo::rodas::create_invite_link(
        &pool,
        roda.id,
        owner_id,
        time::Duration::seconds(-1),
        None,
    )
    .await
    .unwrap();
    let (status, body) = send(
        app(pool.clone()),
        authed_post_empty(&format!("/invites/{}/redeem", expired.code), &other_token),
    )
    .await;
    assert_eq!(status, StatusCode::GONE, "{body}");
    assert_eq!(body["error"], "convite expirado");

    // Exhausted (max_uses = 1, already used once by a third user).
    let exhausted = chat_store::repo::rodas::create_invite_link(
        &pool,
        roda.id,
        owner_id,
        time::Duration::days(7),
        Some(1),
    )
    .await
    .unwrap();
    let (user3_token, _user3_id) = register(shared.clone(), "pam").await;
    let (status, _body) = send(
        app(pool.clone()),
        authed_post_empty(&format!("/invites/{}/redeem", exhausted.code), &user3_token),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (user4_token, _user4_id) = register(shared.clone(), "quin").await;
    let (status, body) = send(
        app(pool.clone()),
        authed_post_empty(&format!("/invites/{}/redeem", exhausted.code), &user4_token),
    )
    .await;
    assert_eq!(status, StatusCode::GONE, "{body}");
    assert_eq!(body["error"], "convite esgotado");

    // Deleted roda.
    let for_deleted = chat_store::repo::rodas::create_invite_link(
        &pool,
        roda.id,
        owner_id,
        time::Duration::days(7),
        None,
    )
    .await
    .unwrap();
    chat_store::repo::rodas::delete_roda(&pool, roda.id, owner_id)
        .await
        .unwrap();
    let (user5_token, _user5_id) = register(shared, "ray").await;
    let (status, body) = send(
        app(pool),
        authed_post_empty(
            &format!("/invites/{}/redeem", for_deleted.code),
            &user5_token,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::GONE, "{body}");
    assert_eq!(body["error"], "roda excluída");
}

#[tokio::test]
async fn concurrent_double_redeem_does_not_duplicate_membership() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (owner_token, owner_id) = register(shared.clone(), "seb").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda Seb")
        .await
        .unwrap();
    let (status, body) = send(
        app(pool.clone()),
        authed_post_empty(&format!("/rodas/{}/invites", roda.id), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let code = body["code"].as_str().unwrap().to_owned();

    let (invitee_token, invitee_id) = register(shared, "tia").await;

    let first = {
        let pool = pool.clone();
        let code = code.clone();
        let token = invitee_token.clone();
        tokio::spawn(async move {
            send(
                app(pool),
                authed_post_empty(&format!("/invites/{code}/redeem"), &token),
            )
            .await
        })
    };
    let second = {
        let pool = pool.clone();
        let code = code.clone();
        let token = invitee_token.clone();
        tokio::spawn(async move {
            send(
                app(pool),
                authed_post_empty(&format!("/invites/{code}/redeem"), &token),
            )
            .await
        })
    };

    let (status1, _) = first.await.unwrap();
    let (status2, _) = second.await.unwrap();
    let statuses = [status1, status2];
    assert!(statuses.contains(&StatusCode::OK), "{statuses:?}");
    assert!(statuses.contains(&StatusCode::CONFLICT), "{statuses:?}");

    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM roda_members WHERE roda_id = $1 AND user_id = $2")
            .bind(roda.id)
            .bind(invitee_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 1);
}

// ---------------------------------------------------------------------------------
// invite_by_username_then_target_sees_and_accepts (+ self/member/unknown/duplicate)
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn invite_by_username_then_target_sees_and_accepts() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (owner_token, owner_id) = register(shared.clone(), "uma").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda Uma")
        .await
        .unwrap();
    let (target_token, _target_id) = register(shared.clone(), "vic").await;

    // A caller who isn't a member of a live roda gets 403, not the repo's own
    // Forbidden-for-everything mapping.
    let (stranger_token, _stranger_id) = register(shared, "vicstranger").await;
    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/invitations", roda.id),
            &stranger_token,
            json!({ "username": "vic" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // An unknown/deleted roda id is 404.
    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/invitations", Uuid::now_v7()),
            &stranger_token,
            json!({ "username": "vic" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    // Case-insensitive username match.
    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/invitations", roda.id),
            &owner_token,
            json!({ "username": "VIC" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    let (status, body) = send(app(pool.clone()), authed_get("/invitations", &target_token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let invitations = body.as_array().unwrap();
    assert_eq!(invitations.len(), 1);
    let invitation_id = invitations[0]["id"].as_str().unwrap().to_owned();
    assert_eq!(invitations[0]["rodaName"], "Roda Uma");

    let (status, body) = send(
        app(pool),
        authed_post_empty(
            &format!("/invitations/{invitation_id}/accept"),
            &target_token,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["id"], roda.id.to_string());
}

#[tokio::test]
async fn decline_invitation_returns_204_and_leaves_no_membership() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (owner_token, owner_id) = register(shared.clone(), "wes").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda Wes")
        .await
        .unwrap();
    let (target_token, target_id) = register(shared, "xan").await;

    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/invitations", roda.id),
            &owner_token,
            json!({ "username": "xan" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let invitation_id = body["id"].as_str().unwrap().to_owned();

    let (status, body) = send(
        app(pool.clone()),
        authed_post_empty(
            &format!("/invitations/{invitation_id}/decline"),
            &target_token,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");

    let role = chat_store::repo::rodas::get_member_role(&pool, roda.id, target_id)
        .await
        .unwrap();
    assert!(role.is_none());
}

#[tokio::test]
async fn invite_self_existing_member_unknown_and_duplicate_are_rejected_without_junk_rows() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let shared = app(pool.clone());
    let (owner_token, owner_id) = register(shared.clone(), "yan").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda Yan")
        .await
        .unwrap();

    // Self-invite.
    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/invitations", roda.id),
            &owner_token,
            json!({ "username": "yan" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // Already a member.
    let (member_token, member_id) = register(shared.clone(), "zed").await;
    chat_store::repo::rodas::add_member(&pool, roda.id, member_id)
        .await
        .unwrap();
    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/invitations", roda.id),
            &owner_token,
            json!({ "username": "zed" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    drop(member_token);

    // Unknown username.
    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/invitations", roda.id),
            &owner_token,
            json!({ "username": "ninguem-com-esse-nome" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    // Duplicate pending invite to the same user.
    let (_outsider_token, _outsider_id) = register(shared, "wilma").await;
    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/invitations", roda.id),
            &owner_token,
            json!({ "username": "wilma" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = send(
        app(pool.clone()),
        authed_post(
            &format!("/rodas/{}/invitations", roda.id),
            &owner_token,
            json!({ "username": "wilma" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // No junk rows: exactly one pending invitation (wilma's) exists.
    let pending_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM roda_invitations WHERE roda_id = $1")
            .bind(roda.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(pending_count, 1);
}

#[tokio::test]
async fn username_lookup_rate_limited() {
    let Some(pool) = test_pool().await else {
        return;
    };
    // Must reuse one `Router` (and so one `Limiter`) across every request: `app(...)`
    // builds a fresh `AppState`/`Limiter` each time, which would otherwise reset the
    // rate-limit window on every call.
    let shared = app(pool.clone());
    let (owner_token, owner_id) = register(shared.clone(), "zara").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda Zara")
        .await
        .unwrap();

    // 30 invite attempts (each counts against the limiter regardless of outcome) succeed
    // (as 404s, since the usernames don't exist); the 31st is rate-limited.
    for i in 0..30 {
        let (status, body) = send(
            shared.clone(),
            authed_post(
                &format!("/rodas/{}/invitations", roda.id),
                &owner_token,
                json!({ "username": format!("inexistente{i}") }),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "attempt {i}: {body}");
    }

    let (status, body) = send(
        shared,
        authed_post(
            &format!("/rodas/{}/invitations", roda.id),
            &owner_token,
            json!({ "username": "inexistente31" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
}

// ---------------------------------------------------------------------------------
// Invite link revoke / bad uuid / unauthenticated
// ---------------------------------------------------------------------------------

#[tokio::test]
async fn revoke_invite_by_creator_or_owner() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (owner_token, owner_id) = register(app(pool.clone()), "abe").await;
    let roda = chat_store::repo::rodas::create_roda(&pool, owner_id, "Roda Abe")
        .await
        .unwrap();
    let (status, body) = send(
        app(pool.clone()),
        authed_post_empty(&format!("/rodas/{}/invites", roda.id), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let code = body["code"].as_str().unwrap().to_owned();

    let (status, _body) = send(
        app(pool.clone()),
        authed_delete(&format!("/invites/{code}"), &owner_token),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // Already revoked: redeeming now is 410.
    let (invitee_token, _invitee_id) = register(app(pool.clone()), "bob").await;
    let (status, body) = send(
        app(pool),
        authed_post_empty(&format!("/invites/{code}/redeem"), &invitee_token),
    )
    .await;
    assert_eq!(status, StatusCode::GONE, "{body}");
}

#[tokio::test]
async fn bad_path_uuid_is_400() {
    let Some(pool) = test_pool().await else {
        return;
    };
    let (token, _user_id) = register(app(pool.clone()), "cid").await;

    let (status, body) = send(
        app(pool.clone()),
        authed_get("/rodas/not-a-uuid/members", &token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    let (status, body) = send(app(pool), authed_delete("/calls/not-a-uuid", &token)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn no_bearer_is_401() {
    let Some(pool) = test_pool().await else {
        return;
    };

    let (status, _body) = send(
        app(pool),
        Request::builder()
            .method(Method::GET)
            .uri("/rodas")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
