// Comunidades (rodas): lista, convites, presença e aplicação de eventos de WS. Mantém o
// mesmo estilo em runes de `auth.svelte.ts`/`room.svelte.ts`: sem acesso a DOM, exceto o
// `document.hidden` do polling de presença, que é injetável/guardado para os testes.

import { SvelteSet } from 'svelte/reactivity';
import { parseConvite } from './convite';
import { ApiError, createAuthedRequest, connectRodaSocket, errorMessageFrom } from './serverApi';
import type {
  Call,
  CallPresence,
  Invitation,
  InviteLink,
  InvitePreview,
  Member,
  MotivoRodaPerdida,
  Roda,
  RodaEvent,
} from './types';

type AuthedRequest = ReturnType<typeof createAuthedRequest>;

function defaultIsHidden(): boolean {
  return typeof document !== 'undefined' && document.hidden;
}

/** Presença de chamadas por roda: `GET /presence` (todas) e `GET /rodas/{id}/presence` (uma). */
export class PresenceStore {
  byRoda = $state<Record<string, CallPresence[]>>({});
  unavailable = $state<SvelteSet<string>>(new SvelteSet());
  allUnavailable = $state(false);

  #api: AuthedRequest;
  #isHidden: () => boolean;

  constructor(api: AuthedRequest, isHidden: () => boolean = defaultIsHidden) {
    this.#api = api;
    this.#isHidden = isHidden;
  }

  /** Observa a presença de todas as rodas do usuário; pausa enquanto a aba está oculta.
   * Devolve a função que para o polling. */
  watchAll(intervalMs = 10_000): () => void {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;

    const tick = async () => {
      if (stopped) return;
      if (!this.#isHidden()) {
        try {
          this.byRoda = await this.#api<Record<string, CallPresence[]>>('/presence');
          this.allUnavailable = false;
          this.unavailable = new SvelteSet();
        } catch {
          // Mantém os dados antigos (não esvazia), só marca como indisponíveis.
          this.allUnavailable = true;
          this.unavailable = new SvelteSet(Object.keys(this.byRoda));
        }
      }
      if (!stopped) timer = setTimeout(tick, intervalMs);
    };

    void tick();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }

  /** Observa a presença de uma única roda (ex.: enquanto ela está aberta na tela). */
  watchRoda(rodaId: string, intervalMs = 3_000): () => void {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;

    const tick = async () => {
      if (stopped) return;
      if (!this.#isHidden()) {
        try {
          const res = await this.#api<{ calls: CallPresence[] }>(`/rodas/${rodaId}/presence`);
          this.byRoda = { ...this.byRoda, [rodaId]: res.calls };
          if (this.unavailable.has(rodaId)) {
            const next = new SvelteSet(this.unavailable);
            next.delete(rodaId);
            this.unavailable = next;
          }
        } catch {
          if (!this.unavailable.has(rodaId)) {
            const next = new SvelteSet(this.unavailable);
            next.add(rodaId);
            this.unavailable = next;
          }
        }
      }
      if (!stopped) timer = setTimeout(tick, intervalMs);
    };

    void tick();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }
}

/** Extrai o código de um link de convite (`.../#/convite/<code>`) ou aceita um código
 * já isolado; devolve `null` para entradas inválidas. Mesma regra de `lib/convite.ts`
 * (`parseConvite`), mantida aqui com esse nome por compatibilidade com quem já a importa. */
export const extractInviteCode = parseConvite;

function findRodaWithCall(rodas: Roda[], callId: string): Roda | undefined {
  return rodas.find((r) => r.calls.some((c) => c.id === callId));
}

/** Lista de rodas do usuário, convites pendentes, e aplicação dos eventos de `GET /ws`. */
export class RodaStore {
  rodas = $state<Roda[]>([]);
  invitations = $state<Invitation[]>([]);
  /** Membros por roda já carregados (lista de convites e avatares dentro da call). */
  members = $state<Record<string, Member[]>>({});
  /** Rodas que esta conta perdeu (excluída, saiu, removida) e por quê: vira o aviso na home. */
  gone = $state<Record<string, MotivoRodaPerdida>>({});
  busy = $state(false);
  error = $state<string | null>(null);

  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- não reativo: só assinantes internos
  #listeners = new Set<(event: RodaEvent) => void>();

