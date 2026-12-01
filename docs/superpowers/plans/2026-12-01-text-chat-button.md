# Text Chat (enable the footer chat button) Implementation Plan

> **Superseded in part by `2026-12-01-accounts-and-rodas.md`:** only Task 2 (auth and sessions in chat-store) is still valid. Tasks 1 and 3–8 assume room-name channels and group-password registration, which the accounts-and-rodas plan replaces.

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn the disabled "Chat de texto (em breve)" button (bottom right of `RoomScreen`) into a working per-room persistent text chat with accounts, history and live delivery.

**Architecture:** Builds on `docs/superpowers/plans/2026-12-01-chat-postgres-schema-and-encryption.md` (crate `chat-store`: schema, AEAD, repos). A new `crates/chat-server` (axum) exposes auth + message REST and a WebSocket, behind Caddy at `/chat/*`. The UI talks to it directly with `fetch`/`WebSocket` from `ui/src/lib/chat.svelte.ts` (same code in Tauri webview and PWA; the CSP already allows `http(s):`/`ws(s):`). Each LiveKit room name maps to one `channels` row of type `text_channel`.

**Tech Stack:** Rust (axum 0.8, sqlx, `argon2`, `jsonwebtoken` 11 as in token-server, `sha2`), Svelte 5 runes + vitest + Testing Library.

**Spec:** the DDL/encryption spec embedded in the earlier plan above, plus the user's request "implementar o botão de chat de texto … de acordo com as especificações do plano".

**Prerequisite:** Tasks 1–6 of the chat-store plan are merged (`Keyring`, `crypto`, `repo::users`, `repo::messages`, `RepoError`, `tests/common::test_pool`).

## Global Constraints

- Passwords: Argon2id (`argon2` crate defaults); refresh token = 32 random bytes Base64url, stored only as SHA-256 in `user_sessions.refresh_token_hash`.
- Access token: JWT HS256 signed with `CHAT_JWT_SECRET`, TTL 15 min, claims `{sub: user_id, sid: session_id, exp}`. Refresh token TTL 30 days, rotated on every `/refresh`; reuse of a rotated token revokes the session.
- Registration requires the group password (`ACCESS_PASSWORD`, same value token-server uses; empty = open, dev only). Login/register failures rate-limited like token-server (`MAX_FAILURES` 10 per 15 min per IP).
- Message content max 4000 chars (chars, after trim); empty content is rejected. Room name max 64 chars (same as `/token`). Attachments and replies are out of scope (columns stay unused).
- Env: `DATABASE_URL`, `CHAT_JWT_SECRET`, `APP_DATA_KEY_V1`, `APP_HMAC_KEY`, `ACCESS_PASSWORD`, `CHAT_SERVER_BIND` (default `127.0.0.1:7891`).
- UI copy in Portuguese, matching existing components; every interactive element keyboard-reachable with an `aria-label`; follow existing `$state` store pattern (`RoomStore`) and CSS variables (`--color-placa`, `--color-trilho`, `--color-nevoa`, accent `#ff2e6e`).
- Postgres tests use `TEST_DATABASE_URL` and skip when unset.

## Review Focus

- Wrong password, unknown email and registered-email must be indistinguishable on login (same 401 body); no account-enumeration on register beyond "email já em uso".
- Non-member / unauthenticated WebSocket or history request must get 401/403, never another room's messages.
- Expired access token during an open WebSocket: connection closes with a code the UI treats as "refresh and reconnect", not an error toast.
- Message sent while the socket is reconnecting: shown as pending and retried or marked failed, never silently lost or duplicated.
- Very long / emoji / multi-line / HTML content renders as text (no `{@html}`), keeps newlines, and is counted in chars not bytes.

---

### Task 1: Channel and membership repository (chat-store)

**Files:**
- Create: `crates/chat-store/migrations/0002_room_channels.sql`, `crates/chat-store/src/repo/channels.rs`
- Test: `crates/chat-store/tests/channels.rs`

**Interfaces:**
- Produces:
  - Migration: `CREATE UNIQUE INDEX idx_channels_room_name ON channels (name) WHERE type = 'text_channel';`
  - `pub struct Channel { pub id: Uuid, pub name: String }`
  - `pub async fn ensure_room_channel(pool: &PgPool, room: &str) -> Result<Channel, RepoError>` (idempotent `INSERT … ON CONFLICT`, UUIDv7)
  - `pub async fn join_channel(pool, channel_id: Uuid, user_id: Uuid) -> Result<(), RepoError>` (idempotent)
  - `pub async fn is_member(pool, channel_id: Uuid, user_id: Uuid) -> Result<bool, RepoError>`
  - `pub async fn mark_read(pool, channel_id: Uuid, user_id: Uuid, message_id: Uuid) -> Result<(), RepoError>` (never moves backwards)
  - `pub async fn unread_count(pool, channel_id: Uuid, user_id: Uuid) -> Result<i64, RepoError>`

