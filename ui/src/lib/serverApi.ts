// Fetch tipado para o servidor de contas (CONTRACT.md): uma função fina por verbo, erros
// mapeados de `{"error": ...}` para uma mensagem em português, e um helper de autenticação
// com retry único em 401 (depois de forçar um refresh via `getAccessToken`).

import { apiBase } from './servidor';

const GENERIC_ERROR_BY_STATUS: Record<number, string> = {
  400: 'O servidor recusou o pedido.',
  401: 'Sua sessão expirou. Entre novamente.',
  403: 'Você não tem permissão para isso.',
  404: 'Não encontrado.',
  409: 'Conflito com o estado atual.',
  410: 'Este convite não é mais válido.',
  413: 'Arquivo muito grande.',
  415: 'Tipo de arquivo não suportado.',
  429: 'Muitas tentativas. Tente novamente mais tarde.',
};

/** Erro de uma chamada ao servidor; `status` deixa o chamador decidir o que fazer (ex.: 401). */
export class ApiError extends Error {
  readonly code?: string;
  readonly retryAfterSeconds?: number;
  readonly challenge?: unknown;
  constructor(
    public readonly status: number,
    message: string,
    details: { code?: string; retryAfterSeconds?: number; challenge?: unknown } = {},
  ) {
    super(message);
    this.name = 'ApiError';
    this.code = details.code;
    this.retryAfterSeconds = details.retryAfterSeconds;
    this.challenge = details.challenge;
  }
}

async function responseError(res: Response): Promise<ApiError> {
  try {
    const body: unknown = await res.clone().json();
    if (body && typeof body === 'object' && typeof (body as { error?: unknown }).error === 'string') {
      const details = body as Record<string, unknown>;
      return new ApiError(res.status, details.error as string, {
        code: typeof details.code === 'string' ? details.code : undefined,
        retryAfterSeconds: typeof details.retryAfterSeconds === 'number'
          && Number.isSafeInteger(details.retryAfterSeconds) && details.retryAfterSeconds > 0
          ? details.retryAfterSeconds : undefined,
        challenge: details.challenge,
      });
    }
  } catch {
    // Corpo não é JSON: cai na mensagem genérica.
  }
  return new ApiError(res.status, GENERIC_ERROR_BY_STATUS[res.status] ?? `O servidor respondeu com erro (${res.status}).`);
}

/** Mensagem legível de um erro de API/rede, em português. */
export function errorMessageFrom(err: unknown): string {
  if (err instanceof ApiError) return err.message;
  if (err instanceof Error) return err.message;
  return 'Algo deu errado. Tente de novo.';
}

export interface RequestOptions {
  method?: string;
  body?: unknown;
  /** Bearer token; omitido nas rotas públicas (`/auth/register`, `/auth/login`, etc.). */
  token?: string;
}

/** Chamada simples (sem retry) ao servidor de contas. `204`/corpo vazio viram `undefined`. */
export async function request<T>(
  fetchImpl: typeof fetch,
  serverUrl: string,
  path: string,
  options: RequestOptions = {},
): Promise<T> {
  const headers: Record<string, string> = {};
  if (options.body !== undefined) headers['content-type'] = 'application/json';
  if (options.token) headers.authorization = `Bearer ${options.token}`;

  const res = await fetchImpl(`${apiBase(serverUrl)}${path}`, {
    method: options.method ?? (options.body !== undefined ? 'POST' : 'GET'),
    headers,
    body: options.body !== undefined ? JSON.stringify(options.body) : undefined,
  });

  if (!res.ok) throw await responseError(res);
  if (res.status === 204) return undefined as T;
  const text = await res.text();
  return (text ? (JSON.parse(text) as T) : (undefined as T));
}

/** Como `request`, mas com um corpo bruto (ex.: bytes de uma imagem) em vez de JSON. */
export async function requestWithRawBody<T>(
  fetchImpl: typeof fetch,
  serverUrl: string,
  path: string,
  method: string,
  token: string,
  body: BodyInit,
): Promise<T> {
  const res = await fetchImpl(`${apiBase(serverUrl)}${path}`, {
    method,
    headers: { authorization: `Bearer ${token}` },
    body,
  });
  if (!res.ok) throw await responseError(res);
  const text = await res.text();
  return (text ? (JSON.parse(text) as T) : (undefined as T));
}