  #currentId = $state<string | null>(null);
  /** Roda selecionada (home/chat); segue `rodas` automaticamente quando ela é atualizada. */
  current = $derived(this.#currentId ? (this.rodas.find((r) => r.id === this.#currentId) ?? null) : null);

  #api: AuthedRequest;
  #selfUserId: () => string | null;

  constructor(
    serverUrl: string,
    getAccessToken: (forceRefresh?: boolean) => Promise<string>,
    options: { fetchImpl?: typeof fetch; selfUserId?: () => string | null } = {},
  ) {
    this.#api = createAuthedRequest(serverUrl, getAccessToken, options.fetchImpl);
    this.#selfUserId = options.selfUserId ?? (() => null);
  }

  /** Recebe cada evento do WS global (o chat reaproveita este mesmo socket); devolve o cancelamento. */
  subscribe(listener: (event: RodaEvent) => void): () => void {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }

  /** Ajusta o contador de não lidas de uma roda (o chat zera ao ler e soma ao receber). */
  setUnread(rodaId: string, unread: number): void {
    this.rodas = this.rodas.map((r) => (r.id === rodaId && r.unread !== unread ? { ...r, unread } : r));
  }

  /** Marca a roda como perdida (some da lista) e guarda o motivo para o aviso. */
  markGone(rodaId: string, reason: MotivoRodaPerdida): void {
    this.gone = { ...this.gone, [rodaId]: reason };
    this.rodas = this.rodas.filter((r) => r.id !== rodaId);
  }

  /** Aviso em português para uma roda perdida (`null` se ela não foi perdida). */
  noticeFor(rodaId: string): string | null {
    switch (this.gone[rodaId]) {
      case 'excluida':
        return 'Esta roda foi excluída.';
      case 'saiu':
        return 'Você saiu da roda.';
      case 'removido':
        return 'Você não faz mais parte desta roda.';
      default:
        return null;
    }
  }

  async loadMembers(rodaId: string): Promise<void> {
    try {
      const list = await this.#api<Member[]>(`/rodas/${rodaId}/members`);
      this.members = { ...this.members, [rodaId]: list };
    } catch {
      // Sem a lista a call só mostra o blob geométrico no lugar da foto.
    }
  }

  async revokeInviteLink(code: string): Promise<boolean> {
    this.error = null;
    try {
      await this.#api(`/invites/${code}`, { method: 'DELETE' });
      return true;
    } catch (err) {
      this.error = errorMessageFrom(err);
      return false;
    }
  }

  /** Escolhe a roda atual (home/chat) por id; `null` para voltar à lista. */
  selectCurrent(rodaId: string | null): void {
    this.#currentId = rodaId;
  }

  async load(): Promise<boolean> {
    this.busy = true;
    this.error = null;
    try {
      const [rodas, invitations] = await Promise.all([
        this.#api<Roda[]>('/rodas'),
        this.#api<Invitation[]>('/invitations'),
      ]);
      this.rodas = rodas;
      this.invitations = invitations;
      return true;
    } catch (err) {
      this.error = errorMessageFrom(err);
      return false;
    } finally {
      this.busy = false;
    }
  }

  async create(name: string): Promise<Roda | null> {
    this.busy = true;
    this.error = null;
    try {
      const roda = await this.#api<Roda>('/rodas', { method: 'POST', body: { name } });
      this.rodas = [...this.rodas, roda];
      return roda;
    } catch (err) {
      this.error = errorMessageFrom(err);
      return null;
    } finally {
      this.busy = false;
    }
  }

  /** Prévia de um convite por link antes de entrar (`GET /invites/{code}`); usado por
   * `ConviteRecebido` para mostrar "Entrar na roda <nome>?". `null` em erro (código
   * inválido/expirado/revogado/esgotado ou roda excluída — a mensagem fica em `error`). */
  async previewInvite(code: string): Promise<InvitePreview | null> {
    this.error = null;
    try {
      return await this.#api<InvitePreview>(`/invites/${code}`);
    } catch (err) {
      this.error = errorMessageFrom(err);
      return null;
    }
  }

  /** Resgata um convite por código já extraído (ver `ConviteRecebido`/`lib/convite.ts`).
   * Um `409` (já é membro) não é tratado como erro: `alreadyMember` avisa o chamador
   * para seguir em frente mesmo assim (a roda já está na lista de qualquer forma). */
  async acceptInviteCode(code: string): Promise<{ ok: boolean; alreadyMember: boolean }> {
    this.busy = true;
    this.error = null;
    try {
      const roda = await this.#api<Roda>(`/invites/${code}/redeem`, { method: 'POST' });
      this.#upsertRoda(roda);
      return { ok: true, alreadyMember: false };
    } catch (err) {
      if (err instanceof ApiError && err.status === 409) return { ok: true, alreadyMember: true };
      this.error = errorMessageFrom(err);
      return { ok: false, alreadyMember: false };
    } finally {
      this.busy = false;
    }
  }

  /** Resgata um convite por link completo ou código isolado. */
  async redeemLink(linkOrCode: string): Promise<boolean> {
    this.busy = true;
    this.error = null;
    try {
      const code = extractInviteCode(linkOrCode);
      if (!code) throw new Error('Link ou código de convite inválido.');
      const roda = await this.#api<Roda>(`/invites/${code}/redeem`, { method: 'POST' });
      this.#upsertRoda(roda);
      return true;
    } catch (err) {
      this.error = errorMessageFrom(err);
      return false;
    } finally {
      this.busy = false;
    }
  }

  async inviteUser(rodaId: string, username: string): Promise<boolean> {
    this.busy = true;
    this.error = null;
    try {
      await this.#api(`/rodas/${rodaId}/invitations`, { method: 'POST', body: { username } });
      return true;
    } catch (err) {
      this.error = errorMessageFrom(err);
      return false;
    } finally {
      this.busy = false;
    }
  }

  async createInviteLink(rodaId: string): Promise<InviteLink | null> {
    this.busy = true;
    this.error = null;
    try {
      return await this.#api<InviteLink>(`/rodas/${rodaId}/invites`, { method: 'POST' });
    } catch (err) {
      this.error = errorMessageFrom(err);
      return null;
    } finally {
      this.busy = false;
    }
  }

  async respond(invitationId: string, accept: boolean): Promise<boolean> {
    this.busy = true;
    this.error = null;
    try {
      const path = `/invitations/${invitationId}/${accept ? 'accept' : 'decline'}`;
      const roda = await this.#api<Roda | undefined>(path, { method: 'POST' });
      this.invitations = this.invitations.filter((i) => i.id !== invitationId);
      if (accept && roda) this.#upsertRoda(roda);
      return true;
    } catch (err) {
      this.error = errorMessageFrom(err);
      return false;
    } finally {
      this.busy = false;
    }
  }

  async leave(rodaId: string): Promise<boolean> {
    this.busy = true;
    this.error = null;
    try {
      await this.#api(`/rodas/${rodaId}/leave`, { method: 'POST' });
      this.markGone(rodaId, 'saiu');
      return true;
    } catch (err) {
      this.error = errorMessageFrom(err);
      return false;
    } finally {
      this.busy = false;
    }
  }

  async remove(rodaId: string): Promise<boolean> {
    this.busy = true;
    this.error = null;
    try {
      await this.#api(`/rodas/${rodaId}`, { method: 'DELETE' });
      this.markGone(rodaId, 'excluida');
      return true;
    } catch (err) {
      this.error = errorMessageFrom(err);
      return false;
    } finally {
      this.busy = false;
    }
  }

  async addCall(rodaId: string, name: string): Promise<Call | null> {
    this.busy = true;
    this.error = null;
    try {
      const call = await this.#api<Call>(`/rodas/${rodaId}/calls`, { method: 'POST', body: { name } });
      this.rodas = this.rodas.map((r) => (r.id === rodaId ? { ...r, calls: [...r.calls, call] } : r));
      return call;
    } catch (err) {
      this.error = errorMessageFrom(err);
      return null;
    } finally {
      this.busy = false;
    }
  }

  async removeCall(callId: string): Promise<boolean> {
    this.busy = true;
    this.error = null;
    try {
      await this.#api(`/calls/${callId}`, { method: 'DELETE' });
      this.#dropCall(callId);
      return true;
    } catch (err) {
      this.error = errorMessageFrom(err);
      return false;
    } finally {
      this.busy = false;
    }
  }

  #upsertRoda(roda: Roda) {
    if (this.gone[roda.id]) {
      const next = { ...this.gone };
      delete next[roda.id];
      this.gone = next;
    }
    const exists = this.rodas.some((r) => r.id === roda.id);
    this.rodas = exists ? this.rodas.map((r) => (r.id === roda.id ? roda : r)) : [...this.rodas, roda];
  }

