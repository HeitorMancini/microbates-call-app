//! `GET /rodas/{id}/presence` and `GET /presence`: who is in each of a roda's calls right
//! now, read from LiveKit's `RoomService::ListParticipants` with a server-held admin
//! token -- never by issuing a client a join token, so peeking is invisible to whoever is
//! actually in the call.
//!
//! Only members of a roda may read its presence (403 otherwise, 404 if the roda is
//! deleted/unknown, mirroring every other roda route's `require_member`). The response
//! never carries anything beyond `userId`/`displayName`/`avatarKey` -- no speaking state,
//! no emails, and any identity LiveKit reports that doesn't parse to a member of that
//! roda is silently skipped rather than leaked.

use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex as AsyncMutex, Semaphore};
use uuid::Uuid;

use crate::auth_routes::AuthUser;
use crate::limiter::Rule;
use crate::roda_routes::{error, parse_uuid, require_member};
use crate::{livekit, AppState};

/// How long a room's participant list is served from cache before the next request
/// triggers a fresh `ListParticipants` call.
const CACHE_TTL: Duration = Duration::from_secs(2);
/// A room untouched for this long is evicted from the cache map, so it cannot grow
/// unbounded as rodas/calls come and go.
const STALE_EVICTION: Duration = Duration::from_secs(60);
/// Max concurrent LiveKit requests `GET /presence` fans out to while building its
/// per-roda aggregate.
const MAX_CONCURRENT_ROOMS: usize = 8;
/// Shown whenever LiveKit itself could not be reached/queried. The UI must render the
/// roda as "unavailable", never silently as "nobody's here".
const UNAVAILABLE_MESSAGE: &str = "Não foi possível ver a roda agora.";

/// A raw participant identity as LiveKit reports it: `<user_id>`, `viewer~<user_id>`, or
/// (in principle) anything else, for identities this server did not issue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity(pub String);

#[derive(Debug, thiserror::Error)]
pub enum PresenceError {
    #[error("livekit unreachable")]
    Unreachable,
}

/// Where a room's live participant identities come from. `LiveKitSource` calls the real
/// `RoomService`; tests can swap in a fake.
#[async_trait]
pub trait ParticipantSource: Send + Sync {
    async fn participants(&self, room: &str) -> Result<Vec<Identity>, PresenceError>;
}

/// Calls LiveKit's `RoomService::ListParticipants` (Twirp-over-JSON) with a short-lived,
/// room-scoped admin token. That token is minted fresh for every call and never leaves
/// this process.
pub struct LiveKitSource {
    client: reqwest::Client,
    api_url: String,
    api_key: String,
    api_secret: String,
}

impl LiveKitSource {
    pub fn new(
        api_url: impl Into<String>,
        api_key: impl Into<String>,
        api_secret: impl Into<String>,
    ) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap_or_default();
        Self {
            client,
            api_url: api_url.into(),
            api_key: api_key.into(),
            api_secret: api_secret.into(),
        }
    }
}

#[derive(Debug, Deserialize, Default)]
struct ListParticipantsResponse {
    #[serde(default)]
    participants: Vec<ParticipantJson>,
}

#[derive(Debug, Deserialize)]
struct ParticipantJson {
    identity: String,
}

/// Twirp error body shape (`{"code": "...", "msg": "...", "meta": {...}}`).
#[derive(Debug, Deserialize)]
struct TwirpError {
    code: String,
}

#[async_trait]
impl ParticipantSource for LiveKitSource {
    async fn participants(&self, room: &str) -> Result<Vec<Identity>, PresenceError> {
        let token = livekit::sign_admin(&self.api_key, &self.api_secret, room)
            .map_err(|_| PresenceError::Unreachable)?;
        let url = format!(
            "{}/twirp/livekit.RoomService/ListParticipants",
            self.api_url.trim_end_matches('/')
        );

        let resp = self
            .client
            .post(&url)
            .bearer_auth(token)
            .json(&serde_json::json!({ "room": room }))
            .send()
            .await
            .map_err(|_| PresenceError::Unreachable)?;

        let status = resp.status();
        let bytes = resp.bytes().await.map_err(|_| PresenceError::Unreachable)?;

        if status.is_success() {
            let parsed: ListParticipantsResponse =
                serde_json::from_slice(&bytes).map_err(|_| PresenceError::Unreachable)?;
            return Ok(parsed
                .participants
                .into_iter()
                .map(|p| Identity(p.identity))
                .collect());
        }

        // A missing room is a Twirp `not_found` error (any HTTP status Twirp chooses to
        // use for it): nobody is in a room that doesn't exist, which is not a failure.
        if let Ok(err) = serde_json::from_slice::<TwirpError>(&bytes) {
            if err.code == "not_found" {
                return Ok(Vec::new());
            }
        }
        Err(PresenceError::Unreachable)
    }
}

