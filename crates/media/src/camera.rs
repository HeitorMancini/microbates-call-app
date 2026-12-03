//! Windows webcam capture. The reader, media source and COM lifetime stay on a
//! dedicated thread. An asynchronous reader lets that thread stop even when no
//! more samples arrive from the device.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use livekit::webrtc::prelude::{I420Buffer, VideoFrame, VideoRotation};
use livekit::webrtc::video_source::{native::NativeVideoSource, VideoResolution};
use sheeshcord_core::Device;
use tokio::sync::oneshot;
use windows::core::{implement, Ref, HRESULT, PWSTR};
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_MULTITHREADED,
};

const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const SAMPLE_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_STOP: Duration = Duration::from_millis(50);

type CameraResult<T> = Result<T, String>;

fn device_error(error: windows::core::Error) -> String {
    tracing::debug!(%error, "Media Foundation camera");
    match error.code() {
        E_ACCESSDENIED => "A câmera está bloqueada. Confira as permissões de câmera do Windows.".into(),
        MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED => "A webcam foi desconectada.".into(),
        MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED | MF_E_HW_MFT_FAILED_START_STREAMING =>
            "A webcam pode estar em uso por outro aplicativo.".into(),
        _ => format!("Não foi possível acessar a webcam. Confira a conexão, as permissões do Windows e se outro app está usando o dispositivo ({:#X}).", error.code().0 as u32),
    }
}

struct Foundation;

impl Foundation {
    fn start() -> windows::core::Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(error) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                CoUninitialize();
                return Err(error);
            }
        }
        Ok(Self)
    }
}

impl Drop for Foundation {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

struct DeviceArray {
    entries: *mut Option<IMFActivate>,
    len: u32,
}

impl Drop for DeviceArray {
    fn drop(&mut self) {
        unsafe {
            if !self.entries.is_null() {
                for i in 0..self.len as usize {
                    self.entries.add(i).drop_in_place();
                }
                CoTaskMemFree(Some(self.entries.cast()));
            }
        }
    }
}

fn attributes(capacity: u32) -> windows::core::Result<IMFAttributes> {
    let mut attributes = None;
    unsafe { MFCreateAttributes(&mut attributes, capacity)? };
    Ok(attributes.expect("MFCreateAttributes succeeded"))
}

fn attribute_string(
    activation: &IMFActivate,
    key: &windows::core::GUID,
) -> windows::core::Result<String> {
    let mut value = PWSTR::null();
    let mut len = 0;
    unsafe {
        activation.GetAllocatedString(key, &mut value, &mut len)?;
        let name = value.to_string();
        CoTaskMemFree(Some(value.0.cast()));
        Ok(name?)
    }
}

fn enumerate() -> windows::core::Result<Vec<(Device, IMFActivate)>> {
    let attrs = attributes(1)?;
    let mut array = DeviceArray {
        entries: std::ptr::null_mut(),
        len: 0,
    };
    unsafe {
        attrs.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?;
        MFEnumDeviceSources(&attrs, &mut array.entries, &mut array.len)?;
    }
    let mut cameras = Vec::new();
    for i in 0..array.len as usize {
        let Some(activation) = (unsafe { &*array.entries.add(i) }).clone() else {
            continue;
        };
        let Ok(id) = attribute_string(
            &activation,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
        ) else {
            continue;
        };
        let name = attribute_string(&activation, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME)
            .unwrap_or_else(|_| format!("Webcam {}", i + 1));
        cameras.push((Device { id, name }, activation));
    }
    Ok(cameras)
}

pub async fn list() -> CameraResult<Vec<Device>> {
    tokio::task::spawn_blocking(|| {
        let _mf = Foundation::start().map_err(device_error)?;
        Ok(enumerate()
            .map_err(device_error)?
            .into_iter()
            .map(|(device, _)| device)
            .collect())
    })
    .await
    .map_err(|error| error.to_string())?
}

struct MediaSource(IMFMediaSource);

impl Drop for MediaSource {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.Shutdown();
        }
    }
}

#[derive(Clone, Copy)]
struct FrameFormat {
    width: u32,
    height: u32,
    stride: i32,
}

impl FrameFormat {
    fn from_type(media_type: &IMFMediaType) -> windows::core::Result<Self> {
        unsafe {
            let size = media_type.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let width = (size >> 32) as u32;
            let height = size as u32;
            let stride = media_type
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map(|n| n as i32)
                .or_else(|_| MFGetStrideForBitmapInfoHeader(MFVideoFormat_RGB32.data1, width))?;
            Ok(Self {
                width,
                height,
                stride,
            })
        }
    }

