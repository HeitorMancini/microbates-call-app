// Conta logada: cadastro/login/refresh/logout, perfil e avatar. Segue o estilo em runes
// de `RoomStore`: sem acesso a DOM além de `localStorage`/`URL.createObjectURL`, que a
// própria regra de segurança do plano exige aqui (refresh token só em `sheeshcord:conta`,
// access token só em memória, avatar revogado no sign-out).

import { SvelteMap } from 'svelte/reactivity';
import { errorMessageFrom as errorMessage, request, requestWithRawBody, requestBytes } from './serverApi';
import { apiBase } from './servidor';
import { DEFAULT_SERVER_URL, type AccountUser } from './types';

const CONTA_KEY = 'sheeshcord:conta';
/** Config antiga (nome/senha da sala): removida ao iniciar, nunca mais lida. */
const LEGACY_ENTRADA_KEY = 'sheeshcord:entrada';
/** Atualiza o access token quando faltam menos de 60s para expirar. */
const REFRESH_SKEW_SECONDS = 60;

interface StoredAccount {
  sessionId: string;
  refreshToken: string;
}

interface JwtPayload {
  sid?: string;
  exp?: number;
}

/** Só decodifica o payload (não verifica assinatura): a verificação de verdade é sempre
 * do servidor. Serve apenas para o `sid`/`exp` de bookkeeping no cliente. */
function decodeJwt(token: string): JwtPayload {
  try {
    const part = token.split('.')[1];
    if (!part) return {};
    const padded = part.replace(/-/g, '+').replace(/_/g, '/') + '='.repeat((4 - (part.length % 4)) % 4);
    return JSON.parse(atob(padded)) as JwtPayload;
  } catch {
    return {};
  }
}

