//! Screen capture through Windows.Graphics.Capture (`windows-capture`).
//!
//! Source ids: `monitor:<1-based index>` and `window:<HWND>`.

#[cfg(windows)]
pub use imp::WgcScreen;

#[cfg(windows)]
mod imp {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use async_trait::async_trait;
    use sheeshcord_core::{
        BoxError, ScreenPreset, ScreenSource, ScreenSourceInfo, ScreenSourceKind,
    };
    use windows::Graphics::Capture::{GraphicsCaptureAccess, GraphicsCaptureAccessKind};
    use windows::Security::Authorization::AppCapabilityAccess::AppCapabilityAccessStatus;
    use windows::Win32::Foundation::{E_ACCESSDENIED, E_NOTIMPL};
    use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
    use windows_capture::capture::{
        CaptureControl, Context, GraphicsCaptureApiError, GraphicsCaptureApiHandler,
    };
    use windows_capture::frame::Frame;
    use windows_capture::graphics_capture_api::{
        Error as SessionError, GraphicsCaptureApi, InternalCaptureControl,
    };
    use windows_capture::monitor::Monitor;
    use windows_capture::settings::{
        ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
        GraphicsCaptureItemType, MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
    };
    use windows_capture::window::Window;

    use crate::hub::{lock, MediaHub};
    use crate::screen_audio::{pid_for_hwnd, AudioTarget, ScreenAudioCapture};

    struct Handler {
        hub: MediaHub,
        interval: Duration,
        last: Option<Instant>,
    }

    impl GraphicsCaptureApiHandler for Handler {
        type Flags = (MediaHub, u32);
        type Error = BoxError;

        fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
            let (hub, fps) = ctx.flags;
            Ok(Self {
                hub,
                interval: Duration::from_secs(1) / fps.max(1),
                last: None,
            })
        }

