//! App Tauri do Sheeshcord. Os comandos seguem o CONTRACT.md e delegam a um
//! [`room::RoomService`], que usa `sheeshcord_core` com a mídia real de `crates/media`
//! (ou fontes sintéticas com `SHEESHCORD_FAKE_MEDIA=1`).

mod aux_windows;
pub mod model;
pub mod room;
pub mod ui_ota;
pub mod update;
mod window_bounds;

use std::sync::Arc;

use sheeshcord_core::{AudioSource, Dependencies, ScreenSource as ScreenCapture};
use sheeshcord_media::{
    FakeAudio, FakeScreen, HttpTokenProvider, LiveKitTransport, MediaHub, TransportOptions,
};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindowBuilder};

use model::{
    AudioDevices, DeviceKind, Participant, RoomState, ScreenPreset, ScreenSource,
    ViewerCredentials, EVENT_PARTICIPANTS, EVENT_STATE,
};
use room::{EventSink, RoomError, RoomService};
use ui_ota::{UiOtaService, UiOtaState, UiPaths, UiSelection, UiUpdateOutcome};

/// Variável de ambiente que troca microfone/tela reais por tom de 440 Hz e barras de cor.
pub const FAKE_MEDIA_ENV: &str = "SHEESHCORD_FAKE_MEDIA";

struct TauriSink(AppHandle);

impl EventSink for TauriSink {
    fn state(&self, state: &RoomState) {
        if let Err(err) = self.0.emit(EVENT_STATE, state) {
            tracing::warn!(%err, "falha ao emitir {EVENT_STATE}");
        }
    }

    fn participants(&self, participants: &[Participant]) {
        if let Err(err) = self.0.emit(EVENT_PARTICIPANTS, participants) {
            tracing::warn!(%err, "falha ao emitir {EVENT_PARTICIPANTS}");
        }
    }
}

fn fake_media_enabled() -> bool {
    std::env::var(FAKE_MEDIA_ENV).is_ok_and(|v| v == "1")
}

/// Liga/desliga a codificação da tela na GPU (`SHEESHCORD_HW_ENCODER`); ligada por padrão.
const HW_ENCODER_ENV: &str = "SHEESHCORD_HW_ENCODER";

fn hardware_encoder_enabled(value: Option<&str>) -> bool {
    !value.is_some_and(|v| {
        ["0", "off", "false"]
            .iter()
            .any(|off| v.trim().eq_ignore_ascii_case(off))
    })
}

/// Monta as dependências reais (LiveKit + servidor HTTP) com fontes de mídia reais
/// ou sintéticas.
fn media_dependencies(hub: &MediaHub, fake: bool) -> (Dependencies, Arc<LiveKitTransport>) {
    let (audio, screen): (Arc<dyn AudioSource>, Arc<dyn ScreenCapture>) = if fake {
        tracing::info!("{FAKE_MEDIA_ENV}=1: usando mídia sintética");
        (
            Arc::new(FakeAudio::new(hub.clone())),
            Arc::new(FakeScreen::new(hub.clone())),
        )
    } else {
        (
            Arc::new(sheeshcord_media::CpalAudio::new(hub.clone())),
            real_screen(hub),
        )
    };
    let transport = Arc::new(LiveKitTransport::with_options(
        hub.clone(),
        TransportOptions {
            hardware_encoder: hardware_encoder_enabled(
                std::env::var(HW_ENCODER_ENV).ok().as_deref(),
            ),
            ..TransportOptions::default()
        },
    ));
    let deps = Dependencies {
        tokens: Arc::new(HttpTokenProvider::new()),
        transport: transport.clone(),
        audio,
        screen,
    };
    (deps, transport)
}

#[cfg(windows)]
fn real_screen(hub: &MediaHub) -> Arc<dyn ScreenCapture> {
    Arc::new(sheeshcord_media::WgcScreen::new(hub.clone()))
}

#[cfg(not(windows))]
fn real_screen(hub: &MediaHub) -> Arc<dyn ScreenCapture> {
    tracing::warn!("captura de tela só existe no Windows; usando padrão de teste");
    Arc::new(FakeScreen::new(hub.clone()))
}

#[tauri::command]
async fn join_room(
    svc: State<'_, RoomService>,
    server_url: String,
    room: String,
    access_token: String,
) -> Result<(), RoomError> {
    svc.join_room(&server_url, &room, &access_token).await
}

#[tauri::command]
async fn update_access_token(
    svc: State<'_, RoomService>,
    access_token: String,
) -> Result<(), RoomError> {
    svc.update_access_token(&access_token).await
}

#[tauri::command]
async fn leave_room(svc: State<'_, RoomService>) -> Result<(), RoomError> {
    svc.leave_room().await
}

#[tauri::command]
async fn set_muted(svc: State<'_, RoomService>, muted: bool) -> Result<(), RoomError> {
    svc.set_muted(muted).await
}

