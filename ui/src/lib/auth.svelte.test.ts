import { beforeEach, describe, expect, it, vi } from 'vitest';
import { AuthStore } from './auth.svelte';

const SERVER = 'wss://contas.teste';
const BASE = 'https://contas.teste';

function nowSeconds(): number {
  return Math.floor(Date.now() / 1000);
}

function makeToken(sid: string, exp: number, sub = 'user-1'): string {
  const payload = btoa(JSON.stringify({ sub, sid, exp }));
  return `h.${payload}.s`;
}

function jsonRes(body: unknown, status = 200): Response {
  return new Response(body === undefined ? null : JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

function errRes(status: number, message: string): Response {
  return jsonRes({ error: message }, status);
}

function urlOf(input: RequestInfo | URL): string {
  return typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
}

function methodOf(input: RequestInfo | URL, init?: RequestInit): string {
  return (init?.method ?? (typeof input === 'object' && 'method' in input ? (input as Request).method : 'GET') ?? 'GET').toUpperCase();
}

function fakeFile(content = 'x'): Blob {
  // jsdom's Blob não implementa `arrayBuffer()`; um stub mínimo basta para o upload.
  return { arrayBuffer: async () => new TextEncoder().encode(content).buffer } as unknown as Blob;
}

function authHeader(init?: RequestInit): string | null {
  const headers = init?.headers as Record<string, string> | undefined;
  return headers?.authorization ?? headers?.Authorization ?? null;
}

beforeEach(() => {
  localStorage.clear();
  let counter = 0;
  // jsdom não implementa `URL.createObjectURL`; stub mínimo só para os testes de avatar.
  URL.createObjectURL = vi.fn(() => `blob:mock-${++counter}`);
  URL.revokeObjectURL = vi.fn();
});

describe('AuthStore', () => {
  it('signUp_then_restore_uses_stored_refresh_only', async () => {
    let sessionCount = 0;
    let perfil = { id: 'user-1', username: 'ana', displayName: 'Ana', accentColor: null as string | null, hasAvatar: false };
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = urlOf(input);
      const method = methodOf(input, init);
      if (url === `${BASE}/auth/register` && method === 'POST') {
        return jsonRes(challenge(), 202);
      }
      if (url === `${BASE}/auth/email-verification/verify` && method === 'POST') {
        sessionCount += 1;
        return jsonRes({ accessToken: makeToken(`s${sessionCount}`, nowSeconds() + 900), refreshToken: 'refresh-1' });
      }
      if (url === `${BASE}/auth/refresh` && method === 'POST') {
        const body = JSON.parse(init!.body as string) as { sessionId: string; refreshToken: string };
        expect(body.refreshToken).toBe('refresh-1');
        sessionCount += 1;
        return jsonRes({ accessToken: makeToken(`s${sessionCount}`, nowSeconds() + 900), refreshToken: 'refresh-2' });
      }
      if (url === `${BASE}/me` && method === 'GET') {
        return jsonRes(perfil);
      }
      if (url === `${BASE}/me` && method === 'PATCH') {
        perfil = { ...perfil, ...JSON.parse(init!.body as string) };
        return jsonRes(perfil);
      }
      throw new Error(`unexpected request ${method} ${url}`);
    });

    const store = new AuthStore(SERVER, fetchMock as unknown as typeof fetch);
    expect(await store.signUp('ana', 'ana@exemplo.com', '12345678')).toBe(true);
    expect(store.status).toBe('signedOut');
    expect(await store.verifyEmail('000123')).toBe('signedIn');
    expect(store.status).toBe('signedIn');
    expect(await store.updateProfile({ accentColor: '#6fa8ff' })).toBe(true);
    localStorage.setItem('microchat:preview:accent', '#000000');

    // Uma segunda instância, como se o app reabrisse: só o refresh token guardado é usado.
    const restored = new AuthStore(SERVER, fetchMock as unknown as typeof fetch);
    await restored.restore();
    expect(restored.status).toBe('signedIn');
    expect(restored.user?.username).toBe('ana');
    expect(restored.user?.accentColor).toBe('#6fa8ff');
    const loginCalls = fetchMock.mock.calls.filter(([u]) => urlOf(u).endsWith('/auth/login'));
    const registerCalls = fetchMock.mock.calls.filter(([u]) => urlOf(u).endsWith('/auth/register'));
    expect(loginCalls).toHaveLength(0);
    expect(registerCalls).toHaveLength(1);
  });

  function challenge(generation = 1) {
    return {
      status: 'verification_required', verificationId: 'pending-1', verificationToken: 'private-proof-token',
      generation, codeLength: 6, delivery: 'sent',
      expiresAt: new Date(Date.now() + 600_000).toISOString(),
      resendAvailableAt: new Date(Date.now() + 60_000).toISOString(),
    };
  }

  function deferred<T>() {
    let resolve!: (value: T) => void;
    const promise = new Promise<T>((done) => { resolve = done; });
    return { promise, resolve };
  }

  function registrationStore(overrides: Record<string, () => Promise<Response>> = {}) {
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const path = new URL(urlOf(input)).pathname;
      if (overrides[path]) return overrides[path]();
      if (path === '/auth/register') {
        expect(JSON.parse(init!.body as string).verificationFlow).toBe('email-code-v1');
        expect(authHeader(init)).toBeNull();
        return jsonRes(challenge(), 202);
      }
      if (path === '/auth/email-verification/verify') return jsonRes({
        accessToken: makeToken('confirmed-session', nowSeconds() + 900), refreshToken: 'confirmed-refresh',
      });
      if (path === '/me') return jsonRes({
        id:'user-1',username:'ana',displayName:'Ana',accentColor:null,hasAvatar:false,
      });
      throw new Error(`unexpected request ${path}`);
    });
    return { auth: new AuthStore(SERVER, fetchMock as typeof fetch), fetchMock };
  }

  describe('mandatory email proof', () => {
    it('signup_202_nao_grava_sessao', async () => {
      const { auth, fetchMock } = registrationStore();
      expect(await auth.signUp('ana','ana@example.test','goodpass1')).toBe(true);
      expect(auth.status).toBe('signedOut');
      expect(auth.pendingRegistration?.generation).toBe(1);
      expect(auth.registrationStep).toBe('code');
      expect(JSON.stringify(auth.pendingRegistration)).not.toContain('private-proof-token');
      expect(localStorage.getItem('sheeshcord:conta')).toBeNull();
      expect(fetchMock.mock.calls.some(([input]) => urlOf(input).endsWith('/me'))).toBe(false);
    });

    it('verify_200_carrega_me_e_adota_sessao', async () => {
      const me = deferred<Response>();
      const { auth, fetchMock } = registrationStore({ '/me': () => me.promise });
      await auth.signUp('ana','ana@example.test','goodpass1');
      const confirmed = auth.verifyEmail('000123');
      await vi.waitFor(() => expect(fetchMock.mock.calls.some(([input])=>urlOf(input).endsWith('/me'))).toBe(true));
      expect(localStorage.getItem('sheeshcord:conta')).toBeNull();
      expect(auth.status).toBe('signedOut');
      me.resolve(jsonRes({id:'user-1',username:'ana',displayName:'Ana',accentColor:null,hasAvatar:false}));
      expect(await confirmed).toBe('signedIn');
      expect(auth.status).toBe('signedIn');
      expect(auth.pendingRegistration).toBeNull();
      expect(JSON.parse(localStorage.getItem('sheeshcord:conta')!)).toEqual({
        sessionId:'confirmed-session',refreshToken:'confirmed-refresh',
      });
      expect(JSON.stringify(localStorage)).not.toContain('private-proof-token');
    });

    it('cancelar_ignora_resposta_antiga', async () => {
      const oldVerify = deferred<Response>();
      const nextRegister = deferred<Response>();
      const { auth, fetchMock } = registrationStore({ '/auth/email-verification/verify': () => oldVerify.promise });
      await auth.signUp('ana','ana@example.test','goodpass1');
      const old = auth.verifyEmail('000123');
      auth.cancelRegistration();
      fetchMock.mockImplementationOnce(() => nextRegister.promise);
      const next = auth.signUp('bia','bia@example.test','goodpass2');
      oldVerify.resolve(jsonRes({accessToken:makeToken('old',nowSeconds()+900),refreshToken:'old-refresh'}));
      await old;
      expect(auth.status).toBe('signedOut');
      expect(auth.registrationStep).toBe('requesting');
      expect(auth.busy).toBe(true);
      expect(auth.user).toBeNull();
      expect(localStorage.getItem('sheeshcord:conta')).toBeNull();
      expect(fetchMock.mock.calls.some(([input]) => urlOf(input).endsWith('/me'))).toBe(false);
      nextRegister.resolve(jsonRes({...challenge(),verificationId:'pending-2'},202));
      expect(await next).toBe(true);
      expect(auth.pendingRegistration?.verificationId).toBe('pending-2');
    });

    it('cancel also ignores a delayed start and a delayed me response', async () => {
      const start = deferred<Response>();
      const first = registrationStore({ '/auth/register': () => start.promise });
      const signingUp = first.auth.signUp('ana','ana@example.test','goodpass1');
      first.auth.cancelRegistration();
      start.resolve(jsonRes(challenge(),202));
      expect(await signingUp).toBe(false);
      expect(first.auth.pendingRegistration).toBeNull();
      const me = deferred<Response>();
      const second = registrationStore({ '/me': () => me.promise });
      await second.auth.signUp('ana','ana@example.test','goodpass1');
      const confirming = second.auth.verifyEmail('000123');
      await vi.waitFor(() => expect(second.fetchMock.mock.calls.some(([input])=>urlOf(input).endsWith('/me'))).toBe(true));
      second.auth.cancelRegistration();
      me.resolve(jsonRes({id:'user-1',username:'ana',displayName:'Ana',accentColor:null,hasAvatar:false}));
      await confirming;
      expect(second.auth.status).toBe('signedOut');
      expect(second.auth.user).toBeNull();
      expect(localStorage.getItem('sheeshcord:conta')).toBeNull();
    });

    it('reenviar_nao_regrede_geracao', async () => {
      const { auth, fetchMock } = registrationStore();
      await auth.signUp('ana','ana@example.test','goodpass1');
      fetchMock.mockResolvedValueOnce(jsonRes({...challenge(2),verificationToken:undefined},202));
      expect(await auth.resendVerification()).toBe('ready');
      for (const metadata of [
        challenge(1), {...challenge(3),verificationId:'someone-else'}, {...challenge(3),expiresAt:'invalid'},
      ]) {
        fetchMock.mockResolvedValueOnce(jsonRes({error:'Use o codigo atual.',code:'verification_superseded',challenge:metadata},409));
        expect(await auth.verifyEmail('000123')).toBe('retry');
        expect(auth.pendingRegistration?.generation).toBe(2);
        expect(auth.pendingRegistration?.verificationId).toBe('pending-1');
      }
    });

    it('lost resend response recovers metadata and verifies without another send', async () => {
      const { auth, fetchMock } = registrationStore();
      await auth.signUp('ana','ana@example.test','goodpass1');
      fetchMock.mockRejectedValueOnce(new TypeError('Network error'));
      expect(await auth.resendVerification()).toBe('retry');
      fetchMock.mockResolvedValueOnce(jsonRes({
        error:'Use o codigo atual.',code:'verification_superseded',
        challenge:{...challenge(2),delivery:'unknown',verificationToken:'must-not-be-adopted',code:'000124'},
      },409));
      expect(await auth.verifyEmail('000123')).toBe('retry');
      expect(auth.pendingRegistration?.generation).toBe(2);
      expect(JSON.stringify(auth.pendingRegistration)).not.toContain('000124');
      expect(await auth.verifyEmail('000124')).toBe('signedIn');
      const proofs = fetchMock.mock.calls.filter(([input]) => urlOf(input).endsWith('/verify'));
      expect(JSON.parse(proofs[1][1]!.body as string)).toMatchObject({
        verificationToken:'private-proof-token',generation:2,code:'000124',
      });
      expect(fetchMock.mock.calls.filter(([input]) => urlOf(input).endsWith('/resend'))).toHaveLength(1);
    });

    it('me_falhou_apos_prova_retorna_login', async () => {
      const { auth } = registrationStore({ '/me': async () => errRes(503,'Indisponivel') });
      await auth.signUp('ana','ana@example.test','goodpass1');
      expect(await auth.verifyEmail('000123')).toBe('loginRequired');
      expect(auth.pendingRegistration).toBeNull();
      expect(auth.registrationError).toBe('Conta confirmada. Entre com sua senha.');
      expect(auth.status).toBe('signedOut');
      expect(localStorage.getItem('sheeshcord:conta')).toBeNull();
    });

    it('confirmacao_consumida_permite_login', async () => {
      const { auth } = registrationStore({ '/auth/email-verification/verify': async () =>
        jsonRes({error:'Concluido',code:'verification_consumed'},409) });
      await auth.signUp('ana','ana@example.test','goodpass1');
      expect(await auth.verifyEmail('000123')).toBe('loginRequired');
      expect(auth.pendingRegistration).toBeNull();
      expect(auth.status).toBe('signedOut');
      expect(localStorage.getItem('sheeshcord:conta')).toBeNull();
    });

    it.each([
      ['registration_expired','restartRequired',false],['verification_locked','restartRequired',false],
      ['verification_expired','retry',true],['verification_invalid','retry',true],
    ])('handles %s without inventing authentication', async (code,outcome,pending) => {
      const { auth } = registrationStore({ '/auth/email-verification/verify': async () =>
        jsonRes({error:'Verificacao recusada',code},410) });
      await auth.signUp('ana','ana@example.test','goodpass1');
      expect(await auth.verifyEmail('000123')).toBe(outcome);
      expect(auth.pendingRegistration !== null).toBe(pending);
      expect(auth.status).toBe('signedOut');
    });

    it('late restore cannot authenticate over a newer pending signup', async () => {
      localStorage.setItem('sheeshcord:conta',JSON.stringify({sessionId:'old-session',refreshToken:'old-refresh'}));
      const refresh = deferred<Response>();
      const { auth } = registrationStore({ '/auth/refresh': () => refresh.promise });
      const restoring = auth.restore();
      await auth.signOut();
      await auth.signUp('ana','ana@example.test','goodpass1');
      refresh.resolve(jsonRes({accessToken:makeToken('old-session',nowSeconds()+900),refreshToken:'rotated-old-refresh'}));
      await restoring;
      expect(auth.status).toBe('signedOut');
      expect(auth.pendingRegistration?.generation).toBe(1);
      expect(auth.user).toBeNull();
      expect(localStorage.getItem('sheeshcord:conta')).toBeNull();
    });

    it('late resend cannot replace a new flow and duplicate submissions are blocked', async () => {
      const resend = deferred<Response>();
      const { auth, fetchMock } = registrationStore({ '/auth/email-verification/resend': () => resend.promise });
      await auth.signUp('ana','ana@example.test','goodpass1');
      const old = auth.resendVerification();
      expect(await auth.resendVerification()).toBe('retry');
      expect(await auth.verifyEmail('000123')).toBe('retry');
      auth.cancelRegistration();
      fetchMock.mockResolvedValueOnce(jsonRes({...challenge(),verificationId:'pending-2'},202));
      await auth.signUp('bia','bia@example.test','goodpass2');
      resend.resolve(jsonRes({...challenge(2),verificationToken:undefined},202));
      await old;
      expect(auth.pendingRegistration?.verificationId).toBe('pending-2');
      expect(auth.pendingRegistration?.generation).toBe(1);
      expect(auth.registrationError).toBeNull();
      expect(fetchMock.mock.calls.filter(([input]) => urlOf(input).endsWith('/resend'))).toHaveLength(1);
    });

    it('timeout_mantem_recuperacao_sem_autenticar', async () => {
      const { auth } = registrationStore({ '/auth/email-verification/verify': async () => { throw new TypeError('Network error'); } });
      await auth.signUp('ana','ana@example.test','goodpass1');
      expect(await auth.verifyEmail('000123')).toBe('retry');
      expect(auth.pendingRegistration?.generation).toBe(1);
      expect(auth.status).toBe('signedOut');
      expect(auth.registrationStep).toBe('code');
      expect(localStorage.getItem('sheeshcord:conta')).toBeNull();
    });
  });

  it('legacy_sheeshcord_entrada_key_is_removed', async () => {
    localStorage.setItem('sheeshcord:entrada', JSON.stringify({ sala: 'resenha', senha: 'antiga' }));
    const fetchMock = vi.fn(async () => {
      throw new Error('não deveria chamar a rede sem conta guardada');
    });
    const store = new AuthStore(SERVER, fetchMock as unknown as typeof fetch);
    await store.restore();
    expect(store.status).toBe('signedOut');
    expect(localStorage.getItem('sheeshcord:entrada')).toBeNull();
  });

  it('failed_refresh_signs_out_and_clears_storage', async () => {
    localStorage.setItem('sheeshcord:conta', JSON.stringify({ sessionId: 'sid-1', refreshToken: 'stale' }));
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = urlOf(input);
      if (url === `${BASE}/auth/refresh`) return errRes(401, 'Sua sessão expirou. Entre novamente.');
      throw new Error(`unexpected request ${url} ${init?.method}`);
    });
    const store = new AuthStore(SERVER, fetchMock as unknown as typeof fetch);
    await store.restore();
    expect(store.status).toBe('signedOut');
    expect(store.user).toBeNull();
    expect(localStorage.getItem('sheeshcord:conta')).toBeNull();
    expect(store.error).toBeTruthy();
  });

  it('updateProfile_keeps_previous_user_on_error', async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = urlOf(input);
      const method = methodOf(input, init);
      if (url === `${BASE}/auth/login` && method === 'POST') {
        return jsonRes({ accessToken: makeToken('sid-1', nowSeconds() + 900), refreshToken: 'refresh-1' });
      }
      if (url === `${BASE}/me` && method === 'GET') {
        return jsonRes({ id: 'user-1', username: 'ana', displayName: 'Ana', accentColor: null, hasAvatar: false });
      }
      if (url === `${BASE}/me` && method === 'PATCH') {
        return errRes(400, 'Nome inválido.');
      }
      throw new Error(`unexpected request ${method} ${url}`);
    });
    const store = new AuthStore(SERVER, fetchMock as unknown as typeof fetch);
    await store.signIn('ana@exemplo.com', 'qualquer123');
    const before = store.user;
    expect(await store.updateProfile({ displayName: 'Nova' })).toBe(false);
    expect(store.user).toEqual(before);
    expect(store.error).toBe('Nome inválido.');
  });

  it('uploadAvatar_sets_hasAvatar_only_after_server_ok', async () => {
    let shouldFail = true;
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = urlOf(input);
      const method = methodOf(input, init);
      if (url === `${BASE}/auth/login` && method === 'POST') {
        return jsonRes({ accessToken: makeToken('sid-1', nowSeconds() + 900), refreshToken: 'refresh-1' });
      }
      if (url === `${BASE}/me` && method === 'GET') {
        return jsonRes({ id: 'user-1', username: 'ana', displayName: 'Ana', accentColor: null, hasAvatar: false });
      }
      if (url === `${BASE}/me/avatar` && method === 'PUT') {
        if (shouldFail) return errRes(415, 'Tipo de arquivo não suportado.');
        return jsonRes({ id: 'user-1', username: 'ana', displayName: 'Ana', accentColor: null, hasAvatar: true });
      }
      throw new Error(`unexpected request ${method} ${url}`);
    });
    const store = new AuthStore(SERVER, fetchMock as unknown as typeof fetch);
    await store.signIn('ana@exemplo.com', 'qualquer123');

    expect(await store.uploadAvatar(fakeFile())).toBe(false);
    expect(store.user?.hasAvatar).toBe(false);

    shouldFail = false;
    const ok = await store.uploadAvatar(fakeFile());
    expect(ok).toBe(true);
    expect(store.user?.hasAvatar).toBe(true);
  });

  it.each([false, true])('PATCH antigo não altera perfil, erro ou operação da nova sessão (falha=%s)', async (falha) => {
    const perfis = [
      { id: 'user-1', username: 'ana', displayName: 'Ana', accentColor: '#ff5c8a', hasAvatar: false },
      { id: 'user-2', username: 'bia', displayName: 'Bia', accentColor: '#6fa8ff', hasAvatar: false },
    ];
    let sessoes = 0;
    const respostas: ((response: Response) => void)[] = [];
    const store = new AuthStore(SERVER, async (input, init) => {
      const path = urlOf(input).slice(BASE.length);
      if (path === '/auth/login') {
        sessoes += 1;
        return jsonRes({ accessToken: makeToken(`s${sessoes}`, nowSeconds() + 900), refreshToken: `r${sessoes}` });
      }
      if (path === '/auth/logout') return jsonRes(undefined);
      if (path === '/me' && methodOf(input, init) === 'GET') return jsonRes(perfis[sessoes - 1]);
      if (path === '/me' && methodOf(input, init) === 'PATCH') {
        return new Promise<Response>((resolve) => respostas.push(resolve));
      }
      throw new Error(`unexpected request ${path}`);
    });
    await store.signIn('ana@exemplo.com', 'qualquer123');
    const antigo = store.updateProfile({ accentColor: '#ffb547' });
    await vi.waitFor(() => expect(respostas).toHaveLength(1));
    await store.signOut();
    await store.signIn('bia@exemplo.com', 'qualquer123');
    const novo = store.updateProfile({ accentColor: '#7fe0be' });
    await vi.waitFor(() => expect(respostas).toHaveLength(2));

    respostas[0](falha ? errRes(400, 'Erro da conta anterior.') : jsonRes({ ...perfis[0], accentColor: '#ffb547' }));
    expect(await antigo).toBe(false);
    expect(store.user).toEqual(perfis[1]);
    expect(store.error).toBeNull();
    expect(store.busy).toBe(true);

    respostas[1](jsonRes({ ...perfis[1], accentColor: '#7fe0be' }));
    expect(await novo).toBe(true);
    expect(store.user?.accentColor).toBe('#7fe0be');
    expect(store.busy).toBe(false);
  });

  it('PATCH concluído após logout não restaura o perfil nem bloqueia o próximo login', async () => {
    const perfil = { id: 'user-1', username: 'ana', displayName: 'Ana', accentColor: null, hasAvatar: false };
    let responder!: (response: Response) => void;
    const store = new AuthStore(SERVER, async (input, init) => {
      const path = urlOf(input).slice(BASE.length);
      if (path === '/auth/login') return jsonRes({ accessToken: makeToken('s1', nowSeconds() + 900), refreshToken: 'r1' });
      if (path === '/auth/logout') return jsonRes(undefined);
      if (path === '/me' && methodOf(input, init) === 'GET') return jsonRes(perfil);
      if (path === '/me' && methodOf(input, init) === 'PATCH') {
        return new Promise<Response>((resolve) => { responder = resolve; });
      }
      throw new Error(`unexpected request ${path}`);
    });
    await store.signIn('ana@exemplo.com', 'qualquer123');
    const salvando = store.updateProfile({ accentColor: '#ffb547' });
    await vi.waitFor(() => expect(responder).toBeTypeOf('function'));
    await store.signOut();
    expect(store.busy).toBe(false);
    responder(jsonRes({ ...perfil, accentColor: '#ffb547' }));
    expect(await salvando).toBe(false);
    expect(store.user).toBeNull();
    expect(store.status).toBe('signedOut');
  });

  it('avatarUrl_is_fetched_with_bearer_cached_by_key_and_refetched_when_key_changes', async () => {
    const seenAuth: (string | null)[] = [];
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = urlOf(input);
      const method = methodOf(input, init);
      if (url === `${BASE}/auth/login` && method === 'POST') {
        return jsonRes({ accessToken: makeToken('sid-1', nowSeconds() + 900), refreshToken: 'refresh-1' });
      }
      if (url === `${BASE}/me` && method === 'GET') {
        return jsonRes({ id: 'user-1', username: 'ana', displayName: 'Ana', accentColor: null, hasAvatar: false });
      }
      if (url.startsWith(`${BASE}/users/u2/avatar`)) {
        seenAuth.push(authHeader(init));
        return new Response(new Blob(['img']), { status: 200 });
      }
      throw new Error(`unexpected request ${method} ${url}`);
    });
    const store = new AuthStore(SERVER, fetchMock as unknown as typeof fetch);
    await store.signIn('ana@exemplo.com', 'qualquer123');

    const first = await store.avatarUrl('u2', 'key1');
    const second = await store.avatarUrl('u2', 'key1');
    expect(second).toBe(first);
    const avatarCalls = fetchMock.mock.calls.filter(([u]) => urlOf(u).includes('/users/u2/avatar'));
    expect(avatarCalls).toHaveLength(1);
    expect(seenAuth[0]).toMatch(/^Bearer /);

    const third = await store.avatarUrl('u2', 'key2');
    expect(third).not.toBe(first);
    const avatarCallsAfter = fetchMock.mock.calls.filter(([u]) => urlOf(u).includes('/users/u2/avatar'));
    expect(avatarCallsAfter).toHaveLength(2);
  });

  it('accessToken_refreshes_once_when_near_expiry_even_with_concurrent_callers', async () => {
    let refreshCount = 0;
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = urlOf(input);
      const method = methodOf(input, init);
      if (url === `${BASE}/auth/login` && method === 'POST') {
        // Token quase expirado de propósito, pra forçar refresh na primeira leitura.
        return jsonRes({ accessToken: makeToken('sid-1', nowSeconds() + 5), refreshToken: 'refresh-1' });
      }
      if (url === `${BASE}/me` && method === 'GET') {
        return jsonRes({ id: 'user-1', username: 'ana', displayName: 'Ana', accentColor: null, hasAvatar: false });
      }
      if (url === `${BASE}/auth/refresh` && method === 'POST') {
        refreshCount += 1;
        await new Promise((r) => setTimeout(r, 5));
        return jsonRes({ accessToken: makeToken('sid-1', nowSeconds() + 900), refreshToken: `refresh-${refreshCount + 1}` });
      }
      throw new Error(`unexpected request ${method} ${url}`);
    });
    const store = new AuthStore(SERVER, fetchMock as unknown as typeof fetch);
    await store.signIn('ana@exemplo.com', 'qualquer123');
    expect(refreshCount).toBe(0);

    const [a, b, c] = await Promise.all([store.accessToken(), store.accessToken(), store.accessToken()]);
    expect(refreshCount).toBe(1);
    expect(a).toBe(b);
    expect(b).toBe(c);
  });

  describe('falhas de refresh', () => {
    const seed = () => localStorage.setItem('sheeshcord:conta', JSON.stringify({ sessionId: 'sid-1', refreshToken: 'r-1' }));

    it('rede_fora_ou_5xx_mantem_a_sessao_e_tenta_de_novo', async () => {
      vi.useFakeTimers();
      try {
        seed();
        let calls = 0;
        const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
          const url = urlOf(input);
          if (url === `${BASE}/auth/refresh`) {
            calls += 1;
            if (calls === 1) throw new TypeError('Failed to fetch');
            if (calls === 2) return errRes(502, 'bad gateway');
            return jsonRes({ accessToken: makeToken('sid-1', nowSeconds() + 900), refreshToken: 'r-2' });
          }
          if (url === `${BASE}/me`) return jsonRes({ id: 'user-1', username: 'ana', displayName: 'Ana', accentColor: null, hasAvatar: false });
          throw new Error(`unexpected ${url}`);
        });
        const store = new AuthStore(SERVER, fetchMock as unknown as typeof fetch);
        await store.restore();
        expect(store.status).toBe('checking');
        expect(store.error).toBeTruthy();
        expect(JSON.parse(localStorage.getItem('sheeshcord:conta')!).refreshToken).toBe('r-1');

        await vi.advanceTimersByTimeAsync(2_000);
        expect(store.status).toBe('checking');
        await vi.advanceTimersByTimeAsync(5_000);
        expect(store.status).toBe('signedIn');
        expect(store.error).toBeNull();
        expect(JSON.parse(localStorage.getItem('sheeshcord:conta')!).refreshToken).toBe('r-2');
      } finally {
        vi.useRealTimers();
      }
    });

    it('429_no_refresh_de_meio_de_sessao_nao_desloga', async () => {
      seed();
      const fetchMock = vi.fn(async () => errRes(429, 'muitas tentativas'));
      const store = new AuthStore(SERVER, fetchMock as unknown as typeof fetch);
      store.status = 'signedIn';
      await store.restore().catch(() => {});
      store.status = 'signedIn';
      await expect(store.accessToken(true)).rejects.toThrow();
      expect(store.status).toBe('signedIn');
      expect(localStorage.getItem('sheeshcord:conta')).not.toBeNull();
      store.status = 'signedOut'; // encerra o timer de retry do restore
      await store.signOut();
    });

    it('usa_o_refresh_token_que_outra_aba_gravou_e_serializa_com_locks', async () => {
      seed();
      const order: string[] = [];
      const locks = {
        request: vi.fn(async (_name: string, cb: () => Promise<unknown>) => {
          // Outra aba rotaciona o token enquanto esperávamos o lock.
          localStorage.setItem('sheeshcord:conta', JSON.stringify({ sessionId: 'sid-1', refreshToken: 'r-outra-aba' }));
          order.push('lock');
          return cb();
        }),
      };
      Object.defineProperty(navigator, 'locks', { value: locks, configurable: true });
      try {
        const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
          const url = urlOf(input);
          if (url === `${BASE}/auth/refresh`) {
            order.push(`refresh:${(JSON.parse(init!.body as string) as { refreshToken: string }).refreshToken}`);
            return jsonRes({ accessToken: makeToken('sid-1', nowSeconds() + 900), refreshToken: 'r-novo' });
          }
          return jsonRes({ id: 'user-1', username: 'ana', displayName: 'Ana', accentColor: null, hasAvatar: false });
        });
        const store = new AuthStore(SERVER, fetchMock as unknown as typeof fetch);
        await store.restore();
        expect(store.status).toBe('signedIn');
        expect(order.slice(0, 2)).toEqual(['lock', 'refresh:r-outra-aba']);
        expect(locks.request.mock.calls[0][0]).toBe('sheeshcord:refresh');
      } finally {
        delete (navigator as unknown as { locks?: unknown }).locks;
      }
    });
  });
});
