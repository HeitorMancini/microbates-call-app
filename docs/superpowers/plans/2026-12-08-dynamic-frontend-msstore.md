# Dynamic Frontend OTA for MSIX Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Decouple updateable UI assets from the native Tauri binary with a verified local cache, safe bundle fallback, native compatibility gates, and an updater-free MSIX feature.

**Architecture:** A local `microchat` protocol resolves each process permanently to either one immutable cache release or Tauri's bundled assets. Startup downloads and validates a newer ZIP in staging, then atomically changes a small active marker for the next launch; the WebView never mixes cache generations. Existing update IPC remains available as Store-managed stubs while the updater plugin is omitted from MSIX builds.

**Tech Stack:** Rust stable, Tauri v2, Svelte 5, TypeScript, Vite, Vitest, `reqwest`, `semver`, `sha2`, `zip`, WebView2 custom URI protocol.

**Spec:** `docs/superpowers/specs/2026-12-08-dynamic-frontend-msstore-design.md`

## Global Constraints

- Manifest endpoint: `https://chat.microbates.com/ui-manifest.json`.
- Cache root: `app.path().app_local_data_dir()/ui/`; never write inside `WindowsApps`.
- Manifest fields are exactly semver `version`, HTTPS `url`, and hexadecimal `sha256`.
- SHA-256 must match downloaded bytes before ZIP opening; reject ZIP path traversal, symlinks, unsupported entries, duplicate normalized paths, oversized expansion, and missing `index.html`.
- One running WebView resolves one fixed UI root and does not switch roots mid-process.
- Offline, absent, malformed, or corrupt cache always falls back to the compiled Tauri assets.
- Grant no `remote.urls` or dangerous remote IPC access to any HTTPS origin.
- `ui/package.json` version, not the native Cargo version, is the bundled UI baseline.
- The Store build command is `pnpm tauri build --no-bundle --no-default-features --features msstore`.
- `tauri dev` continues to use `http://localhost:5173` and Vite HMR.
- Windows release validation uses `$env:CARGO_TARGET_DIR = 'C:\t'` to avoid `webrtc-sys` `MAX_PATH` failures.
- Each task ends in a commit containing `Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>`.

## Review Focus

- A ZIP with `../`, absolute paths, duplicate normalized names, symlink entries, excessive expanded bytes, or no `index.html`: reject it without changing `active.json` — Task 3 tests.
- Offline first launch or corrupt active marker: every path is served from Tauri's bundle and the window is not blank — Task 5 tests.
- A download finishes while cached chunks are still being requested: the current process continues using its startup root and the next launch uses the new marker — Task 4/5 tests.
- UI from a shell older than `get_native_version`: `app_version` fallback works; absent native IPC means feature support is `false`, not an exception — Task 2 tests.
- MSIX build: updater plugin and its types are absent from Cargo's graph, update IPC remains Store-safe, and no external origin gains IPC — Task 1/5/7 tests.
- An activated UI waits for an explicit restart, is visible even if the frontend
  missed the event, and restarting during a call requires confirmation — Task 4/6 tests.

---

## File Structure

| File | Responsibility |
|---|---|
| `src-tauri/Cargo.toml`, `Cargo.lock` | Optional updater and UI-update dependencies/features |
| `src-tauri/src/update.rs`, `src-tauri/src/lib.rs` | Standalone updater implementation, MSIX stubs, native version |
| `src-tauri/src/ui_ota/mod.rs` | Manifest state, paths, startup selection, activation orchestration |
| `src-tauri/src/ui_ota/archive.rs` | Hash verification and safe ZIP extraction |
| `src-tauri/src/ui_ota/protocol.rs` | Canonical path lookup and bundle/cache protocol responses |
| `src-tauri/src/aux_windows.rs` | Debug Vite versus release custom-protocol URLs |
| `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json` | Manual main-window startup and local-only IPC |
| `ui/vite.config.ts` | Emit bundled `ui-version.json` from `ui/package.json` |
| `ui/src/lib/native-capabilities.ts`, `.test.ts` | Native semver feature gate and compatibility tests |
| `ui/src/lib/types.ts`, `api.ts`, `room.svelte.ts`, mock/web backends | Pending UI update state, event, query, and restart |
| `ui/src/components/IndicadorAtualizacao.svelte`, related tests | Confirmed restart notice for a ready UI |
| `scripts/package-ui-ota.ps1`, `scripts/package-msix.ps1`, `README.md` | Reproducible UI publication and MSIX builds |

