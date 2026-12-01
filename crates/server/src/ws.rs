//! `GET /ws?token=<access jwt>`: one realtime WebSocket per client, fanning out every
//! roda event the user is entitled to (see [`crate::hub`]).
//!
//! The token is validated (HS256 signature, expiry, active session) *before* the HTTP
//! upgrade, so a bad/expired/revoked token is a plain `401`, not an upgrade followed by
//! an immediate close. Once connected, the socket is closed with `4001`/`"token_expired"`
//! at the access token's `exp`, or `4002`/`"session_revoked"` the next time the session is
//! polled (every [`Config::ws_session_poll_interval`], default 30 s) and found no longer
//! active. Inbound client frames are never acted on (no client-to-server protocol exists
//! yet) beyond ping/close, which axum/tungstenite already answer automatically before
//! application code sees them; the message/frame size cap just bounds memory for frames
//! this server has no use for.
//!
//! The query string carries the token, so it must never be logged: `build_app`'s
//! `TraceLayer` is configured (see `lib.rs`) to record only the request path, not the
//! full URI/query.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::get;
use axum::Router;
use chat_store::sessions;
use serde::Deserialize;
use uuid::Uuid;

use crate::hub::ConnId;
use crate::roda_routes::error;
use crate::AppState;

/// Max inbound frame/message size this socket accepts. Clients never need to send
/// anything beyond control frames (ping/close, handled below axum), so this is small
/// and only exists to bound memory for a misbehaving/malicious client.
const MAX_INBOUND_MESSAGE_BYTES: usize = 1024;

#[derive(Debug, Deserialize)]
struct WsQuery {
    token: String,
}

/// Unregisters a connection when its handler task ends, on every exit path (normal
/// close, error, or panic unwind), since relying on an explicit call at the end of
/// `handle_socket` would miss early `return`s/unwinds.
struct ConnGuard {
    hub: crate::hub::Hub,
    user_id: Uuid,
    conn_id: ConnId,
}

impl Drop for ConnGuard {
    fn drop(&mut self) {
        self.hub.unregister(self.user_id, self.conn_id);
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

async fn ws_upgrade(
    State(state): State<Arc<AppState>>,
    Query(query): Query<WsQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    let Ok(claims) = crate::jwt::verify(&state.config.jwt_secret, &query.token) else {
        return error(StatusCode::UNAUTHORIZED, "não autorizado");
    };
    let Ok(user_id) = Uuid::parse_str(&claims.sub) else {
        return error(StatusCode::UNAUTHORIZED, "não autorizado");
    };
    let Ok(session_id) = Uuid::parse_str(&claims.sid) else {
        return error(StatusCode::UNAUTHORIZED, "não autorizado");
    };

    match sessions::session_is_active(&state.pool, session_id).await {
        Ok(true) => {}
        _ => return error(StatusCode::UNAUTHORIZED, "não autorizado"),
    }

    let exp = claims.exp;
    ws.max_message_size(MAX_INBOUND_MESSAGE_BYTES)
        .max_frame_size(MAX_INBOUND_MESSAGE_BYTES)
        .on_upgrade(move |socket| handle_socket(socket, state, user_id, session_id, exp))
}

async fn handle_socket(
    mut socket: WebSocket,
    state: Arc<AppState>,
    user_id: Uuid,
    session_id: Uuid,
    exp: u64,
) {
    let (conn_id, mut events) = state.hub.register(user_id);
    let _guard = ConnGuard {
        hub: state.hub.clone(),
        user_id,
        conn_id,
    };

    let remaining = Duration::from_secs(exp.saturating_sub(unix_now()));
    let expiry_sleep = tokio::time::sleep(remaining);
    tokio::pin!(expiry_sleep);

    let mut revoke_check = tokio::time::interval(state.config.ws_session_poll_interval);
    // The upgrade already checked the session was active; skip the immediate first tick
    // so the first *re*-check happens after one full interval, not at connect time.
    revoke_check.tick().await;

    loop {
        tokio::select! {
            () = &mut expiry_sleep => {
                let _ = socket.send(close_message(4001, "token_expired")).await;
                break;
            }
            _ = revoke_check.tick() => {
                match sessions::session_is_active(&state.pool, session_id).await {
                    Ok(true) => {}
                    _ => {
                        let _ = socket.send(close_message(4002, "session_revoked")).await;
                        break;
                    }
                }
            }
            event = events.recv() => {
                match event {
                    Some(event) => {
                        let Ok(text) = serde_json::to_string(&event) else { continue };
                        if socket.send(Message::Text(text.into())).await.is_err() {
                            break;
                        }
                    }
                    // The hub only drops its sender when this same connection is
                    // unregistered, which cannot happen while this task is still
                    // running; kept only so this match is exhaustive.
                    None => break,
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Close(_))) | None => break,
                    // Any other inbound frame (text/binary/ping/pong) is ignored: there
                    // is no client-to-server protocol over this socket.
                    Some(Ok(_)) => {}
                    Some(Err(_)) => break,
                }
            }
        }
    }
}

fn close_message(code: u16, reason: &'static str) -> Message {
    Message::Close(Some(CloseFrame {
        code,
        reason: reason.into(),
    }))
}

pub fn router() -> Router<Arc<AppState>> {
    Router::new().route("/ws", get(ws_upgrade))
}
