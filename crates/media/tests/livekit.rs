//! Two `LiveKitTransport` clients with synthetic media against a local `livekit-server`.
//! Skipped (with a message) when `livekit-server` is not installed.

use std::time::Duration;

use integration_tests::{build_token, find_livekit_server, LiveKitServer, API_SECRET};
use sheeshcord_core::{
    AudioSource, ScreenPreset, ScreenSource, Session, Transport, TransportEvent,
};
use sheeshcord_media::{
    FakeAudio, FakeScreen, LiveKitTransport, MediaHub, TransportOptions, FAKE_MONITOR_ID,
};

struct Client {
    hub: MediaHub,
    transport: LiveKitTransport,
    audio: FakeAudio,
    screen: FakeScreen,
    session: Session,
}

async fn join(ws_url: &str, identity: &str, hardware_encoder: bool) -> Client {
    // `/token` now needs an account and roda membership, so mint the LiveKit token directly.
    let token = build_token(API_SECRET, "media-it", identity);
    let hub = MediaHub::default();
    let transport = LiveKitTransport::with_options(
        hub.clone(),
        TransportOptions {
            subscribe_video: true,
            hardware_encoder,
            ..Default::default()
        },
    );
    let session = transport.connect(ws_url, &token).await.expect("connect");
    Client {
        audio: FakeAudio::new(hub.clone()),
        screen: FakeScreen::new(hub.clone()),
        hub,
        transport,
        session,
    }
}

