// Chat de texto por roda. Um único `ChatStore` serve a tela da call e a tela de chat da home:
// ele recebe os eventos do WS global via `RodaStore.subscribe` (sem abrir outro socket) e o
// contador de não lidas vive em `RodaStore.rodas[].unread`, que é o que a home já mostra.

import type { RodaStore } from './rodas.svelte';
import { ApiError, createAuthedRequest, errorMessageFrom } from './serverApi';
import type { ChatMessage, RodaEvent } from './types';

type AuthedRequest = ReturnType<typeof createAuthedRequest>;

export const MAX_MENSAGEM = 4000;
export const CONTADOR_A_PARTIR_DE = 3800;
const PAGINA = 50;

export interface ChatDaRoda {
  /** Em ordem cronológica; mensagens locais pendentes/falhas ficam no fim. */
  messages: ChatMessage[];
  loaded: boolean;
  loading: boolean;
  hasMore: boolean;
  /** Falha ao carregar o histórico ("Chat indisponível"). */
  error: string | null;
  /** Último erro de envio que não é de uma mensagem específica (ex.: limite de envios). */
  sendError: string | null;
}

const VAZIO: ChatDaRoda = { messages: [], loaded: false, loading: false, hasMore: false, error: null, sendError: null };

const porData = (a: ChatMessage, b: ChatMessage) => Date.parse(a.createdAt) - Date.parse(b.createdAt);

function ehLocal(m: ChatMessage): boolean {
  return m.status !== undefined;
}

export interface ChatStoreOptions {
  fetchImpl?: typeof fetch;
  self: () => { id: string; displayName: string } | null;
}

export class ChatStore {
  chats = $state<Record<string, ChatDaRoda>>({});
  /** Roda cujo chat está visível agora (na call ou na home); `null` se nenhum. */
  openId = $state<string | null>(null);
  #janelaCallId: string | null = null;

  #api: AuthedRequest;
  #rodas: RodaStore;
  #self: ChatStoreOptions['self'];
  #seq = 0;
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- controle interno, não alimenta a UI
  #ultimaLida = new Map<string, string>();
  #cancelar: () => void;

  constructor(
    serverUrl: string,
    getAccessToken: (forceRefresh?: boolean) => Promise<string>,
    rodas: RodaStore,
    options: ChatStoreOptions,
  ) {
    this.#api = createAuthedRequest(serverUrl, getAccessToken, options.fetchImpl);
    this.#rodas = rodas;
    this.#self = options.self;
    this.#cancelar = rodas.subscribe((event) => this.applyEvent(event));
  }

  dispose(): void {
    this.#cancelar();
  }

  /** Aviso em português se a roda deixou de existir para esta conta (excluída/saiu/removida). */
  noticeFor(rodaId: string): string | null {
    return this.#rodas.noticeFor(rodaId);
  }

  selfId(): string | null {
    return this.#self()?.id ?? null;
  }

  chatOf(rodaId: string): ChatDaRoda {
    return this.chats[rodaId] ?? VAZIO;
  }

  unreadOf(rodaId: string): number {
    return this.#rodas.rodas.find((r) => r.id === rodaId)?.unread ?? 0;
  }

