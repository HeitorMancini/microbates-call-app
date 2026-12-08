//! Atualização OTA: baixa a versão nova em segundo plano e só instala quando o usuário pede.

use std::sync::Mutex;
#[cfg(feature = "standalone-updater")]
use std::time::Duration;

use serde::Serialize;
#[cfg(feature = "standalone-updater")]
use tauri::Emitter;
use tauri::{AppHandle, Manager};
#[cfg(feature = "standalone-updater")]
use tauri_plugin_updater::{Update, UpdaterExt};

#[cfg(all(feature = "standalone-updater", feature = "msstore"))]
compile_error!(
    "standalone-updater and msstore are mutually exclusive; pass --no-default-features when building with --features msstore"
);

pub const EVENT_UPDATE: &str = "update://state";
#[cfg(feature = "standalone-updater")]
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(10);
#[cfg(feature = "standalone-updater")]
const CHECK_EVERY: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum UpdateState {
    Idle,
    ManagedByStore,
    Downloading { percent: Option<u8> },
    Ready { version: String },
}

#[cfg(any(feature = "standalone-updater", test))]
fn percent(downloaded: u64, total: Option<u64>) -> Option<u8> {
    let total = total.filter(|&t| t > 0)?;
    Some((downloaded.min(total) * 100 / total) as u8)
}

pub struct UpdateService {
    state: Mutex<UpdateState>,
    #[cfg(feature = "standalone-updater")]
    pending: Mutex<Option<(Update, Vec<u8>)>>,
}

#[cfg(all(feature = "standalone-updater", windows))]
fn has_package_identity() -> bool {
    use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
    use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;

    let mut length = 0;
    // A chamada sem buffer só mede o nome. Um app fora de MSIX não tem identidade.
    unsafe { GetCurrentPackageFullName(&mut length, None) == ERROR_INSUFFICIENT_BUFFER }
}

#[cfg(all(feature = "standalone-updater", not(windows)))]
fn has_package_identity() -> bool {
    false
}

impl UpdateService {
    pub fn new() -> Self {
        #[cfg(feature = "msstore")]
        let state = UpdateState::ManagedByStore;
        #[cfg(all(feature = "standalone-updater", not(feature = "msstore")))]
        let state = if has_package_identity() {
            UpdateState::ManagedByStore
        } else {
            UpdateState::Idle
        };
        #[cfg(not(any(feature = "standalone-updater", feature = "msstore")))]
        let state = UpdateState::Idle;
        Self {
            state: Mutex::new(state),
            #[cfg(feature = "standalone-updater")]
            pending: Mutex::new(None),
        }
    }

    pub fn state(&self) -> UpdateState {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    #[cfg(feature = "standalone-updater")]
    fn set(&self, app: &AppHandle, next: UpdateState) {
        {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if *state == next {
                return;
            }
            *state = next.clone();
        }
        if let Err(err) = app.emit(EVENT_UPDATE, &next) {
            tracing::warn!(%err, "falha ao emitir {EVENT_UPDATE}");
        }
    }

    #[cfg(feature = "standalone-updater")]
    fn take_pending(&self) -> Option<(Update, Vec<u8>)> {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }
}

impl Default for UpdateService {
    fn default() -> Self {
        Self::new()
    }
}

/// Devolve `true` quando há versão nova (já baixada ou em andamento).
#[cfg(feature = "standalone-updater")]
async fn check_once(app: &AppHandle) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    let svc = app.state::<UpdateService>();
    match svc.state() {
        UpdateState::ManagedByStore => return Ok(false),
        UpdateState::Ready { .. } | UpdateState::Downloading { .. } => return Ok(true),
        UpdateState::Idle => {}
    }
    let Some(update) = app.updater()?.check().await? else {
        return Ok(false);
    };
    svc.set(app, UpdateState::Downloading { percent: None });
    let mut downloaded = 0u64;
    let progress_app = app.clone();
    let result = update
        .download(
            move |chunk, total| {
                downloaded += chunk as u64;
                progress_app.state::<UpdateService>().set(
                    &progress_app,
                    UpdateState::Downloading {
                        percent: percent(downloaded, total),
                    },
                );
            },
            || {},
        )
        .await;
    match result {
        Ok(bytes) => {
            let version = update.version.clone();
            *svc.pending.lock().unwrap_or_else(|e| e.into_inner()) = Some((update, bytes));
            svc.set(app, UpdateState::Ready { version });
            Ok(true)
        }
        Err(e) => {
            svc.set(app, UpdateState::Idle);
            Err(e.into())
        }
    }
}

