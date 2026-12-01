import { apiBase } from './servidor';
import { hasErrors, normalizeJoin, validateJoin } from './validation';
import type {
  AccountUser,
  AudioDevices,
  Backend,
  Call,
  CallPresence,
  DeviceKind,
  Invitation,
  ChatMessage,
  InviteLink,
  JoinParams,
  Participant,
  Roda,
  RoomState,
  ScreenPreset,
  ScreenSource,
  Unlisten,
  UpdateState,
  VideoSession,
  VideoUpdate,
} from './types';
import { DEFAULT_SERVER_URL } from './types';

export interface MockOptions {
  /** Atraso simulado entre `connecting` e `connected`. */
  latencyMs?: number;
  /** Intervalo entre mudanças de quem está falando (0 desliga). */
  speakTickMs?: number;
  autoSpeak?: boolean;
  /** Gera vídeo de teste (canvas.captureStream) para quem compartilha tela. */
  frames?: boolean;
  /** Um amigo já entra compartilhando tela. */
  remoteSharing?: boolean;
  random?: () => number;
}

const FRIENDS = ['Bia Rocha', 'Caio', 'Duda Lima', 'Gui'];

const DEVICES: AudioDevices = {
  inputs: [
    { id: 'default', name: 'Padrão do sistema' },
    { id: 'mic-usb', name: 'Microfone USB' },
  ],
  outputs: [
    { id: 'default', name: 'Padrão do sistema' },
    { id: 'headset', name: 'Headset' },
  ],
};

const SOURCES: ScreenSource[] = [
  { id: 'monitor:0', name: 'Tela principal', kind: 'monitor' },
  { id: 'monitor:1', name: 'Segundo monitor', kind: 'monitor' },
  { id: 'window:game', name: 'Jogo', kind: 'window' },
];

const PRESET_SIZE: Record<ScreenPreset, [number, number, number]> = {
  '1080p30': [1920, 1080, 30],
  '1080p60': [1920, 1080, 60],
  '720p30': [1280, 720, 30],
};

type Handlers = {
  state: Set<(s: RoomState) => void>;
  participants: Set<(p: Participant[]) => void>;
};

const canMakeVideo = () =>
  typeof document !== 'undefined' &&
  typeof navigator !== 'undefined' &&
  !/jsdom/i.test(navigator.userAgent);