#[tauri::command]
async fn set_deafened(svc: State<'_, RoomService>, deafened: bool) -> Result<(), RoomError> {
    svc.set_deafened(deafened).await
}

#[tauri::command]
async fn list_audio_devices(svc: State<'_, RoomService>) -> Result<AudioDevices, RoomError> {
    svc.list_audio_devices().await
}

#[tauri::command]
async fn select_audio_device(
    svc: State<'_, RoomService>,
    kind: DeviceKind,
    id: String,
) -> Result<(), RoomError> {
    svc.select_audio_device(kind, &id).await
}

#[tauri::command]
fn set_mic_volume(hub: State<'_, MediaHub>, percent: u32) {
    hub.set_mic_volume(percent);
}

#[tauri::command]
fn set_noise_suppression(hub: State<'_, MediaHub>, enabled: bool) {
    hub.set_noise_suppression(enabled);
}

#[tauri::command]
fn set_mic_sensitivity(hub: State<'_, MediaHub>, percent: u32) {
    hub.set_mic_sensitivity(percent);
}

/// Nível do microfone em dBFS (antes do corte da sensibilidade); `-100` sem sinal.
#[tauri::command]
fn mic_level(hub: State<'_, MediaHub>) -> f32 {
    hub.mic_level_dbfs()
}

#[tauri::command]
fn set_participant_volume(hub: State<'_, MediaHub>, id: String, percent: u32) {
    hub.set_participant_volume(&id, percent);
}

#[tauri::command]
fn set_screen_volume(hub: State<'_, MediaHub>, id: String, percent: u32) {
    hub.set_screen_volume(&id, percent);
}

#[tauri::command]
fn select_screen_audio(hub: State<'_, MediaHub>, window: tauri::WebviewWindow, id: Option<String>) {
    hub.select_screen_audio(window.label(), id.as_deref());
}

#[tauri::command]
async fn list_screen_sources(svc: State<'_, RoomService>) -> Result<Vec<ScreenSource>, RoomError> {
    svc.list_screen_sources().await
}

#[tauri::command]
async fn start_screen_share(
    svc: State<'_, RoomService>,
    source_id: String,
    preset: ScreenPreset,
    with_audio: bool,
) -> Result<(), RoomError> {
    svc.start_screen_share(&source_id, preset, with_audio).await
}

#[tauri::command]
async fn stop_screen_share(svc: State<'_, RoomService>) -> Result<(), RoomError> {
    svc.stop_screen_share().await
}

#[tauri::command]
async fn list_cameras() -> Result<Vec<sheeshcord_core::Device>, String> {
    #[cfg(windows)]
    {
        LiveKitTransport::list_cameras().await
    }
    #[cfg(not(windows))]
    {
        Ok(vec![])
    }
}

#[tauri::command]
async fn start_camera(
    svc: State<'_, RoomService>,
    transport: State<'_, Arc<LiveKitTransport>>,
    app: AppHandle,
    call_id: String,
    device_id: Option<String>,
) -> Result<(), String> {
    if svc.joined().map_err(|error| error.to_string())?.room != call_id {
        return Err(RoomError::NotConnected.to_string());
    }
    #[cfg(windows)]
    {
        transport
            .start_camera(&call_id, device_id, move |error| {
                let _ = app.emit("room://camera-error", error);
            })
            .await
    }
    #[cfg(not(windows))]
    {
        let _ = (transport, app, device_id);
        Err("A câmera está disponível no Windows.".into())
    }
}

#[tauri::command]
async fn stop_camera(transport: State<'_, Arc<LiveKitTransport>>) -> Result<(), String> {
    #[cfg(windows)]
    {
        transport.stop_camera().await
    }
    #[cfg(not(windows))]
    {
        let _ = transport;
        Ok(())
    }
}

#[tauri::command]
async fn viewer_credentials(
    svc: State<'_, RoomService>,
    tokens: State<'_, HttpTokenProvider>,
) -> Result<ViewerCredentials, RoomError> {
    let joined = svc.joined()?;
    let creds = tokens
        .fetch_viewer_token(&joined)
        .await
        .map_err(|e| RoomError::Token(e.to_string()))?;
    Ok(ViewerCredentials {
        url: creds.url,
        token: creds.token,
    })
}

/// O WebView2 ignora `autocomplete="off"` e mostra nomes digitados antes; desliga as sugestões.
#[cfg(windows)]
fn desligar_autofill(janela: &tauri::WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings4;
    use windows_core::Interface;

    let _ = janela.with_webview(|wv| unsafe {
        let ajustes = wv
            .controller()
            .CoreWebView2()
            .and_then(|core| core.Settings())
            .and_then(|s| s.cast::<ICoreWebView2Settings4>());
        if let Ok(ajustes) = ajustes {
            let _ = ajustes.SetIsGeneralAutofillEnabled(false);
        }
    });
}