  #patch(rodaId: string, patch: Partial<ChatDaRoda>) {
    this.chats = { ...this.chats, [rodaId]: { ...this.chatOf(rodaId), ...patch } };
  }

  /** Mescla mensagens confirmadas sem duplicar por id; as locais continuam no fim.
   * Com `substituir`, a página do servidor é a verdade para o trecho que ela cobre. */
  #merge(rodaId: string, incoming: ChatMessage[], substituir = false) {
    const atual = this.chatOf(rodaId).messages;
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- local e descartável
    const confirmadas = new Map<string, ChatMessage>();
    const ids = new Set(incoming.map((m) => m.id)); // eslint-disable-line svelte/prefer-svelte-reactivity
    const maisAntiga = incoming[0];
    for (const m of atual) {
      if (ehLocal(m)) continue;
      const sumiu = substituir && !ids.has(m.id) && (!maisAntiga || porData(m, maisAntiga) >= 0);
      if (!sumiu) confirmadas.set(m.id, m);
    }
    for (const m of incoming) confirmadas.set(m.id, m);
    const locais = atual.filter(ehLocal);
    this.#patch(rodaId, { messages: [...[...confirmadas.values()].sort(porData), ...locais] });
  }

  /** 403/404 numa rota da roda: a conta saiu, foi removida ou a roda foi excluída. */
  #aoPerder(rodaId: string, err: unknown): boolean {
    if (!(err instanceof ApiError) || (err.status !== 403 && err.status !== 404)) return false;
    if (this.openId === rodaId) this.openId = null;
    this.#rodas.markGone(rodaId, err.status === 404 ? 'excluida' : 'removido');
    return true;
  }

  async load(rodaId: string): Promise<void> {
    if (this.chatOf(rodaId).loading) return;
    this.#patch(rodaId, { loading: true, error: null });
    try {
      const lista = await this.#api<ChatMessage[]>(`/rodas/${rodaId}/messages?limit=${PAGINA}`);
      const cronologica = lista.filter((m) => m.content !== null).reverse();
      this.#merge(rodaId, cronologica, true);
      this.#patch(rodaId, { loaded: true, hasMore: lista.length >= PAGINA });
    } catch (err) {
      if (!this.#aoPerder(rodaId, err)) this.#patch(rodaId, { error: errorMessageFrom(err) });
    } finally {
      this.#patch(rodaId, { loading: false });
    }
    if (this.#estaAberto(rodaId)) this.#marcarLida(rodaId);
  }

  async loadOlder(rodaId: string): Promise<void> {
    const chat = this.chatOf(rodaId);
    const maisAntiga = chat.messages.find((m) => !ehLocal(m));
    if (chat.loading || !chat.hasMore || !maisAntiga) return;
    this.#patch(rodaId, { loading: true });
    try {
      const lista = await this.#api<ChatMessage[]>(
        `/rodas/${rodaId}/messages?limit=${PAGINA}&before=${encodeURIComponent(maisAntiga.id)}`,
      );
      this.#merge(rodaId, lista.filter((m) => m.content !== null).reverse());
      this.#patch(rodaId, { hasMore: lista.length >= PAGINA });
    } catch (err) {
      if (!this.#aoPerder(rodaId, err)) this.#patch(rodaId, { error: errorMessageFrom(err) });
    } finally {
      this.#patch(rodaId, { loading: false });
    }
  }

  /** Abre/fecha o chat visível; abrir carrega o histórico e zera as não lidas uma única vez. */
  setOpen(rodaId: string, open: boolean, origem?: 'janela-call'): void {
    if (origem === 'janela-call') {
      if (open) this.#janelaCallId = rodaId;
      else if (this.#janelaCallId === rodaId) this.#janelaCallId = null;
    } else {
      if (open) this.openId = rodaId;
      else if (this.openId === rodaId) this.openId = null;
    }
    if (!open) {
      return;
    }
    if (!this.chatOf(rodaId).loaded) void this.load(rodaId);
    else this.#marcarLida(rodaId);
  }

  fecharChatDaJanela() {
    this.#janelaCallId = null;
  }

  #estaAberto(rodaId: string) {
    return this.openId === rodaId || this.#janelaCallId === rodaId;
  }

  #marcarLida(rodaId: string) {
    const ultima = [...this.chatOf(rodaId).messages].reverse().find((m) => !ehLocal(m));
    if (this.unreadOf(rodaId) > 0) this.#rodas.setUnread(rodaId, 0);
    if (!ultima || this.#ultimaLida.get(rodaId) === ultima.id) return;
    this.#ultimaLida.set(rodaId, ultima.id);
    void this.#api(`/rodas/${rodaId}/read`, { method: 'POST', body: { messageId: ultima.id } }).catch((err) => {
      this.#ultimaLida.delete(rodaId);
      this.#aoPerder(rodaId, err);
    });
  }

  async send(rodaId: string, texto: string): Promise<boolean> {
    if (texto.trim() === '' || [...texto].length > MAX_MENSAGEM) return false;
    const eu = this.#self();
    const local: ChatMessage = {
      id: `local-${++this.#seq}`,
      rodaId,
      senderId: eu?.id ?? null,
      senderName: eu?.displayName ?? null,
      content: texto,
      // eslint-disable-next-line svelte/prefer-svelte-reactivity -- apenas um carimbo de hora
      createdAt: new Date().toISOString(),
      editedAt: null,
      status: 'pending',
    };
    this.#patch(rodaId, { messages: [...this.chatOf(rodaId).messages, local], sendError: null });
    return this.#enviar(rodaId, local);
  }

  async retry(rodaId: string, localId: string): Promise<boolean> {
    const local = this.chatOf(rodaId).messages.find((m) => m.id === localId && m.status === 'failed');
    if (!local) return false;
    this.#trocarLocal(rodaId, localId, { ...local, status: 'pending' });
    this.#patch(rodaId, { sendError: null });
    return this.#enviar(rodaId, local);
  }

  #trocarLocal(rodaId: string, localId: string, nova: ChatMessage | null) {
    const resto = this.chatOf(rodaId).messages.filter((m) => m.id !== localId);
    this.#patch(rodaId, { messages: nova ? [...resto, nova] : resto });
  }

  async #enviar(rodaId: string, local: ChatMessage): Promise<boolean> {
    try {
      const confirmada = await this.#api<ChatMessage>(`/rodas/${rodaId}/messages`, {
        method: 'POST',
        body: { content: local.content },
      });
      this.#trocarLocal(rodaId, local.id, null);
      this.#merge(rodaId, [confirmada]);
      if (this.#estaAberto(rodaId)) this.#marcarLida(rodaId);
      return true;
    } catch (err) {
      if (this.#aoPerder(rodaId, err)) return false;
      // Se o eco já trocou este pendente, não há o que marcar como falho.
      if (this.chatOf(rodaId).messages.some((m) => m.id === local.id)) {
        this.#trocarLocal(rodaId, local.id, { ...local, status: 'failed' });
      }
      this.#patch(rodaId, {
        sendError:
          err instanceof ApiError && err.status === 429
            ? 'Você está enviando mensagens rápido demais. Espere um instante e tente de novo.'
            : errorMessageFrom(err),
      });
      return false;
    }
  }

  applyEvent(event: RodaEvent): void {
    switch (event.type) {
      case 'message': {
        const chat = this.chats[event.rodaId];
        if (chat?.loaded) {
          if (event.senderId === this.#self()?.id) {
            // Eco do próprio envio: o pendente mais antigo com o mesmo texto vira a mensagem confirmada.
            const pendente = chat.messages.find((m) => m.status === 'pending' && m.content === event.content);
            if (pendente) this.#trocarLocal(event.rodaId, pendente.id, null);
          }
          this.#merge(event.rodaId, [
            {
              id: event.id,
              rodaId: event.rodaId,
              senderId: event.senderId,
              senderName: event.senderName,
              content: event.content,
              createdAt: event.createdAt,
              editedAt: null,
            },
          ]);
        }
        if (this.#estaAberto(event.rodaId)) {
          if (chat?.loaded) this.#marcarLida(event.rodaId);
        } else if (event.senderId !== this.#self()?.id) {
          this.#rodas.setUnread(event.rodaId, this.unreadOf(event.rodaId) + 1);
        }
        break;
      }
      case 'edited': {
        const chat = this.chats[event.rodaId];
        if (!chat) break;
        this.#patch(event.rodaId, {
          messages: chat.messages.map((m) =>
            m.id === event.id ? { ...m, content: event.content, editedAt: event.editedAt } : m,
          ),
        });
        break;
      }
      case 'deleted': {
        const chat = this.chats[event.rodaId];
        if (!chat) break;
        this.#patch(event.rodaId, { messages: chat.messages.filter((m) => m.id !== event.id) });
        break;
      }
      case 'resync':
        for (const [rodaId, chat] of Object.entries(this.chats)) if (chat.loaded) void this.load(rodaId);
        break;
      case 'rodaDeleted':
        this.#esquecer(event.rodaId);
        break;
      case 'memberLeft':
        if (event.userId === this.#self()?.id) this.#esquecer(event.rodaId);
        break;
      default:
        break;
    }
  }

  #esquecer(rodaId: string) {
    if (this.openId === rodaId) this.openId = null;
    const next = { ...this.chats };
    delete next[rodaId];
    this.chats = next;
    this.#ultimaLida.delete(rodaId);
  }
}