/** Backend falso para desenvolvimento no navegador e E2E. */
export function createMockBackend(options: MockOptions = {}): Backend & { readonly participants: Participant[] } {
  const {
    latencyMs = 350,
    speakTickMs = 700,
    autoSpeak = true,
    frames = canMakeVideo(),
    remoteSharing = false,
    random = Math.random,
  } = options;

  const handlers: Handlers = { state: new Set(), participants: new Set() };
  let participants: Participant[] = [];
  let connected = false;
  let deafened = false;
  let mutedBeforeDeafen = false;
  let share: { preset: ScreenPreset } | null = null;
  let speakTimer: ReturnType<typeof setInterval> | undefined;
  let joinTimer: ReturnType<typeof setTimeout> | undefined;

  const emitState = (s: RoomState) => handlers.state.forEach((cb) => cb({ ...s }));
  const emitParticipants = () => {
    const snapshot = participants.map((p) => ({ ...p }));
    handlers.participants.forEach((cb) => cb(snapshot));
  };
  const local = () => participants.find((p) => p.isLocal);
  const requireLocal = () => {
    const me = local();
    if (!connected || !me) throw 'Você não está em nenhuma sala.';
    return me;
  };
  const update = (id: string, patch: Partial<Participant>) => {
    participants = participants.map((p) => (p.id === id ? { ...p, ...patch } : p));
  };

  function tickSpeaking() {
    let changed = false;
    for (const p of participants) {
      if (p.muted) continue;
      const speaking = random() < (p.isLocal ? 0.25 : 0.4);
      if (speaking !== p.speaking) {
        update(p.id, { speaking });
        changed = true;
      }
    }
    if (changed) emitParticipants();
  }

  function stopTimers() {
    clearInterval(speakTimer);
    clearTimeout(joinTimer);
    speakTimer = joinTimer = undefined;
  }

  function videoSession(): VideoSession {
    return {
      watch(id, el, onUpdate) {
        let frameNo = 0;
        let timer: ReturnType<typeof setInterval> | undefined;
        const sharer = () => participants.find((p) => p.id === id && p.sharingScreen);
        const size = () => {
          const [w, h, fps] = sharer()?.isLocal && share ? PRESET_SIZE[share.preset] : PRESET_SIZE['720p30'];
          return { width: w, height: h, fps, bitrateKbps: fps * 60 };
        };
        const canvas = frames ? document.createElement('canvas') : undefined;
        if (canvas) {
          canvas.width = 480;
          canvas.height = 270;
          el.srcObject = canvas.captureStream(30);
          void el.play().catch(() => {});
        }
        const draw = () => {
          const ctx = canvas?.getContext('2d');
          if (!canvas || !ctx) return;
          const bars = ['#e9f3ef', '#f3e37c', '#8fe3f0', '#7fe0be', '#d6b8ff', '#ff9fb2', '#9fc2ff'];
          const bw = canvas.width / bars.length;
          bars.forEach((c, i) => {
            ctx.fillStyle = c;
            ctx.fillRect(i * bw, 0, bw + 1, canvas.height);
          });
          ctx.fillStyle = '#0f1a1e';
          ctx.fillRect(((frameNo * 6) % (canvas.width + 80)) - 40, canvas.height * 0.62, 40, 40);
        };
        const tick = () => {
          frameNo++;
          const update: VideoUpdate = sharer() ? { status: 'playing', stats: size() } : { status: 'waiting' };
          if (update.status === 'playing') draw();
          onUpdate(update);
        };
        onUpdate({ status: 'connecting' });
        timer = setInterval(tick, 1000 / 30);
        return () => {
          clearInterval(timer);
          timer = undefined;
          if (canvas) el.srcObject = null;
        };
      },
      close() {},
    };
  }

  const subscribe =
    <K extends keyof Handlers>(key: K) =>
    async (cb: Parameters<Handlers[K]['add']>[0]): Promise<Unlisten> => {
      const set = handlers[key] as Set<typeof cb>;
      set.add(cb);
      return () => set.delete(cb);
    };

  return {
    kind: 'mock',
    get participants() {
      return participants.map((p) => ({ ...p }));
    },

    async joinRoom(params: JoinParams) {
      const errors = validateJoin(params);
      if (hasErrors(errors)) throw Object.values(errors)[0];
      if (connected || joinTimer) throw 'Você já está em uma sala.';
      normalizeJoin(params);
      emitState({ status: 'connecting' });
      await new Promise<void>((resolve) => {
        joinTimer = setTimeout(resolve, latencyMs);
      });
      joinTimer = undefined;
      connected = true;
      deafened = false;
      share = null;
      participants = [
        { id: 'local', name: 'Você', muted: false, speaking: false, sharingScreen: false, isLocal: true },
        ...FRIENDS.map((friend, i) => ({
          id: `friend-${i}`,
          name: friend,
          muted: i === 2,
          speaking: false,
          sharingScreen: remoteSharing && i === 0,
          isLocal: false,
        })),
      ];
      emitState({ status: 'connected' });
      emitParticipants();
      if (autoSpeak && speakTickMs > 0) speakTimer = setInterval(tickSpeaking, speakTickMs);
    },

    async updateAccessToken() {},

    async leaveRoom() {
      stopTimers();
      connected = false;
      deafened = false;
      share = null;
      participants = [];
      emitState({ status: 'disconnected' });
      emitParticipants();
    },

    async setMuted(muted: boolean) {
      const me = requireLocal();
      if (!muted && deafened) deafened = false;
      update(me.id, { muted, speaking: muted ? false : me.speaking });
      emitParticipants();
    },

    async setDeafened(value: boolean) {
      const me = requireLocal();
      if (value && !deafened) mutedBeforeDeafen = me.muted;
      if (value) update(me.id, { muted: true, speaking: false });
      else if (deafened) update(me.id, { muted: mutedBeforeDeafen });
      deafened = value;
      emitParticipants();
    },

    async listAudioDevices() {
      return structuredClone(DEVICES);
    },

    async selectAudioDevice(kind: DeviceKind, id: string) {
      const list = kind === 'input' ? DEVICES.inputs : DEVICES.outputs;
      if (!list.some((d) => d.id === id)) throw `Dispositivo de áudio não encontrado: ${id}`;
    },

    async setMicVolume() {},
    async setNoiseSuppression() {},
    async setMicSensitivity() {},
    /** Onda lenta entre -50 e -15 dBFS, para o medidor mexer no navegador sem backend. */
    async getMicLevel() {
      return -32 + 18 * Math.sin(Date.now() / 600);
    },
    async setParticipantVolume() {},

    async listScreenSources() {
      return structuredClone(SOURCES);
    },

    async startScreenShare(sourceId: string, preset: ScreenPreset, _withAudio = true) {
      if (!SOURCES.some((s) => s.id === sourceId)) throw `Fonte de tela não encontrada: ${sourceId}`;
      const me = requireLocal();
      share = { preset };
      update(me.id, { sharingScreen: true });
      emitParticipants();
    },

    async stopScreenShare() {
      const me = requireLocal();
      share = null;
      update(me.id, { sharingScreen: false });
      emitParticipants();
    },

    onRoomState: subscribe('state'),
    onParticipants: subscribe('participants'),
    getUpdateState: async () => ({ status: 'idle' }) as UpdateState,
    onUpdateState: async () => () => {},
    installUpdate: async () => {},
    checkForUpdate: async () => false,
    getAppVersion: async () => '0.0.0-dev',
    openVideo: async () => videoSession(),
  };
}