        fn on_frame_arrived(
            &mut self,
            frame: &mut Frame,
            _control: InternalCaptureControl,
        ) -> Result<(), Self::Error> {
            let now = Instant::now();
            // Small tolerance so 60 Hz displays still deliver 60 fps for the 60 fps preset.
            if self.last.is_some_and(|last| {
                now.duration_since(last) + Duration::from_millis(2) < self.interval
            }) {
                return Ok(());
            }
            self.last = Some(now);
            let mut buffer = frame.buffer()?;
            let (width, height, pitch) = (buffer.width(), buffer.height(), buffer.row_pitch());
            self.hub
                .push_screen_bgra(width, height, pitch, buffer.as_raw_buffer());
            Ok(())
        }
    }

    enum Target {
        Monitor(Monitor),
        Window(Window),
    }

    fn resolve(source_id: &str) -> Result<Target, BoxError> {
        if let Some(index) = source_id.strip_prefix("monitor:") {
            return Ok(Target::Monitor(Monitor::from_index(index.parse()?)?));
        }
        if let Some(hwnd) = source_id.strip_prefix("window:") {
            let window = Window::from_raw_hwnd(hwnd.parse::<usize>()? as *mut std::ffi::c_void);
            if !window.is_valid() {
                return Err(format!("janela indisponível: {source_id}").into());
            }
            return Ok(Target::Window(window));
        }
        Err(format!("fonte de tela desconhecida: {source_id}").into())
    }

    fn border_settings() -> DrawBorderSettings {
        // The capability check and consent prompt both use WinRT on this worker.
        if let Err(error) = unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
            tracing::debug!(%error, "borderless screen capture unavailable; using system border");
            return DrawBorderSettings::Default;
        }
        let border = match GraphicsCaptureApi::is_border_settings_supported() {
            Ok(true) => {
                let status = GraphicsCaptureAccess::RequestAccessAsync(
                    GraphicsCaptureAccessKind::Borderless,
                )
                .and_then(|operation| operation.join());
                match status {
                    Ok(AppCapabilityAccessStatus::Allowed) => DrawBorderSettings::WithoutBorder,
                    Ok(_) => DrawBorderSettings::Default,
                    Err(error) => {
                        tracing::debug!(%error, "borderless screen capture unavailable; using system border");
                        DrawBorderSettings::Default
                    }
                }
            }
            _ => DrawBorderSettings::Default,
        };
        unsafe { RoUninitialize() };
        border
    }

    fn settings<T>(
        item: T,
        flags: (MediaHub, u32),
        border: DrawBorderSettings,
    ) -> Settings<(MediaHub, u32), T>
    where
        T: TryInto<windows_capture::settings::GraphicsCaptureItemType>,
    {
        Settings::new(
            item,
            CursorCaptureSettings::Default,
            border,
            SecondaryWindowSettings::Default,
            MinimumUpdateIntervalSettings::Default,
            DirtyRegionSettings::Default,
            ColorFormat::Bgra8,
            flags,
        )
    }

    fn start_capture<T>(
        item: T,
        flags: (MediaHub, u32),
        border: DrawBorderSettings,
    ) -> Result<CaptureControl<Handler, BoxError>, GraphicsCaptureApiError<BoxError>>
    where
        T: TryInto<GraphicsCaptureItemType> + Copy + Send + 'static,
    {
        let result = Handler::start_free_threaded(settings(item, flags.clone(), border));
        if border != DrawBorderSettings::Default
            && match &result {
                Err(GraphicsCaptureApiError::GraphicsCaptureApiError(
                    SessionError::BorderConfigUnsupported,
                )) => true,
                Err(GraphicsCaptureApiError::GraphicsCaptureApiError(
                    SessionError::WindowsError(error),
                )) => {
                    matches!(error.code(), E_ACCESSDENIED | E_NOTIMPL)
                }
                _ => false,
            }
        {
            return Handler::start_free_threaded(settings(
                item,
                flags,
                DrawBorderSettings::Default,
            ));
        }
        result
    }

    /// Whose audio goes with `source_id`: a window's own app, or the whole system without
    /// this app (`own_pid`) for a monitor. `None` when the owner cannot be determined.
    fn audio_target(
        source_id: &str,
        own_pid: u32,
        window_pid: impl Fn(isize) -> Option<u32>,
    ) -> Option<AudioTarget> {
        if source_id.starts_with("monitor:") {
            return Some(AudioTarget::ExcludeProcess(own_pid));
        }
        let hwnd = source_id.strip_prefix("window:")?.parse::<usize>().ok()?;
        window_pid(hwnd as isize).map(AudioTarget::IncludeProcess)
    }

    /// [`ScreenSource`] backed by Windows.Graphics.Capture (Windows 10 1903+).
    pub struct WgcScreen {
        hub: MediaHub,
        control: Mutex<Option<CaptureControl<Handler, BoxError>>>,
        audio: Mutex<Option<ScreenAudioCapture>>,
    }

    impl WgcScreen {
        pub fn new(hub: MediaHub) -> Self {
            Self {
                hub,
                control: Mutex::new(None),
                audio: Mutex::new(None),
            }
        }

        fn stop_capture(&self) {
            lock(&self.audio).take();
            let control = lock(&self.control).take();
            if let Some(control) = control {
                if let Err(e) = control.stop() {
                    tracing::warn!(error = %e, "failed to stop screen capture");
                }
            }
        }
    }

    impl Drop for WgcScreen {
        fn drop(&mut self) {
            self.stop_capture();
        }
    }

    fn list_sources() -> Result<Vec<ScreenSourceInfo>, BoxError> {
        let mut sources = Vec::new();
        for (i, monitor) in Monitor::enumerate()?.iter().enumerate() {
            let name = monitor
                .name()
                .or_else(|_| monitor.device_name())
                .unwrap_or_else(|_| format!("Monitor {}", i + 1));
            sources.push(ScreenSourceInfo {
                id: format!("monitor:{}", i + 1),
                name,
                kind: ScreenSourceKind::Monitor,
            });
        }
        for window in Window::enumerate()? {
            if !window.is_valid() {
                continue;
            }
            let Ok(title) = window.title() else { continue };
            if title.trim().is_empty() {
                continue;
            }
            sources.push(ScreenSourceInfo {
                id: format!("window:{}", window.as_raw_hwnd() as usize),
                name: title,
                kind: ScreenSourceKind::Window,
            });
        }
        Ok(sources)
    }

    #[async_trait]
    impl ScreenSource for WgcScreen {
        async fn list_sources(&self) -> Result<Vec<ScreenSourceInfo>, BoxError> {
            tokio::task::spawn_blocking(list_sources).await?
        }

        async fn start(
            &self,
            source_id: &str,
            preset: ScreenPreset,
            with_audio: bool,
        ) -> Result<(), BoxError> {
            self.stop_capture();
            let flags = (self.hub.clone(), preset.fps());
            let target = resolve(source_id)?;
            let control = tokio::task::spawn_blocking(move || {
                let border = border_settings();
                match target {
                    Target::Monitor(m) => start_capture(m, flags, border),
                    Target::Window(w) => start_capture(w, flags, border),
                }
                .map_err(|e| format!("falha ao iniciar captura de tela: {e}"))
            })
            .await??;
            *lock(&self.control) = Some(control);
            if with_audio {
                match audio_target(source_id, std::process::id(), pid_for_hwnd) {
                    Some(target) => match ScreenAudioCapture::start(target, self.hub.clone()) {
                        Ok(capture) => *lock(&self.audio) = Some(capture),
                        Err(e) => {
                            tracing::warn!(error = %e, "screen audio unavailable; sharing without audio");
                        }
                    },
                    None => tracing::warn!(source_id, "no audio target for this source"),
                }
            }
            Ok(())
        }

        async fn stop(&self) {
            self.stop_capture();
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn audio_target_monitor_excludes_own_pid() {
            assert_eq!(
                audio_target("monitor:2", 77, |_| None),
                Some(AudioTarget::ExcludeProcess(77))
            );
        }

        #[test]
        fn audio_target_window_includes_owner() {
            assert_eq!(
                audio_target("window:1234", 77, |hwnd| (hwnd == 1234).then_some(500)),
                Some(AudioTarget::IncludeProcess(500))
            );
        }

        #[test]
        fn audio_target_unknown_window_or_id_is_none() {
            assert_eq!(audio_target("window:1234", 77, |_| None), None);
            assert_eq!(audio_target("window:abc", 77, |_| Some(1)), None);
            assert_eq!(audio_target("tv:1", 77, |_| Some(1)), None);
        }

        #[test]
        fn rejects_unknown_ids() {
            assert!(resolve("tv:1").is_err());
            assert!(resolve("monitor:abc").is_err());
            assert!(resolve("monitor:0").is_err());
            assert!(resolve("window:0").is_err());
        }

        #[test]
        fn lists_sources_without_panicking() {
            // Headless CI may have no monitors; only the listing contract is checked.
            if let Ok(sources) = list_sources() {
                assert!(sources
                    .iter()
                    .all(|s| s.id.starts_with("monitor:") || s.id.starts_with("window:")));
            }
        }
    }
}