- [ ] **Step 1: Failing tests:** `ensure_room_channel_is_idempotent` (two calls → same id, one row); `join_is_idempotent_and_is_member_true`; `non_member_is_not_member`; `unread_counts_messages_after_last_read` (3 messages, mark_read second → 1); `mark_read_does_not_go_backwards`.
- [ ] **Step 2:** `cargo test -p chat-store --test channels` → FAIL.
- [ ] **Step 3:** Implement; unread = messages with `id > last_read_message_id` (UUIDv7 ordering), not deleted, not sent by the user.
- [ ] **Step 4:** → PASS.
- [ ] **Step 5: Commit** `feat(chat-store): room channels, membership and unread count`

### Task 2: Auth and sessions (chat-store)

**Files:**
- Create: `crates/chat-store/src/auth.rs`, `crates/chat-store/src/repo/sessions.rs`
- Modify: `crates/chat-store/Cargo.toml` (`argon2`, `sha2`, `base64`)
- Test: `crates/chat-store/tests/auth.rs`

**Interfaces:**
- Consumes: `repo::users::{create_user, find_by_email, NewUser, User}`.
- Produces:
  - `pub fn hash_password(pw: &str) -> String`, `pub fn verify_password(pw: &str, hash: &str) -> bool`
  - `pub async fn register(pool, keyring, username: &str, email: &str, password: &str) -> Result<User, AuthError>` (username 3–32 chars `[A-Za-z0-9_.-]`, password ≥ 8 chars, email contains `@`)
  - `pub async fn login(pool, keyring, email: &str, password: &str) -> Result<User, AuthError>` (verifies a dummy hash when the user does not exist, to equalize timing)
  - `pub struct NewSession { pub session_id: Uuid, pub refresh_token: String }`
  - `pub async fn create_session(pool, user_id: Uuid, user_agent: Option<&str>, ip: Option<IpAddr>) -> Result<NewSession, RepoError>`
  - `pub async fn rotate_session(pool, session_id: Uuid, presented_refresh: &str) -> Result<NewSession, AuthError>` (wrong token for a live session → revoke session, `AuthError::Reuse`)
  - `pub async fn session_is_active(pool, session_id: Uuid) -> Result<bool, RepoError>`; `pub async fn revoke_session(pool, session_id: Uuid) -> Result<(), RepoError>`
  - `AuthError { InvalidCredentials, Invalid(String), DuplicateEmail, DuplicateUsername, Expired, Reuse, Repo(RepoError) }`

- [ ] **Step 1: Failing tests:** `register_then_login`; `login_wrong_password_and_unknown_email_same_error` (both `InvalidCredentials`); `register_validates_username_password_email`; `suspended_user_cannot_login`; `rotate_returns_new_token_and_old_one_is_rejected_as_reuse`; `reuse_revokes_session` (`session_is_active` false after); `expired_session_rejected`; `refresh_token_not_stored_in_plaintext` (raw column ≠ token bytes).
- [ ] **Step 2:** `cargo test -p chat-store --test auth` → FAIL.
- [ ] **Step 3:** Implement; compare hashes with constant-time equality.
- [ ] **Step 4:** → PASS.
- [ ] **Step 5: Commit** `feat(chat-store): argon2id auth and refresh-token sessions`

### Task 3: chat-server — config, JWT, auth endpoints

**Files:**
- Create: `crates/chat-server/Cargo.toml`, `src/lib.rs`, `src/main.rs`, `src/config.rs`, `src/jwt.rs`, `src/auth_routes.rs`
- Test: `crates/chat-server/tests/auth_http.rs`

