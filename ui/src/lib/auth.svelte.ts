// Conta logada: cadastro/login/refresh/logout, perfil e avatar. Segue o estilo em runes
// de `RoomStore`: sem acesso a DOM além de `localStorage`/`URL.createObjectURL`, que a
// própria regra de segurança do plano exige aqui (refresh token só em `sheeshcord:conta`,
// access token só em memória, avatar revogado no sign-out).

import { SvelteDate, SvelteMap } from 'svelte/reactivity';
import { ApiError, errorMessageFrom as errorMessage, request, requestWithRawBody, requestBytes } from './serverApi';
import { apiBase } from './servidor';
import { DEFAULT_SERVER_URL, type AccountUser } from './types';
import { parsePendingRegistration, type PendingRegistration, type VerificationChallenge,
  type VerifyEmailOutcome, type ResendVerificationOutcome } from './email-verification';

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

const REFRESH_LOCK = 'sheeshcord:refresh';

/** Roda `fn` sob um lock entre abas quando `navigator.locks` existe; senão, direto. */
function withRefreshLock<T>(fn: () => Promise<T>): Promise<T> {
  const locks = typeof navigator !== 'undefined' ? navigator.locks : undefined;
  if (!locks || typeof locks.request !== 'function') return fn();
  return locks.request(REFRESH_LOCK, fn) as Promise<T>;
}

