// Tipos do contrato IPC (CONTRACT.md).
import type { CameraListener } from './camera';

export type ConnectionStatus = 'disconnected' | 'connecting' | 'connected' | 'reconnecting' | 'error';

export interface RoomState {
  status: ConnectionStatus;
  error?: string;
}

export interface Participant {
  id: string;
  name: string;
  muted: boolean;
  speaking: boolean;
  sharingScreen: boolean;
  isLocal: boolean;
}

export interface Device {
  id: string;
  name: string;
}

export interface AudioDevices {
  inputs: Device[];
  outputs: Device[];
  currentInput?: string | null;
  currentOutput?: string | null;
}

export type DeviceKind = 'input' | 'output';

export interface ScreenSource {
  id: string;
  name: string;
  kind: 'monitor' | 'window';
}

export type ScreenPreset = '1080p30' | '1080p60' | '720p30';

export const SCREEN_PRESETS: readonly { id: ScreenPreset; label: string; hint: string }[] = [
  { id: '1080p30', label: '1080p · 30 fps', hint: 'Equilíbrio entre nitidez e banda' },
  { id: '1080p60', label: '1080p · 60 fps', hint: 'Jogos rápidos, exige mais da rede' },
  { id: '720p30', label: '720p · 30 fps', hint: 'Conexão fraca ou muita gente vendo' },
];

export type VideoStatus = 'connecting' | 'waiting' | 'playing' | 'stalled' | 'error';

export interface VideoStats {
  width: number;
  height: number;
  fps: number;
  bitrateKbps: number;
}

export interface VideoUpdate {
  status: VideoStatus;
  message?: string;
  stats?: VideoStats;
}

/** Conexão somente-assinatura que entrega a tela de quem compartilha direto num <video>. */
export interface VideoSession {
  /** Liga a tela de `participantId` ao elemento; devolve a função que desliga. */
  watch(participantId: string, el: HTMLVideoElement, onUpdate: (u: VideoUpdate) => void): () => void;
  close(): void;
}

export interface ViewerCredentials {
  url: string;
  token: string;
}

export interface JoinParams {
  serverUrl: string;
  /** `call.id` (uuid), nunca um nome livre — ver CONTRACT.md `/token`. */
  room: string;
  /** Access token da conta logada; nunca nome/senha (ver `JoinParams` do Rust). */
  accessToken: string;
}

/** Endereço padrão do servidor de contas (`crates/server`). */
export const DEFAULT_SERVER_URL = 'wss://live.microbates.com:8443';

// --- Contas e rodas (CONTRACT.md: `/auth/*`, `/me`, `/rodas*`, `/invites*`, `/invitations*`) ---

/** `GET /me`/`PATCH /me` etc. — perfil da conta logada. */
export interface AccountUser {
  id: string;
  username: string;
  displayName: string;
  accentColor: string | null;
  hasAvatar: boolean;
}

/** `CallDto`: uma chamada de voz de uma roda (sala LiveKit `call-<id>`). */
export interface Call {
  id: string;
  rodaId: string;
  name: string;
  position: number;
}

/** `RodaDto`. */
export interface Roda {
  id: string;
  name: string;
  ownerId: string;
  channelId: string;
  memberCount: number;
  role: string;
  calls: Call[];
  unread: number;
}

/** `MemberDto`. */
export interface Member {
  userId: string;
  username: string;
  displayName: string;
  role: string;
  avatarKey: string | null;
}

/** `InvitationDto`: convite direto por nome de usuário. */
export interface Invitation {
  id: string;
  rodaId: string;
  rodaName: string;
  inviteeId: string;
  invitedBy: string;
  invitedByName: string;
  status: string;
}

/** Resposta de `POST /rodas/{id}/invites` (link de convite). */
export interface InviteLink {
  code: string;
  link: string;
  expiresAt: string;
}

/** Resposta de `GET /invites/{code}` (prévia antes de entrar). */
export interface InvitePreview {
  rodaName: string;
  memberCount: number;
}

/** `ParticipantDto` de presença: quem está numa chamada agora (sem estado de fala). */
export interface PresenceParticipant {
  userId: string;
  displayName: string;
  avatarKey: string | null;
}

/** `CallPresenceDto`. */
export interface CallPresence {
  callId: string;
  participants: PresenceParticipant[];
}

/** `MessageDto` do chat de uma roda; `status` só existe localmente (envio em andamento/falho). */
export interface ChatMessage {
  id: string;
  rodaId: string;
  senderId: string | null;
  senderName: string | null;
  content: string | null;
  createdAt: string;
  editedAt: string | null;
  status?: 'pending' | 'failed';
}

/** Por que uma roda deixou de estar disponível para esta conta (vira o aviso na home). */
export type MotivoRodaPerdida = 'excluida' | 'saiu' | 'removido';

