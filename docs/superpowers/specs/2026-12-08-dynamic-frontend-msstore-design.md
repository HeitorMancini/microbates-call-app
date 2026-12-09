# Dynamic Frontend OTA for MSIX — design

**Status:** aprovado para planejamento.

## Intent and why

The Windows desktop shell must remain a Store-managed native binary while visual
changes to the web interface can be published independently. The app must use a
locally cached, server-published UI when one is valid, and it must continue to use
the compiled-in `ui/dist/` assets when the cache is absent, invalid, or the OTA
service is unavailable.

## Goals

- Check `https://chat.microbates.com/ui-manifest.json` at startup.
- Download, hash, extract, and activate a newer UI package without writing inside
  `WindowsApps`.
- Never replace the currently active UI tree in place.
- Keep the currently running WebView on one UI version; activate an update for the
  next app launch.
- Notify the frontend after activation with the new UI version, while allowing
  an explicit, user-confirmed restart to consume it.
- Serve cache and bundle through one trusted Tauri custom protocol.
- Let remote UI gate native-only features by the installed Rust binary version.
- Exclude `tauri-plugin-updater` entirely from the MSIX build.
- Keep `tauri dev`, standalone NSIS builds, browser/PWA builds, and all current
  Tauri commands working.
- Preserve the existing update-command API in MSIX as Store-managed stubs even
  though the updater plugin is absent.

## Non-goals

- Updating native code, DLLs, permissions, or `WindowsApps` content without Store
  certification.
- Navigating the WebView directly to the remote site or granting a public HTTPS
  origin access to Tauri IPC.
- Binary updater behavior inside Store-managed installations.
- Automatic rollback, staged percentage rollout, UI signing, or UI delta updates.
- Showing an in-app download progress surface.

## Anti-goals

- A partially extracted package becoming active.
- A network failure causing a blank window.
- Remote websites gaining IPC access.
- Mixing JS/CSS files from two UI versions during one process lifetime.
- Downloaded ZIP paths escaping the configured UI data directory.
- Trusting a hash supplied by the same manifest without verifying the downloaded
  bytes first.

## Constraints

- Native version: the Cargo workspace version, currently `0.8.5`.
- UI manifest fields are `version` (semver), `url` (HTTPS), and `sha256`
  (64 lowercase or uppercase hexadecimal characters).
- Manifest endpoint: `https://chat.microbates.com/ui-manifest.json`.
- Cache root: `app.path().app_local_data_dir()/ui/`.
- Bundled UI baseline: `ui/package.json` version, emitted as
  `ui/dist/ui-version.json` during every Vite build.
- Store package location is read-only; no code in this design writes to
  `WindowsApps`.
- Tauri v2 is authoritative for protocol registration, asset resolution, paths,
  and capability matching.
- The UI served by the custom protocol is privileged application content: its
  manifest server must be treated as a trusted deployment origin.
- Only local application origins may receive the existing Tauri capability; no
  `remote.urls` entry is added for an HTTPS origin.
- Store builds use an explicit Cargo feature invocation with no default
  standalone updater feature.
- Windows release commands continue to use the short `C:\t` Cargo target path.

## Current state

The frontend is a Svelte/Vite workspace in `ui/`; production Tauri assets come
from `ui/dist/`, and development uses `http://localhost:5173`. `main.ts` already
detects Tauri and routes commands through `@tauri-apps/api`. Main and auxiliary
windows all use local app assets today.

The Rust backend registers its commands in `src-tauri/src/lib.rs`. It already has
`update.rs` for native standalone-binary updates and a package-identity check
that avoids running that updater inside MSIX. However, `tauri-plugin-updater` is
still linked into every binary. The current `scripts/package-msix.ps1` packages an
already-built executable and does not select an MSIX-specific Cargo feature.

`src-tauri/capabilities/default.json` is scoped to the `main`, `call`, and
`configuracoes` windows and grants core window/event permissions. No external
remote origin is allowed. Custom app commands are exposed only through the app's
invoke handler; the protocol remains a local application URL, not an IPC grant to
the manifest server.

## Approaches considered

1. **Navigate directly to the remote web app.** This keeps the UI entirely on the
   server, but it changes the origin, requires dangerous remote IPC
   configuration, exposes the UI to outages at every navigation, and weakens the
   local/cache security boundary. Rejected.
