import { errorMessage } from './api';
import { normalizeJoin } from './validation';
import type {
  AudioDevices,
  Backend,
  Call,
  ConnectionStatus,
  Device,
  DeviceKind,
  Participant,
  Roda,
  ScreenPreset,
  ScreenSource,
  Unlisten,
  UpdateState,
} from './types';
import { DEFAULT_SERVER_URL } from './types';

const AUDIO_KEY = 'sheeshcord:audio';
const CAMERA_KEY = 'sheeshcord:camera';
/** Intervalo (ms) para conferir o access token durante a call; menor que a folga de renovação. */
const TOKEN_SYNC_MS = 30_000;

interface SavedAudio {
  noiseSuppression?: boolean;
  micSensitivity?: number;
  micVolume?: number;
}

function savedCamera(): string {
  try {
    return localStorage.getItem(CAMERA_KEY) ?? '';
  } catch {
    return '';
  }
}

/** Ajustes de áudio salvos; qualquer campo ausente ou inválido é ignorado. */
function readSavedAudio(): SavedAudio {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(AUDIO_KEY) ?? 'null');
    if (typeof raw !== 'object' || raw === null) return {};
    const r = raw as Record<string, unknown>;
    const number = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : undefined);
    return {
      noiseSuppression: typeof r.noiseSuppression === 'boolean' ? r.noiseSuppression : undefined,
      micSensitivity: number(r.micSensitivity),
      micVolume: number(r.micVolume),
    };
  } catch {
    return {};
  }
}

/** Estado da sala em runes. Não conhece DOM: testável só com um `Backend`. */
export class RoomStore {
  status = $state<ConnectionStatus>('disconnected');
  error = $state<string | null>(null);
  participants = $state<Participant[]>([]);
  deafened = $state(false);
  roomName = $state('');
  serverUrl = $state('');
  /** Roda e chamada atuais (para a UI de chat/seleção de chamada; `null` fora de uma call). */
  roda = $state<Roda | null>(null);
  call = $state<Call | null>(null);
  devices = $state<AudioDevices>({ inputs: [], outputs: [] });
  selectedInput = $state('default');
  selectedOutput = $state('default');
  /** Ganho do microfone em % (0–200). */
  micVolume = $state(100);
  /** Supressão de ruído (RNNoise) ligada. */
  noiseSuppression = $state(true);
  /** Sensibilidade do microfone 0–100; 100 = gate aberto (nada é cortado). */
  micSensitivity = $state(100);
  /** Volume local por pessoa (id → %); ausente = 100. */
  volumes = $state<Record<string, number>>({});
  screenVolumes = $state<Record<string, number>>({});
  screenViewerPaused = $state(false);
  screenSources = $state<ScreenSource[]>([]);
  sharePreset = $state<ScreenPreset>('1080p30');
  cameraActive = $state(false);
  cameraBusy = $state(false);
  cameras = $state<Device[]>([]);
  selectedCamera = $state(savedCamera());
  cameraListError = $state<string | null>(null);
  cameraListBusy = $state(false);
  /** Mensagem curta para a região `aria-live`. */
  announcement = $state('');
  busy = $state(false);
  /** Troca de sala em andamento: a call continua visível enquanto dura. */
  trocando = $state(false);
  /** Última troca de sala falhou: mantém a call aberta mostrando o erro. */
  falhaTroca = $state(false);
  update = $state<UpdateState>({ status: 'idle' });
  pendingUiVersion = $state<string | null>(null);

  local = $derived(this.participants.find((p) => p.isLocal) ?? null);
  muted = $derived(this.local?.muted ?? false);
  sharing = $derived(this.local?.sharingScreen ?? false);
  sharers = $derived(this.participants.filter((p) => p.sharingScreen));
  inRoom = $derived(this.status === 'connected' || this.status === 'reconnecting');
  /** O que o `App` usa para decidir entre a tela de login e a de call. */
  presente = $derived(this.inRoom || this.trocando || this.falhaTroca);

  readonly backend: Backend;
  #unlisten: Unlisten[] = [];
  #ready: Promise<void> | null = null;
  #tokenTimer: ReturnType<typeof setInterval> | null = null;
  #lastSentToken: string | null = null;
  #cameraGeneration = 0;
  #lifecycleGeneration = 0;
  #leaving = false;
  /** Provedor do access token da conta logada (`AuthStore.accessToken`), injetado para
   * manter este store testável sem depender de `AuthStore`. */
  #getAccessToken: () => Promise<string>;

