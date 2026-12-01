# Accounts and Rodas (communities with voice + text) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Remove the shared room password / free-text name login entirely. Users create an account and sign in, create a **roda** (community/group) that starts with one text chat and one voice call (more voice calls can be added later, and adding a call never creates a text chat), and invite others by username or by link.

**Architecture:** One backend service `crates/server` (axum) replaces `crates/token-server`: auth, rodas, invites, messages, WebSocket and the LiveKit `/token` endpoint (now requiring a Bearer access token and roda membership). Persistence and encryption come from `crates/chat-store`. The desktop/PWA UI signs in, lists rodas, and joining one of a roda's voice calls connects the LiveKit room `call-<call_id>` and opens that roda's chat. Voice calls (`roda_calls`) and the text channel (`channels`) are independent entities: a roda has one text channel for now and N calls, and creating a call never touches `channels`. The Rust media/Tauri layer stops sending name/password and sends the access token instead.

**Tech Stack:** Rust (axum 0.8, sqlx, argon2, jsonwebtoken 11, livekit token code moved from token-server), Svelte 5 runes, vitest, Playwright, Tauri 2.

**Spec:** the user's request ("remova a logica de login atual por completo … criar a conta e fazer login, criar uma roda … convidar outros usuarios por nome ou link") + the DDL/encryption spec embedded in `2026-12-01-chat-postgres-schema-and-encryption.md`.

## Relationship to the other plans

- `2026-12-01-chat-postgres-schema-and-encryption.md` Tasks 1–6 (chat-store base, crypto, users, messages, rotation): **keep as is** (prerequisite).
- `2026-12-01-text-chat-button.md`: keep its **Task 2** (argon2 auth + sessions in chat-store). Its Tasks 1, 3, 4, 5, 6, 7, 8 are **superseded** by this plan (room-name channels, group-password registration and the single-room UI no longer apply). Its chat store/panel behavior (pending/failed sends, 4001 reconnect, `{content}` rendering, unread badge, Esc/focus rules, Ctrl+Shift+C) is reused in Task 9 here.
- Prerequisite order: chat-store plan T1–T6 → text-chat plan T2 → this plan.

## Global Constraints

