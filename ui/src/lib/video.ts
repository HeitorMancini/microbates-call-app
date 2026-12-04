import {
  ConnectionState,
  Room,
  RoomEvent,
  Track,
  type RemoteParticipant,
  type RemoteTrackPublication,
  type RemoteVideoTrack,
} from 'livekit-client';
import { observeCameraTracks, type CameraListener } from './camera';
import type { VideoSession, VideoStats, VideoUpdate, ViewerCredentials } from './types';

const STATS_INTERVAL_MS = 1000;
/** Sem vídeo depois disso, o visualizador avisa em vez de ficar "aguardando" para sempre. */
const WAIT_WARNING_MS = 10_000;
/** Quadros parados por mais que isso contam como imagem travada. */
const STALL_MS = 2000;
/** Registra as estatísticas de recepção no console a cada N leituras. */
const LOG_EVERY_POLLS = 5;

/** Campos de `inbound-rtp` usados aqui (`getReceiverStats()` não traz freezeCount nem keyFramesDecoded). */
interface InboundVideoStats {
  bytesReceived?: number;
  framesDecoded?: number;
  frameWidth?: number;
  frameHeight?: number;
  packetsLost?: number;
  freezeCount?: number;
  keyFramesDecoded?: number;
  pliCount?: number;
  nackCount?: number;
  decoderImplementation?: string;
}

async function inboundVideoStats(track: RemoteVideoTrack): Promise<InboundVideoStats | undefined> {
  const report = await track.getRTCStatsReport();
  let found: InboundVideoStats | undefined;
  report?.forEach((s: { type?: string; kind?: string } & InboundVideoStats) => {
    if (s.type === 'inbound-rtp' && s.kind === 'video') found = s;
  });
  return found;
}

function diagnostics(s: InboundVideoStats) {
  return {
    packetsLost: s.packetsLost,
    freezeCount: s.freezeCount,
    keyFramesDecoded: s.keyFramesDecoded,
    pliCount: s.pliCount,
    nackCount: s.nackCount,
    decoder: s.decoderImplementation,
  };
}

function screenPublication(p: RemoteParticipant | undefined): RemoteTrackPublication | undefined {
  return p?.getTrackPublication(Track.Source.ScreenShare) as RemoteTrackPublication | undefined;
}

/**
 * Conecta à sala como visualizador (somente assinatura) e liga a tela de cada participante a um
 * `<video>`: a decodificação AV1/H.264/VP8 fica com a WebView (aceleração de hardware) e não há
 * conversão para imagem nem passagem de quadros pelo IPC do Tauri.
 */
export function createDesktopVideo(credentials: () => Promise<ViewerCredentials>) {
  interface Viewer {
    room: Room;
    ready: Promise<void>;
    cameras: number;
    screens: number;
  }
  let current: Viewer | undefined;
  let closing: Promise<void> = Promise.resolve();

  function subscribe(viewer: Viewer, pub: RemoteTrackPublication) {
    const wanted = pub.source === Track.Source.Camera ? viewer.cameras > 0
      : pub.source === Track.Source.ScreenShare && viewer.screens > 0;
    if (pub.isDesired !== wanted) pub.setSubscribed(wanted);
  }

  function refresh(viewer: Viewer) {
    viewer.room.remoteParticipants.forEach((p) => p.trackPublications.forEach((pub) => subscribe(viewer, pub)));
  }

  function acquire(kind: 'cameras' | 'screens') {
    if (!current) {
      const room = new Room({ adaptiveStream: false });
      const viewer: Viewer = {
        room, cameras: 0, screens: 0,
        ready: closing.then(async () => {
          if (current !== viewer) return;
          const { url, token } = await credentials();
          if (current !== viewer) return;
          await room.connect(url, token, { autoSubscribe: false });
          if (current === viewer) refresh(viewer);
        }),
      };
      room.on(RoomEvent.TrackPublished, (pub) => subscribe(viewer, pub));
      room.on(RoomEvent.Reconnected, () => refresh(viewer));
      current = viewer;
    }
    const viewer = current;
    viewer[kind]++;
    refresh(viewer);
    let released = false;
    const release = () => {
      if (released) return;
      released = true;
      viewer[kind]--;
      if (viewer.cameras || viewer.screens) {
        refresh(viewer);
      } else if (current === viewer) {
        current = undefined;
        const disconnect = viewer.room.disconnect().catch(() => {});
        closing = Promise.all([closing, disconnect]).then(() => {});
      }
    };
    return { ...viewer, release };
  }

  return {
    async openVideo(signal?: AbortSignal): Promise<VideoSession> {
      signal?.throwIfAborted();
      const { room, ready, release } = acquire('screens');
      signal?.addEventListener('abort', release, { once: true });
      try {
        await ready;
        signal?.throwIfAborted();
        return { ...videoSessionFromRoom(room, false), close: release };
      } catch (error) {
        release();
        throw error;
      } finally {
        signal?.removeEventListener('abort', release);
      }
    },
    watchCameras(listener: CameraListener) {
      const { room, ready, release } = acquire('cameras');
      const unlisten = observeCameraTracks(room, listener);
      let closed = false;
      void ready.catch((error: unknown) => {
        if (!closed) console.warn('Não foi possível receber as câmeras da sala:', error);
        release();
      });
      return () => {
        closed = true;
        unlisten();
        release();
      };
    },
  };
}