  constructor(backend: Backend, getAccessToken: () => Promise<string> = () => Promise.reject(new Error('Sem conta logada.'))) {
    this.backend = backend;
    this.#getAccessToken = getAccessToken;
  }

  /** Assina os eventos do backend. Idempotente. */
  start(): Promise<void> {
    if (this.#ready) return this.#ready;
    const generation = ++this.#lifecycleGeneration;
    const current = () => generation === this.#lifecycleGeneration;
    const fail = (error: unknown): never => {
      if (current()) {
        this.#lifecycleGeneration++;
        this.#unlisten.forEach((stop) => stop());
        this.#unlisten = [];
      }
      throw error;
    };
    const acquire = async (subscription: Promise<Unlisten>) => {
      try {
        const unlisten = await subscription;
        if (current()) this.#unlisten.push(unlisten);
        else unlisten();
      } catch (error) {
        fail(error);
      }
    };
    const starting = (async () => {
      await Promise.all([
        acquire(this.backend.onRoomState((s) => {
          if (!current()) return;
          const was = this.status;
          this.status = s.status;
          if (s.status === 'error') this.error = s.error ?? 'A conexão com a sala falhou.';
          if (s.status === 'connected' && was !== 'connected') {
            this.error = null;
            this.#startTokenSync();
            this.announce(was === 'reconnecting' ? 'Conexão restabelecida.' : `Você entrou na sala ${this.roomName}.`);
          }
          if (s.status === 'reconnecting') {
            this.#resetCamera();
            this.announce('Conexão instável, reconectando…');
          }
          if (s.status === 'disconnected' || s.status === 'error') {
            this.#stopTokenSync();
            this.#resetCamera();
          }
          if (s.status === 'disconnected') {
            this.deafened = false;
            this.participants = [];
          }
        })),
        acquire(this.backend.onParticipants((list) => {
          if (!current()) return;
          this.participants = list;
        })),
        acquire(this.backend.onUpdateState((s) => {
          if (!current()) return;
          this.update = s;
        })),
        acquire(this.backend.onUiUpdateReady((version) => {
          if (!current()) return;
          this.pendingUiVersion = version;
        })),
        acquire(this.backend.camera?.onError((error) => {
          if (!current()) return;
          this.#resetCamera();
          this.error = error;
          this.announce(error);
        }) ?? Promise.resolve(() => {})),
      ]);
      if (!current()) return;

      const update = await this.backend.getUpdateState().catch(() => this.update);
      if (!current()) return;
      this.update = update;
      const pendingUiVersion = await this.backend.getPendingUiUpdate().catch(() => null);
      if (!current()) return;
      if (pendingUiVersion !== null) this.pendingUiVersion = pendingUiVersion;
      await this.#applySavedAudio();
    })();
    this.#ready = starting;
    void starting.catch(() => {
      if (this.#ready === starting) this.#ready = null;
    });
    return starting;
  }

  stop() {
    this.#lifecycleGeneration++;
    this.#stopTokenSync();
    this.#resetCamera();
    this.#unlisten.forEach((u) => u());
    this.#unlisten = [];
    this.#ready = null;
  }

  /** O access token vive 15 min e o backend nativo o reutiliza em reconexões e no
   * visualizador de tela: enquanto há call, mantém o backend com o token mais novo. */
  #startTokenSync() {
    if (this.#tokenTimer) return;
    this.#lastSentToken = null;
    this.#tokenTimer = setInterval(() => void this.syncAccessToken(), TOKEN_SYNC_MS);
  }

  #stopTokenSync() {
    if (this.#tokenTimer) clearInterval(this.#tokenTimer);
    this.#tokenTimer = null;
    this.#lastSentToken = null;
  }

  /** Pega o token vigente (renovando se perto de expirar) e o envia ao backend se mudou. */
  async syncAccessToken(): Promise<void> {
    try {
      const token = await this.#getAccessToken();
      if (token === this.#lastSentToken) return;
      await this.backend.updateAccessToken(token);
      this.#lastSentToken = token;
    } catch {
      // Sem sessão ou rede: a próxima rodada tenta de novo.
    }
  }

  announce(message: string) {
    // Troca o texto mesmo se repetido, para leitores de tela anunciarem de novo.
    this.announcement = this.announcement === message ? `${message}\u00a0` : message;
  }

  async #run(action: () => Promise<void>): Promise<boolean> {
    try {
      await action();
      return true;
    } catch (err) {
      this.error = errorMessage(err);
      this.announce(this.error);
      return false;
    }
  }

  /** Entra na `call` de uma `roda`, pegando o access token da conta logada. */
  async join(roda: Roda, call: Call, serverUrl: string = DEFAULT_SERVER_URL): Promise<boolean> {
    await this.start();
    this.error = null;
    this.busy = true;
    const ok = await this.#run(async () => {
      const accessToken = await this.#getAccessToken();
      const clean = normalizeJoin({ serverUrl, room: call.id, accessToken });
      this.roomName = call.name;
      this.serverUrl = clean.serverUrl;
      this.roda = roda;
      if (this.call?.id !== call.id) this.screenViewerPaused = false;
      this.call = call;
      await this.backend.joinRoom(clean);
    });
    this.busy = false;
    if (!ok && this.status === 'connecting') this.status = 'error';
    return ok;
  }

