import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { createMockBackend, type MockOptions } from './mock';
import { createWebBackend } from './web';
import { createDesktopVideo } from './video';
import {
  EVENTS,
  type AudioDevices,
  type Backend,
  type Device,
  type Participant,
  type RoomState,
  type ScreenSource,
  type UiUpdateReady,
  type UpdateState,
  type ViewerCredentials,
} from './types';

/** Backend real: comandos e eventos exatamente como no CONTRACT.md. */
export function createTauriBackend(): Backend {
  const on =
    <T>(event: string) =>
    async (cb: (payload: T) => void) =>
      listen<T>(event, (e) => cb(e.payload));

  const video = createDesktopVideo(() => invoke<ViewerCredentials>('viewer_credentials'));
  let selecaoAudio: Promise<void> = Promise.resolve();
  return {
    kind: 'tauri',
    joinRoom: ({ serverUrl, room, accessToken }) => invoke('join_room', { serverUrl, room, accessToken }),
    leaveRoom: () => invoke('leave_room'),
    updateAccessToken: (accessToken) => invoke('update_access_token', { accessToken }),
    setMuted: (muted) => invoke('set_muted', { muted }),
    setDeafened: (deafened) => invoke('set_deafened', { deafened }),
    listAudioDevices: () => invoke<AudioDevices>('list_audio_devices'),
    selectAudioDevice: (kind, id) => invoke('select_audio_device', { kind, id }),
    setMicVolume: (percent) => invoke('set_mic_volume', { percent }),
    setNoiseSuppression: (enabled) => invoke('set_noise_suppression', { enabled }),
    setMicSensitivity: (percent) => invoke('set_mic_sensitivity', { percent }),
    getMicLevel: () => invoke<number>('mic_level'),
    setParticipantVolume: (id, percent) => invoke('set_participant_volume', { id, percent }),
    setScreenVolume: (id, percent) => invoke('set_screen_volume', { id, percent }),
    selectScreenAudio(id) {
      const selecao = selecaoAudio.then(() => invoke<void>('select_screen_audio', { id }));
      selecaoAudio = selecao.catch(() => {});
      return selecao;
    },
    listScreenSources: () => invoke<ScreenSource[]>('list_screen_sources'),
    startScreenShare: (sourceId, preset, withAudio) =>
      invoke('start_screen_share', { sourceId, preset, withAudio }),
    stopScreenShare: () => invoke('stop_screen_share'),
    onRoomState: on<RoomState>(EVENTS.state),
    onParticipants: on<Participant[]>(EVENTS.participants),
    getUpdateState: () => invoke<UpdateState>('update_state'),
    onUpdateState: on<UpdateState>(EVENTS.update),
    installUpdate: () => invoke('install_update'),
    getPendingUiUpdate: () => invoke<string | null>('get_pending_ui_update'),
    onUiUpdateReady: async (cb) =>
      listen<UiUpdateReady>(EVENTS.uiUpdate, (event) => cb(event.payload.version)),
    restartForUiUpdate: () => invoke('restart_for_ui_update'),
    checkForUpdate: () => invoke<boolean>('check_update_now'),
    getAppVersion: () => invoke<string>('app_version'),
    ...video,
    camera: {
      list: () => invoke<Device[]>('list_cameras'),
      start: (callId, deviceId) => invoke('start_camera', { callId, deviceId }),
      stop: () => invoke('stop_camera'),
      onError: on<string>('room://camera-error'),
    },
  };
}

/** Mock quando fora do Tauri (navegador puro) ou quando a URL pede `?mock=1`. */
export function shouldUseMock(search: string, insideTauri: boolean): boolean {
  const flag = new URLSearchParams(search).get('mock');
  if (flag === '1' || flag === 'true') return true;
  if (flag === '0' || flag === 'false') return !insideTauri;
  return !insideTauri;
}

/** O build --mode web (PWA) fala direto com o LiveKit; no dev e nos testes continua o mock. */
export function shouldUseWeb(search: string, insideTauri: boolean, mode: string): boolean {
  const flag = new URLSearchParams(search).get('mock');
  return mode === 'web' && !insideTauri && flag !== '1' && flag !== 'true';
}

export function mockOptionsFromSearch(search: string): MockOptions {
  const params = new URLSearchParams(search);
  return {
    remoteSharing: params.get('remoteShare') === '1',
    autoSpeak: params.get('speak') !== '0',
  };
}

export function createBackend(): Backend {
  const search = typeof location === 'undefined' ? '' : location.search;
  if (shouldUseWeb(search, isTauri(), import.meta.env.MODE)) return createWebBackend();
  return shouldUseMock(search, isTauri())
    ? createMockBackend(mockOptionsFromSearch(search))
    : createTauriBackend();
}

/** Converte o erro do `invoke` (string serializada pelo Rust) em mensagem legível. */
export function errorMessage(err: unknown): string {
  if (typeof err === 'string') return err;
  if (err instanceof Error) return err.message;
  return 'Algo deu errado. Tente de novo.';
}