**Interfaces:**
- Consumes: Task 2 functions, `Keyring`. Mirrors `token-server` layout (`Config::from_lookup`, `build_app`, redacted `Debug`).
- Produces:
  - `pub struct Config { database_url, jwt_secret, bind: SocketAddr, access_password: Option<String> }`, `Config::from_lookup(impl Fn(&str)->Option<String>) -> Result<Config, ConfigError>`
  - `pub struct AppState { pool: PgPool, keyring: Keyring, config: Config, hub: Hub }` (`Hub` defined in Task 5; a stub struct until then)
  - `pub fn build_app(state: AppState) -> Router`
  - `jwt::issue(secret, user_id, session_id) -> String`, `jwt::verify(secret, token) -> Result<Claims, JwtError>`, extractor `AuthUser { user_id: Uuid, session_id: Uuid }` that also checks `session_is_active`
  - Routes: `POST /chat/auth/register {username,email,password,groupPassword}` and `/chat/auth/login {email,password}` → `200 {accessToken, refreshToken, user:{id,username,displayName}}`; `POST /chat/auth/refresh {sessionId, refreshToken}` → same shape minus user; `POST /chat/auth/logout` (Bearer) → 204; `GET /chat/health`.
  - Status mapping: bad input 400; bad credentials / bad group password 401 `{"error":"credenciais inválidas"}`; duplicate 409; rate limited 429.

- [ ] **Step 1: Failing tests** (tower `oneshot` against `build_app`, real pool via `test_pool`): `register_requires_group_password`; `register_login_refresh_logout_flow`; `login_failures_return_identical_body`; `eleventh_failure_is_429`; `expired_jwt_is_401`; `revoked_session_token_is_401`; `config_requires_jwt_secret_and_keys`.
- [ ] **Step 2:** `cargo test -p chat-server --test auth_http` → FAIL.
- [ ] **Step 3:** Implement; reuse the failure-window limiter approach from `token-server/src/lib.rs` (copy the small struct; do not couple crates).
- [ ] **Step 4:** → PASS.
- [ ] **Step 5: Commit** `feat(chat-server): auth endpoints and JWT`

### Task 4: chat-server — rooms and message endpoints

**Files:**
- Create: `crates/chat-server/src/room_routes.rs`
- Modify: `crates/chat-server/src/lib.rs` (mount routes)
- Test: `crates/chat-server/tests/messages_http.rs`

**Interfaces:**
- Consumes: `AuthUser`, `repo::channels`, `repo::messages`.
- Produces (all Bearer-authenticated):
  - `POST /chat/rooms/{room}/join` → `200 {channelId, unread}` (validates room name, `ensure_room_channel` + `join_channel`; any registered user may join, since registration is already gated by the group password)
  - `GET /chat/rooms/{room}/messages?before=<uuid>&limit=<1..100, default 50>` → `200 [{id, senderId, senderName, content, createdAt, editedAt}]` newest first; `403` if not a member
  - `POST /chat/rooms/{room}/messages {content}` → `201` message JSON; trims; 400 on empty or > 4000 chars; 403 if not member
  - `PATCH /chat/messages/{id} {content}` (own only) and `DELETE /chat/messages/{id}` (own only) → 200/204; `404` otherwise
  - `POST /chat/rooms/{room}/read {messageId}` → 204
  - `senderName` comes from `user_profiles.display_name` (join in query; add `repo::messages::list_with_senders` if needed).

- [ ] **Step 1: Failing tests:** `unauthenticated_is_401`; `non_member_gets_403_on_history_and_send`; `send_then_history_roundtrip_with_cursor`; `content_validation` (empty/whitespace → 400, 4000 chars OK, 4001 → 400, 4000 emoji ok because chars); `edit_and_delete_only_by_author`; `room_name_over_64_chars_is_400`; `join_returns_unread_count`.
- [ ] **Step 2:** `cargo test -p chat-server --test messages_http` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** → PASS.
- [ ] **Step 5: Commit** `feat(chat-server): room join, history and message endpoints`

### Task 5: chat-server — WebSocket fan-out

**Files:**
- Create: `crates/chat-server/src/hub.rs`, `crates/chat-server/src/ws.rs`
- Modify: `lib.rs`, `room_routes.rs` (publish after send/edit/delete)
- Test: `crates/chat-server/tests/ws.rs` (use `tokio-tungstenite` dev-dependency against a bound ephemeral port)

**Interfaces:**
- Produces:
  - `pub struct Hub` (`Clone`; `DashMap`-free: `Mutex<HashMap<Uuid, broadcast::Sender<Event>>>`), `Hub::subscribe(channel_id) -> broadcast::Receiver<Event>`, `Hub::publish(channel_id, Event)`
  - `#[derive(Serialize, Clone)] #[serde(tag = "type", rename_all = "camelCase")] enum Event { Message{..same fields as REST..}, Edited{..}, Deleted{id: Uuid} }`
  - `GET /chat/ws?room=<name>&token=<access jwt>` (token in query because browsers cannot set WS headers): validates JWT + membership before upgrade (401/403 otherwise); streams `Event` JSON text frames; closes with code `4001` (reason `token_expired`) when the JWT `exp` passes; ignores client frames except ping.