async fn wait_for(what: &str, limit: Duration, mut check: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + limit;
    while !check() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires a physical webcam and LIVEKIT_SERVER_BIN"]
async fn hardware_camera_publishes_on_voice_connection_and_releases_on_stop() {
    use futures_util::StreamExt;
    use livekit::prelude::{RemoteTrack, Room, RoomEvent, RoomOptions, TrackSource};
    use livekit::webrtc::video_stream::native::NativeVideoStream;

    let bin = find_livekit_server().expect("set LIVEKIT_SERVER_BIN");
    let log = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("camera-livekit-server.log");
    let server = LiveKitServer::start(&bin, &log).await.unwrap();
    let room = "call-webcam-smoke";
    let hub = MediaHub::default();
    let transport = LiveKitTransport::with_options(
        hub.clone(),
        TransportOptions {
            hardware_encoder: false,
            screen_codec: livekit::options::VideoCodec::VP8,
            ..Default::default()
        },
    );
    let cameras = LiveKitTransport::list_cameras().await.unwrap();
    let camera = cameras.first().expect("connect a webcam").id.clone();
    let session = transport
        .connect(
            &server.ws_url(),
            &build_token(API_SECRET, room, "camera-alice"),
        )
        .await
        .unwrap();
    let (viewer, mut events) = Room::connect(
        &server.ws_url(),
        &build_token(API_SECRET, room, "camera-bob"),
        RoomOptions::default(),
    )
    .await
    .unwrap();
    let screen = FakeScreen::new(hub);
    screen
        .start(FAKE_MONITOR_ID, ScreenPreset::P720Fps30, false)
        .await
        .unwrap();
    transport
        .publish_screen(ScreenPreset::P720Fps30, false)
        .await
        .unwrap();

    for _ in 0..2 {
        transport
            .start_camera("webcam-smoke", Some(camera.clone()), |error| {
                eprintln!("{error}");
            })
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                if let RoomEvent::TrackSubscribed {
                    track: RemoteTrack::Video(track),
                    participant,
                    publication,
                } = events.recv().await.expect("viewer disconnected")
                {
                    if publication.source() != TrackSource::Camera {
                        continue;
                    }
                    assert_eq!(participant.identity().as_str(), session.local_identity);
                    let mut stream = NativeVideoStream::new(track.rtc_track());
                    stream.next().await.expect("camera never delivered a frame");
                    break;
                }
            }
        })
        .await
        .expect("receive camera frame on the voice participant");
        transport.stop_camera().await.unwrap();
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let RoomEvent::TrackUnpublished { publication, .. } =
                    events.recv().await.expect("viewer disconnected")
                {
                    if publication.source() == TrackSource::Camera {
                        break;
                    }
                }
            }
        })
        .await
        .expect("camera track removed after stopping");
    }
    assert_eq!(viewer.remote_participants().len(), 1);
    let remotes = viewer.remote_participants();
    let alice = remotes.values().next().unwrap();
    let publications = alice.track_publications();
    assert!(publications
        .values()
        .any(|pubn| pubn.source() == TrackSource::Screenshare));
    assert!(publications
        .values()
        .any(|pubn| pubn.source() == TrackSource::Microphone));
    transport.set_microphone_muted(true).await.unwrap();
    screen.stop().await;
    transport.disconnect().await;
    viewer.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_clients_exchange_tone_and_test_pattern() {
    let Some(bin) = find_livekit_server() else {
        eprintln!("SKIPPED: livekit-server not found (set LIVEKIT_SERVER_BIN or add it to PATH)");
        return;
    };
    let log = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("media-livekit-server.log");
    let server = LiveKitServer::start(&bin, &log)
        .await
        .expect("start livekit-server");

    let mut alice = join(&server.ws_url(), "alice", false).await;
    let mut bob = join(&server.ws_url(), "bob", false).await;

    // Alice was already in the room, so Bob sees her in the initial snapshot or right after.
    let alice_id = alice.session.local_identity.clone();
    let mut bob_sees_alice = bob.session.participants.iter().any(|p| p.id == alice_id);
    let mut alice_sees_bob = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !(bob_sees_alice && alice_sees_bob) {
        assert!(
            tokio::time::Instant::now() < deadline,
            "participants not visible"
        );
        tokio::select! {
            Some(TransportEvent::ParticipantJoined(p)) = alice.session.events.recv() => {
                alice_sees_bob |= p.id == bob.session.local_identity;
            }
            Some(TransportEvent::ParticipantJoined(p)) = bob.session.events.recv() => {
                bob_sees_alice |= p.id == alice_id;
            }
            _ = tokio::time::sleep(Duration::from_millis(100)) => {}
        }
    }

    let mut previews = bob.hub.subscribe_previews();
    alice.audio.start().await.unwrap();
    bob.audio.start().await.unwrap();
    alice
        .screen
        .start(FAKE_MONITOR_ID, ScreenPreset::P720Fps30, false)
        .await
        .unwrap();
    alice
        .transport
        .publish_screen(ScreenPreset::P720Fps30, false)
        .await
        .unwrap();

    let limit = Duration::from_secs(20);
    let bob_hub = bob.hub.clone();
    wait_for("remote audio", limit, || {
        bob_hub.stats().remote_audio_samples > 0
    })
    .await;
    wait_for("remote video", limit, || {
        bob_hub.stats().remote_video_frames > 0
    })
    .await;
    wait_for("tone playback", limit, || {
        bob_hub.stats().played_samples > 0
    })
    .await;

    let frame = tokio::time::timeout(limit, async {
        loop {
            match previews.recv().await {
                Ok(f) if f.participant_id == alice_id => break f,
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => panic!("preview channel closed: {e}"),
            }
        }
    })
    .await
    .expect("preview frame");
    assert!(frame.width > 0 && frame.width <= 1280);
    assert_eq!(frame.rgba.len(), (frame.width * frame.height * 4) as usize);

    let mut sharing_seen = false;
    while let Ok(event) = bob.session.events.try_recv() {
        if let TransportEvent::ScreenShareChanged { id, sharing: true } = event {
            sharing_seen |= id == alice_id;
        }
    }
    assert!(
        sharing_seen,
        "bob must be told that alice shares her screen"
    );

    let stats = bob_hub.stats();
    eprintln!("bob stats: {stats:?}");
    eprintln!("alice stats: {:?}", alice.hub.stats());
    let info = alice
        .transport
        .screen_encoder()
        .await
        .expect("screen encoder info");
    assert!(
        !info.hardware,
        "hardware_encoder=false must encode in software: {info:?}"
    );

    alice.transport.unpublish_screen().await.unwrap();
    alice.screen.stop().await;
    alice.audio.stop().await;
    bob.audio.stop().await;
    alice.transport.disconnect().await;
    bob.transport.disconnect().await;
}

/// Shares alice's fake screen to bob with the GPU encoder enabled. Set `MEDIA_EXPECT_HW`
/// on machines with a hardware encoder to require that it is used.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn screen_share_uses_gpu_encoder_when_available() {
    let Some(bin) = find_livekit_server() else {
        eprintln!("SKIPPED: livekit-server not found (set LIVEKIT_SERVER_BIN or add it to PATH)");
        return;
    };
    let log = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("media-gpu-server.log");
    let server = LiveKitServer::start(&bin, &log)
        .await
        .expect("start livekit-server");
    let alice = join(&server.ws_url(), "alice", true).await;
    let bob = join(&server.ws_url(), "bob", true).await;

    alice
        .screen
        .start(FAKE_MONITOR_ID, ScreenPreset::P720Fps30, false)
        .await
        .unwrap();
    alice
        .transport
        .publish_screen(ScreenPreset::P720Fps30, false)
        .await
        .unwrap();
    let bob_hub = bob.hub.clone();
    wait_for("remote video", Duration::from_secs(20), || {
        bob_hub.stats().remote_video_frames > 30
    })
    .await;

    let info = alice
        .transport
        .screen_encoder()
        .await
        .expect("screen encoder info");
    eprintln!("screen encoder: {info:?}");
    if std::env::var_os("MEDIA_EXPECT_HW").is_some() {
        assert!(info.hardware, "expected a GPU encoder, got {info:?}");
    }

    alice.transport.unpublish_screen().await.unwrap();
    assert!(alice.transport.screen_encoder().await.is_none());
    alice.screen.stop().await;
    alice.transport.disconnect().await;
    bob.transport.disconnect().await;
}