    fn decode(self, sample: &IMFSample) -> CameraResult<I420Buffer> {
        // Lock supplies the contiguous RGB32 representation. A negative stride
        // means the first row in memory is the bottom of the image.
        let buffer = unsafe { sample.ConvertToContiguousBuffer() }.map_err(device_error)?;
        let (mut ptr, mut len) = (std::ptr::null_mut(), 0);
        unsafe { buffer.Lock(&mut ptr, None, Some(&mut len)) }.map_err(device_error)?;
        let result = if let Some(bytes) = self.checked_length(len).filter(|_| !ptr.is_null()) {
            let pixels = unsafe { std::slice::from_raw_parts(ptr, bytes) };
            let stride = self.stride.unsigned_abs();
            if self.stride < 0 {
                let mut upright = Vec::with_capacity(bytes);
                for row in pixels.chunks_exact(stride as usize).rev() {
                    upright.extend_from_slice(row);
                }
                Ok(crate::video::bgra_to_i420(
                    self.width,
                    self.height,
                    stride,
                    &upright,
                ))
            } else {
                Ok(crate::video::bgra_to_i420(
                    self.width,
                    self.height,
                    stride,
                    pixels,
                ))
            }
        } else {
            Err("A webcam retornou um quadro inválido.".into())
        };
        unsafe {
            let _ = buffer.Unlock();
        }
        result
    }

    fn checked_length(self, len: u32) -> Option<usize> {
        let stride = self.stride.unsigned_abs();
        let size = stride.checked_mul(self.height)?;
        (self.width >= 2 && self.height >= 2 && stride >= self.width.checked_mul(4)? && size <= len)
            .then_some(size as usize)
    }
}

fn configure(reader: &IMFSourceReader) -> CameraResult<FrameFormat> {
    let mut modes = Vec::new();
    for i in 0.. {
        let media_type = match unsafe { reader.GetNativeMediaType(STREAM, i) } {
            Ok(media_type) => media_type,
            Err(error) if error.code() == MF_E_NO_MORE_TYPES => break,
            Err(error) => return Err(device_error(error)),
        };
        unsafe {
            let (Ok(size), Ok(rate)) = (
                media_type.GetUINT64(&MF_MT_FRAME_SIZE),
                media_type.GetUINT64(&MF_MT_FRAME_RATE),
            ) else {
                continue;
            };
            let (width, height) = ((size >> 32) as u32, size as u32);
            let (num, den) = (rate >> 32, u64::from(rate as u32));
            if (2..=1280).contains(&width)
                && (2..=720).contains(&height)
                && den > 0
                && num > 0
                && num <= 30 * den
            {
                modes.push(((width * height, num * 1000 / den), media_type));
            }
        }
    }
    // Stable sort keeps the device's own preference among equivalent modes.
    modes.sort_by_key(|(quality, _)| std::cmp::Reverse(*quality));
    let output = unsafe { MFCreateMediaType() }.map_err(device_error)?;
    unsafe {
        output
            .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .map_err(device_error)?;
        output
            .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
            .map_err(device_error)?;
        for (_, media_type) in modes {
            if reader
                .SetCurrentMediaType(STREAM, None, &media_type)
                .is_ok()
                && reader.SetCurrentMediaType(STREAM, None, &output).is_ok()
            {
                let active = reader.GetCurrentMediaType(STREAM).map_err(device_error)?;
                return FrameFormat::from_type(&active).map_err(device_error);
            }
        }
    }
    Err("A webcam não ofereceu um formato de vídeo compatível até 720p a 30 fps.".into())
}

type CameraSample = CameraResult<Option<I420Buffer>>;

#[implement(IMFSourceReaderCallback)]
struct SampleCallback {
    format: Arc<Mutex<Option<FrameFormat>>>,
    frames: mpsc::SyncSender<CameraSample>,
}

impl IMFSourceReaderCallback_Impl for SampleCallback_Impl {
    fn OnReadSample(
        &self,
        status: HRESULT,
        _: u32,
        flags: u32,
        _: i64,
        sample: Ref<IMFSample>,
    ) -> windows::core::Result<()> {
        let frame = if let Err(error) = status.ok() {
            Err(device_error(error))
        } else if flags
            & (MF_SOURCE_READERF_ERROR.0
                | MF_SOURCE_READERF_ENDOFSTREAM.0
                | MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0) as u32
            != 0
        {
            Err("A webcam foi desconectada ou mudou de formato.".into())
        } else if let Some(sample) = sample.as_ref() {
            let format = *self
                .format
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            format.map_or(Ok(None), |format| format.decode(sample).map(Some))
        } else {
            Ok(None)
        };
        let _ = self.frames.try_send(frame);
        Ok(())
    }