// --- Mock do servidor de contas (CONTRACT.md), para `pnpm dev`/e2e sem o `crates/server` ---

function randomId(prefix: string): string {
  return `${prefix}-${Math.random().toString(36).slice(2)}${Date.now().toString(36)}`;
}

function base64url(value: string): string {
  return btoa(value).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

/** Monta um JWT com payload legível (o cliente só decodifica, nunca verifica a
 * assinatura) para que `AuthStore` extraia `sid`/`exp` como faria com o servidor real. */
function fakeAccessToken(userId: string, sessionId: string, ttlSeconds = 900): string {
  const header = base64url(JSON.stringify({ alg: 'none', typ: 'JWT' }));
  const payload = base64url(
    JSON.stringify({ sub: userId, sid: sessionId, exp: Math.floor(Date.now() / 1000) + ttlSeconds }),
  );
  return `${header}.${payload}.mock`;
}

interface MockAccount {
  id: string;
  username: string;
  email: string;
  password: string;
  displayName: string;
  accentColor: string | null;
  hasAvatar: boolean;
}

interface MockSession {
  id: string;
  userId: string;
  refreshToken: string;
  revoked: boolean;
}

function json(body: unknown, status = 200): Response {
  return new Response(status === 204 ? null : JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

function errorResponse(status: number, message: string): Response {
  return json({ error: message }, status);
}

/**
 * Fake em memória do servidor de contas inteiro (auth, perfil, rodas, convites,
 * presença), semeado com uma conta (`demo`/`demo@sheeshcord.app`/`sheeshcord123`) e uma
 * roda ("Roda Demo") com uma chamada. Devolve um `typeof fetch` que intercepta qualquer
 * chamada cujo endereço comece com `apiBase(serverUrl)`; outras URLs caem no `fetch` real
 * (útil se algum teste misturar as duas coisas, embora não seja o uso esperado).
 */
export function createMockServerApi(serverUrl: string = DEFAULT_SERVER_URL): typeof fetch {
  const base = apiBase(serverUrl);

  const demo: MockAccount = {
    id: randomId('user'),
    username: 'demo',
    email: 'demo@sheeshcord.app',
    password: 'sheeshcord123',
    displayName: 'Demo',
    accentColor: '#7fe0be',
    hasAvatar: false,
  };
  const accounts = new Map<string, MockAccount>([[demo.email, demo]]);
  const accountsById = new Map<string, MockAccount>([[demo.id, demo]]);
  const sessions = new Map<string, MockSession>();

  const demoCall: Call = { id: randomId('call'), rodaId: '', name: 'Geral', position: 0 };
  const demoRoda: Roda = {
    id: randomId('roda'),
    name: 'Roda Demo',
    ownerId: demo.id,
    channelId: randomId('channel'),
    memberCount: 1,
    role: 'owner',
    calls: [demoCall],
    unread: 0,
  };
  demoCall.rodaId = demoRoda.id;
  const rodas = new Map<string, Roda>([[demoRoda.id, demoRoda]]);
  const memberships = new Map<string, Set<string>>([[demo.id, new Set([demoRoda.id])]]);
  const invitations = new Map<string, Invitation>();
  const inviteLinks = new Map<string, { rodaId: string; expiresAt: string }>();
  const messages = new Map<string, ChatMessage[]>();

  function userOf(account: MockAccount): AccountUser {
    return {
      id: account.id,
      username: account.username,
      displayName: account.displayName,
      accentColor: account.accentColor,
      hasAvatar: account.hasAvatar,
    };
  }

  function startSession(account: MockAccount): { accessToken: string; refreshToken: string } {
    const sessionId = randomId('session');
    const refreshToken = randomId('refresh');
    sessions.set(sessionId, { id: sessionId, userId: account.id, refreshToken, revoked: false });
    return { accessToken: fakeAccessToken(account.id, sessionId), refreshToken };
  }

  function authenticate(req: Request): MockAccount | null {
    const header = req.headers.get('authorization') ?? '';
    const token = header.startsWith('Bearer ') ? header.slice('Bearer '.length) : null;
    if (!token) return null;
    try {
      const payload = JSON.parse(atob(token.split('.')[1])) as { sub?: string; sid?: string };
      if (!payload.sub || !payload.sid) return null;
      const session = sessions.get(payload.sid);
      if (!session || session.revoked || session.userId !== payload.sub) return null;
      return accountsById.get(payload.sub) ?? null;
    } catch {
      return null;
    }
  }

  function userRodas(userId: string): Roda[] {
    const ids = memberships.get(userId) ?? new Set<string>();
    return [...rodas.values()].filter((r) => ids.has(r.id));
  }

  function emptyPresence(roda: Roda): CallPresence[] {
    return roda.calls.map((c) => ({ callId: c.id, participants: [] }));
  }

  async function body<T>(req: Request): Promise<T> {
    try {
      return (await req.json()) as T;
    } catch {
      return {} as T;
    }
  }

  const handler: typeof fetch = async (input, init) => {
    const req = new Request(input, init);
    const url = new URL(req.url);
    if (!req.url.startsWith(base)) return fetch(input, init);
    const path = req.url.slice(base.length).split('?')[0] || '/';
    const method = req.method.toUpperCase();

    if (path === '/auth/register' && method === 'POST') {
      const b = await body<{ username: string; email: string; password: string }>(req);
      if (accounts.has(b.email)) return errorResponse(409, 'Este e-mail já está em uso.');
      const account: MockAccount = {
        id: randomId('user'),
        username: b.username,
        email: b.email,
        password: b.password,
        displayName: b.username,
        accentColor: null,
        hasAvatar: false,
      };
      accounts.set(account.email, account);
      accountsById.set(account.id, account);
      memberships.set(account.id, new Set());
      return json({ ...startSession(account), user: userOf(account) });
    }

    if (path === '/auth/login' && method === 'POST') {
      const b = await body<{ email: string; password: string }>(req);
      const account = accounts.get(b.email);
      if (!account || account.password !== b.password) return errorResponse(401, 'E-mail ou senha incorretos.');
      return json({ ...startSession(account), user: userOf(account) });
    }

    if (path === '/auth/refresh' && method === 'POST') {
      const b = await body<{ sessionId: string; refreshToken: string }>(req);
      const session = sessions.get(b.sessionId);
      if (!session || session.revoked || session.refreshToken !== b.refreshToken) {
        return errorResponse(401, 'Sua sessão expirou. Entre novamente.');
      }
      session.refreshToken = randomId('refresh');
      return json({ accessToken: fakeAccessToken(session.userId, session.id), refreshToken: session.refreshToken });
    }

    if (path === '/auth/logout' && method === 'POST') {
      const account = authenticate(req);
      if (!account) return errorResponse(401, 'Sua sessão expirou. Entre novamente.');
      for (const session of sessions.values()) if (session.userId === account.id) session.revoked = true;
      return json(undefined, 204);
    }

    const account = authenticate(req);
    if (!account) return errorResponse(401, 'Sua sessão expirou. Entre novamente.');

    if (path === '/me' && method === 'GET') return json(userOf(account));
    if (path === '/me' && method === 'PATCH') {
      const b = await body<{ displayName?: string; accentColor?: string | null }>(req);
      if (b.displayName !== undefined) account.displayName = b.displayName;
      if (b.accentColor !== undefined) account.accentColor = b.accentColor;
      return json(userOf(account));
    }
    if (path === '/me/avatar' && method === 'PUT') {
      account.hasAvatar = true;
      return json(userOf(account));
    }
    if (path === '/me/avatar' && method === 'DELETE') {
      account.hasAvatar = false;
      return json(undefined, 204);
    }
    if (/^\/users\/[^/]+\/avatar$/.test(path) && method === 'GET') {
      return errorResponse(404, 'Não encontrado.');
    }

    if (path === '/rodas' && method === 'GET') return json(userRodas(account.id));
    if (path === '/rodas' && method === 'POST') {
      const b = await body<{ name: string }>(req);
      const call: Call = { id: randomId('call'), rodaId: '', name: 'Geral', position: 0 };
      const roda: Roda = {
        id: randomId('roda'),
        name: b.name,
        ownerId: account.id,
        channelId: randomId('channel'),
        memberCount: 1,
        role: 'owner',
        calls: [call],
        unread: 0,
      };
      call.rodaId = roda.id;
      rodas.set(roda.id, roda);
      memberships.set(account.id, (memberships.get(account.id) ?? new Set()).add(roda.id));
      return json(roda);
    }

    const rodaIdMatch = /^\/rodas\/([^/]+)(\/.*)?$/.exec(path);
    if (rodaIdMatch) {
      const rodaId = rodaIdMatch[1];
      const rest = rodaIdMatch[2] ?? '';
      const roda = rodas.get(rodaId);
      if (!roda) return errorResponse(404, 'Não encontrado.');

      if (rest === '' && method === 'DELETE') {
        rodas.delete(rodaId);
        return json(undefined, 204);
      }
      if (rest === '/leave' && method === 'POST') {
        memberships.get(account.id)?.delete(rodaId);
        roda.memberCount = Math.max(0, roda.memberCount - 1);
        return json(undefined, 204);
      }
      if (rest === '/calls' && method === 'POST') {
        const b = await body<{ name: string }>(req);
        const call: Call = { id: randomId('call'), rodaId, name: b.name, position: roda.calls.length };
        roda.calls = [...roda.calls, call];
        return json(call);
      }
      if (rest === '/invites' && method === 'POST') {
        const code = randomId('code').replace(/-/g, '').slice(0, 10);
        inviteLinks.set(code, { rodaId, expiresAt: new Date(Date.now() + 86_400_000).toISOString() });
        const link: InviteLink = {
          code,
          link: `https://chat.microbates.com/#/convite/${code}`,
          expiresAt: inviteLinks.get(code)!.expiresAt,
        };
        return json(link);
      }
      if (rest === '/invitations' && method === 'POST') {
        const b = await body<{ username: string }>(req);
        const invitee = [...accountsById.values()].find((a) => a.username === b.username);
        if (!invitee) return errorResponse(404, 'Usuário não encontrado.');
        const invitation: Invitation = {
          id: randomId('invitation'),
          rodaId,
          rodaName: roda.name,
          inviteeId: invitee.id,
          invitedBy: account.id,
          invitedByName: account.displayName,
          status: 'pending',
        };
        invitations.set(invitation.id, invitation);
        return json(invitation);
      }
      if (rest === '/presence' && method === 'GET') return json({ calls: emptyPresence(roda) });
      if (!memberships.get(account.id)?.has(rodaId)) return errorResponse(403, 'Você não faz parte desta roda.');
      if (rest === '/members' && method === 'GET') {
        const members = [...accountsById.values()]
          .filter((a) => memberships.get(a.id)?.has(rodaId))
          .map((a) => ({
            userId: a.id,
            username: a.username,
            displayName: a.displayName,
            role: roda.ownerId === a.id ? 'owner' : 'member',
            avatarKey: null,
          }));
        return json(members);
      }
      if (rest === '/read' && method === 'POST') return json(undefined, 204);
      if (rest.startsWith('/messages')) {
        const lista = messages.get(rodaId) ?? [];
        if (method === 'GET') {
          const limit = Number(url.searchParams.get('limit') ?? 50);
          const before = url.searchParams.get('before');
          const fim = before ? lista.findIndex((m) => m.id === before) : lista.length;
          const pagina = lista.slice(Math.max(0, (fim < 0 ? lista.length : fim) - limit), fim < 0 ? lista.length : fim);
          return json([...pagina].reverse());
        }
        if (method === 'POST') {
          const b = await body<{ content?: string }>(req);
          if (!b.content || b.content.trim() === '') return errorResponse(400, 'A mensagem não pode ser vazia.');
          const mensagem: ChatMessage = {
            id: randomId('msg'),
            rodaId,
            senderId: account.id,
            senderName: account.displayName,
            content: b.content,
            createdAt: new Date().toISOString(),
            editedAt: null,
          };
          messages.set(rodaId, [...lista, mensagem]);
          return json(mensagem, 201);
        }
      }
    }

    const callMatch = /^\/calls\/([^/]+)$/.exec(path);
    if (callMatch && method === 'DELETE') {
      const dona = [...rodas.values()].find((r) => r.calls.some((c) => c.id === callMatch[1]));
      if (!dona) return errorResponse(404, 'Não encontrado.');
      if (dona.ownerId !== account.id) return errorResponse(403, 'Só o dono da roda pode remover calls.');
      if (dona.calls.length <= 1) return errorResponse(409, 'A roda precisa ter pelo menos uma call.');
      dona.calls = dona.calls.filter((c) => c.id !== callMatch[1]);
      return json(undefined, 204);
    }

    const revokeMatch = /^\/invites\/([^/]+)$/.exec(path);
    if (revokeMatch && method === 'DELETE') {
      inviteLinks.delete(revokeMatch[1]);
      return json(undefined, 204);
    }

    if (path === '/invitations' && method === 'GET') {
      return json([...invitations.values()].filter((i) => i.inviteeId === account.id));
    }

    const inviteRespondMatch = /^\/invitations\/([^/]+)\/(accept|decline)$/.exec(path);
    if (inviteRespondMatch && method === 'POST') {
      const invitation = invitations.get(inviteRespondMatch[1]);
      if (!invitation) return errorResponse(404, 'Não encontrado.');
      invitations.delete(invitation.id);
      if (inviteRespondMatch[2] === 'decline') return json(undefined, 204);
      const roda = rodas.get(invitation.rodaId);
      if (!roda) return errorResponse(404, 'Não encontrado.');
      memberships.set(account.id, (memberships.get(account.id) ?? new Set()).add(roda.id));
      roda.memberCount += 1;
      return json(roda);
    }

    const previewMatch = /^\/invites\/([^/]+)$/.exec(path);
    if (previewMatch && method === 'GET') {
      const invite = inviteLinks.get(previewMatch[1]);
      if (!invite) return errorResponse(404, 'convite não encontrado');
      if (new Date(invite.expiresAt).getTime() < Date.now()) return errorResponse(410, 'convite expirado');
      const roda = rodas.get(invite.rodaId);
      if (!roda) return errorResponse(410, 'roda excluída');
      return json({ rodaName: roda.name, memberCount: roda.memberCount });
    }

    const redeemMatch = /^\/invites\/([^/]+)\/redeem$/.exec(path);
    if (redeemMatch && method === 'POST') {
      const invite = inviteLinks.get(redeemMatch[1]);
      if (!invite || new Date(invite.expiresAt).getTime() < Date.now()) {
        return errorResponse(410, 'Este convite não é mais válido.');
      }
      const roda = rodas.get(invite.rodaId);
      if (!roda) return errorResponse(404, 'Não encontrado.');
      if (memberships.get(account.id)?.has(roda.id)) return errorResponse(409, 'já é membro dessa roda');
      memberships.set(account.id, (memberships.get(account.id) ?? new Set()).add(roda.id));
      roda.memberCount += 1;
      return json(roda);
    }

    if (path === '/presence' && method === 'GET') {
      const out: Record<string, CallPresence[]> = {};
      for (const roda of userRodas(account.id)) out[roda.id] = emptyPresence(roda);
      return json(out);
    }

    return errorResponse(404, 'Não encontrado.');
  };

  return handler;
}