- [ ] **Step 1: Failing tests:** `ws_rejects_without_token_and_for_non_member`; `second_client_receives_message_posted_via_rest`; `events_are_not_delivered_across_rooms`; `edit_and_delete_events_delivered`; `connection_closes_4001_after_expiry` (JWT with 2 s TTL built via `jwt::issue_with_ttl` test helper).
- [ ] **Step 2:** `cargo test -p chat-server --test ws` → FAIL.
- [ ] **Step 3:** Implement; lagged receivers send `{"type":"resync"}` so the UI refetches history.
- [ ] **Step 4:** → PASS.
- [ ] **Step 5: Commit** `feat(chat-server): websocket fan-out per room`

### Task 6: Deploy wiring and contract

**Files:**
- Create: `crates/chat-server/Dockerfile` (copy `token-server/Dockerfile` pattern)
- Modify: `deploy/docker-compose.yml` (add `postgres:16` with volume + `chat-server` service, `network_mode: host`, bind `127.0.0.1:7891`), `deploy/Caddyfile` (`handle /chat/*` → `127.0.0.1:7891`, including WebSocket), `deploy/.env.example` (`POSTGRES_PASSWORD`, `CHAT_JWT_SECRET`, `APP_DATA_KEY_V1`, `APP_HMAC_KEY`), `.github/workflows/deploy.yml` (build/push chat-server image like token-server), `CONTRACT.md` (replace "sem chat"; document endpoints and WS events), `PRIVACY.md`, `deploy/README.md` (backup note: DB backup is useless without the keys; keep keys separately)
- [ ] **Step 1:** Make the edits; compose must fail fast (`:?`) when any secret is unset.
- [ ] **Step 2:** `docker compose -f deploy/docker-compose.yml config` with a filled `.env` → exits 0; without secrets → error naming the variable.
- [ ] **Step 3: Commit** `chore(deploy): chat-server, postgres and caddy route`

### Task 7: UI chat client store

**Files:**
- Create: `ui/src/lib/chat.svelte.ts`, `ui/src/lib/chatApi.ts`
- Modify: `ui/src/lib/servidor.ts` (add `chatBase(serverUrl): string` → `https://host/chat` using the same ws→http rule as `tokenEndpoint`), `ui/src/lib/types.ts` (chat types)
- Test: `ui/src/lib/chat.svelte.test.ts`, `ui/src/lib/servidor.test.ts` (extend)

**Interfaces:**
- Produces:
  - Types `ChatMessage { id; senderId; senderName; content; createdAt; editedAt?; status?: 'pending'|'failed' }`, `ChatUser { id; username; displayName }`
  - `chatApi.ts`: `createChatApi(base: string, fetchImpl = fetch, wsImpl = WebSocket)` with `register/login/refresh/logout/join/history/send/edit/remove/markRead/openSocket(room, token, onEvent, onClose)`
  - `class ChatStore` (runes): `user: ChatUser|null`, `messages: ChatMessage[]` (chronological), `unread: number`, `open: boolean`, `status: 'signedOut'|'loading'|'ready'|'offline'`, `error: string|null`; methods `signIn(email,password)`, `signUp(username,email,password,groupPassword)`, `signOut()`, `enterRoom(room)`, `leaveRoom()`, `send(text)`, `loadOlder()`, `setOpen(open)` (opening zeroes `unread` and calls `markRead`).
  - Tokens persisted in `localStorage` under `sheeshcord:chat` (refresh token + sessionId only; access token in memory); on `401`, one transparent `refresh` then retry; on WS close `4001` refresh and reconnect; other closes reconnect with backoff 1 s→15 s and refetch history on reopen.

- [ ] **Step 1: Failing tests** (fake `fetch` + fake `WebSocket`): `signIn_stores_refresh_not_access_token`; `enterRoom_loads_history_chronologically`; `incoming_message_when_closed_increments_unread`; `opening_resets_unread_and_marks_read`; `send_shows_pending_then_confirmed_without_duplicate_when_ws_echo_arrives`; `send_failure_marks_failed`; `401_triggers_single_refresh_then_retry`; `close_4001_refreshes_and_reconnects`; `chatBase` maps `wss://x`→`https://x/chat`, `localhost:7881`→`http://localhost:7881/chat`.
- [ ] **Step 2:** `pnpm -C ui test -- chat servidor` → FAIL.
- [ ] **Step 3:** Implement; de-duplicate by message `id` (REST response and WS echo).
- [ ] **Step 4:** → PASS.
- [ ] **Step 5: Commit** `feat(ui): chat store and api client`