#[cfg(not(windows))]
fn desligar_autofill(_janela: &tauri::WebviewWindow) {}

#[tauri::command]
fn get_native_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

#[tauri::command]
fn get_pending_ui_update(state: State<'_, UiOtaState>) -> Option<String> {
    state.pending_version()
}

#[tauri::command]
fn restart_for_ui_update(app: AppHandle, state: State<'_, UiOtaState>) -> Result<(), String> {
    if state.pending_version().is_none() {
        Err("nenhuma atualização de interface pronta".into())
    } else {
        app.restart()
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(feature = "standalone-updater")]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());

    ui_ota::protocol::register(builder)
        .on_window_event(aux_windows::evento)
        .setup(|app| {
            let ui_state = UiOtaState::default();
            app.manage(ui_state.clone());
            let bundled_version = match app.asset_resolver().get("ui-version.json".into()) {
                Some(asset) => match ui_ota::parse_bundled_ui_version(asset.bytes()) {
                    Ok(version) => Some(version),
                    Err(error) => {
                        tracing::warn!(%error, "ui-version.json incluído é inválido; OTA desativado nesta execução");
                        None
                    }
                },
                None => {
                    tracing::warn!("ui-version.json não encontrado no bundle; OTA desativado nesta execução");
                    None
                }
            };
            let paths = match UiPaths::from_app(app.handle()) {
                Ok(paths) => Some(paths),
                Err(error) => {
                    tracing::warn!(%error, "não foi possível resolver o cache da interface; usando bundle");
                    None
                }
            };
            let selection = match (&paths, &bundled_version) {
                (Some(paths), Some(version)) => ui_ota::select_ui_at_startup(paths, version),
                _ => UiSelection::Bundled,
            };
            app.manage(selection);
            if let (Some(paths), Some(version)) = (paths, bundled_version) {
                match UiOtaService::new(paths, ui_state) {
                    Ok(service) => {
                        let handle = app.handle().clone();
                        tauri::async_runtime::spawn(async move {
                            match service.check_and_activate(&version).await {
                                Ok(UiUpdateOutcome::Updated { version }) => {
                                    if let Err(error) =
                                        handle.emit("ui://update-ready", serde_json::json!({ "version": version }))
                                    {
                                        tracing::warn!(%error, "falha ao emitir ui://update-ready");
                                    }
                                }
                                Ok(UiUpdateOutcome::Current) => {}
                                Err(error) => tracing::warn!(%error, "falha ao atualizar interface; mantendo versão atual"),
                            }
                        });
                    }
                    Err(error) => tracing::warn!(%error, "falha ao criar cliente OTA; mantendo interface atual"),
                }
            }
            let updater = update::UpdateService::new();
            #[cfg(feature = "standalone-updater")]
            let run_updater =
                !cfg!(debug_assertions) && updater.state() == update::UpdateState::Idle;
            app.manage(updater);
            #[cfg(feature = "standalone-updater")]
            if run_updater {
                tauri::async_runtime::spawn(update::run(app.handle().clone()));
            }
            let sink = Arc::new(TauriSink(app.handle().clone()));
            let hub = MediaHub::default();
            let (deps, transport) = media_dependencies(&hub, fake_media_enabled());
            app.manage(hub);
            app.manage(transport);
            // O controlador da sala cria tarefas Tokio: precisa do runtime do Tauri.
            let service =
                tauri::async_runtime::block_on(async move { RoomService::new(deps, sink) });
            app.manage(service);
            app.manage(HttpTokenProvider::new());
            let main = app
                .config()
                .app
                .windows
                .iter()
                .find(|window| window.label == "main")
                .expect("main window configured")
                .clone();
            #[cfg(not(dev))]
            let main = {
                let mut main = main;
                main.url = ui_ota::protocol::app_webview_url();
                main
            };
            let janela = WebviewWindowBuilder::from_config(app.handle(), &main)?.build()?;
            desligar_autofill(&janela);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            aux_windows::auxiliar,
            window_bounds::set_window_bounds,
            join_room,
            update_access_token,
            leave_room,
            set_muted,
            set_deafened,
            list_audio_devices,
            select_audio_device,
            set_mic_volume,
            set_noise_suppression,
            set_mic_sensitivity,
            mic_level,
            set_participant_volume,
            set_screen_volume,
            select_screen_audio,
            list_screen_sources,
            start_screen_share,
            stop_screen_share,
            viewer_credentials,
            list_cameras,
            start_camera,
            stop_camera,
            update::update_state,
            update::install_update,
            update::check_update_now,
            update::app_version,
            get_native_version,
            get_pending_ui_update,
            restart_for_ui_update,
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o μChat");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardware_encoder_env_switch() {
        assert!(hardware_encoder_enabled(None));
        assert!(hardware_encoder_enabled(Some("1")));
        for off in ["0", "off", "FALSE"] {
            assert!(!hardware_encoder_enabled(Some(off)));
        }
    }
}