/** Busca os bytes de um recurso autenticado (ex.: avatar); `null` em 404. */
export async function requestBytes(
  fetchImpl: typeof fetch,
  serverUrl: string,
  path: string,
  token: string,
): Promise<Blob | null> {
  const res = await fetchImpl(`${apiBase(serverUrl)}${path}`, {
    headers: { authorization: `Bearer ${token}` },
  });
  if (res.status === 404) return null;
  if (!res.ok) throw await responseError(res);
  return res.blob();
}

/**
 * Fábrica de um fetch autenticado: pede o token a `getAccessToken` (que a `AuthStore` já
 * mantém com refresh single-flight), e numa resposta `401` força um refresh e tenta mais
 * uma vez antes de desistir — nunca mais que uma repetição por chamada.
 */
export function createAuthedRequest(
  serverUrl: string,
  getAccessToken: (forceRefresh?: boolean) => Promise<string>,
  fetchImpl: typeof fetch = (...a) => fetch(...a),
) {
  return async function authed<T>(path: string, options: Omit<RequestOptions, 'token'> = {}): Promise<T> {
    const token = await getAccessToken();
    try {
      return await request<T>(fetchImpl, serverUrl, path, { ...options, token });
    } catch (err) {
      if (err instanceof ApiError && err.status === 401) {
        const refreshed = await getAccessToken(true);
        return request<T>(fetchImpl, serverUrl, path, { ...options, token: refreshed });
      }
      throw err;
    }
  };
}

// --- WebSocket de eventos (`GET /ws?token=...`) ---

export interface RodaSocketHandlers {
  /** Um evento `{"type": ...}` chegou (inclui `Resync`). */
  onEvent(event: unknown): void;
  /** O token expirou (close 4001): pede um access token novo antes de reconectar. */
  onTokenExpired(): Promise<string>;
  /** A sessão foi revogada (close 4002): desconecta de vez (ex.: `AuthStore.signOut`). */
  onSessionRevoked(): void;
  /** O socket reabriu depois de uma queda: eventos podem ter sido perdidos. */
  onReconnected?(): void;
}

const RECONNECT_BASE_MS = 500;
const RECONNECT_MAX_MS = 15_000;

/**
 * Mantém um WebSocket de eventos conectado: reconecta com backoff exponencial em quedas
 * inesperadas, troca o token e reconecta em 4001, e desiste (chamando `onSessionRevoked`)
 * em 4002. Nunca loga o token (nem a URL completa). Devolve a função que fecha de vez.
 */
export function connectRodaSocket(
  serverUrl: string,
  getAccessToken: () => Promise<string>,
  handlers: RodaSocketHandlers,
  WebSocketImpl: typeof WebSocket = WebSocket,
): () => void {
  let closed = false;
  let socket: WebSocket | null = null;
  let attempt = 0;
  let hasOpened = false;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function backoffMs(): number {
    return Math.min(RECONNECT_MAX_MS, RECONNECT_BASE_MS * 2 ** attempt);
  }

  function scheduleReconnect() {
    if (closed) return;
    attempt += 1;
    timer = setTimeout(() => void connect(), backoffMs());
  }

  async function connect() {
    if (closed) return;
    let token: string;
    try {
      token = await getAccessToken();
    } catch {
      scheduleReconnect();
      return;
    }
    const base = serverUrl.trim().replace(/\/+$/, '');
    const wsBase = /^https?:\/\//.test(base) ? base.replace(/^http/, 'ws') : base;
    const url = `${wsBase}/ws?token=${encodeURIComponent(token)}`;
    const ws = new WebSocketImpl(url);
    socket = ws;

    ws.addEventListener('open', () => {
      attempt = 0;
      if (hasOpened) handlers.onReconnected?.();
      hasOpened = true;
    });
    ws.addEventListener('message', (e: MessageEvent) => {
      try {
        handlers.onEvent(JSON.parse(e.data as string));
      } catch {
        // Evento não é JSON válido: ignora em vez de derrubar a conexão.
      }
    });
    ws.addEventListener('close', (e: CloseEvent) => {
      if (closed) return;
      socket = null;
      if (e.code === 4002) {
        handlers.onSessionRevoked();
        return;
      }
      if (e.code === 4001) {
        void handlers
          .onTokenExpired()
          .then(() => connect())
          .catch(() => scheduleReconnect());
        return;
      }
      scheduleReconnect();
    });
  }

  void connect();

  return () => {
    closed = true;
    clearTimeout(timer);
    socket?.close();
    socket = null;
  };
}