  async installUpdate() {
    await this.#run(() => this.backend.installUpdate());
  }

  async restartForUiUpdate() {
    await this.#run(() => this.backend.restartForUiUpdate());
  }

  async leave() {
    this.#leaving = true;
    this.#resetCamera();
    await this.#run(() => this.backend.leaveRoom());
    this.#leaving = false;
    this.deafened = false;
    this.falhaTroca = false;
    this.roda = null;
    this.call = null;
    this.screenViewerPaused = false;
    this.announce('Você saiu da sala.');
  }

  /** Troca de chamada dentro da mesma roda, sem passar pela tela de login: sai e volta a
   * entrar com os mesmos dados. */
  async trocarCall(call: Call): Promise<boolean> {
    if (this.trocando || !this.roda) return false;
    if (call.id === this.call?.id && !this.falhaTroca) return true;
    const roda = this.roda;
    const estavaMudo = this.muted;
    const estavaEnsurdecido = this.deafened;
    const estavaCompartilhando = this.sharing;
    this.trocando = true;
    this.#resetCamera();
    try {
      if (!(await this.#run(() => this.backend.leaveRoom()))) {
        this.falhaTroca = true;
        return false;
      }
      const ok = await this.join(roda, call, this.serverUrl || undefined);
      this.falhaTroca = !ok;
      if (ok) {
        const restaurou = await this.#run(async () => {
          if (estavaEnsurdecido) {
            await this.backend.setDeafened(true);
            this.deafened = true;
          } else if (estavaMudo) {
            await this.backend.setMuted(true);
          }
        });
        if (!restaurou) {
          this.falhaTroca = true;
          return false;
        }
        if (estavaCompartilhando) this.announce('Compartilhamento encerrado ao trocar de chamada.');
      }
      return ok;
    } finally {
      this.trocando = false;
    }
  }

  /** Reage a um `CallRemoved` da roda atual: fica na primeira chamada restante, ou sai se
   * não sobrar nenhuma. Chamadas de outras rodas devem ser ignoradas pelo chamador. */
  async applyCallRemoved(removedCallId: string, remainingCalls: Call[]): Promise<void> {
    if (this.call?.id !== removedCallId) return;
    if (remainingCalls.length > 0) {
      await this.trocarCall(remainingCalls[0]);
    } else {
      await this.leave();
    }
  }

  async toggleMute() {
    const next = !this.muted;
    if (await this.#run(() => this.backend.setMuted(next))) {
      if (!next) this.deafened = false;
      this.announce(next ? 'Microfone desligado.' : 'Microfone ligado.');
    }
  }

  async toggleDeafen() {
    const next = !this.deafened;
    if (await this.#run(() => this.backend.setDeafened(next))) {
      this.deafened = next;
      this.announce(next ? 'Áudio da sala desligado.' : 'Áudio da sala ligado.');
    }
  }

  async loadDevices() {
    await this.#run(async () => {
      const devices = await this.backend.listAudioDevices();
      this.devices = devices;
      const pick = (list: { id: string }[], current: string | null | undefined, now: string) =>
        list.some((d) => d.id === now) ? now : (current ?? list[0]?.id ?? now);
      this.selectedInput = pick(devices.inputs, devices.currentInput, this.selectedInput);
      this.selectedOutput = pick(devices.outputs, devices.currentOutput, this.selectedOutput);
    });
  }

  async selectDevice(kind: DeviceKind, id: string) {
    if (await this.#run(() => this.backend.selectAudioDevice(kind, id))) {
      if (kind === 'input') this.selectedInput = id;
      else this.selectedOutput = id;
    }
  }

  async setMicVolume(percent: number) {
    const value = Math.min(200, Math.max(0, Math.round(percent)));
    if (await this.#run(() => this.backend.setMicVolume(value))) {
      this.micVolume = value;
      this.#saveAudio();
    }
  }

  async setNoiseSuppression(enabled: boolean) {
    if (await this.#run(() => this.backend.setNoiseSuppression(enabled))) {
      this.noiseSuppression = enabled;
      this.#saveAudio();
    }
  }

  async setMicSensitivity(percent: number) {
    const value = Math.min(100, Math.max(0, Math.round(percent)));
    if (await this.#run(() => this.backend.setMicSensitivity(value))) {
      this.micSensitivity = value;
      this.#saveAudio();
    }
  }

  /** Lê os ajustes de áudio salvos e os reenvia ao backend (que volta aos padrões a cada abertura). */
  async #applySavedAudio() {
    const saved = readSavedAudio();
    if (saved.noiseSuppression !== undefined) await this.setNoiseSuppression(saved.noiseSuppression);
    if (saved.micSensitivity !== undefined) await this.setMicSensitivity(saved.micSensitivity);
    if (saved.micVolume !== undefined) await this.setMicVolume(saved.micVolume);
  }

  #saveAudio() {
    try {
      localStorage.setItem(
        AUDIO_KEY,
        JSON.stringify({
          noiseSuppression: this.noiseSuppression,
          micSensitivity: this.micSensitivity,
          micVolume: this.micVolume,
        }),
      );
    } catch {
      // Armazenamento indisponível: o ajuste vale só para esta sessão.
    }
  }

  volumeOf(id: string): number {
    return this.volumes[id] ?? 100;
  }

  async setParticipantVolume(id: string, percent: number) {
    const value = Math.min(200, Math.max(0, Math.round(percent)));
    if (await this.#run(() => this.backend.setParticipantVolume(id, value))) this.volumes[id] = value;
  }

  screenVolumeOf(id: string): number {
    return this.screenVolumes[id] ?? 100;
  }

  async setScreenViewerPaused(callId: string, paused: boolean) {
    if (this.call?.id === callId) this.screenViewerPaused = paused;
  }

  async setScreenVolume(id: string, percent: number) {
    const value = Math.min(200, Math.max(0, Math.round(percent)));
    if (await this.#run(() => this.backend.setScreenVolume(id, value))) this.screenVolumes[id] = value;
  }

  async loadScreenSources() {
    await this.#run(async () => {
      this.screenSources = await this.backend.listScreenSources();
    });
  }

  async startShare(sourceId: string, preset: ScreenPreset, withAudio = true): Promise<boolean> {
    this.sharePreset = preset;
    const ok = await this.#run(() => this.backend.startScreenShare(sourceId, preset, withAudio));
    if (ok) this.announce('Você está compartilhando a tela.');
    return ok;
  }

  async stopShare() {
    if (await this.#run(() => this.backend.stopScreenShare())) this.announce('Compartilhamento encerrado.');
  }

  async loadCameras() {
    const camera = this.backend.camera;
    if (!camera || this.cameraListBusy) return;
    this.cameraListBusy = true;
    this.cameraListError = null;
    try {
      this.cameras = await camera.list();
    } catch (error) {
      this.cameraListError = errorMessage(error);
    } finally {
      this.cameraListBusy = false;
    }
  }

  selectCamera(id: string) {
    if (id && !this.cameras.some((device) => device.id === id)) return;
    this.selectedCamera = id;
    try {
      if (id) localStorage.setItem(CAMERA_KEY, id);
      else localStorage.removeItem(CAMERA_KEY);
    } catch {
      // Sem armazenamento, mantém a escolha para a sessão atual.
    }
  }

  async toggleCamera(callId: string) {
    const camera = this.backend.camera;
    if (!camera || this.cameraBusy || this.busy || this.#leaving || this.trocando ||
        this.call?.id !== callId || this.status !== 'connected') return;
    const generation = ++this.#cameraGeneration;
    const next = !this.cameraActive;
    this.cameraBusy = true;
    this.error = null;
    try {
      if (next) await camera.start(callId, this.selectedCamera || null);
      else await camera.stop();
      if (generation !== this.#cameraGeneration) return;
      this.cameraActive = next;
      this.announce(next ? 'Câmera ligada.' : 'Câmera desligada.');
    } catch (error) {
      if (generation !== this.#cameraGeneration) return;
      this.error = errorMessage(error);
      this.announce(this.error);
    } finally {
      if (generation === this.#cameraGeneration) this.cameraBusy = false;
    }
  }

  #resetCamera() {
    this.#cameraGeneration++;
    this.cameraActive = false;
    this.cameraBusy = false;
  }

  dismissError() {
    this.error = null;
    if (this.status === 'error') this.status = 'disconnected';
  }
}