/// Verifica logo após abrir e depois periodicamente; falhas só vão para o log.
#[cfg(feature = "standalone-updater")]
pub async fn run(app: AppHandle) {
    tokio::time::sleep(FIRST_CHECK_DELAY).await;
    loop {
        if let Err(err) = check_once(&app).await {
            tracing::warn!(%err, "verificação de atualização falhou");
        }
        tokio::time::sleep(CHECK_EVERY).await;
    }
}

/// Verificação manual (botão das Configurações). `true` = há versão nova.
#[tauri::command]
pub async fn check_update_now(app: AppHandle) -> Result<bool, String> {
    #[cfg(feature = "standalone-updater")]
    {
        return check_once(&app).await.map_err(|e| e.to_string());
    }
    #[cfg(feature = "msstore")]
    {
        let _ = app;
        return Ok(store_has_downloadable_update());
    }
    #[cfg(not(any(feature = "standalone-updater", feature = "msstore")))]
    {
        let _ = app;
        Ok(false)
    }
}

#[tauri::command]
pub fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
pub fn update_state(svc: tauri::State<'_, UpdateService>) -> UpdateState {
    svc.state()
}

/// Instala a atualização já baixada e reinicia o app.
#[tauri::command]
pub fn install_update(app: AppHandle, svc: tauri::State<'_, UpdateService>) -> Result<(), String> {
    #[cfg(feature = "standalone-updater")]
    {
        let (update, bytes) = svc
            .take_pending()
            .ok_or_else(|| "nenhuma atualização pronta".to_owned())?;
        update.install(bytes).map_err(|e| e.to_string())?;
        return app.restart();
    }
    #[cfg(feature = "msstore")]
    {
        let _ = (app, svc);
        return Err(store_install_error().to_owned());
    }
    #[cfg(not(any(feature = "standalone-updater", feature = "msstore")))]
    {
        let _ = (app, svc);
        Err("nenhuma atualização pronta".to_owned())
    }
}

#[cfg(feature = "msstore")]
fn store_has_downloadable_update() -> bool {
    false
}

#[cfg(feature = "msstore")]
fn store_install_error() -> &'static str {
    "A atualização do aplicativo é gerenciada pela Microsoft Store."
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn percent_is_clamped_and_needs_a_known_total() {
        assert_eq!(percent(50, Some(200)), Some(25));
        assert_eq!(percent(300, Some(200)), Some(100));
        assert_eq!(percent(10, None), None);
        assert_eq!(percent(10, Some(0)), None);
    }

    #[test]
    fn state_serializes_with_a_status_tag() {
        assert_eq!(
            serde_json::to_value(UpdateState::Ready {
                version: "1.2.3".into()
            })
            .unwrap(),
            json!({ "status": "ready", "version": "1.2.3" })
        );
        assert_eq!(
            serde_json::to_value(UpdateState::Downloading { percent: Some(4) }).unwrap(),
            json!({ "status": "downloading", "percent": 4 })
        );
        assert_eq!(
            serde_json::to_value(UpdateState::Idle).unwrap(),
            json!({ "status": "idle" })
        );
    }

    #[cfg(feature = "msstore")]
    #[test]
    fn msstore_state_is_managed_and_install_is_unavailable() {
        assert_eq!(UpdateService::new().state(), UpdateState::ManagedByStore);
        assert!(!store_has_downloadable_update());
        assert_eq!(
            store_install_error(),
            "A atualização do aplicativo é gerenciada pela Microsoft Store."
        );
    }
}
