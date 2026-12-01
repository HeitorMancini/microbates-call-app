//! `Hub`: the in-process fan-out of realtime events to every open `/ws` connection.
//!
//! Each connection registers with its user id and gets back a bounded `mpsc::Receiver`;
//! publishing looks recipients up from `roda_members` *at publish time* (the caller
//! passes the current member id list), so a user who already left no longer receives
//! events for that roda even if their socket is still open. A connection's channel is
//! bounded ([`CHANNEL_CAPACITY`]) so a slow/stuck reader can never make `publish_to`
//! block: on overflow the event is dropped and a single `Resync` is queued instead (best
//! effort -- if the channel is already full, the `Resync` attempt silently fails too,
//! which is fine, since the reader will drain the backlog and the client is expected to
//! treat `Resync` as "refetch your rodas/messages from the REST API").

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use time::OffsetDateTime;
use tokio::sync::mpsc;
use uuid::Uuid;

use chat_store::repo::rodas::Call;

/// Bounded per-connection channel capacity. Generous enough to absorb a short burst
/// (e.g. several messages arriving while the client is briefly busy) without ever
/// growing unbounded.
pub const CHANNEL_CAPACITY: usize = 64;

/// Identifies one registered connection (one open `/ws` socket) for a user, so
/// `unregister` removes exactly that connection and not any other concurrent one the
/// same user might have open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ConnId(Uuid);

/// A voice call, as carried by [`Event::CallAdded`]. Mirrors `roda_routes::CallDto`'s
/// shape (kept separate since that type is private to `roda_routes` and this module must
/// not depend on it).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallEventPayload {
    pub id: Uuid,
    pub roda_id: Uuid,
    pub name: String,
    pub position: i32,
}

impl From<Call> for CallEventPayload {
    fn from(c: Call) -> Self {
        Self {
            id: c.id,
            roda_id: c.roda_id,
            name: c.name,
            position: c.position,
        }
    }
}

/// A realtime event pushed to a user's open `/ws` connection(s).
#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Event {
    Message {
        roda_id: Uuid,
        id: Uuid,
        sender_id: Uuid,
        sender_name: String,
        content: String,
        #[serde(with = "time::serde::rfc3339")]
        created_at: OffsetDateTime,
    },
    Edited {
        roda_id: Uuid,
        id: Uuid,
        content: String,
        #[serde(with = "time::serde::rfc3339")]
        edited_at: OffsetDateTime,
    },
    Deleted {
        roda_id: Uuid,
        id: Uuid,
    },
    InvitationReceived {
        id: Uuid,
        roda_id: Uuid,
        roda_name: String,
        invited_by: Uuid,
        invited_by_name: String,
    },
    MemberJoined {
        roda_id: Uuid,
        user_id: Uuid,
        username: String,
    },
    MemberLeft {
        roda_id: Uuid,
        user_id: Uuid,
    },
    RodaDeleted {
        roda_id: Uuid,
    },
    CallAdded {
        roda_id: Uuid,
        call: CallEventPayload,
    },
    CallRemoved {
        roda_id: Uuid,
        call_id: Uuid,
    },
    /// Sent instead of a dropped event when a connection's channel is full: tells the
    /// client its event stream has a gap and it must refetch state from the REST API
    /// rather than assume it saw everything.
    Resync,
}

/// A user's open connections: connection id -> its sender half.
type UserConnections = HashMap<Uuid, mpsc::Sender<Event>>;

/// The fan-out hub itself: a map of user id -> that user's open connections' senders.
/// `Clone`s share the same underlying map (`Arc`), as every holder of an `AppState`
/// needs to publish to the same set of live connections.
#[derive(Clone, Default)]
pub struct Hub {
    connections: Arc<Mutex<HashMap<Uuid, UserConnections>>>,
}

impl Hub {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a new connection for `user_id`, returning its id and the receiving end
    /// of its bounded channel. Call [`Hub::unregister`] with the same pair when the
    /// connection ends (on every exit path, including errors/panics -- callers should do
    /// this via a drop guard rather than only on the success path).
    pub fn register(&self, user_id: Uuid) -> (ConnId, mpsc::Receiver<Event>) {
        let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
        let conn_id = ConnId(Uuid::new_v4());
        let mut connections = self.connections.lock().unwrap_or_else(|e| e.into_inner());
        connections
            .entry(user_id)
            .or_default()
            .insert(conn_id.0, tx);
        (conn_id, rx)
    }

    /// Removes one connection. A no-op if it was already removed (idempotent), so it is
    /// safe to call from a `Drop` impl that might run after an explicit unregister too.
    pub fn unregister(&self, user_id: Uuid, conn_id: ConnId) {
        let mut connections = self.connections.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(user_conns) = connections.get_mut(&user_id) {
            user_conns.remove(&conn_id.0);
            if user_conns.is_empty() {
                connections.remove(&user_id);
            }
        }
    }

    /// Publishes `event` to every open connection of every user in `users`. Never blocks:
    /// a full connection channel drops the event and gets a single best-effort `Resync`
    /// instead. `users` is expected to be looked up from `roda_members` immediately
    /// before calling this (not cached), so it reflects current membership.
    pub fn publish_to(&self, users: &[Uuid], event: Event) {
        let connections = self.connections.lock().unwrap_or_else(|e| e.into_inner());
        for user_id in users {
            let Some(user_conns) = connections.get(user_id) else {
                continue;
            };
            for tx in user_conns.values() {
                if let Err(mpsc::error::TrySendError::Full(_)) = tx.try_send(event.clone()) {
                    // Best-effort only: if this also fails because the channel is still
                    // full, there is nothing more to do without blocking the publisher.
                    let _ = tx.try_send(Event::Resync);
                }
            }
        }
    }
}