/** Espera entre tentativas de restaurar a sessão sem rede/servidor. */
const RESTORE_RETRY_MS = [2_000, 5_000, 15_000, 30_000];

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
  pendingRegistration = $state<PendingRegistration | null>(null);
  registrationStep = $state<'idle' | 'requesting' | 'code' | 'verifying' | 'resending'>('idle');
  registrationError = $state<string | null>(null);
  /** Sobe a cada foto enviada: `AccountUser` não traz `avatarKey`, então é a chave de cache da própria foto. */
  avatarVersion = $state(0);

  readonly serverUrl: string;
  #fetch: typeof fetch;
  #account: StoredAccount | null = null;
  #accessToken: string | null = null;
  #refreshing: Promise<string> | null = null;
  #restoreTimer: ReturnType<typeof setTimeout> | null = null;
  #avatares = new SvelteMap<string, { url: string; blob: Blob }>();
  #sessionVersion = 0;
  #verificationToken: string | null = null;

  constructor(serverUrl: string = DEFAULT_SERVER_URL, fetchImpl: typeof fetch = (...a) => fetch(...a)) {
    this.serverUrl = serverUrl;
    this.#fetch = fetchImpl;
  }

  #req<T>(path: string, options: { method?: string; body?: unknown; token?: string } = {}): Promise<T> {
    return request<T>(this.#fetch, this.serverUrl, path, options);
  }

  /** Lê `sheeshcord:conta` e tenta restaurar a sessão com um refresh; nunca reenvia senha.
   * Remove a config legada (`sheeshcord:entrada`) de qualquer jeito. */
  async restore(attempt = 0): Promise<void> {
    const version = this.#sessionVersion;
    if (this.#restoreTimer) clearTimeout(this.#restoreTimer);
    this.#restoreTimer = null;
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
      if (version !== this.#sessionVersion) return;
      const user = await this.#loadMe();
      if (version !== this.#sessionVersion) return;
      this.user = user;
      this.status = 'signedIn';
      this.error = null;
    } catch (err) {
      if (version !== this.#sessionVersion) return;
      if (err instanceof ApiError && (err.status === 401 || err.status === 403)) {
        // Sessão inválida (normalmente já limpa por `#doRefresh`).
        this.#clearSession();
        this.status = 'signedOut';
        this.error = errorMessage(err);
        return;
      }
      // Sem rede, 5xx ou 429: mantém a sessão guardada e tenta de novo com espera crescente.
      this.status = 'checking';
      this.error = `${errorMessage(err)} Tentando de novo…`;
      const wait = RESTORE_RETRY_MS[Math.min(attempt, RESTORE_RETRY_MS.length - 1)];
      this.#restoreTimer = setTimeout(() => void this.restore(attempt + 1), wait);
    }
  }

  async signUp(username: string, email: string, password: string): Promise<boolean> {
    if (this.busy) return false;
    this.#clearSession();
    const version = this.#sessionVersion;
    this.status = 'signedOut';
    this.busy = true;
    this.error = null;
    this.registrationStep = 'requesting';
    try {
      const response = await this.#req<VerificationChallenge>('/auth/register', {
        method:'POST',body:{ username,email,password,verificationFlow:'email-code-v1' },
      });
      if (version !== this.#sessionVersion) return false;
      const pending = parsePendingRegistration(response);
      if (!pending || typeof response.verificationToken !== 'string' || !response.verificationToken) {
        throw new Error('O servidor devolveu uma verificacao invalida.');
      }
      this.#verificationToken = response.verificationToken;
      this.pendingRegistration = pending;
      this.registrationStep = 'code';
      return true;
    } catch (error) {
      if (version === this.#sessionVersion) {
        this.registrationError = errorMessage(error);
        this.error = this.registrationError;
        this.registrationStep = 'idle';
      }
      return false;
    } finally {
      if (version === this.#sessionVersion) this.busy = false;
    }
  }

  async signIn(email: string, password: string): Promise<boolean> {
    this.cancelRegistration();
    return this.#authenticate('/auth/login', { email, password });
  }

  async #authenticate(path: string, body: unknown): Promise<boolean> {
    const version = ++this.#sessionVersion;
    this.busy = true;
    this.error = null;
    try {
      const res = await this.#req<AuthResponse>(path, { method: 'POST', body });
      return await this.#acceptSession(res, version);
    } catch (err) {
      if (version === this.#sessionVersion) this.error = errorMessage(err);
      return false;
    } finally {
      if (version === this.#sessionVersion) this.busy = false;
    }
  }

  async #acceptSession(res: AuthResponse, version: number): Promise<boolean> {
    if (version !== this.#sessionVersion) return false;
    const sessionId = decodeJwt(res.accessToken).sid;
    if (!sessionId || !res.refreshToken) throw new Error('O servidor devolveu uma sessao invalida.');
    const user = await this.#req<AccountUser>('/me', { token: res.accessToken });
    if (version !== this.#sessionVersion) return false;
    this.#account = { sessionId, refreshToken: res.refreshToken };
    this.#accessToken = res.accessToken;
    this.user = user;
    writeStoredAccount(this.#account);
    this.#resetRegistration();
    this.status = 'signedIn';
    return true;
  }

  #resetRegistration() {
    this.#verificationToken = null;
    this.pendingRegistration = null;
    this.registrationStep = 'idle';
    this.registrationError = null;
  }

  cancelRegistration(): void {
    this.#sessionVersion += 1;
    this.#resetRegistration();
    this.busy = false;
    this.error = null;
  }

  #recoverChallenge(error: unknown) {
    if (!(error instanceof ApiError) || error.code !== 'verification_superseded') return;
    const next = parsePendingRegistration(error.challenge);
    const current = this.pendingRegistration;
    if (next && current && next.verificationId === current.verificationId && next.generation >= current.generation) {
      this.pendingRegistration = next;
    }
  }

  #registrationFailure(error: unknown, confirmed = false): Exclude<VerifyEmailOutcome, 'signedIn'> {
    if (confirmed || (error instanceof ApiError && error.code === 'verification_consumed')) {
      this.#resetRegistration();
      this.registrationError = this.error = 'Conta confirmada. Entre com sua senha.';
      return 'loginRequired';
    }
    if (error instanceof ApiError && (error.code === 'registration_expired' || error.code === 'verification_locked')) {
      this.#resetRegistration();
      this.registrationError = this.error = errorMessage(error);
      return 'restartRequired';
    }
    this.#recoverChallenge(error);
    this.registrationError = errorMessage(error);
    if (error instanceof ApiError && error.retryAfterSeconds && this.pendingRegistration) {
      this.pendingRegistration = {
        ...this.pendingRegistration,
        resendAvailableAt:new SvelteDate(Math.max(Date.parse(this.pendingRegistration.resendAvailableAt),
          Date.now() + error.retryAfterSeconds * 1000)).toISOString(),
      };
    }
    return 'retry';
  }

  async verifyEmail(code: string): Promise<VerifyEmailOutcome> {
    if (this.registrationStep !== 'code' || !this.pendingRegistration || !this.#verificationToken) return 'retry';
    const version = this.#sessionVersion;
    const { verificationId, generation } = this.pendingRegistration;
    this.registrationStep = 'verifying';
    this.busy = true;
    this.registrationError = null;
    let confirmed = false;
    try {
      const response = await this.#req<AuthResponse>('/auth/email-verification/verify', { method:'POST',body:{
        verificationId, generation, verificationToken:this.#verificationToken, code,
      } });
      if (version !== this.#sessionVersion) return 'retry';
      confirmed = true;
      return await this.#acceptSession(response, version) ? 'signedIn' : 'retry';
    } catch (error) {
      return version === this.#sessionVersion ? this.#registrationFailure(error, confirmed) : 'retry';
    } finally {
      if (version === this.#sessionVersion) {
        this.busy = false;
        if (this.pendingRegistration) this.registrationStep = 'code';
      }
    }
  }

  async resendVerification(): Promise<ResendVerificationOutcome> {
    if (this.registrationStep !== 'code' || !this.pendingRegistration || !this.#verificationToken) return 'retry';
    const version = this.#sessionVersion;
    const current = this.pendingRegistration;
    this.registrationStep = 'resending';
    this.busy = true;
    this.registrationError = null;
    try {
      const response = await this.#req<PendingRegistration>('/auth/email-verification/resend', { method:'POST',body:{
        verificationId:current.verificationId, generation:current.generation, verificationToken:this.#verificationToken,
      } });
      if (version !== this.#sessionVersion) return 'retry';
      const next = parsePendingRegistration(response);
      if (!next || next.verificationId !== current.verificationId || next.generation < current.generation) {
        throw new Error('O servidor devolveu uma verificacao invalida.');
      }
      this.pendingRegistration = next;
      return 'ready';
    } catch (error) {
      if (version !== this.#sessionVersion) return 'retry';
      const outcome = this.#registrationFailure(error);
      return outcome === 'loginRequired' ? 'restartRequired' : outcome;
    } finally {
      if (version === this.#sessionVersion) {
        this.busy = false;
        if (this.pendingRegistration) this.registrationStep = 'code';
      }
    }
  }

  async #loadMe(): Promise<AccountUser> {
    const token = await this.accessToken();
    return this.#req<AccountUser>('/me', { token });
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
    this.#sessionVersion += 1;
    this.#resetRegistration();
    this.busy = false;
    if (this.#restoreTimer) clearTimeout(this.#restoreTimer);
    this.#restoreTimer = null;
    this.#account = null;
    this.#accessToken = null;
    this.#refreshing = null;
    writeStoredAccount(null);
    this.user = null;
    for (const { url } of this.#avatares.values()) URL.revokeObjectURL(url);
    this.#avatares.clear();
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

    if (!this.#refreshing) {
      const refreshing = this.#doRefresh().finally(() => {
        if (this.#refreshing === refreshing) this.#refreshing = null;
      });
      this.#refreshing = refreshing;
    }
    return this.#refreshing;
  }

  async #doRefresh(): Promise<string> {
    const version = this.#sessionVersion;
    if (!this.#account) {
      this.status = 'signedOut';
      throw new Error('Sem sessão para atualizar.');
    }
    try {
      // Serializa entre abas: a rotação do refresh token é de uso único e reutilizar o
      // antigo revoga a sessão em todas as abas.
      return await withRefreshLock(async () => {
        if (version !== this.#sessionVersion) throw new Error('Sessao alterada.');
        // Outra aba pode ter rotacionado o token enquanto esperávamos o lock.
        const stored = readStoredAccount();
        if (stored) this.#account = stored;
        const account = this.#account!;
        const res = await this.#req<AuthResponse>('/auth/refresh', {
          method: 'POST',
          body: { sessionId: account.sessionId, refreshToken: account.refreshToken },
        });
        if (version !== this.#sessionVersion) throw new Error('Sessao alterada.');
        this.#account = { sessionId: account.sessionId, refreshToken: res.refreshToken };
        writeStoredAccount(this.#account);
        this.#accessToken = res.accessToken;
        return res.accessToken;
      });
    } catch (err) {
      // Só um 401/403 do servidor significa sessão inválida; rede fora, 5xx e 429 são
      // transitórios e mantêm a sessão guardada para uma nova tentativa.
      if (version === this.#sessionVersion && err instanceof ApiError && (err.status === 401 || err.status === 403)) {
        this.#clearSession();
        this.status = 'signedOut';
        this.error = errorMessage(err);
      }
      throw err;
    }
  }

  async updateProfile(patch: { displayName?: string; accentColor?: string | null }): Promise<boolean> {
    const sessionVersion = this.#sessionVersion;
    const currentSession = () => sessionVersion === this.#sessionVersion;
    this.busy = true;
    this.error = null;
    try {
      const token = await this.accessToken();
      if (!currentSession()) return false;
      // Só troca `user` depois do servidor confirmar: um erro deixa o perfil atual intacto.
      const user = await this.#req<AccountUser>('/me', { method: 'PATCH', body: patch, token });
      if (!currentSession()) return false;
      this.user = user;
      return true;
    } catch (err) {
      if (currentSession()) this.error = errorMessage(err);
      return false;
    } finally {
      if (currentSession()) this.busy = false;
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
    return (await this.#avatar(userId, key))?.url ?? null;
  }

  /** A janela auxiliar cria sua própria URL a partir dos mesmos bytes cacheados. */
  async avatarBlob(userId: string, key: string | null): Promise<Blob | null> {
    return (await this.#avatar(userId, key))?.blob ?? null;
  }

  async #avatar(userId: string, key: string | null) {
    if (!key) return null;
    const cacheKey = `${userId}:${key}`;
    const cached = this.#avatares.get(cacheKey);
    if (cached) return cached;
    const sessao = this.#sessionVersion;
    const token = await this.accessToken();
    const blob = await requestBytes(
      this.#fetch,
      this.serverUrl,
      `/users/${userId}/avatar?v=${encodeURIComponent(key)}`,
      token,
    );
    if (!blob || sessao !== this.#sessionVersion) return null;
    const pronto = this.#avatares.get(cacheKey) ?? { url: URL.createObjectURL(blob), blob };
    this.#avatares.set(cacheKey, pronto);
    return pronto;
  }

  /** Base HTTP do servidor de contas, exposta para quem precise montar uma URL própria. */
  get apiBase(): string {
    return apiBase(this.serverUrl);
  }
}