- No shared password anywhere: `ACCESS_PASSWORD`, `password` fields/params, "senha do grupo" copy and the 10-wrong-passwords limiter in token-server are deleted. Final check: `grep -rniE "access_password|password" crates src-tauri ui/src deploy CONTRACT.md` only matches account-password code (`argon2`, `AuthScreen`, `hash_password`).
- Account: email (encrypted + blind index, from chat-store), `username` 3–32 chars `[A-Za-z0-9_.-]` unique case-insensitive (the invite handle), password ≥ 8 chars (Argon2id). `display_name` defaults to `username`.
- Tokens: access JWT HS256 15 min `{sub, sid, exp}`; refresh 30 days, rotated, reuse revokes session (as in text-chat plan T2). LiveKit token TTL stays 6 h.
- Roda: name 1–64 chars (trimmed); creator is `owner`; created with exactly one text channel and one default voice call named `Geral`. Voice call: name 1–64 chars, LiveKit room `call-<call_id>`; only the owner adds/removes calls; the last remaining call cannot be removed (409); calls are independent of text channels (adding one creates no channel). Any member may invite; only the owner may delete the roda; any member may leave; the owner cannot leave without deleting (409).
- Invite link: `https://chat.microbates.com/#/convite/<code>`; code = 10 chars Crockford base32 from CSPRNG; expires in 7 days by default, max uses unlimited by default, revocable by its creator or the owner. Invite by username = exact case-insensitive match, creates a pending invitation the target accepts or declines.
- Rate limits (per IP, in-memory like token-server): login/register failures 10 per 15 min; register 5 per hour; username lookup 30 per minute. Over limit → 429.
- Messages: max 4000 chars, text only, rendered with `{content}` (never `{@html}`); attachments/replies out of scope.
- Profile: `display_name` 1–64 chars (trimmed, counted in chars); `accent_color` NULL (= automatic, derived from the avatar blob by the existing `destaqueDe(corDoBlob(...))`) or `#rrggbb`; avatar photo optional, replaces the geometric blob when set and removed by `DELETE /me/avatar`; the photo is shown everywhere that person appears (home cards, dropdown, peek, member list, call), never in chat bubbles.
- Avatar upload: `image/png|jpeg|webp` detected by magic bytes (never by the client's Content-Type), body ≤ 2 MiB, decoded dimensions ≤ 4096×4096, always **decoded and re-encoded** to a 256×256 WebP (strips EXIF/polyglots), stored under `AVATAR_DIR` (default `/data/avatars`) with an unguessable file key kept in `user_profiles.avatar_url`; served only through an authenticated endpoint to users who share a roda with the owner. Photos are visible to roda mates everywhere (user decision: not only inside calls); people without a photo show the geometric blob. Presence and member payloads carry `avatarKey` (the stored file key or null) so clients fetch `GET /users/{id}/avatar?v=<avatarKey>` and refresh when it changes.
- Presence/peek: the server reads who is in each call from LiveKit's RoomService `ListParticipants` (server-side admin token, never exposed). Peeking never calls `/token`, never joins LiveKit, and therefore the people in the call cannot see that someone is peeking. Only members of the roda may read its presence; presence returns user ids, display names and `avatarKey` only (no speaking state).
- Env: `DATABASE_URL`, `JWT_SECRET`, `APP_DATA_KEY_V1`, `APP_HMAC_KEY`, `LIVEKIT_API_KEY`, `LIVEKIT_API_SECRET`, `LIVEKIT_URL`, `LIVEKIT_API_URL` (HTTP base for RoomService; default derived from `LIVEKIT_URL` by `wss→https`, `ws→http`), `AVATAR_DIR`, `SERVER_BIND` (default `127.0.0.1:7890`, same port Caddy already targets).
- UI copy in Portuguese; accessibility rules and CSS variables as in the existing components. Postgres tests use `TEST_DATABASE_URL` and skip when unset.

## Decisions the request leaves open (change them now if you disagree)

- A roda's voice calls replace the hard-coded `SALAS` "Call 1/2/3"; the in-call selector (`SeletorSala`) lists the current roda's calls and lets the owner add one. Switching call keeps the same roda chat open.
- Home is a split screen (approved mockup `festa-b-dividida-v4`): left = profile (avatar, display name, pencil that opens a popover with change/remove photo, display name, accent color and "Configurações completas"); right = one card per roda with a **peek** (eye) button and a **chat** (bubble) button, plus "Criar roda" and "Entrar com convite". Hovering a card slides the avatar toward it (translate only; respects `prefers-reduced-motion`).
- Clicking a card (not its buttons; Enter/Space on it) joins the roda's call directly when it has **one** call; when it has **more than one** it opens a dropdown listing each call with the avatars of who is in it, and picking one joins it. Peek opens a read-only view of the roda's calls and who is in them; chat opens the roda's text chat and allows sending, both **without joining voice**. Chat is per roda, not per call.
- A call keeps running while the user is on home, peeking or reading another roda's chat: home shows a "Em call: <roda> · <call> — Voltar / Sair" bar. Joining a call from another card while already in a call leaves the current one first (LiveKit is one room at a time) — my call, change if you disagree.
- Home window size 960×620 (min 720×520), below 720 px width the two halves stack (profile on top).
- The draft's key icon and top-right gear are dropped (user: the key does not exist; settings live in the pencil popover).
- "Speaking glow" in the mockup only applies inside a call; `ListParticipants` has no speaking flag, so cards and peek show no glow.
- Desktop has no deep-link handler yet: desktop users paste the invite link or code in "Entrar com convite"; the PWA reads the `#/convite/<code>` hash.
- Email verification (`email_verified_at`), password reset, OAuth, kicking members, admin role and multiple channels per roda are out of scope.
- Open registration (no group password) means anyone who finds the server can create accounts; mitigated only by the rate limits above.

## Review Focus

- Existing client config: a stored `sheeshcord:entrada` (old name/password) and an old app version calling `/token` without a Bearer must fail cleanly (401 with a message to update/sign in), never crash or silently join.
- A user removed from / leaving a roda while connected must stop receiving its WS events and must be refused a new LiveKit token and history (403), though an already-issued LiveKit token lives until its TTL.
- Invite link used twice by the same user, expired, revoked, exhausted or for a deleted roda: each gives a distinct clear error (409 already member, 410 expired/revoked/exhausted/deleted), and a join never creates a duplicate member row under concurrent requests.
- Inviting yourself, an existing member, a nonexistent username, or the same user twice (pending already) must not create junk rows (409/404 with explicit messages).
- Adding or removing a voice call must never create/delete a text channel or lose chat history; removing a call someone is in must disconnect them gracefully to another call (UI falls back to the first remaining call), and the last call cannot be removed.
- Avatar upload abuse: a renamed `.exe`/SVG/HTML, a PNG with a payload after IEND, a 2 MiB+ body, a decompression bomb (tiny file, huge dimensions) and a truncated image must all be rejected (415/413/400) or neutralized by re-encoding; the stored file is never served with the client's type.
- Peeking leaks nothing: a non-member gets 403 (404 for a deleted roda); peek and home presence never request a LiveKit token, never join, and never expose emails or users of other rodas; polling stops when the view closes.
- Chat without a call: sending from home while the token is near expiry refreshes silently; a user who left/was removed while the chat view is open gets it closed with the "Esta roda foi excluída."/"Você saiu" notice; the call in progress is not dropped by opening/closing chat or peek.
- Profile edits: empty/65-char display name, invalid accent hex, uploading while offline and removing a photo that is already gone must give clear errors and leave the previous profile intact (no half-updated avatar).
- Access token expiring mid-call or mid-WebSocket: UI refreshes silently; failing refresh (revoked session) returns the user to the sign-in screen without leaving a ghost call open.

---

### Task 1: Roda schema and repository (chat-store)

**Files:**
- Create: `crates/chat-store/migrations/0002_rodas.sql`, `crates/chat-store/src/repo/rodas.rs`
- Modify: `crates/chat-store/src/repo/mod.rs`
- Test: `crates/chat-store/tests/rodas.rs`

**Interfaces:**
- Produces migration: `rodas(id uuid pk, name varchar(64) not null, owner_id uuid not null references users(id), channel_id uuid not null references channels(id), created_at, deleted_at)`; `roda_members(roda_id references rodas on delete cascade, user_id references users on delete cascade, role varchar(20) not null default 'member', joined_at, primary key (roda_id, user_id))` with index on `user_id`; `roda_calls(id uuid pk, roda_id uuid not null references rodas on delete cascade, name varchar(64) not null, position int not null, created_at, deleted_at)` with a unique partial index on `(roda_id, lower(name)) where deleted_at is null` (no link to `channels`); `roda_invites(id uuid pk, roda_id, code varchar(10) unique not null, created_by, created_at, expires_at timestamptz, max_uses int, uses int not null default 0, revoked_at)`; `roda_invitations(id uuid pk, roda_id, invitee_id, invited_by, created_at, responded_at, status varchar(10) not null default 'pending')` with a unique partial index on `(roda_id, invitee_id) where status = 'pending'`.
- Produces repo (all `async fn(pool: &PgPool, …) -> Result<_, RepoError>`):
  - `pub struct Call { id, roda_id, name, position: i32 }`; `pub struct Roda { id, name, owner_id, channel_id, member_count: i64, role: String /* of the caller */, calls: Vec<Call> /* ordered by position */ }`
  - `create_roda(pool, owner: Uuid, name: &str) -> Roda` (one tx: channel `type='text_channel'`, roda, default call `Geral` at position 0, owner member with role `owner`, `channel_members` row)
  - `add_call(pool, roda: Uuid, by: Uuid, name: &str) -> Call` (owner only else `Forbidden`; `DuplicateCallName`; appends at `max(position)+1`; touches no `channels` row); `remove_call(pool, call: Uuid, by: Uuid) -> Result<Uuid /* roda id */, RepoError>` (owner only; `LastCall` when it is the only live call; soft delete); `get_call(pool, call: Uuid) -> Option<Call>`
  - `list_rodas(pool, user: Uuid) -> Vec<Roda>`; `get_member_role(pool, roda: Uuid, user: Uuid) -> Option<String>`
  - `add_member(pool, roda: Uuid, user: Uuid) -> bool` (idempotent; also inserts `channel_members`; returns false when already member)
  - `leave_roda(pool, roda, user) -> Result<(), RepoError>` (`RepoError::OwnerCannotLeave`); `delete_roda(pool, roda, by: Uuid) -> Result<(), RepoError>` (owner only else `Forbidden`; soft delete)
  - `create_invite_link(pool, roda, by: Uuid, ttl: Duration, max_uses: Option<i32>) -> InviteLink { code, expires_at }`; `preview_invite(pool, code) -> InvitePreview { roda_name, member_count }` or `InviteError::{NotFound, Expired, Revoked, Exhausted, RodaDeleted}`; `redeem_invite(pool, code, user) -> Result<Roda, InviteError>` (`AlreadyMember`; locks the invite row `FOR UPDATE`, increments `uses` only when a member row was actually added); `revoke_invite(pool, code, by)`
  - `invite_user(pool, roda, by: Uuid, username: &str) -> Result<Invitation, InviteError>` (`UserNotFound`, `AlreadyMember`, `AlreadyInvited`, `SelfInvite`); `list_invitations(pool, user) -> Vec<Invitation { id, roda_id, roda_name, invited_by_name }>`; `respond_invitation(pool, id, user, accept: bool) -> Result<Option<Roda>, InviteError>`
  - Reuse `repo::channels`-style `mark_read`/`unread_count` from the earlier plan's Task 1 semantics, implemented here keyed by `channel_id` and exposed as `mark_read(pool, channel, user, message)` / `unread_count(pool, channel, user)` (the earlier `repo::channels` module is not built).

- [ ] **Step 1: Failing tests:** `create_roda_makes_owner_member_channel_and_default_call`; `add_call_creates_no_channel_and_keeps_order` (count of `channels` rows unchanged); `add_call_owner_only_and_unique_name_case_insensitive`; `remove_call_soft_deletes_but_last_call_is_refused`; `removing_call_keeps_chat_messages`; `list_rodas_only_mine_with_member_count`; `redeem_valid_link_adds_member_and_counts_use`; `redeem_twice_is_already_member_and_does_not_burn_a_use`; `concurrent_redeems_of_max_uses_1_admit_exactly_one` (two tasks, `tokio::join!`); `expired_revoked_exhausted_and_deleted_roda_links_have_distinct_errors`; `invite_by_username_is_case_insensitive_and_rejects_self_member_duplicate_unknown`; `accept_invitation_adds_member_decline_does_not`; `owner_cannot_leave_but_member_can`; `only_owner_deletes_and_deleted_roda_hidden_from_list`; `unread_counts_after_last_read_and_never_moves_backwards`.
- [ ] **Step 2:** `cargo test -p chat-store --test rodas` → FAIL.
- [ ] **Step 3:** Implement; invite code from `rand` CSPRNG → Crockford base32, 10 chars; UUIDv7 ids; add the new `RepoError`/`InviteError` variants.
- [ ] **Step 4:** → PASS.
- [ ] **Step 5: Commit** `feat(chat-store): rodas, members, invites and invitations`

### Task 2: server crate skeleton, config, JWT, auth endpoints (replaces token-server)

**Files:**
- Create: `crates/server/{Cargo.toml,src/lib.rs,src/main.rs,src/config.rs,src/jwt.rs,src/limiter.rs,src/auth_routes.rs,src/livekit.rs}`, `crates/server/Dockerfile`
- Move: `crates/token-server/src/token.rs` → `crates/server/src/livekit.rs` (keep `Claims`, `VideoGrant`, signing and tests)
- Delete: `crates/token-server/` (after the move)
- Test: `crates/server/tests/auth_http.rs`

**Interfaces:**
- Consumes: text-chat plan Task 2 (`register`, `login`, `create_session`, `rotate_session`, `revoke_session`, `session_is_active`, `AuthError`), `Keyring`.
- Produces: `Config { database_url, jwt_secret, livekit_api_key, livekit_api_secret, livekit_url, bind }` + `Config::from_lookup`; `AppState { pool, keyring, config, hub: Hub, limiter: Limiter }` (`Hub` stubbed until Task 5); `pub fn build_app(state: AppState) -> Router`; `Limiter::check(key: &str, rule: Rule) -> bool`; `AuthUser { user_id, session_id }` extractor (Bearer JWT + `session_is_active`); same route/response shapes as text-chat plan Task 3 **without** `groupPassword`: `POST /auth/register {username,email,password}`, `/auth/login`, `/auth/refresh`, `/auth/logout`, `GET /me` → `{id, username, displayName, accentColor: string|null, hasAvatar: boolean}` (profile fields come from `user_profiles`; Task 4A adds editing), `GET /health`.
- Paths have no `/chat` prefix any more; Caddy routes by path list (Task 10).

- [ ] **Step 1: Failing tests:** `register_login_refresh_logout_flow`; `register_has_no_group_password_requirement`; `login_failures_identical_body`; `eleventh_login_failure_and_sixth_register_in_an_hour_are_429`; `expired_or_revoked_jwt_is_401`; `config_requires_jwt_secret_keys_and_livekit_vars`; the moved livekit token unit tests still pass.
- [ ] **Step 2:** `cargo test -p server` → FAIL.
- [ ] **Step 3:** Implement (`git mv` the token code first so history follows); delete `ACCESS_PASSWORD` handling and the wrong-password limiter.
- [ ] **Step 4:** `cargo test -p server` → PASS; `cargo build --workspace` still compiles (token-server removal must not break other crates; fix references in `Cargo.toml`/CI if any).
- [ ] **Step 5: Commit** `feat(server): replace token-server with account-based server`

### Task 3: LiveKit token endpoint behind membership

**Files:**
- Create: `crates/server/src/token_route.rs`
- Modify: `crates/server/src/lib.rs`
- Test: `crates/server/tests/token_http.rs`

**Interfaces:**
- Produces: `POST /token` Bearer, body `{ "room": "<call uuid>", "viewer": bool }` → `200 {token, url}`; membership is checked against the call's roda. Room claim = `call-<uuid>`; display name = account `display_name`; identity = `<user_id>` for normal tokens and `viewer~<user_id>` for viewer tokens (the existing `viewer~` prefix convention is preserved; the executor must read the old `token.rs` identity code and the UI's participant-name handling, keep whatever suffix scheme they depend on, and put the display name in the token `name` claim). `401` no/invalid token, `403` not a member, `404` unknown/deleted roda, `400` bad uuid.