/**
 * Liga as telas de uma sala já conectada a elementos <video>. Com ownsRoom o close() também
 * desconecta a sala (canal de vídeo do desktop); na PWA a sala é a da call e continua aberta.
 */
export function videoSessionFromRoom(room: Room, ownsRoom: boolean): VideoSession {
  return {
    watch(participantId, el, onUpdate) {
      let track: RemoteVideoTrack | undefined;
      let prev: { bytes: number; frames: number; at: number } | undefined;
      let progressAt = 0;
      let polls = 0;
      let waitingSince = Date.now();
      let last: VideoUpdate = { status: 'connecting' };

      const emit = (u: VideoUpdate) => {
        last = u;
        onUpdate(u);
      };

      const detach = () => {
        track?.detach(el);
        track = undefined;
        prev = undefined;
      };

      const bind = () => {
        const next = screenPublication(room.remoteParticipants.get(participantId))?.videoTrack as
          | RemoteVideoTrack
          | undefined;
        if (next === track) return;
        detach();
        track = next;
        if (track) {
          track.attach(el);
          void el.play().catch(() => {});
        } else {
          waitingSince = Date.now();
          emit({ status: 'waiting' });
        }
      };

      const poll = async () => {
        if (room.state !== ConnectionState.Connected) {
          emit({ status: 'connecting', message: 'Reconectando ao vídeo…' });
          return;
        }
        if (!track) {
          if (Date.now() - waitingSince > WAIT_WARNING_MS) {
            emit({ status: 'waiting', message: 'A imagem ainda não chegou. Verifique a conexão com o servidor.' });
          }
          return;
        }
        const s = await inboundVideoStats(track);
        if (!s) return;
        const now = performance.now();
        const bytes = s.bytesReceived ?? 0;
        const frames = s.framesDecoded ?? 0;
        let stats: VideoStats | undefined;
        if (prev && now > prev.at) {
          const secs = (now - prev.at) / 1000;
          stats = {
            width: s.frameWidth ?? el.videoWidth,
            height: s.frameHeight ?? el.videoHeight,
            fps: Math.round((frames - prev.frames) / secs),
            bitrateKbps: Math.round(((bytes - prev.bytes) * 8) / 1000 / secs),
          };
        }
        if (frames !== prev?.frames) progressAt = now;
        prev = { bytes, frames, at: now };
        if (++polls % LOG_EVERY_POLLS === 0) console.info('[sheeshcord] vídeo', participantId, diagnostics(s));
        if (frames === 0) return;
        if (now - progressAt > STALL_MS) {
          if (last.status !== 'stalled') console.warn('[sheeshcord] imagem travada', participantId, diagnostics(s));
          emit({ status: 'stalled', message: 'A imagem travou. Aguardando um novo quadro…', stats: last.stats });
        } else {
          emit({ status: 'playing', stats: stats ?? last.stats });
        }
      };

      room.on(RoomEvent.TrackSubscribed, bind);
      room.on(RoomEvent.TrackUnsubscribed, bind);
      room.on(RoomEvent.TrackPublished, bind);
      room.on(RoomEvent.TrackUnpublished, bind);
      room.on(RoomEvent.ParticipantConnected, bind);
      room.on(RoomEvent.ParticipantDisconnected, bind);
      const reconnecting = () => emit({ status: 'connecting', message: 'Reconectando ao vídeo…' });
      room.on(RoomEvent.Reconnecting, reconnecting);
      bind();
      emit(track ? { status: 'connecting' } : { status: 'waiting' });
      const timer = setInterval(() => void poll().catch(() => {}), STATS_INTERVAL_MS);

      return () => {
        clearInterval(timer);
        room.off(RoomEvent.TrackSubscribed, bind);
        room.off(RoomEvent.TrackUnsubscribed, bind);
        room.off(RoomEvent.TrackPublished, bind);
        room.off(RoomEvent.TrackUnpublished, bind);
        room.off(RoomEvent.ParticipantConnected, bind);
        room.off(RoomEvent.ParticipantDisconnected, bind);
        room.off(RoomEvent.Reconnecting, reconnecting);
        detach();
      };
    },
    close() {
      if (ownsRoom) void room.disconnect();
    },
  };
}