  #dropCall(callId: string) {
    this.rodas = this.rodas.map((r) =>
      r.calls.some((c) => c.id === callId) ? { ...r, calls: r.calls.filter((c) => c.id !== callId) } : r,
    );
  }

  /** Aplica um evento recebido do WS (`connectRodaSocket`) ao estado local. */
  applyEvent(event: RodaEvent): void {
    switch (event.type) {
      case 'invitationReceived':
        this.invitations = [
          ...this.invitations,
          {
            id: event.id,
            rodaId: event.rodaId,
            rodaName: event.rodaName,
            inviteeId: this.#selfUserId() ?? '',
            invitedBy: event.invitedBy,
            invitedByName: event.invitedByName,
            status: 'pending',
          },
        ];
        break;
      case 'memberJoined':
        this.rodas = this.rodas.map((r) =>
          r.id === event.rodaId ? { ...r, memberCount: r.memberCount + 1 } : r,
        );
        if (this.members[event.rodaId]) void this.loadMembers(event.rodaId);
        break;
      case 'memberLeft':
        if (event.userId === this.#selfUserId()) {
          this.markGone(event.rodaId, 'saiu');
        } else {
          this.rodas = this.rodas.map((r) =>
            r.id === event.rodaId ? { ...r, memberCount: Math.max(0, r.memberCount - 1) } : r,
          );
          const lista = this.members[event.rodaId];
          if (lista) {
            this.members = { ...this.members, [event.rodaId]: lista.filter((m) => m.userId !== event.userId) };
          }
        }
        break;
      case 'rodaDeleted':
        this.markGone(event.rodaId, 'excluida');
        break;
      case 'callAdded':
        this.rodas = this.rodas.map((r) =>
          r.id === event.rodaId ? { ...r, calls: [...r.calls, event.call] } : r,
        );
        break;
      case 'callRemoved':
        this.#dropCall(event.callId);
        break;
      default:
        break;
    }
    for (const listener of this.#listeners) listener(event);
  }

  /** Conecta ao WS de eventos e aplica cada evento recebido; `Resync` força um `load()`
   * em vez de tentar reconciliar o estado incrementalmente. */
  connect(
    serverUrl: string,
    getAccessToken: (forceRefresh?: boolean) => Promise<string>,
    onSessionRevoked: () => void,
    WebSocketImpl?: typeof WebSocket,
  ): () => void {
    return connectRodaSocket(
      serverUrl,
      () => getAccessToken(),
      {
        onEvent: (raw) => {
          const event = raw as RodaEvent;
          if (event && event.type === 'resync') {
            for (const listener of this.#listeners) listener(event);
            void this.load();
            return;
          }
          this.applyEvent(event);
        },
        onTokenExpired: () => getAccessToken(true),
        onSessionRevoked,
        onReconnected: () => {
          for (const listener of this.#listeners) listener({ type: 'resync' });
          void this.load();
        },
      },
      WebSocketImpl,
    );
  }
}

export { findRodaWithCall };