### Task 8: UI chat panel and enabled button

**Files:**
- Create: `ui/src/components/ChatPanel.svelte`, `ui/src/components/ChatAuth.svelte`
- Modify: `ui/src/components/RoomScreen.svelte` (replace the disabled button at lines ~79-87 and its `.chat`/`.chat::after`/`cursor: not-allowed` CSS; create `ChatStore` for the session and call `enterRoom(store.roomName)` when the room changes, `leaveRoom()` on leave), `ui/src/components/RoomScreen.test.ts` (replace the test at lines 105-109)
- Test: `ui/src/components/ChatPanel.test.ts`, `ui/src/components/ChatAuth.test.ts`

**Interfaces:**
- Consumes: `ChatStore` (Task 7), `Icon name="chat"`, `Dialog.svelte` conventions.
- Produces: `ChatPanel` props `{ chat: ChatStore }`; `ChatAuth` props `{ chat: ChatStore }` (login/register toggle; register shows the group-password field).
- Behavior: button `aria-label="Abrir chat de texto"` (`"Fechar chat de texto"` when open), `aria-expanded`, **enabled**; unread shows the accent dot/number badge (replaces the always-on dot; hidden at 0); panel slides over the right edge above the footer (does not resize the `Palco`), `Esc` closes, focus moves to the input on open and returns to the button on close; shortcut `Ctrl+Shift+C` toggles. Messages: own right-aligned, others show `senderName`; text rendered with `{content}` (never `{@html}`) and `white-space: pre-wrap`; `Enter` sends, `Shift+Enter` newline; counter shown from 3800 chars; `aria-live="polite"` log; failed message shows "Falhou · tentar de novo". When `status==='signedOut'` the panel shows `ChatAuth`; when `offline` shows "Chat indisponível" with retry.

- [ ] **Step 1: Failing tests:** in `RoomScreen.test.ts`: `chat_button_is_enabled_and_toggles_panel` (role button name "Abrir chat de texto", not `aria-disabled`; click → dialog/region "Chat de texto" visible; Esc closes); `unread_badge_shows_count_when_closed`. In `ChatPanel.test.ts`: `enter_sends_and_shift_enter_adds_newline`; `renders_html_as_text` (`<img src=x onerror=…>` appears literally, no `img` element); `own_vs_other_messages`; `failed_message_retry`; `shows_auth_when_signed_out`. In `ChatAuth.test.ts`: `register_requires_group_password_field`; `shows_server_error_in_alert`.
- [ ] **Step 2:** `pnpm -C ui test -- Chat RoomScreen` → FAIL.
- [ ] **Step 3:** Implement components per the behavior block; reuse CSS variables; `ChatStore` is built with `createChatApi(chatBase(store.serverUrl))`; in the mock backend (`kind==='mock'`) inject a fake api so `pnpm dev` works offline.
- [ ] **Step 4:** `pnpm -C ui test` and `pnpm -C ui lint` and `pnpm -C ui check` (existing scripts; confirm names in `ui/package.json`) → all PASS.
- [ ] **Step 5:** Extend `ui/e2e/app.spec.ts` with: open chat, sign up against the mock api, send a message, see it in the log (`pnpm -C ui e2e`) → PASS.
- [ ] **Step 6: Commit** `feat(ui): enable text chat button with panel`

## Self-Review

- Spec coverage: encrypted columns/AAD/rotation come from the earlier plan and are used unchanged by Tasks 4–5; button enabled (T8); history, live delivery, unread (T1, T4, T5, T7, T8); accounts/sessions tables used (T2, T3); OAuth table unused (out of scope).
- Types: `Channel`, `AuthUser`, `Event`, `ChatMessage` field names match between REST (T4), WS (T5) and UI (T7). `RepoError` reused; `AuthError` wraps it.
- Review Focus lines each map to tests: T3 (identical login body), T4/T5 (403/401), T5 + T7 (4001), T7 (pending/duplicate), T8 (text rendering) and T4 (chars not bytes).
- Risks to confirm when executing: sqlx and `argon2` ARM64 build on the Oracle host; CSP already permits the chat URL (`connect-src … http: https: ws: wss:`).