    fn OnFlush(&self, _: u32) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnEvent(&self, _: u32, _: Ref<IMFMediaEvent>) -> windows::core::Result<()> {
        Ok(())
    }
}

pub struct Capture {
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl Capture {
    pub async fn start(
        id: Option<String>,
    ) -> CameraResult<(Self, NativeVideoSource, oneshot::Receiver<CameraResult<()>>)> {
        let (ready, started) = oneshot::channel();
        let (done, finished) = oneshot::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_worker = Arc::clone(&stop);
        let runtime = tokio::runtime::Handle::current();
        let worker = thread::Builder::new()
            .name("webcam".into())
            .spawn(move || {
                let mut ready = Some(ready);
                let result = run(id, &stop_worker, &mut ready, &runtime);
                if let Some(ready) = ready {
                    let error = result
                        .err()
                        .unwrap_or_else(|| "A captura da webcam foi cancelada.".into());
                    let _ = ready.send(Err(error));
                } else {
                    let _ = done.send(result);
                }
            })
            .map_err(|error| error.to_string())?;
        let capture = Self {
            stop,
            worker: Some(worker),
        };
        let source = tokio::time::timeout(Duration::from_secs(12), started)
            .await
            .map_err(|_| "A webcam demorou para responder.".to_owned())?
            .map_err(|_| "A captura da webcam foi encerrada.".to_owned())??;
        Ok((capture, source, finished))
    }

    pub async fn stop(mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = tokio::task::spawn_blocking(move || worker.join()).await;
        }
    }
}

fn run(
    id: Option<String>,
    stop: &AtomicBool,
    ready: &mut Option<oneshot::Sender<CameraResult<NativeVideoSource>>>,
    runtime: &tokio::runtime::Handle,
) -> CameraResult<()> {
    let _mf = Foundation::start().map_err(device_error)?;
    let cameras = enumerate().map_err(device_error)?;
    let (_, activation) = cameras
        .into_iter()
        .find(|(device, _)| id.as_ref().is_none_or(|id| id == &device.id))
        .ok_or_else(|| {
            if id.is_some() {
                "A webcam selecionada não está conectada. Escolha uma câmera nas Configurações."
            } else {
                "Nenhuma webcam foi encontrada."
            }
            .to_owned()
        })?;
    let device = MediaSource(unsafe { activation.ActivateObject() }.map_err(device_error)?);
    let (frames, samples) = mpsc::sync_channel(1);
    let format = Arc::new(Mutex::new(None));
    let callback: IMFSourceReaderCallback = SampleCallback {
        format: format.clone(),
        frames,
    }
    .into();
    let attrs = attributes(2).map_err(device_error)?;
    let reader = unsafe {
        attrs
            .SetUnknown(&MF_SOURCE_READER_ASYNC_CALLBACK, &callback)
            .map_err(device_error)?;
        attrs
            .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
            .map_err(device_error)?;
        MFCreateSourceReaderFromMediaSource(&device.0, &attrs).map_err(device_error)?
    };
    let selected = configure(&reader)?;
    *format
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(selected);
    let source = {
        // libwebrtc spawns a Tokio task when creating a raw video source.
        let _entered = runtime.enter();
        NativeVideoSource::new(
            VideoResolution {
                width: selected.width & !1,
                height: selected.height & !1,
            },
            false,
        )
    };
    let mut last_frame = Instant::now();
    while !stop.load(Ordering::Acquire) {
        unsafe { reader.ReadSample(STREAM, 0, None, None, None, None) }.map_err(device_error)?;
        let sample = loop {
            if stop.load(Ordering::Acquire) {
                return Ok(());
            }
            if last_frame.elapsed() >= SAMPLE_TIMEOUT {
                return Err(
                    "A webcam parou de enviar imagem. Confira se continua conectada.".into(),
                );
            }
            match samples.recv_timeout(POLL_STOP) {
                Ok(result) => break result?,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("A captura da webcam foi encerrada.".into())
                }
            }
        };
        if let Some(buffer) = sample {
            last_frame = Instant::now();
            let frame = VideoFrame::new(VideoRotation::VideoRotation0, buffer);
            source.capture_frame(&frame);
            if let Some(ready) = ready.take() {
                if ready.send(Ok(source.clone())).is_err() {
                    return Ok(());
                }
            }
        }
    }
    Ok(())
}