/// Per-room cache state: a 2 s TTL cache plus a lock that serializes refreshes, so
/// concurrent requests for the same (expired) room coalesce into a single
/// `ListParticipants` call instead of a thundering herd.
struct RoomCache {
    refresh_lock: AsyncMutex<()>,
    cached: StdMutex<Option<(Vec<Identity>, Instant)>>,
    last_access: StdMutex<Instant>,
}

impl RoomCache {
    fn new(now: Instant) -> Self {
        Self {
            refresh_lock: AsyncMutex::new(()),
            cached: StdMutex::new(None),
            last_access: StdMutex::new(now),
        }
    }

    fn fresh(&self) -> Option<Vec<Identity>> {
        let cached = self.cached.lock().unwrap_or_else(|e| e.into_inner());
        cached.as_ref().and_then(|(ids, at)| {
            if at.elapsed() < CACHE_TTL {
                Some(ids.clone())
            } else {
                None
            }
        })
    }

    fn store(&self, ids: &[Identity]) {
        *self.cached.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((ids.to_vec(), Instant::now()));
    }

    fn touch(&self, now: Instant) {
        *self.last_access.lock().unwrap_or_else(|e| e.into_inner()) = now;
    }
}

/// Caches each room's participant list for [`CACHE_TTL`], backed by a pluggable
/// [`ParticipantSource`].
pub struct PresenceCache {
    source: Arc<dyn ParticipantSource>,
    rooms: StdMutex<HashMap<String, Arc<RoomCache>>>,
}

impl PresenceCache {
    pub fn new(source: Arc<dyn ParticipantSource>) -> Self {
        Self {
            source,
            rooms: StdMutex::new(HashMap::new()),
        }
    }

    fn room(&self, room: &str) -> Arc<RoomCache> {
        let now = Instant::now();
        let mut rooms = self.rooms.lock().unwrap_or_else(|e| e.into_inner());
        // Bound memory use: drop any room not touched in a while, so the map tracks
        // only currently-peeked calls rather than growing forever.
        rooms.retain(|_, r| {
            now.duration_since(*r.last_access.lock().unwrap_or_else(|e| e.into_inner()))
                < STALE_EVICTION
        });
        rooms
            .entry(room.to_owned())
            .or_insert_with(|| Arc::new(RoomCache::new(now)))
            .clone()
    }

    /// Returns `room`'s cached participant identities, refreshing from the source when
    /// the cache is missing/expired. Concurrent callers for the same expired room block
    /// on a per-room lock rather than each issuing their own `ListParticipants` call;
    /// a failed refresh is never cached, so the next call retries immediately.
    pub async fn get(&self, room: &str) -> Result<Vec<Identity>, PresenceError> {
        let entry = self.room(room);
        entry.touch(Instant::now());

        if let Some(ids) = entry.fresh() {
            return Ok(ids);
        }

        let _guard = entry.refresh_lock.lock().await;
        if let Some(ids) = entry.fresh() {
            return Ok(ids);
        }

        let ids = self.source.participants(room).await?;
        entry.store(&ids);
        Ok(ids)
    }
}