function readStoredAccount(): StoredAccount | null {
  try {
    const raw = localStorage.getItem(CONTA_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<StoredAccount>;
    if (typeof parsed.sessionId === 'string' && typeof parsed.refreshToken === 'string') {
      return { sessionId: parsed.sessionId, refreshToken: parsed.refreshToken };
    }
  } catch {
    // Sem armazenamento ou JSON corrompido: trata como deslogado.
  }
  return null;
}

function writeStoredAccount(account: StoredAccount | null) {
  try {
    if (account) localStorage.setItem(CONTA_KEY, JSON.stringify(account));
    else localStorage.removeItem(CONTA_KEY);
  } catch {
    // Armazenamento indisponível: a sessão só dura a aba atual.
  }
}

function nowSeconds(): number {
  return Math.floor(Date.now() / 1000);
}

export type AuthStatus = 'checking' | 'signedOut' | 'signedIn';

interface AuthResponse {
  accessToken: string;
  refreshToken: string;
}

/** Conta em runes: nunca loga tokens; o refresh token só existe em `sheeshcord:conta`, o
 * access token só em memória. */
export class AuthStore {
  user = $state<AccountUser | null>(null);
  status = $state<AuthStatus>('checking');
  error = $state<string | null>(null);
  busy = $state(false);
  /** Sobe a cada foto enviada: `AccountUser` não traz `avatarKey`, então é a chave de cache da própria foto. */
  avatarVersion = $state(0);

  readonly serverUrl: string;
  #fetch: typeof fetch;
  #account: StoredAccount | null = null;
  #accessToken: string | null = null;
  #refreshing: Promise<string> | null = null;
  #avatarUrls = new SvelteMap<string, string>();

  constructor(serverUrl: string = DEFAULT_SERVER_URL, fetchImpl: typeof fetch = (...a) => fetch(...a)) {
    this.serverUrl = serverUrl;
    this.#fetch = fetchImpl;
  }

  #req<T>(path: string, options: { method?: string; body?: unknown; token?: string } = {}): Promise<T> {
    return request<T>(this.#fetch, this.serverUrl, path, options);
  }

  /** Lê `sheeshcord:conta` e tenta restaurar a sessão com um refresh; nunca reenvia senha.
   * Remove a config legada (`sheeshcord:entrada`) de qualquer jeito. */
  async restore(): Promise<void> {
    try {
      localStorage.removeItem(LEGACY_ENTRADA_KEY);
    } catch {
      // Sem armazenamento: nada a limpar.
    }
    this.status = 'checking';
    const stored = readStoredAccount();
    if (!stored) {
      this.status = 'signedOut';
      return;
    }
    this.#account = stored;
    try {
      await this.#doRefresh();
      await this.#loadMe();
      this.status = 'signedIn';
    } catch {
      // `#doRefresh`/`#loadMe` já limpam a sessão e ajustam `error`/`status` no caminho de erro.
    }
  }

  async signUp(username: string, email: string, password: string): Promise<boolean> {
    return this.#authenticate('/auth/register', { username, email, password });
  }

  async signIn(email: string, password: string): Promise<boolean> {
    return this.#authenticate('/auth/login', { email, password });
  }

  async #authenticate(path: string, body: unknown): Promise<boolean> {
    this.busy = true;
    this.error = null;
    try {
      const res = await this.#req<AuthResponse>(path, { method: 'POST', body });
      const sessionId = decodeJwt(res.accessToken).sid;
      if (!sessionId) throw new Error('O servidor devolveu um token de acesso inválido.');
      this.#account = { sessionId, refreshToken: res.refreshToken };
      writeStoredAccount(this.#account);
      this.#accessToken = res.accessToken;
      await this.#loadMe();
      this.status = 'signedIn';
      return true;
    } catch (err) {
      this.error = errorMessage(err);
      return false;
    } finally {
      this.busy = false;
    }
  }

  async #loadMe(): Promise<void> {
    const token = await this.accessToken();
    this.user = await this.#req<AccountUser>('/me', { token });
  }

  async signOut(): Promise<void> {
    const token = this.#accessToken;
    this.#clearSession();
    this.status = 'signedOut';
    if (token) {
      try {
        await this.#req('/auth/logout', { method: 'POST', token });
      } catch {
        // Best-effort: a sessão já foi esquecida localmente de qualquer forma.
      }
    }
  }

  #clearSession() {
    this.#account = null;
    this.#accessToken = null;
    writeStoredAccount(null);
    this.user = null;
    for (const url of this.#avatarUrls.values()) URL.revokeObjectURL(url);
    this.#avatarUrls.clear();
  }

  /** Devolve um access token válido, atualizando-o quando faltam menos de 60s (ou com
   * `forceRefresh`). Chamadas concorrentes compartilham o mesmo refresh em andamento
   * (nunca duas chamadas a `/auth/refresh` ao mesmo tempo). Um refresh que falha desloga. */
  async accessToken(forceRefresh = false): Promise<string> {
    const expiringSoon = () => {
      if (!this.#accessToken) return true;
      const exp = decodeJwt(this.#accessToken).exp;
      return exp === undefined || exp - nowSeconds() < REFRESH_SKEW_SECONDS;
    };
    if (!forceRefresh && !expiringSoon()) return this.#accessToken!;

    this.#refreshing ??= this.#doRefresh().finally(() => {
      this.#refreshing = null;
    });
    return this.#refreshing;
  }

  async #doRefresh(): Promise<string> {
    if (!this.#account) {
      this.status = 'signedOut';
      throw new Error('Sem sessão para atualizar.');
    }
    try {
      const res = await this.#req<AuthResponse>('/auth/refresh', {
        method: 'POST',
        body: { sessionId: this.#account.sessionId, refreshToken: this.#account.refreshToken },
      });
      this.#account = { sessionId: this.#account.sessionId, refreshToken: res.refreshToken };
      writeStoredAccount(this.#account);
      this.#accessToken = res.accessToken;
      return res.accessToken;
    } catch (err) {
      this.#clearSession();
      this.status = 'signedOut';
      this.error = errorMessage(err);
      throw err;
    }
  }

  async updateProfile(patch: { displayName?: string; accentColor?: string | null }): Promise<boolean> {
    this.busy = true;
    this.error = null;
    try {
      const token = await this.accessToken();
      // Só troca `user` depois do servidor confirmar: um erro deixa o perfil atual intacto.
      this.user = await this.#req<AccountUser>('/me', { method: 'PATCH', body: patch, token });
      return true;
    } catch (err) {
      this.error = errorMessage(err);
      return false;
    } finally {
      this.busy = false;
    }
  }

  async uploadAvatar(file: Blob): Promise<boolean> {
    this.busy = true;
    this.error = null;
    try {
      const token = await this.accessToken();
      const bytes = await file.arrayBuffer();
      this.user = await requestWithRawBody<AccountUser>(this.#fetch, this.serverUrl, '/me/avatar', 'PUT', token, bytes);
            this.avatarVersion += 1;
      return true;
    } catch (err) {
      this.error = errorMessage(err);
      return false;
    } finally {
      this.busy = false;
    }
  }

  async removeAvatar(): Promise<boolean> {
    this.busy = true;
    this.error = null;
    try {
      const token = await this.accessToken();
      await this.#req('/me/avatar', { method: 'DELETE', token });
      if (this.user) this.user = { ...this.user, hasAvatar: false };
      return true;
    } catch (err) {
      this.error = errorMessage(err);
      return false;
    } finally {
      this.busy = false;
    }
  }

  /** URL de objeto do avatar de `userId` para a chave de cache (o `avatarKey` do membro),
   * buscada com o Bearer do access token; cacheada por `userId+key`, `null` sem chave ou
   * 404 do servidor. Revogada em `signOut`. */
  async avatarUrl(userId: string, key: string | null): Promise<string | null> {
    if (!key) return null;
    const cacheKey = `${userId}:${key}`;
    const cached = this.#avatarUrls.get(cacheKey);
    if (cached) return cached;
    const token = await this.accessToken();
    const blob = await requestBytes(
      this.#fetch,
      this.serverUrl,
      `/users/${userId}/avatar?v=${encodeURIComponent(key)}`,
      token,
    );
    if (!blob) return null;
    const url = URL.createObjectURL(blob);
    this.#avatarUrls.set(cacheKey, url);
    return url;
  }

  /** Base HTTP do servidor de contas, exposta para quem precise montar uma URL própria. */
  get apiBase(): string {
    return apiBase(this.serverUrl);
  }
}