/** Eventos de `GET /ws?token=...` (ver CONTRACT.md e `crates/server/src/hub.rs`). O
 * servidor serializa `Event` com `#[serde(tag = "type", rename_all = "camelCase",
 * rename_all_fields = "camelCase")]`: a tag no fio é o nome da variante em camelCase
 * (`"message"`, `"invitationReceived"`, `"resync"`, ...), não o PascalCase do Rust. */
export type RodaEvent =
  | { type: 'message'; rodaId: string; id: string; senderId: string; senderName: string; content: string; createdAt: string }
  | { type: 'edited'; rodaId: string; id: string; content: string; editedAt: string }
  | { type: 'deleted'; rodaId: string; id: string }
  | { type: 'invitationReceived'; id: string; rodaId: string; rodaName: string; invitedBy: string; invitedByName: string }
  | { type: 'memberJoined'; rodaId: string; userId: string; username: string }
  | { type: 'memberLeft'; rodaId: string; userId: string }
  | { type: 'rodaDeleted'; rodaId: string }
  | { type: 'callAdded'; rodaId: string; call: Call }
  | { type: 'callRemoved'; rodaId: string; callId: string }
  | { type: 'resync' };

export const EVENTS = {
  state: 'room://state',
  participants: 'room://participants',
  update: 'update://state',
  uiUpdate: 'ui://update-ready',
} as const;

export type UpdateState =
  | { status: 'idle' }
  | { status: 'managedByStore' }
  | { status: 'downloading'; percent: number | null }
  | { status: 'ready'; version: string };

export interface UiUpdateReady {
  version: string;
}

export type Unlisten = () => void;

/** Superfície do backend usada pela UI: implementada pelo Tauri ou pelo mock. */
export interface Backend {
  readonly kind: 'tauri' | 'mock' | 'web';
  joinRoom(params: JoinParams): Promise<void>;
  leaveRoom(): Promise<void>;
  /** Entrega o access token renovado ao backend nativo (reconexão/visualizador); no-op no web/mock. */
  updateAccessToken(accessToken: string): Promise<void>;
  setMuted(muted: boolean): Promise<void>;
  setDeafened(deafened: boolean): Promise<void>;
  listAudioDevices(): Promise<AudioDevices>;
  selectAudioDevice(kind: DeviceKind, id: string): Promise<void>;
  /** Ganho do microfone em porcentagem (0–200, 100 = sem alteração). */
  setMicVolume(percent: number): Promise<void>;
  /** Liga/desliga a supressão de ruído (RNNoise) do microfone. */
  setNoiseSuppression(enabled: boolean): Promise<void>;
  /** Sensibilidade do microfone 0–100 (100 = sem corte; menor corta mais ruído de fundo). */
  setMicSensitivity(percent: number): Promise<void>;
  /** Nível atual do microfone em dBFS (antes do corte); `-100` quando não há sinal. */
  getMicLevel(): Promise<number>;
  /** Volume local de uma pessoa (voz e áudio de tela) em % (0–200). */
  setParticipantVolume(id: string, percent: number): Promise<void>;
  setScreenVolume(id: string, percent: number): Promise<void>;
  selectScreenAudio(id: string | null): Promise<void>;
  listScreenSources(): Promise<ScreenSource[]>;
  startScreenShare(sourceId: string, preset: ScreenPreset, withAudio: boolean): Promise<void>;
  stopScreenShare(): Promise<void>;
  onRoomState(cb: (state: RoomState) => void): Promise<Unlisten>;
  onParticipants(cb: (participants: Participant[]) => void): Promise<Unlisten>;
  getUpdateState(): Promise<UpdateState>;
  onUpdateState(cb: (state: UpdateState) => void): Promise<Unlisten>;
  /** Instala a atualização já baixada e reinicia o app (encerra a call). */
  installUpdate(): Promise<void>;
  getPendingUiUpdate(): Promise<string | null>;
  onUiUpdateReady(cb: (version: string) => void): Promise<Unlisten>;
  /** Reinicia o app para ativar a interface já baixada (encerra a call). */
  restartForUiUpdate(): Promise<void>;
  checkForUpdate(): Promise<boolean>;
  getAppVersion(): Promise<string>;
  /** Abre o canal de vídeo (decodificado pela WebView, com aceleração de hardware). */
  openVideo(signal?: AbortSignal): Promise<VideoSession>;
  watchCameras?(listener: CameraListener): Unlisten;
  camera?: {
    list(): Promise<Device[]>;
    start(callId: string, deviceId: string | null): Promise<void>;
    stop(): Promise<void>;
    onError(listener: (error: string) => void): Promise<Unlisten>;
  };
}