impl Default for PresenceCache {
    /// A `PresenceCache` whose source is never actually reached by any test that doesn't
    /// exercise presence: just enough to keep `AppState` constructible without every
    /// unrelated test needing to know about LiveKit.
    fn default() -> Self {
        Self::new(Arc::new(LiveKitSource::new("", "", "")))
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ParticipantDto {
    user_id: Uuid,
    display_name: String,
    avatar_key: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CallPresenceDto {
    call_id: Uuid,
    participants: Vec<ParticipantDto>,
}

/// `<user_id>` -> `user_id`; anything else (including `viewer~<user_id>`, handled
/// separately by `resolve_participants`) is `None`.
fn parse_user_id(raw: &str) -> Option<Uuid> {
    Uuid::parse_str(raw).ok()
}

/// Maps raw LiveKit identities to the member-only, deduplicated participant list a
/// response actually carries. `viewer~`-prefixed identities are the subscribe-only video
/// viewer the WebView opens alongside the native participant (see
/// `livekit::VIEWER_IDENTITY_PREFIX`/`crates/media`'s `is_viewer` roster filter) and are
/// never listed as participants, not even merged into their user's entry. Identities
/// that don't parse, or that parse to a user who isn't a member of this roda, are
/// silently dropped.
fn resolve_participants(
    identities: &[Identity],
    members: &HashMap<Uuid, (String, Option<String>)>,
) -> Vec<ParticipantDto> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for Identity(raw) in identities {
        if raw.starts_with(livekit::VIEWER_IDENTITY_PREFIX) {
            continue;
        }
        let Some(user_id) = parse_user_id(raw) else {
            continue;
        };
        if !seen.insert(user_id) {
            continue;
        }
        let Some((display_name, avatar_key)) = members.get(&user_id) else {
            continue;
        };
        out.push(ParticipantDto {
            user_id,
            display_name: display_name.clone(),
            avatar_key: avatar_key.clone(),
        });
    }
    out
}

fn members_map(
    members: Vec<chat_store::repo::rodas::Member>,
) -> HashMap<Uuid, (String, Option<String>)> {
    members
        .into_iter()
        .map(|m| (m.user_id, (m.display_name, m.avatar_key)))
        .collect()
}

async fn get_roda_presence(
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    Path(roda_id): Path<String>,
) -> Response {
    let roda_id = match parse_uuid(&roda_id) {
        Ok(id) => id,
        Err(resp) => return *resp,
    };
    if let Err(resp) = require_member(&state.pool, roda_id, user.user_id).await {
        return *resp;
    }

    let calls = match chat_store::repo::rodas::list_calls(&state.pool, roda_id).await {
        Ok(calls) => calls,
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    };
    let members = match chat_store::repo::rodas::list_members(&state.pool, roda_id).await {
        Ok(members) => members_map(members),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    };

    let mut calls_out = Vec::with_capacity(calls.len());
    for call in calls {
        let room = format!("call-{}", call.id);
        match state.presence.get(&room).await {
            Ok(identities) => calls_out.push(CallPresenceDto {
                call_id: call.id,
                participants: resolve_participants(&identities, &members),
            }),
            Err(_) => return error(StatusCode::BAD_GATEWAY, UNAVAILABLE_MESSAGE),
        }
    }

    Json(serde_json::json!({ "calls": calls_out })).into_response()
}

/// Fetches every room in `rooms` concurrently (capped at [`MAX_CONCURRENT_ROOMS]`),
/// through the shared cache. `Err` as soon as any room fails -- a partial aggregate
/// would present a failed roda as empty, which this must never do.
async fn fetch_many(
    state: &Arc<AppState>,
    rooms: Vec<String>,
) -> Result<HashMap<String, Vec<Identity>>, PresenceError> {
    let semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT_ROOMS));
    let mut set = tokio::task::JoinSet::new();
    for room in rooms {
        let state = Arc::clone(state);
        let semaphore = Arc::clone(&semaphore);
        set.spawn(async move {
            let _permit = semaphore
                .acquire_owned()
                .await
                .expect("semaphore is never closed");
            let result = state.presence.get(&room).await;
            (room, result)
        });
    }

    let mut results = HashMap::new();
    while let Some(joined) = set.join_next().await {
        let (room, result) = joined.expect("presence fetch task panicked");
        results.insert(room, result?);
    }
    Ok(results)
}

async fn get_presence_aggregate(State(state): State<Arc<AppState>>, user: AuthUser) -> Response {
    if !state
        .limiter
        .check(&user.user_id.to_string(), Rule::Presence)
    {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "muitas tentativas, tente novamente mais tarde",
        );
    }

    let rodas = match chat_store::repo::rodas::list_rodas(&state.pool, user.user_id).await {
        Ok(list) => list,
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
    };

    let mut members_by_roda = HashMap::with_capacity(rodas.len());
    let mut rooms = Vec::new();
    for roda in &rodas {
        let members = match chat_store::repo::rodas::list_members(&state.pool, roda.id).await {
            Ok(members) => members_map(members),
            Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "erro interno"),
        };
        for call in &roda.calls {
            rooms.push(format!("call-{}", call.id));
        }
        members_by_roda.insert(roda.id, members);
    }

    let results = match fetch_many(&state, rooms).await {
        Ok(results) => results,
        Err(_) => return error(StatusCode::BAD_GATEWAY, UNAVAILABLE_MESSAGE),
    };

    let mut out = serde_json::Map::with_capacity(rodas.len());
    for roda in rodas {
        let members = &members_by_roda[&roda.id];
        let mut calls_out = Vec::with_capacity(roda.calls.len());
        for call in &roda.calls {
            let room = format!("call-{}", call.id);
            let identities = results
                .get(&room)
                .expect("fetch_many returns a result for every requested room");
            calls_out.push(CallPresenceDto {
                call_id: call.id,
                participants: resolve_participants(identities, members),
            });
        }
        out.insert(
            roda.id.to_string(),
            serde_json::to_value(calls_out).expect("CallPresenceDto always serializes"),
        );
    }

    Json(serde_json::Value::Object(out)).into_response()
}

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/rodas/{roda_id}/presence", get(get_roda_presence))
        .route("/presence", get(get_presence_aggregate))
}