- [ ] **Step 1: Failing tests:** `member_gets_token_with_call_room_and_display_name`; `removed_call_404`; `two_calls_of_same_roda_get_different_rooms`; `viewer_token_is_subscribe_only_with_viewer_prefix`; `non_member_403`; `no_bearer_401`; `deleted_roda_404`; `old_password_body_without_bearer_is_401_with_update_message` (body `{"room":"Call 1","name":"Ana","password":"x"}` → 401 JSON `{"error": "Entre com sua conta (atualize o app)."}`).
- [ ] **Step 2:** `cargo test -p server --test token_http` → FAIL.
- [ ] **Step 3:** Implement using `livekit.rs` signer.
- [ ] **Step 4:** → PASS.
- [ ] **Step 5: Commit** `feat(server): /token requires account and roda membership`

### Task 4: Roda and invite endpoints

**Files:**
- Create: `crates/server/src/roda_routes.rs`
- Modify: `crates/server/src/lib.rs`
- Test: `crates/server/tests/rodas_http.rs`

**Interfaces:**
- Consumes: Task 1 repo, `AuthUser`.
- Produces (Bearer, JSON, camelCase): `POST /rodas {name}` → 201 `Roda` (with `calls`); `GET /rodas` → `[Roda]`; `POST /rodas/{id}/calls {name}` (owner) → 201 `Call`; `DELETE /calls/{id}` (owner) 204 (409 last call, 403 non-owner); `GET /rodas/{id}/members` → `[{userId, username, displayName, role, avatarKey}]` (members only); `DELETE /rodas/{id}` (owner) 204; `POST /rodas/{id}/leave` 204 (409 owner); `POST /rodas/{id}/invites` → 201 `{code, link, expiresAt}` (`link` built from `Config.public_app_url`, default `https://chat.microbates.com`; add that env var `PUBLIC_APP_URL`); `DELETE /invites/{code}` 204; `GET /invites/{code}` → `{rodaName, memberCount}` (auth required, any user); `POST /invites/{code}/redeem` → 200 `Roda`; `POST /rodas/{id}/invitations {username}` → 201; `GET /invitations` → pending list; `POST /invitations/{id}/accept|decline` → 200 `Roda` / 204. Error map: `InviteError` → 404 NotFound/UserNotFound, 409 AlreadyMember/AlreadyInvited/SelfInvite, 410 Expired/Revoked/Exhausted/RodaDeleted; non-member on member-only routes 403. Username lookups use the 30/min limiter.