/// Measures the frame rate bob receives from a 1080p60 GPU-encoded share. Run with
/// `--ignored` on machines with a hardware encoder.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "performance check; needs a GPU encoder"]
async fn screen_share_sustains_1080p60_on_gpu() {
    let Some(bin) = find_livekit_server() else {
        eprintln!("SKIPPED: livekit-server not found (set LIVEKIT_SERVER_BIN or add it to PATH)");
        return;
    };
    let log = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("media-perf-server.log");
    let server = LiveKitServer::start(&bin, &log)
        .await
        .expect("start livekit-server");
    let alice = join(&server.ws_url(), "alice", true).await;
    let bob = join(&server.ws_url(), "bob", true).await;

    alice
        .screen
        .start(FAKE_MONITOR_ID, ScreenPreset::P1080Fps60, false)
        .await
        .unwrap();
    alice
        .transport
        .publish_screen(ScreenPreset::P1080Fps60, false)
        .await
        .unwrap();
    let info = alice
        .transport
        .screen_encoder()
        .await
        .expect("encoder info");
    if !info.hardware {
        eprintln!("SKIPPED: no GPU encoder on this machine ({info:?})");
    } else {
        let bob_hub = bob.hub.clone();
        wait_for("remote video", Duration::from_secs(20), || {
            bob_hub.stats().remote_video_frames > 0
        })
        .await;
        let window = Duration::from_secs(10);
        let before = bob_hub.stats().remote_video_frames;
        tokio::time::sleep(window).await;
        let frames = bob_hub.stats().remote_video_frames - before;
        let fps = frames as f64 / window.as_secs_f64();
        eprintln!("{info:?}: {fps:.1} fps at 1080p60");
        assert!(fps >= 50.0, "{info:?}: {fps:.1} fps");
    }

    alice.transport.unpublish_screen().await.unwrap();
    alice.screen.stop().await;
    alice.transport.disconnect().await;
    bob.transport.disconnect().await;
}

/// When the GPU encoder dies mid-share the screen is republished in software and bob keeps
/// receiving video.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hardware_failure_falls_back_to_software() {
    let Some(bin) = find_livekit_server() else {
        eprintln!("SKIPPED: livekit-server not found (set LIVEKIT_SERVER_BIN or add it to PATH)");
        return;
    };
    let log = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("media-hwfail-server.log");
    let server = LiveKitServer::start(&bin, &log)
        .await
        .expect("start livekit-server");
    let alice = join(&server.ws_url(), "alice", true).await;
    let bob = join(&server.ws_url(), "bob", true).await;

    alice
        .screen
        .start(FAKE_MONITOR_ID, ScreenPreset::P720Fps30, false)
        .await
        .unwrap();
    alice
        .transport
        .publish_screen(ScreenPreset::P720Fps30, false)
        .await
        .unwrap();
    let info = alice
        .transport
        .screen_encoder()
        .await
        .expect("encoder info");
    if !info.hardware {
        eprintln!("SKIPPED: no GPU encoder on this machine ({info:?})");
    } else {
        let bob_hub = bob.hub.clone();
        wait_for("remote video", Duration::from_secs(20), || {
            bob_hub.stats().remote_video_frames > 30
        })
        .await;
        alice.transport.fail_hardware_encoder_for_test().await;
        let before = bob_hub.stats().remote_video_frames;
        wait_for("video after fallback", Duration::from_secs(15), || {
            bob_hub.stats().remote_video_frames > before + 30
        })
        .await;
        let info = alice
            .transport
            .screen_encoder()
            .await
            .expect("encoder info");
        eprintln!("after fallback: {info:?}");
        assert!(!info.hardware, "still on the GPU: {info:?}");
    }

    alice.transport.unpublish_screen().await.unwrap();
    alice.screen.stop().await;
    alice.transport.disconnect().await;
    bob.transport.disconnect().await;
}