2. **Overwrite `ui/` in place after download.** This is smaller, but an interrupted
   replacement can leave mixed or missing assets, and directory replacement is
   awkward to make reliable on Windows when a file is in use. Rejected.
3. **Versioned cache plus an atomic active pointer, served by one local custom
   protocol.** Each update is extracted into a fresh immutable directory under
   `ui/releases/`. A small active marker is atomically replaced only after full
   validation. At startup the protocol captures either that release directory or
   the bundled asset resolver for the entire process. Selected and approved.

## Design

### Cache lifecycle

The backend creates a `UiRuntime` during setup:

```text
app_local_data_dir/
  ui/
    active.json
    releases/
      0.3.2-<hash-prefix>-<unique-id>/
        index.html
        assets/...
    staging/
      <random>/
```

At process startup, `UiRuntime::load`:

1. Reads and validates `active.json`.
2. Accepts it only when its versioned release path remains inside `ui/releases/`
   and the extracted file inventory matches the fingerprint in the marker.
   The fingerprint covers file paths and SHA-256 digests, including `index.html`.
3. Selects that immutable directory for this process, or selects the compiled-in
   asset resolver as fallback.
4. Starts the manifest check asynchronously after the WebView can open.

The current process never changes its selected root. A successful update writes a
new `active.json` for the next launch, so requests within one process cannot mix
old and new chunks. A previous active release remains available until a future
cleanup task; cleanup during installation is deliberately out of scope.

After activation, the backend stores the pending version in memory, emits
`ui://update-ready` with `{ version }`, and exposes
`get_pending_ui_update() -> Option<String>` so a newly mounted frontend cannot
miss an event. `restart_for_ui_update()` restarts only when that pending version
exists. The frontend asks for confirmation before invoking it, because restarting
ends an active call.

### Manifest and package validation

The updater accepts only an HTTPS manifest response with the three required
fields and a valid semantic version with higher precedence than the active UI
version (build metadata is ignored). It
downloads the declared HTTPS URL to the staging area, computes SHA-256 over the
ZIP bytes, compares the digest using constant-time-capable byte equality, and
only then opens the archive.

When no valid active marker exists, "active UI version" means the version read
from the bundled `ui-version.json`. A manifest version equal to or older than
that baseline is not installed. Only a verified cache's marker version is used
for update comparison.

Extraction rejects absolute paths, `..`, separators that could be interpreted
outside the target, duplicate normalized output paths, symlinks, unsupported
entry types, and aggregate expansion over a fixed sensible limit. It verifies
that the extracted directory contains `index.html`, fingerprints its files,
closes all handles, and atomically renames the staging directory into
`ui/releases/<version>-<hash-prefix>-<unique-id>`. The active marker contains
that directory and fingerprint, and is atomically replaced last. If activation
is interrupted, a retry publishes to a fresh directory rather than trusting or
overwriting the orphan. Older cached markers without a fingerprint fall back to
the bundle and can be refreshed through the usual update check.

Failures are logged and leave the currently active marker untouched. The running
UI remains the fallback or prior cache without surfacing a false success state.

### Custom protocol

Override the built-in `tauri` URI scheme in the production Tauri builder. The
handler normalizes and allows only file paths beneath the startup-selected
cache root. It resolves directory/index requests, sets a MIME type, and returns
404 for missing files. If the startup selection is bundled assets, it resolves
the same path from Tauri's asset resolver.

Main, `call`, and `configuracoes` windows use Tauri app URLs, preserving the
original app origin and its WebView storage (`http://tauri.localhost` on
Windows). Development uses the Vite `devUrl` without registering the override
or running cache selection or activation. No code uses a remote HTTPS page as
the WebView origin.

### Pages publication

Retain the generated manifest and immutable ZIPs in `pages/ui-ota/` on `main`.
The Pages workflow validates the manifest and its archive and adds all retained
ZIPs and the manifest to each deployment after the PWA build. The desktop OTA
artifacts are not part of the native bundle or the PWA precache.

### Native compatibility

Add `get_native_version() -> String`, returning exactly
`env!("CARGO_PKG_VERSION")`. Add `ui/src/lib/native-capabilities.ts` with:

```ts
isNativeFeatureSupported(minVersion: string): Promise<boolean>
```