- [ ] **Step 1: Failing tests:** one per Review Focus invite/membership bullet plus `create_list_delete_roda_ownership`, `members_list_forbidden_for_outsider`, `invite_link_roundtrip_preview_then_redeem`, `invite_by_username_then_target_sees_and_accepts`, `name_validation_64_chars_trimmed`, `username_lookup_rate_limited`, `add_call_owner_only_and_chat_unchanged`, `delete_last_call_409`.
- [ ] **Step 2:** `cargo test -p server --test rodas_http` → FAIL.
- [ ] **Step 3:** Implement as thin handlers over Task 1.
- [ ] **Step 4:** → PASS.
- [ ] **Step 5: Commit** `feat(server): roda and invite endpoints`

### Task 4A: Profile and avatar endpoints

**Files:**
- Create: `crates/chat-store/src/repo/profiles.rs`, `crates/server/src/profile_routes.rs`, `crates/server/src/avatar.rs`
- Modify: `crates/chat-store/src/repo/mod.rs`, `crates/server/src/lib.rs`, `crates/server/Cargo.toml` (`image` with only png/jpeg/webp features, default-features off), `crates/server/src/config.rs` (`avatar_dir`)
- Test: `crates/chat-store/tests/profiles.rs`, `crates/server/tests/profile_http.rs`

**Interfaces:**
- Produces repo: `pub struct Profile { user_id, display_name, accent_color: Option<String>, avatar_key: Option<String> }`; `get_profile(pool, user) -> Profile`; `update_profile(pool, user, display_name: Option<&str>, accent: Option<Option<&str>>) -> Result<Profile, RepoError>` (`accent: Some(None)` resets to automatic; validates 1–64 chars and `^#[0-9a-fA-F]{6}$`, else `RepoError::Invalid(field)`); `set_avatar_key(pool, user, key: Option<&str>) -> Option<String> /* previous key */`.
- Produces `avatar.rs`: `pub fn normalize(bytes: &[u8]) -> Result<Vec<u8> /* 256x256 webp */, AvatarError>` (`TooLarge`, `UnsupportedType`, `TooManyPixels`, `Corrupt`; type by magic bytes; checks dimensions from the header **before** decoding); `AvatarStore { dir }` with `save(user, bytes) -> key`, `read(key) -> Vec<u8>`, `delete(key)` (key = `<uuidv7>.webp`, never derived from user input; writes to a temp file then renames).
- Produces routes (Bearer): `PATCH /me {displayName?, accentColor?: string|null}` → `GET /me` shape; `PUT /me/avatar` (raw body; 413/415/400 mapped from `AvatarError`) → `GET /me` shape; `DELETE /me/avatar` 204 (idempotent); `GET /users/{id}/avatar` → `image/webp`, `Cache-Control: private, max-age=300`, `X-Content-Type-Options: nosniff`, 200 only if the caller is the owner or shares a roda with them, else 404 (also 404 when no avatar). A new upload deletes the previous file only after the DB update succeeds. Upload limit 10 per hour per user via the limiter.

- [ ] **Step 1: Failing tests:** repo: `update_profile_validates_name_and_accent`, `accent_null_resets_to_automatic`, `set_avatar_key_returns_previous`; `avatar.rs`: `png_jpeg_webp_become_256_webp`, `svg_html_and_exe_renamed_png_are_unsupported`, `payload_after_png_iend_is_dropped_by_reencode`, `huge_dimensions_tiny_file_is_too_many_pixels_without_decoding`, `truncated_image_is_corrupt`, `over_2mib_is_too_large`; http: `patch_me_updates_display_name_and_accent`, `put_avatar_then_get_me_has_avatar_true`, `delete_avatar_is_idempotent`, `avatar_visible_only_to_self_and_roda_mates`, `second_upload_replaces_file_and_removes_old_one`, `failed_db_update_keeps_old_avatar_file`, `upload_rate_limited`.
- [ ] **Step 2:** `cargo test -p chat-store --test profiles; cargo test -p server --test profile_http` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** → PASS.
- [ ] **Step 5: Commit** `feat(server): profile editing and avatar upload`

### Task 4B: Presence endpoints (peek without joining)

**Files:**
- Create: `crates/server/src/presence.rs`
- Modify: `crates/server/src/livekit.rs` (admin token with `roomAdmin`/`roomList` grant, short TTL, never returned to clients), `crates/server/src/config.rs` (`livekit_api_url`), `crates/server/src/lib.rs`
- Test: `crates/server/tests/presence_http.rs` (LiveKit faked by a local axum server speaking the Twirp JSON `POST /twirp/livekit.RoomService/ListParticipants`)

**Interfaces:**
- Consumes: Task 1 repo (calls, members), Task 4 auth.
- Produces: `trait ParticipantSource { async fn participants(&self, room: &str) -> Result<Vec<Identity>, PresenceError> }` implemented by `LiveKitSource` (calls RoomService, identity = `<user_id>` or `viewer~<user_id>`; viewer identities are collapsed into their user) and a fake for tests; `GET /rodas/{id}/presence` → `{ "calls": [{ "callId", "participants": [{ "userId", "displayName", "avatarKey": string|null }] }] }` (one entry per live call, order of `position`); `GET /presence` → `{ "<rodaId>": [ ...same calls... ] }` for all the caller's rodas, with a 2 s per-room cache and one concurrent LiveKit request per room. Errors: 403 non-member, 404 deleted roda, 502 `{"error": "Não foi possível ver a roda agora."}` when LiveKit is unreachable (the UI shows rodas as "indisponível", never as empty). Limiter: 60 requests/minute per user.

- [ ] **Step 1: Failing tests:** `member_sees_participants_per_call_with_display_names_and_avatar_key`; `non_member_403_and_deleted_404`; `peek_never_creates_a_livekit_participant_or_token` (the fake records only `ListParticipants` calls); `unknown_identity_is_skipped_not_leaked`; `viewer_identity_collapses_to_its_user`; `livekit_down_is_502_not_empty`; `aggregate_only_includes_my_rodas`; `cache_serves_second_call_within_2s`; `rate_limited_61st_is_429`.
- [ ] **Step 2:** `cargo test -p server --test presence_http` → FAIL.
- [ ] **Step 3:** Implement; use `reqwest` (already used by the media crate; add to server) with a 3 s timeout.
- [ ] **Step 4:** → PASS.
- [ ] **Step 5: Commit** `feat(server): roda presence so members can peek without joining`

### Task 5: Messages and per-user WebSocket

**Files:**
- Create: `crates/server/src/message_routes.rs`, `crates/server/src/hub.rs`, `crates/server/src/ws.rs`
- Modify: `crates/server/src/lib.rs`, `roda_routes.rs` (publish membership events)
- Test: `crates/server/tests/messages_http.rs`, `crates/server/tests/ws.rs` (dev-dep `tokio-tungstenite`)