All commands start from the repository root.

### Task 1: Isolate the binary updater and expose the native version

**Files:**
- Modify: `src-tauri/Cargo.toml`
- Modify: `src-tauri/src/update.rs`
- Modify: `src-tauri/src/lib.rs`
- Modify: `Cargo.lock`
- Test: `src-tauri/src/update.rs` inline unit tests

**Interfaces:**
- Consumes: no OTA types from later tasks.
- Produces: Cargo features `standalone-updater` (default) and `msstore`; common commands `update_state()`, `check_update_now(...)`, `install_update(...)`, `app_version(...)`; and `get_native_version() -> String`.
- `standalone-updater` links `tauri-plugin-updater`; `msstore` does not.
- Enabling both `standalone-updater` and `msstore` is a compile error that instructs the builder to pass `--no-default-features`.

- [ ] **Step 1: Add failing Store-mode update tests**

In `src-tauri/src/update.rs`, add a `#[cfg(feature = "msstore")]` test named
`msstore_state_is_managed_and_install_is_unavailable`. It must assert:

```rust
assert_eq!(UpdateService::new().state(), UpdateState::ManagedByStore);
assert!(!store_has_downloadable_update());
assert_eq!(
    store_install_error(),
    "A atualização do aplicativo é gerenciada pela Microsoft Store."
);
```

Define the test-only support signatures
`fn store_has_downloadable_update() -> bool` and
`fn store_install_error() -> &'static str`; the command implementations must
use those same values rather than duplicate literals.

- [ ] **Step 2: Run the Store test and verify it fails**

Run:

```powershell
cargo test -p sheeshcord-app --no-default-features --features msstore msstore_state_is_managed_and_install_is_unavailable
```

Expected: FAIL because `msstore` is not yet a declared feature or the Store
helpers do not exist.

- [ ] **Step 3: Add mutually exclusive features and split updater implementation**

In `src-tauri/Cargo.toml`, declare:

```toml
[features]
default = ["standalone-updater"]
standalone-updater = ["dep:tauri-plugin-updater"]
msstore = []
```

Make `tauri-plugin-updater` optional. Keep `UpdateState` and all command
signatures common. Behind `#[cfg(feature = "standalone-updater")]`, retain the
current plugin imports, pending `Update`, download/install logic, and periodic
`run`. Behind `#[cfg(feature = "msstore")]`, make `check_update_now` return
`Ok(false)`, `install_update` return the exact Store-management string from the
test, and construct `ManagedByStore` without consulting package identity. Add a
compile error for both updater features together. In `lib.rs`, conditionally
register/start the plugin and add:

```rust
#[tauri::command]
pub fn get_native_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}
```

Register the new command in `generate_handler!`.

- [ ] **Step 4: Verify standalone and MSIX graphs**

Run:

```powershell
cargo test -p sheeshcord-app --lib
cargo test -p sheeshcord-app --no-default-features --features msstore msstore_state_is_managed_and_install_is_unavailable
cargo tree -e normal -p sheeshcord-app --no-default-features --features msstore | Select-String 'tauri-plugin-updater'
```