The helper returns `false` outside Tauri, validates `minVersion` as semver,
memoizes the native-version lookup, tries `get_native_version`, and falls back
to the already-existing `app_version` command for compatible older shells. If
neither IPC command is available, it returns `false` so the UI can hide the
feature or show a friendly Store-update prompt rather than crashing.

### IPC boundary

Keep `capabilities/default.json` local-only and attached to the three known
window labels. Add only any explicitly required core protocol permissions if
Tauri's generated manifest requires them; do not add `remote.urls`,
`dangerousRemoteDomainIpcAccess`, wildcard windows, shell, filesystem, HTTP, or
plugin permissions. The downloaded files gain no additional capability beyond
the normal local window because the trust boundary is enforced by the custom
protocol origin and the fixed window labels.

### Standalone updater feature

Make `tauri-plugin-updater` optional and gate its implementation imports,
plugin registration, download state, and background task behind a default
standalone feature. The update command module itself remains available for
Store-compatible stubs. Store builds run:

```powershell
pnpm tauri build --no-bundle --no-default-features --features msstore
```

The `msstore` feature does not implement an alternate updater; in that build the
plugin implementation, its types, and its dependency are absent. The existing
update command surface remains compiled as Store-managed stubs:
`update_state`/`check_update_now` report no downloadable binary update and
`install_update` reports "managed by Microsoft Store". `app_version` remains
common code. The standalone/default release continues to use the existing
updater and release workflow unchanged.

## Proposed file map

```text
src-tauri/Cargo.toml
  - optional OTA/runtime dependencies
  - optional standalone updater dependency
  - default/standalone/msstore features

src-tauri/src/lib.rs
  - register the UI protocol and get_native_version
  - gate updater wiring by feature
  - initialize UiRuntime during setup

src-tauri/src/aux_windows.rs
  - select Vite app URL in debug and custom protocol in release

src-tauri/src/ui_ota/mod.rs
  - startup selection, manifest check, active marker swap, pending update IPC

src-tauri/src/ui_ota/archive.rs
  - streaming hash and safe ZIP extraction

src-tauri/src/ui_ota/protocol.rs
  - cache/bundle URI resolution and responses

src-tauri/src/update.rs
  - common Store-safe commands plus feature-gated standalone updater internals

src-tauri/tauri.conf.json
  - production custom-protocol entry configuration if required by verified
    Tauri v2 behavior

src-tauri/capabilities/default.json
  - explicitly preserve local-only IPC for known windows

ui/src/lib/native-capabilities.ts
  - native version lookup and semver feature gate

ui/src/lib/native-capabilities.test.ts
  - version, fallback, web, invalid input, and unavailable-command behavior

ui/src/lib/types.ts, ui/src/lib/api.ts, ui/src/lib/room.svelte.ts
  - pending UI update query/event/restart contract and state

ui/src/components/IndicadorAtualizacao.svelte
  - ready-UI notice with call-ending confirmation

ui/vite.config.ts
  - emit ui-version.json from ui/package.json

scripts/package-msix.ps1
  - optionally build with the Store-specific feature before packaging

scripts/package-ui-ota.ps1
  - build ui/dist, produce the versioned ZIP, and emit ui-manifest.json

README.md
  - standalone versus MSIX build and OTA manifest/package publication
```

Exact protocol response and Tauri builder APIs are to be verified against the
installed Tauri v2.12 dependency while implementing, but the file ownership and
security invariants above are fixed.

## Verification

The plan must prove:

- a valid ZIP with the declared hash becomes active for a later process;
- a wrong hash, malformed path, symlink, oversized extraction, or missing
  `index.html` never changes the active marker;
- protocol requests cannot leave the selected release directory;
- corrupt/missing cache and offline startup use bundled assets;
- two update requests cannot activate an incomplete or mixed release;
- a ready UI version is discoverable by late event subscribers and command
  queries, and restart requires user confirmation;
- `tauri dev` still uses Vite/HMR;
- all current commands work from main and auxiliary custom-protocol windows;
- external HTTPS origins receive no local Tauri capability;
- native feature gating handles supported, older, web, missing-command, and
  invalid-semver cases;
- an MSIX-feature Cargo build contains no `tauri-plugin-updater`;
- the default standalone build retains the existing updater behavior.