**Interfaces:**
- Consumes: `repo::messages` (chat-store plan T5; add `list_with_senders`), Task 1 repo.
- Produces: `GET /rodas/{id}/messages?before=<uuid>&limit=<1..100,default 50>` newest first, `POST /rodas/{id}/messages {content}` → 201, `PATCH /messages/{id}`, `DELETE /messages/{id}` (author only), `POST /rodas/{id}/read {messageId}` → 204; message JSON `{id, rodaId, senderId, senderName, content, createdAt, editedAt}`; `GET /rodas` now also carries `unread`.
- `Hub` (`Clone`): `register(user_id) -> (ConnId, mpsc::Receiver<Event>)`, `unregister(ConnId)`, `publish_to(users: &[Uuid], Event)`; `Event` = `#[serde(tag="type", rename_all="camelCase")] enum { Message{..}, Edited{..}, Deleted{rodaId,id}, InvitationReceived{..}, MemberJoined{rodaId,userId,username}, MemberLeft{rodaId,userId}, RodaDeleted{rodaId}, CallAdded{rodaId,call}, CallRemoved{rodaId,callId}, Resync }`. Call events are published by the Task 4 handlers. Recipients are looked up from `roda_members` at publish time, so a user who left stops receiving immediately.
- `GET /ws?token=<access jwt>` (one socket per client, all of the user's rodas): 401 before upgrade on bad token; closes `4001 token_expired` at JWT `exp`; closes `4002 session_revoked` when the session is revoked (checked every 30 s); bounded channel → on overflow send `Resync` and drop events.

- [ ] **Step 1: Failing tests:** `non_member_403_on_history_send_read`; `send_history_cursor_roundtrip`; `content_validation_counts_chars_not_bytes`; `edit_delete_author_only`; `unread_in_roda_list`; `ws_requires_valid_token`; `member_receives_message_event_from_rest_post`; `no_events_for_other_rodas`; `left_user_stops_receiving`; `invitee_receives_invitation_event`; `ws_closes_4001_after_jwt_expiry` (test helper `jwt::issue_with_ttl`); `ws_closes_4002_after_logout`.
- [ ] **Step 2:** `cargo test -p server --test messages_http --test ws` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** → PASS.
- [ ] **Step 5: Commit** `feat(server): messages and realtime websocket`

### Task 6: Desktop Rust layer — drop name/password, send access token

**Files:**
- Modify: `crates/core/src/types.rs` (`JoinParams`: remove `password` and `name`; add `access_token: String` (redacted in `Debug`); `room` now documented as the voice call id), `crates/core/src/room.rs` and `crates/core/tests/room.rs`, `crates/media/src/token.rs` (POST `{room, viewer}` with `Authorization: Bearer`; map 401/403 to distinct `TokenError` variants; keep `token_endpoint`), `crates/media/src/*` and `crates/integration-tests` callers, `src-tauri/src/lib.rs` + `room.rs` (`join_room({serverUrl, room, accessToken})`; `viewer_credentials` reuses the stored token), `crates/load-test` (callers; load test now needs a seeded user: give it `--access-token`/`LOADTEST_ACCESS_TOKEN` or a helper that registers N throwaway users), `CONTRACT.md` (rewrite the token-server section and `join_room` signature; document `/auth/*`, `/rodas*`, `/invites*`, `/ws`, `/token`)
- Test: updated unit/integration tests in the same crates

**Interfaces:**
- Produces: `join_room({ serverUrl: string, room: string, accessToken: string })`; participant display names now come from the token `name` claim (verify how `crates/core` derives `Participant.name` from the LiveKit identity; change it to use the participant name, not identity, if needed).

- [ ] **Step 1: Failing tests:** `token.rs`: `sends_bearer_and_no_password` (mock HTTP server asserts header and body shape), `unauthorized_maps_to_signin_error`, `forbidden_maps_to_not_member_error`; `core`: `join_params_debug_redacts_access_token`; participant-name test using the name claim.
- [ ] **Step 2:** `cargo test -p core -p media --lib` (+ the core integration test) → FAIL.
- [ ] **Step 3:** Implement; update every caller until `cargo build --workspace` is clean.
- [ ] **Step 4:** `cargo test --workspace --lib` and `cargo clippy --workspace -- -D warnings` → PASS (skip crates that need LiveKit/GPU, as CI does).
- [ ] **Step 5: Commit** `refactor: join rooms with an account access token instead of name/password`

### Task 7: UI foundations — remove old login, add account and roda stores

**Files:**
- Create: `ui/src/lib/auth.svelte.ts`, `ui/src/lib/rodas.svelte.ts`, `ui/src/lib/serverApi.ts` (typed fetch wrapper with single-flight refresh + retry on 401)
- Modify: `ui/src/lib/types.ts` (`JoinParams = { serverUrl; room /* call id */; accessToken }`; delete `SALAS`, `DEFAULT_ROOM`, password docs), `ui/src/lib/validation.ts` (drop name/room rules; add `validateRegister`, `validateLogin`, `validateRodaName`, `validateCallName`), `ui/src/lib/room.svelte.ts` (join by call id + token provider; add `roda`/`call` state; `trocarSala(sala: string)` → `trocarCall(call: Call)` within the same roda; remove `sheeshcord:entrada` usage), `ui/src/lib/mock.ts`, `ui/src/lib/web.ts` (request `/token` with Bearer; surface 401/403 messages), `ui/src/lib/api.ts`, `ui/src/lib/servidor.ts` (`apiBase(serverUrl)`, same ws→http rule as `tokenEndpoint`)
- Test: `ui/src/lib/auth.svelte.test.ts`, `ui/src/lib/rodas.svelte.test.ts`, updates to `room.svelte.test.ts`, `validation.test.ts`, `web.test.ts`, `mock.test.ts`, `servidor.test.ts`

**Interfaces:**
- Produces:
  - `class AuthStore`: `user: {id, username, displayName, accentColor: string|null, hasAvatar: boolean}|null`, `status: 'checking'|'signedOut'|'signedIn'`, `error`, `busy`; `restore()` (uses stored `sheeshcord:conta` = `{sessionId, refreshToken}`), `signUp(username,email,password)`, `signIn(email,password)`, `signOut()`, `accessToken(): Promise<string>` (refreshes when < 60 s left); a failed refresh sets `status='signedOut'`; `updateProfile({displayName?, accentColor?})`, `uploadAvatar(file: Blob)`, `removeAvatar()` (update `user` only after the server confirms; on error `user` is unchanged); `avatarUrl(userId, key: string | null): Promise<string | null>` returns an object URL fetched with the Bearer token from `/users/{id}/avatar?v=<key>` (cached by `userId+key`, `null` when `key` is null or the fetch 404s, revoked on sign-out).
  - `class PresenceStore` (in `rodas.svelte.ts`): `byRoda: Record<string, CallPresence[]>`, `unavailable: Set<string>`, `watchAll(intervalMs = 10000): () => void` (polls `GET /presence`, pauses while `document.hidden`), `watchRoda(rodaId, intervalMs = 3000): () => void` (polls `GET /rodas/{id}/presence`); the returned function stops polling.
  - `class RodaStore`: `rodas: Roda[]`, `invitations: Invitation[]`, `current: Roda|null`; `load()`, `create(name)`, `redeemLink(linkOrCode)` (accepts a full URL or bare code), `inviteUser(rodaId, username)`, `createInviteLink(rodaId)`, `respond(invitationId, accept)`, `leave(rodaId)`, `remove(rodaId)`; applies WS events (`InvitationReceived`, `MemberJoined`, `RodaDeleted`, …).
  - `RoomStore.join(roda: Roda, call: Call)` obtains the token via `AuthStore.accessToken()` and fills `JoinParams.room = call.id`; `roomName = call.name`, `roda` exposed for the chat. `RodaStore` also exposes `addCall(rodaId, name)`, `removeCall(callId)` and applies `CallAdded/CallRemoved`.
- Mock backend: keeps working offline for `pnpm dev`/e2e with an in-memory fake of the server API (`createMockServerApi()`), seeded with one account and one roda.

- [ ] **Step 1: Failing tests:** `signUp_then_restore_uses_stored_refresh_only`; `updateProfile_keeps_previous_user_on_error`; `uploadAvatar_sets_hasAvatar_only_after_server_ok`; `avatarUrl_is_fetched_with_bearer_cached_by_key_and_refetched_when_key_changes`; `watchRoda_stops_polling_when_unsubscribed_and_pauses_when_hidden`; `presence_failure_marks_roda_unavailable_not_empty`; `failed_refresh_signs_out_and_clears_storage`; `accessToken_refreshes_once_when_near_expiry_even_with_concurrent_callers`; `legacy_sheeshcord_entrada_key_is_removed`; `redeemLink_accepts_full_url_and_bare_code_and_rejects_garbage`; `rodas_update_on_ws_events`; `room_join_sends_access_token_and_call_id_not_name_or_password`; `trocarCall_keeps_call_visible_and_roda`; `CallRemoved_for_current_call_falls_back_to_first_remaining`; `CallAdded_event_updates_roda_calls_without_touching_messages`; validators (`username` 3–32 charset, password ≥ 8, roda name ≤ 64 chars not bytes).
- [ ] **Step 2:** `pnpm -C ui test` → FAIL.
- [ ] **Step 3:** Implement; stores follow the `RoomStore` runes style; no DOM access in stores.
- [ ] **Step 4:** `pnpm -C ui test`, `pnpm -C ui lint`, `pnpm -C ui check` (confirm script names in `ui/package.json`) → PASS.
- [ ] **Step 5: Commit** `refactor(ui): account and roda stores, drop room password`

### Task 8: Sign-in screen and invite plumbing

**Files:**
- Create: `ui/src/components/AuthScreen.svelte`, `ui/src/components/EntrarConvite.svelte`, `ui/src/components/ConviteRecebido.svelte`, `ui/src/lib/convite.ts` (`parseConvite(input: string): string | null`; `conviteDoHash(hash: string): string | null` for `#/convite/<code>`)
- Delete: `ui/src/components/JoinScreen.svelte` and `JoinScreen.test.ts`, `ui/src/lib/validation.ts` bits made unused (keep only what is used)
- Modify: `ui/src/App.svelte` (phases: checking → auth → home → room, wired fully in Task 8A; the window "entrada" size is used for auth only; read the invite hash at startup and clear it after handling; pending invite code is kept across sign-in/sign-up), `ui/e2e/app.spec.ts`
- Test: `ui/src/components/AuthScreen.test.ts`, `ui/src/lib/convite.test.ts`

**Interfaces:**
- Consumes: `AuthStore`, `RodaStore`.
- Behavior: `AuthScreen` keeps the existing visual identity (LogoMicro, blobatar preview of the `username` while typing, `BotaoEntrar`, shuffle background) with login/register toggle; fields: email, password (+ username on register); errors in `role="alert"`; no server-URL or room fields. A deep link to an invite shows `ConviteRecebido` ("Entrar na roda <name>?" via `GET /invites/{code}`), then redeem and open the roda; an invalid/expired link shows the server's message. `EntrarConvite` is the link/code field used by the home screen.

- [ ] **Step 1: Failing tests:** `parseConvite` cases (full URL with hash, bare code, whitespace, wrong host still accepted by code shape, garbage → null); `AuthScreen`: toggles modes, register needs username, shows API error, no password-of-room field (`queryByLabelText(/senha da sala|servidor/i)` is null).
- [ ] **Step 2:** `pnpm -C ui test -- convite AuthScreen` → FAIL.
- [ ] **Step 3:** Implement per the behavior block.
- [ ] **Step 4:** `pnpm -C ui test`, `lint`, `check` → PASS.
- [ ] **Step 5: Commit** `feat(ui): account sign-in and invite link parsing`

### Task 8A: Split home screen — profile, rodas, peek

Visual reference: `.superpowers/brainstorm/189-1796097751/content/festa-b-dividida-v4.html` (gitignored; the executor may not have it, so the values below are authoritative). Style = the existing design tokens in `ui/src/app.css` (`placa`, `trilho`, `nevoa`, `valvula*`, radii 22/14/9 px, `ease-saida`/`ease-mola`), Bricolage Grotesque, `FundoAscii` background dimmed, the 34 px title bar with `ControlesJanela`, and real `Blobatar`s.

**Files:**
- Create: `ui/src/components/HomeScreen.svelte`, `Avatar.svelte`, `PerfilPainel.svelte` (left half), `PerfilEditar.svelte` (popover), `RodaCard.svelte`, `ChamadasMenu.svelte`, `PeekRoda.svelte`, `CriarRoda.svelte`, `ConviteRecebido` reuse from Task 8, `ui/src/lib/foto.ts` (`prepararFoto(file: File): Promise<Blob>` — client-side downscale to ≤ 512 px via canvas, rejects non-images and > 10 MiB before any upload)
- Modify: `ui/src/lib/janela.ts` (`export const TAMANHO_HOME: Tamanho = { width: 960, height: 620 }`, reuse `MINIMO_SALA`), `ui/src/lib/tema.ts` usage (home applies `user.accentColor` or the blob-derived accent through `aplicarDestaque`), `ui/src/App.svelte`, `ui/e2e/app.spec.ts`
- Delete: nothing
- Test: `ui/src/components/HomeScreen.test.ts`, `PerfilPainel.test.ts`, `RodaCard.test.ts`, `ChamadasMenu.test.ts`, `PeekRoda.test.ts`, `ui/src/lib/foto.test.ts`

**Interfaces:**
- Consumes: `AuthStore` (profile + `avatarUrl`), `RodaStore`, `PresenceStore`, `RoomStore`.
- `PerfilPainel` props `{ auth: AuthStore }`: shows the user's own avatar (their photo when `hasAvatar`, fetched through `avatarUrl(self.id)`, else the geometric blob seeded by `username`), the display name and a pencil button `aria-label="Editar perfil"` (`aria-expanded`), nothing else.
  - Photos are visible to roda mates everywhere (user decision): cards, the call dropdown, peek, members list and the call screen all use `avatarUrl(userId, avatarKey)` with the geometric blob as fallback.
- `PerfilEditar` (popover opened by the pencil; Esc closes and returns focus to the pencil): "Trocar foto" (file input `accept="image/png,image/jpeg,image/webp"`, runs `prepararFoto`, then `uploadAvatar`), "Remover" (disabled without photo), display-name field (saves on Enter/blur, trimmed, 1–64 chars), accent swatches (first = "Automática" = `accentColor: null`, then 5 fixed colors; selected one has the 3 px ring style; applies immediately via `aplicarDestaque`), "Configurações completas" (opens the existing settings dialog from `RoomScreen`, extracted to a shared component if needed). Errors in `role="alert"`; nothing changes locally until the server confirms.
- `RodaCard` props `{ roda: Roda; presence: CallPresence[] | undefined; unavailable: boolean; ontrar(call: Call): void; onespiar(): void; onchat(): void }`: whole card is a button (Enter/Space activates it), name, "N na call"/"vazia"/"indisponível", up to 4 avatars (photo or blob) of people currently in calls (overflow "+N"), unread badge, and two icon buttons at the vertical center of the right edge: eye `aria-label="Espiar roda"` and bubble `aria-label="Abrir chat da roda"` (both `stopPropagation`, ≥ 44 px targets, tooltips). Activating the card calls `ontrar(call)` immediately when `roda.calls.length === 1`; otherwise it toggles `ChamadasMenu`.
- `ChamadasMenu` (`ui/src/components/ChamadasMenu.svelte`, props `{ calls: Call[]; presence: CallPresence[] | undefined; onescolher(call: Call): void; onfechar(): void }`): dropdown anchored under the card (`role="menu"`, items `role="menuitem"`), one row per call in `position` order: call name, "N na call"/"vazia", and the avatars (photo or blob, max 5 + "+N") of who is in it. Arrow keys move, Enter picks, Esc/outside click closes and returns focus to the card; only one menu open at a time; it follows presence updates while open and closes itself if the roda's calls drop to one (the card then joins directly next time). If the user is already in one of these calls it is marked "Você está aqui".
- `HomeScreen`: two halves (CSS grid `1fr 1fr`; stacked under 720 px). On card hover/focus the avatar translates toward the card (CSS variable `--alvo-y` set from the card's offset, `transform` only, `ease-saida` 450 ms; disabled with `prefers-reduced-motion`; hovering the buttons does not move it differently). Right half scrolls when there are many rodas; "Criar roda" dashed card (accent-colored border) opens `CriarRoda`; `EntrarConvite` field and pending invitations with Aceitar/Recusar and a badge; empty state "Você ainda não está em nenhuma roda."; "Sair da conta" lives in `PerfilEditar`'s footer. `PresenceStore.watchAll()` runs while the screen is mounted and visible. If a call is active, a bar "Em call: <roda> · <call> — Voltar / Sair" appears (see Decisions).
- `PeekRoda` props `{ roda: Roda; rodas: RodaStore; presence: PresenceStore; onclose(): void; onentrar(call: Call): void }`: modal view showing each of the roda's calls with its people laid out like the call screen's ring (reuse `Palco`/`roda.ts` positions with static `Participant`s: `muted=false, speaking=false, isLocal=false`; if `Palco` cannot take static participants, extract the layout part), a "Espiando — sem áudio" label, per-call "Entrar" and a close button; Esc closes; `presence.watchRoda(roda.id)` runs only while open. It must not import or call anything from `RoomStore`/the token API.

- [ ] **Step 1: Failing tests:** `PerfilPainel`: renders only avatar, name and pencil (`queryByText(/trocar foto|cor de destaque|configura/i)` is null until the pencil is clicked); pencil toggles the popover, Esc closes and returns focus. `PerfilEditar`: changing the name calls `updateProfile` and keeps the old name on error; swatch calls `updateProfile({accentColor})`, "Automática" sends `null`; file input rejects `text/plain` and > 10 MiB client-side without a request; "Remover" disabled with no photo. `foto.test.ts`: downscales a 2000×1000 image to ≤ 512 px. `RodaCard`: click/Enter joins directly with one call and opens the menu with two; eye and bubble call their handlers and **do not** call `ontrar` or open the menu; shows "2 na call", "vazia", "indisponível" distinctly; labels exist. `ChamadasMenu`: lists every call with its people and counts, arrow/Enter/Esc keyboard behavior and focus return, picking calls `onescolher` with that call, marks the current call, avatar shows the photo when `avatarKey` is set and the blob otherwise, closes when calls drop to one. `PerfilPainel`/cards use the photo for other people outside a call (`photo_shown_outside_call`). `HomeScreen`: lists rodas, hover sets `--alvo-y` and removes it on leave, no transform under `prefers-reduced-motion`, create flow, invitation accept/decline, empty state text, "Em call" bar appears when `RoomStore` is connected and "Voltar" returns to the call. `PeekRoda`: `peek_never_requests_token_or_joins` (spy on `RoomStore.join` and the token fetch: zero calls), renders every call's people, polling stops after close, Esc closes. e2e (mock server): sign up → create roda → card appears → peek shows it empty → hover moves the avatar → open pencil, rename, pick a color and see the accent change.
- [ ] **Step 2:** `pnpm -C ui test -- HomeScreen Perfil RodaCard Peek foto` → FAIL.
- [ ] **Step 3:** Implement per the behavior blocks; wire `App.svelte` phases (checking → auth → home → room) and `animarPara(TAMANHO_HOME, { minimo: MINIMO_SALA, redimensionavel: true })` on entering home.
- [ ] **Step 4:** `pnpm -C ui test`, `lint`, `check`, `pnpm -C ui e2e` → PASS; open `pnpm -C ui dev`, check the home at 960×620 and 720×520, keyboard-only (Tab order: pencil → cards (card, eye, chat) → create → invite field), and `prefers-reduced-motion`.
- [ ] **Step 5: Commit** `feat(ui): split home screen with profile, rodas and peek`

### Task 9: In-call roda UI — selector, invite dialog, chat panel

**Files:**
- Create: `ui/src/lib/chat.svelte.ts` (`ChatStore` bound to the global WS from `serverApi`; per-roda message lists, pending/failed sends with de-dup by id, `loadOlder`, unread per roda, `setOpen`), `ui/src/components/ChatPanel.svelte`, `ui/src/components/ChatRoda.svelte`, `ui/src/components/ConvidarDialog.svelte`, `ui/src/components/MembrosLista.svelte`
- Modify: `ui/src/components/SeletorSala.svelte` (lists the current roda's `calls` instead of `SALAS`; for the owner adds an "Adicionar call" item opening a name prompt and a remove action per call, hidden when only one call remains; the title shows the call name, and the roda name appears as a small label above it), `ui/src/components/RoomScreen.svelte` (replace the disabled chat button at lines ~79-87 and its `.chat`/`.chat::after`/`cursor: not-allowed` CSS; add "Convidar" action and "Sair da roda"/"Excluir roda" in the settings dialog), `ui/src/components/RoomScreen.test.ts` (replace the "em breve" test), `ui/src/components/SeletorSala.test.ts`, `ui/src/lib/types.ts` (chat types)
- Test: `ui/src/lib/chat.svelte.test.ts`, `ui/src/components/ChatPanel.test.ts`, `ConvidarDialog.test.ts`

**Interfaces:**
- Chat behavior and tests are those of text-chat plan Task 7/8 (button `aria-label="Abrir chat de texto"`/`"Fechar chat de texto"` + `aria-expanded`, unread badge, Enter/Shift+Enter, 3800-char counter, `aria-live` log, Esc closes and returns focus, Ctrl+Shift+C, `{content}` rendering, close 4001 → refresh + reconnect, `Resync` → refetch history, "Falhou · tentar de novo"), now keyed by `rodaId` and with no auth form inside the panel (the user is always signed in here).
- `ConvidarDialog` props `{ roda: Roda; rodas: RodaStore }`: field "Nome de usuário" + "Convidar" (shows 404/409 messages inline), "Gerar link" → shows the link with a "Copiar" button (`navigator.clipboard`, fallback select-all) and expiry text, revoke button for links you created. `MembrosLista`: members with role, live updates from `MemberJoined/MemberLeft`.
- When `RodaDeleted` arrives for the current roda: leave the call and return to `HomeScreen` with the notice "Esta roda foi excluída.".
- **Chat from home without joining voice:** `HomeScreen` wires `RodaCard.onchat` to a `ChatRoda.svelte` view (create it here: `{ roda: Roda; chat: ChatStore; onclose(): void }`, same window as home, a header with the roda name and a back button, the reusable `ChatPanel` filling the body, can read and send). Opening it never joins a call and never touches an active call (the "Em call" bar stays); when the chat is also open inside the call screen the two share one `ChatStore` state (no duplicate sockets, unread resets once). Esc/back returns to home. Test: `chat_from_home_sends_without_calling_join`, `active_call_survives_opening_and_closing_chat_from_home`, `chat_view_closes_with_notice_when_roda_is_deleted_or_left`, `home_unread_badge_clears_after_reading_in_chat_view`.
- Participant photos: a shared `Avatar.svelte` (`{ userId, name, avatarKey, size }`: photo via `avatarUrl`, falls back to `Blobatar` seeded by `name` on null key/404/error) is used by home cards, `ChamadasMenu`, `PeekRoda`, `MembrosLista` and `Blob.svelte` in the call (the call looks up each participant's `avatarKey` from the roda's members list by identity `userId`); chat bubbles show no avatars. Tests: `avatar_uses_photo_and_falls_back_on_404`, `blob_in_call_uses_member_avatar_key`. Create `ui/src/components/Avatar.svelte` in Task 8A (first consumer) and reuse it here.

- [ ] **Step 1: Failing tests:** all chat tests listed in text-chat plan T7/T8 (pending→confirmed without duplicate, failed retry, unread reset on open, 401 single refresh, 4001 reconnect, HTML rendered as text, Enter vs Shift+Enter); `chat_button_is_enabled_and_toggles_panel` in `RoomScreen.test.ts`; `SeletorSala_lists_calls_of_current_roda_and_switches_keeping_chat_open`; `owner_sees_add_call_and_member_does_not`; `adding_a_call_does_not_add_a_chat_or_clear_messages`; `remove_hidden_for_last_call`; `ConvidarDialog`: invites by username showing server errors, generates and copies link; `RodaDeleted_returns_to_home_with_notice`; `kicked_or_left_user_chat_closes`.
- [ ] **Step 2:** `pnpm -C ui test -- Chat Convidar RoomScreen SeletorSala` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `pnpm -C ui test`, `lint`, `check`, `pnpm -C ui e2e` → PASS. Extend e2e: create roda, open chat, send a message, see it; generate a link, open it as a second mock account and join.
- [ ] **Step 5: Commit** `feat(ui): roda selector, invites and text chat in the call`

### Task 10: Deploy, CI and docs

**Files:**
- Modify: `deploy/docker-compose.yml` (service `server` replaces `token-server`; add `postgres:16` with named volume and healthcheck; named volume `avatars` mounted at `/data/avatars` with `AVATAR_DIR`; `LIVEKIT_API_URL` pointing at the LiveKit container; remove `ACCESS_PASSWORD`; fail-fast `:?` on `POSTGRES_PASSWORD`, `JWT_SECRET`, `APP_DATA_KEY_V1`, `APP_HMAC_KEY`), `deploy/Caddyfile` (`handle /health /auth/* /me /me/* /users/* /rodas* /calls/* /presence /invites* /invitations* /messages* /ws /token` → `127.0.0.1:7890`, keeping WebSocket upgrade and a `request_body max_size 3MB` on `/me/avatar`), `deploy/.env.example`, `deploy/README.md` (document backing up the `avatars` volume alongside Postgres), `deploy/bootstrap.sh` comment, `deploy/sheeshcord-update.{sh,service}` (image/container names `sheeshcord-server`), `.github/workflows/deploy.yml` (publish `ghcr.io/heitormancini/sheeshcord-server`), `.github/workflows/ci.yml` (postgres service + `TEST_DATABASE_URL`), `README.md`, `PRIVACY.md` (accounts, encrypted email/messages, server operator holds keys, no E2EE, rodas visible to members, profile photos stored unencrypted on the server disk and visible to members of rodas you share, presence visible to roda members), `CONTRACT.md` header ("sem chat" removed), `deploy/livekit.dev.yaml` comment about port 7881
- Test: compose validation + repo-wide grep

- [ ] **Step 1:** Make the edits; keep the old image tag documented as deprecated for one release in `deploy/README.md` (the VM's update timer must switch images: document the one-time `docker compose pull && up -d`).
- [ ] **Step 2:** `docker compose -f deploy/docker-compose.yml --env-file deploy/.env.example config` → exits 0 with a filled example; with a secret removed → error naming the variable.
- [ ] **Step 3:** `grep -rniE "access_password|token-server|senha do grupo" . --exclude-dir=node_modules --exclude-dir=target --exclude-dir=docs --exclude-dir=.git` → no matches except the deprecation note.
- [ ] **Step 4:** Full verification: `cargo test --workspace --lib`, `cargo test -p chat-store -p server` with `TEST_DATABASE_URL`, `pnpm -C ui test && pnpm -C ui e2e` → all PASS.
- [ ] **Step 5: Commit** `chore(deploy): server + postgres stack, docs for accounts and rodas`

## Self-Review

- Request coverage: remove login/room password (T2 delete limiter/password, T3 old-body 401, T6 Rust, T7–T8 UI, T10 grep gate); create account + sign in (T2, T7, T8); create roda with one text chat and one initial voice call, extra calls never creating chats (T1 schema/tests, T3 token per call, T4 call endpoints, T6, T9 selector) and text (T5, T9); invite by name (T1, T4, T9, T8 accept) and by link (T1, T4, T8, T9); chat button (T9); split home with profile (photo/name/accent, pencil popover) and roda cards (T4A, T7, T8A); peek without being seen (T4B, T8A); chat without joining voice, call kept alive meanwhile (T9, T8A bar); photos visible to roda mates everywhere via `Avatar` (T4A endpoint rule, T4B/T4 `avatarKey`, T8A, T9); card with several calls opens a dropdown of calls with who is in each (T8A `ChamadasMenu`).
- Types: `Roda`, `Invitation`, `Event`, `AuthUser`, `InviteError` are defined once (T1/T2/T5) and reused; `JoinParams` is `{serverUrl, room, accessToken}` in Rust (T6) and TS (T7) alike; `room` always means the voice call id.
- Review Focus mapped: legacy client (T3 test, T7 storage test), leaving/removal (T5), invite edge cases (T1, T4), self/duplicate invites (T1, T4), token expiry (T5 4001/4002, T7 refresh, T9 reconnect).
- Risks to confirm while executing: how `core` derives participant names from LiveKit identity (T6); the `load-test` crate needs a credential source (T6); LiveKit's RoomService Twirp JSON shape and required admin grant (T4B, verify against the pinned LiveKit server version); the `image` crate's WebP encoder is lossless-only in some versions (T4A: if so, encode 256×256 PNG instead and keep the `Content-Type` consistent); PWA host (`chat.microbates.com`, GitHub Pages) supports hash routing only, hence `#/convite/<code>`.