Expected: both test commands pass; `Select-String` prints no updater dependency.

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/Cargo.toml src-tauri/src/update.rs src-tauri/src/lib.rs Cargo.lock
git commit -m "feat: separate store and standalone updater" -m "Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>"
```

### Task 2: Gate frontend features by native semver

**Files:**
- Modify: `ui/package.json`, `pnpm-lock.yaml`
- Create: `ui/src/lib/native-capabilities.ts`
- Create: `ui/src/lib/native-capabilities.test.ts`

**Interfaces:**
- Consumes: Task 1's `get_native_version` command and the pre-existing
  `app_version` command.
- Produces:
  `isNativeFeatureSupported(minVersion: string): Promise<boolean>`.
- Invalid `minVersion` rejects; not running in Tauri resolves `false`; a shell
  missing both version commands resolves `false`.

- [ ] **Step 1: Add failing compatibility tests**

Create `ui/src/lib/native-capabilities.test.ts` with mocked
`isTauri`/`invoke`, covering exactly:

```ts
expect(await isNativeFeatureSupported('0.9.0')).toBe(true);  // native 0.9.0
expect(await isNativeFeatureSupported('0.9.0')).toBe(false); // native 0.8.5
expect(await isNativeFeatureSupported('0.8.5')).toBe(true);  // app_version fallback
await expect(isNativeFeatureSupported('next')).rejects.toThrow(/semver/i);
expect(await isNativeFeatureSupported('0.8.0')).toBe(false); // outside Tauri
expect(await isNativeFeatureSupported('0.8.0')).toBe(false); // both commands missing
```

Add one test proving repeated calls invoke the native version command only
once.

- [ ] **Step 2: Run the focused tests and verify they fail**

Run:

```powershell
pnpm --filter @sheeshcord/ui test -- src/lib/native-capabilities.test.ts
```

Expected: FAIL because `native-capabilities.ts` does not exist.

- [ ] **Step 3: Implement the helper and dependency**

Add `semver` and `@types/semver` to `ui/package.json`, then implement
`native-capabilities.ts`. Validate `minVersion` with `valid(minVersion)` before
environment detection. Export `isNativeFeatureSupported`; lazily memoize one
promise that tries `get_native_version`, then `app_version`, and returns `null`
only when both IPC commands are unavailable. Compare with `gte(current, min)`.
Do not swallow an invalid native version as `false`; reject with the explicit
semver error so a corrupted shell response is diagnosable.

- [ ] **Step 4: Verify the focused tests**

Run:

```powershell
pnpm --filter @sheeshcord/ui test -- src/lib/native-capabilities.test.ts
```

Expected: all compatibility tests pass.

- [ ] **Step 5: Commit**

```powershell
git add ui/package.json pnpm-lock.yaml ui/src/lib/native-capabilities.ts ui/src/lib/native-capabilities.test.ts
git commit -m "feat: gate UI by native version" -m "Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>"
```

### Task 3: Validate OTA manifests and archives

**Files:**
- Modify: `src-tauri/Cargo.toml`, `Cargo.lock`
- Modify: `ui/vite.config.ts`
- Create: `src-tauri/src/ui_ota/mod.rs`
- Create: `src-tauri/src/ui_ota/archive.rs`
- Test: inline tests in `archive.rs` and `mod.rs`

**Interfaces:**
- Consumes: an embedded/bundled UI version and raw manifest/ZIP bytes.
- Produces: `UiManifest`, `parse_ui_manifest(bytes) -> Result<UiManifest, UiOtaError>`,
  `is_newer_ui_version(candidate, current) -> Result<bool, UiOtaError>`,
  `verify_sha256(bytes, expected) -> Result<String, UiOtaError>`, and
  `extract_verified_zip(bytes, expected_sha256, destination, limits) -> Result<(), UiOtaError>`.
- Vite emits `ui-version.json` as `{"version":"<ui/package.json version>"}` in
  every `ui/dist` build.

- [ ] **Step 1: Write failing manifest/archive tests**

Add tests that assert:

```rust
assert!(is_newer_ui_version("0.4.0", "0.3.1").unwrap());
assert!(!is_newer_ui_version("0.3.1-rc.1", "0.3.1").unwrap());
assert!(parse_ui_manifest(br#"{"version":"next","url":"https://x","sha256":"00"}"#).is_err());
assert!(parse_ui_manifest(br#"{"version":"0.4.0","url":"http://x/ui.zip","sha256":"0000000000000000000000000000000000000000000000000000000000000000"}"#).is_err());
assert!(verify_sha256(b"ui", "wrong").is_err());
```

Build ZIP fixtures in-memory and test: valid `index.html` extraction succeeds;
`../escape`, `/absolute`, two names normalizing to the same path, a symlink
entry, an expansion over the configured byte limit, and no `index.html` each
fail. Assert no file appears outside the destination and a failed extraction
leaves no partially accepted destination.

- [ ] **Step 2: Run the Rust tests and verify they fail**

Run:

```powershell
cargo test -p sheeshcord-app --lib ui_ota
```

Expected: FAIL because `ui_ota` or its tested interfaces do not exist.

- [ ] **Step 3: Implement UI metadata, manifest types, hash, and extraction**

Add `reqwest = { version = "0.13", default-features = false, features = ["rustls"] }`,
`semver = { version = "1", features = ["serde"] }`, `sha2 = "0.10"`,
`hex = "0.4"`, and `zip = "9.5"` to app dependencies; add `tempfile = "3"` to
dev-dependencies. The manifest URL must be HTTPS and SHA-256 exactly 32 decoded
bytes. Define fixed archive limits in this module and count every extracted
byte before writing. Normalize ZIP names with components; reject `Prefix`,
`RootDir`, `ParentDir`, duplicates, directories that become files, symlinks,
and any destination outside the supplied canonical target. Extract only into a
temporary sibling directory and rename it into place after `index.html` is
confirmed.

- [ ] **Step 4: Emit and validate bundled UI version metadata**

In `ui/vite.config.ts`, read `ui/package.json` and add a Vite plugin whose
`generateBundle` emits `ui-version.json` with the exact version and no other
properties. Build and parse:

```powershell
pnpm --filter @sheeshcord/ui build
$metadata = Get-Content ui/dist/ui-version.json -Raw | ConvertFrom-Json
$expected = (Get-Content ui/package.json -Raw | ConvertFrom-Json).version
if ($metadata.version -ne $expected) { throw "ui-version mismatch" }
```

- [ ] **Step 5: Verify archive and semver tests**

Run:

```powershell
cargo test -p sheeshcord-app --lib ui_ota
```

Expected: all manifest, hash, path, symlink, size, and missing-index tests pass.

- [ ] **Step 6: Commit**

```powershell
git add src-tauri/Cargo.toml Cargo.lock ui/vite.config.ts src-tauri/src/ui_ota
git commit -m "feat: validate UI update archives" -m "Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>"
```

### Task 4: Activate cache releases safely

**Files:**
- Modify: `src-tauri/src/ui_ota/mod.rs`
- Modify: `src-tauri/src/lib.rs`
- Modify: `src-tauri/Cargo.toml`
- Test: inline tests in `ui_ota/mod.rs`

**Interfaces:**
- Consumes: Task 3's manifest and `extract_verified_zip`.
- Produces:
  - `UiPaths::from_app(&AppHandle) -> Result<UiPaths, UiOtaError>`
  - `UiSelection::Cached(PathBuf) | UiSelection::Bundled`
  - `ActiveUi { version: String, sha256: String, directory: PathBuf }`,
    serialized to `active.json` without an absolute root outside
    `app_local_data_dir()/ui`
  - `select_ui_at_startup(paths, bundled_version) -> UiSelection`
  - `UiOtaService::check_and_activate(&self, baseline_version: &str) -> Result<UiUpdateOutcome, UiOtaError>`
  - Managed `UiOtaState` with `pending_version()`, event `ui://update-ready`,
    command `get_pending_ui_update() -> Option<String>`, and command
    `restart_for_ui_update(app, state) -> Result<(), String>`
- `UiUpdateOutcome` is `Current` or `Updated { version: String }`.
- A process's `UiSelection` is immutable; only a future launch rereads
  `active.json`.

- [ ] **Step 1: Add failing selection/activation tests**

Using `tempfile::tempdir`, assert:

```rust
select_ui_at_startup(&paths, "0.3.1") == UiSelection::Bundled;
```

Then install a valid release through the pure activation helper and assert
`active.json` contains its version/hash and the next
`select_ui_at_startup` returns its directory. Add regressions for malformed
marker, marker path outside `releases`, missing release `index.html`, an older
manifest, and a failed ZIP that leave the prior marker bytes byte-for-byte
unchanged. Reapplying the active version must return `Current` without replacing
the release directory or marker. A successful activation sets the pending
version exactly once; a failed activation leaves it `None`.

- [ ] **Step 2: Run tests and verify they fail**

Run:

```powershell
cargo test -p sheeshcord-app --lib ui_ota::tests
```

Expected: FAIL because cache paths, selection, and activation do not exist.

- [ ] **Step 3: Implement manifest fetch and activation**

`UiOtaService` uses a bounded HTTPS `reqwest::Client`, reads the approved
manifest URL, rejects redirects to non-HTTPS URLs, rejects non-success status,
limits the body to the fixed ZIP limit, validates SHA-256, extracts into
`ui/staging/<random>`, and renames the complete release directory to
`ui/releases/<semver>-<hash-prefix>`. Serialize `active.json` to a sibling
temporary file. On Windows use `MoveFileExW` with
`MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`; on POSIX use atomic
`rename`. Replace the marker only after all file handles close. Keep the
previous release directory. Add `Win32_Storage_FileSystem` to the existing
Windows `windows` dependency features for the FFI call.

Read `ui-version.json` from Tauri's bundled asset resolver in setup. If it is
missing or malformed, log it explicitly and skip the OTA check for that process;
never invent a version or write a fake active marker.

Add the managed `UiOtaState` and common Tauri commands
`get_pending_ui_update` and `restart_for_ui_update`. The restart command fails
with `"nenhuma atualização de interface pronta"` when state has no pending
version; otherwise it calls `AppHandle::restart`.

- [ ] **Step 4: Start the check without blocking the window**

In `lib.rs` setup, construct `UiPaths`, select the process root, manage it and
then spawn exactly one `tauri::async_runtime` task for
`UiOtaService::check_and_activate`. Network/manifest/archive failures log with
`tracing::warn!` and never become setup errors. A successful activation records
the version in `UiOtaState` and emits `ui://update-ready` with `{ "version": V }`.
It does not navigate or restart the current process.

- [ ] **Step 5: Verify tests and compile**

Run:

```powershell
cargo test -p sheeshcord-app --lib ui_ota
cargo check -p sheeshcord-app
```

Expected: all cache tests pass and the default app compiles with updater and
OTA wiring.

- [ ] **Step 6: Commit**

```powershell
git add src-tauri/src/ui_ota/mod.rs src-tauri/src/lib.rs
git add src-tauri/Cargo.toml
git commit -m "feat: activate verified UI releases" -m "Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>"
```

### Task 5: Serve cache and bundle through one local protocol

**Files:**
- Create: `src-tauri/src/ui_ota/protocol.rs`
- Modify: `src-tauri/src/ui_ota/mod.rs`
- Modify: `src-tauri/src/lib.rs`
- Modify: `src-tauri/src/aux_windows.rs`
- Modify: `src-tauri/tauri.conf.json`
- Modify: `src-tauri/capabilities/default.json`
- Test: inline tests in `protocol.rs`

**Interfaces:**
- Consumes: Task 4's immutable `UiSelection`.
- Produces: `protocol::register(builder)`, path resolver
  `resolve_cache_file(root, request_path) -> Result<PathBuf, UiOtaError>`, and
  `app_webview_url() -> WebviewUrl` used by auxiliary windows.
- Every production window loads `microchat://localhost/index.html`; debug
  windows continue to use `WebviewUrl::App("index.html")` and Vite's `devUrl`.

- [ ] **Step 1: Add failing protocol/path tests**

In `protocol.rs`, test:

```rust
assert_eq!(
    resolve_cache_file(root, "/assets/main.js").unwrap(),
    root.join("assets/main.js")
);
assert!(resolve_cache_file(root, "/../secret").is_err());
assert!(resolve_cache_file(root, "/%2e%2e/secret").is_err());
assert!(resolve_cache_file(root, "/missing").is_ok()); // request maps safely; 404 is later
```

Also test Windows-drive/absolute paths, duplicate separators, query/fragment
stripping by URL parsing, `index.html` for `/`, and MIME mapping for `.html`,
`.js`, `.css`, `.svg`, `.woff2`, `.png`, and octet-stream fallback.
For a `Bundled` selection, inject a fake bundle reader and assert it receives
the normalized path. For a `Cached` selection with a missing file, assert the
response is 404 and the fake bundle reader is never called; this pins the
no-mixed-source invariant.

- [ ] **Step 2: Run tests and verify they fail**

Run:

```powershell
cargo test -p sheeshcord-app --lib ui_ota::protocol
```

Expected: FAIL because the protocol module does not exist.

- [ ] **Step 3: Implement cache/bundle responses**

Register `microchat` with `Builder::register_uri_scheme_protocol`. Canonicalize
the selected root once; percent-decode and normalize the URL path; reject
escaping after normalization. For `UiSelection::Cached`, return the exact file
bytes or 404 and set `Content-Type`. For `UiSelection::Bundled`, resolve the
same path with Tauri's `AssetResolver`, preserving its MIME and 404 semantics.
Never fetch a missing cache path from the network or from the bundle within the
same process.

- [ ] **Step 4: Preserve debug and route every production window**

Set the configured `main` window `"create": false`. During setup, clone the
window config, override its URL only in non-debug builds to
`microchat://localhost/index.html`, and build it with
`WebviewWindowBuilder::from_config`; debug leaves the original config so Tauri
resolves `devUrl`. In `aux_windows.rs`, use the same `cfg` URL helper when
building `call` and `configuracoes`. Ensure autofill disabling runs after the
main window exists.

- [ ] **Step 5: Keep IPC local-only**

In `capabilities/default.json`, set `"local": true`, retain only the known
window labels and existing core permissions, and add no `remote` object.
Keep the CSP `default-src 'self'` model. Do not add filesystem, shell, HTTP,
plugin, or wildcard window permissions.

- [ ] **Step 6: Verify protocol, capability, and dev mode**

Run:

```powershell
cargo test -p sheeshcord-app --lib ui_ota::protocol
pnpm tauri dev
```

Expected: unit tests pass; `tauri dev` opens the existing app from Vite, HMR
works, and main/call/configuration navigation remains functional. Stop the dev
process after checking it.

- [ ] **Step 7: Commit**

```powershell
git add src-tauri/src/ui_ota src-tauri/src/lib.rs src-tauri/src/aux_windows.rs src-tauri/tauri.conf.json src-tauri/capabilities/default.json
git commit -m "feat: serve OTA UI through local protocol" -m "Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>"
```

### Task 6: Offer a confirmed restart for the ready UI

**Files:**
- Modify: `ui/src/lib/types.ts`
- Modify: `ui/src/lib/api.ts`
- Modify: `ui/src/lib/mock.ts`, `ui/src/lib/web.ts`
- Modify: `ui/src/lib/room.svelte.ts`
- Modify: `ui/src/lib/janelas-auxiliares.svelte.ts`
- Modify: `ui/src/components/IndicadorAtualizacao.svelte`
- Modify: `ui/src/lib/api.test.ts`
- Modify: `ui/src/lib/room.svelte.test.ts`
- Modify: `ui/src/components/RoomScreen.test.ts`

**Interfaces:**
- Consumes: Task 4 commands `get_pending_ui_update` and
  `restart_for_ui_update`, and event `ui://update-ready`.
- Produces `EVENTS.uiUpdate`; `Backend.getPendingUiUpdate()`,
  `Backend.onUiUpdateReady(cb)`, and `Backend.restartForUiUpdate()`;
  `RoomStore.pendingUiVersion`; and `RoomStore.restartForUiUpdate()`.
- Mock/web implementations subscribe to no events, return `null`, and treat a
  restart request as an explicit no-op.

- [ ] **Step 1: Add failing IPC and interaction tests**

In `ui/src/lib/api.test.ts`, assert that the Tauri backend calls:

```ts
await backend.getPendingUiUpdate();
await backend.restartForUiUpdate();
expect(invoke.mock.calls).toEqual([
  ['get_pending_ui_update'],
  ['restart_for_ui_update'],
]);
```

Capture `listen('ui://update-ready', handler)`, send `{ version: '0.3.2' }`,
and assert the callback receives `'0.3.2'`.

In `RoomScreen.test.ts`, set `store.pendingUiVersion = '0.3.2'`, find the
button `Nova interface pronta (v0.3.2). Reiniciar?`, assert no restart after
the first click, then click `Isso encerra a call. Reiniciar interface?` and
assert `store.backend.restartForUiUpdate` was called once.

In `room.svelte.test.ts`, start the store after mocking
`getPendingUiUpdate()` as `null`, deliver an `onUiUpdateReady` callback with
`0.3.2`, and assert `store.pendingUiVersion` becomes `0.3.2`. Repeat with the
command returning `0.3.2` and no event to prove late-subscriber recovery.

- [ ] **Step 2: Run focused tests and verify they fail**

Run:

```powershell
pnpm --filter @sheeshcord/ui test -- src/lib/api.test.ts src/components/RoomScreen.test.ts
```

Expected: FAIL because pending UI IPC/state and the restart button do not
exist.

- [ ] **Step 3: Implement backend state synchronization**

Add `UiUpdateReady` as `{ version: string }` and `uiUpdate:
'ui://update-ready'` to `EVENTS` and `Backend`. Implement the three methods in
`createTauriBackend`; map no-op versions into mock/web backends. In
`RoomStore.start`, subscribe before querying state, set
`pendingUiVersion` from either source, and add
`restartForUiUpdate()` through `#run`. Include `pendingUiVersion` in the
auxiliary-window mirrored fields and `restartForUiUpdate` in mirrored commands.

- [ ] **Step 4: Implement the ready-UI notice**

Extend `IndicadorAtualizacao.svelte` without changing the native updater
presentation: a native binary `ready` state keeps priority; otherwise a
non-null `pendingUiVersion` renders a compact notice. The first click changes
the button to the exact call-ending confirmation from the test; the second
invokes `store.restartForUiUpdate()`. Keep `role="status"` on the notice and
reset confirmation when focus leaves.

- [ ] **Step 5: Verify focused and backend-interface tests**

Run:

```powershell
pnpm --filter @sheeshcord/ui test -- src/lib/api.test.ts src/components/RoomScreen.test.ts src/lib/room.svelte.test.ts
```

Expected: IPC mapping, late pending-state recovery, two-click confirmation,
and mock/web no-op behavior pass.

- [ ] **Step 6: Commit**

```powershell
git add ui/src/lib/types.ts ui/src/lib/api.ts ui/src/lib/mock.ts ui/src/lib/web.ts ui/src/lib/room.svelte.ts ui/src/lib/janelas-auxiliares.svelte.ts ui/src/components/IndicadorAtualizacao.svelte ui/src/lib/api.test.ts ui/src/lib/room.svelte.test.ts ui/src/components/RoomScreen.test.ts
git commit -m "feat: prompt to apply UI update" -m "Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>"
```

### Task 7: Package UI releases and Store builds reproducibly

**Files:**
- Create: `scripts/package-ui-ota.ps1`
- Modify: `scripts/package-msix.ps1`
- Modify: `README.md`
- Test: generated OTA artifacts and release/MSIX feature checks

**Interfaces:**
- Consumes: a built `ui/dist` and the `ui/package.json` version.
- Produces `dist/ui-ota/ui-<version>.zip` and
  `dist/ui-ota/ui-manifest.json`.
- MSIX packaging can build the executable with the Store feature or retain the
  existing prebuilt-executable mode.

- [ ] **Step 1: Add a failing publication check**

Run the intended command before the script exists:

```powershell
.\scripts\package-ui-ota.ps1 -BaseUrl 'https://chat.microbates.com'
```

Expected: FAIL because `scripts/package-ui-ota.ps1` does not exist.

- [ ] **Step 2: Implement the UI artifact script**

`package-ui-ota.ps1` must run `pnpm --filter @sheeshcord/ui build`, read the
version from `ui/package.json`, ZIP the contents of `ui/dist` so `index.html`
is at archive root, compute a lowercase SHA-256, and emit:

```json
{
  "version": "<ui version>",
  "url": "https://chat.microbates.com/ui-<ui version>.zip",
  "sha256": "<64 lowercase hex>"
}
```

The script must fail if `ui/dist/index.html` or `ui/dist/ui-version.json` is
missing, if the metadata version differs from `ui/package.json`, or if the
BaseUrl is not HTTPS.

- [ ] **Step 3: Add the Store-feature build path**

In `scripts/package-msix.ps1`, add an optional `-Build` switch. When present,
set `CARGO_TARGET_DIR` to `C:\t` (unless explicitly set), run
`pnpm tauri build --no-bundle --no-default-features --features msstore`, and
then package `C:\t\release\sheeshcord-app.exe`. Preserve existing behavior
when `-Build` is omitted. Fail if both `msstore` and the default updater feature
are requested.

- [ ] **Step 4: Verify generated UI artifacts and package graphs**

Run:

```powershell
.\scripts\package-ui-ota.ps1 -BaseUrl 'https://chat.microbates.com'
$manifest = Get-Content dist/ui-ota/ui-manifest.json -Raw | ConvertFrom-Json
$actual = (Get-FileHash "dist/ui-ota/ui-$($manifest.version).zip" -Algorithm SHA256).Hash.ToLowerInvariant()
if ($manifest.sha256 -ne $actual) { throw "manifest hash mismatch" }
if ($manifest.url -ne "https://chat.microbates.com/ui-$($manifest.version).zip") { throw "manifest URL mismatch" }
$tree = cargo tree -e normal -p sheeshcord-app --no-default-features --features msstore
if ($tree -match 'tauri-plugin-updater') { throw "updater linked into MSIX build" }
```

Expected: ZIP, metadata, and Store dependency graph checks pass.

- [ ] **Step 5: Document operations and native compatibility**

Update `README.md` with: the distinction between UI OTA and native updater,
`package-ui-ota.ps1` upload instructions, required same-origin static hosting of
ZIP/manifest, `package-msix.ps1 -Build`, the explicit no-default-features
command, and `isNativeFeatureSupported` usage with a friendly Store-update
fallback. State that changing Rust IPC, native permissions, or native behavior
still requires a new MSIX and Microsoft Store release.

- [ ] **Step 6: Run final targeted verification**

Run:

```powershell
cargo test -p sheeshcord-app --lib
cargo check -p sheeshcord-app --no-default-features --features msstore
pnpm --filter @sheeshcord/ui test
pnpm --filter @sheeshcord/ui lint
pnpm --filter @sheeshcord/ui build
```

Expected: Rust tests/checks, UI tests/lint/build all exit 0 for the final diff.

- [ ] **Step 7: Commit**

```powershell
git add scripts/package-ui-ota.ps1 scripts/package-msix.ps1 README.md
git commit -m "docs: document OTA UI and Store packaging" -m "Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>"
```
