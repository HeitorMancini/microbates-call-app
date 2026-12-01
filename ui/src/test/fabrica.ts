import { vi } from 'vitest';
import { AuthStore } from '../lib/auth.svelte';
import type { AccountUser, Call, CallPresence, Roda } from '../lib/types';

/** Conta já logada, sem rede; as fotos viram `blob:<id>-<chave>` para os testes. */
export function criarAuth(user: Partial<AccountUser> = {}): AuthStore {
  const auth = new AuthStore('wss://contas.teste', vi.fn());
  auth.user = { id: 'u-eu', username: 'ana', displayName: 'Ana', accentColor: null, hasAvatar: false, ...user };
  auth.status = 'signedIn';
  vi.spyOn(auth, 'avatarUrl').mockImplementation(async (id, key) => (key ? `blob:${id}-${key}` : null));
  return auth;
}

export function criarCall(id: string, name: string, position = 0, rodaId = 'roda-1'): Call {
  return { id, rodaId, name, position };
}

export function criarRoda(calls: Call[], extra: Partial<Roda> = {}): Roda {
  return {
    id: 'roda-1',
    name: 'Roda Teste',
    ownerId: 'u-eu',
    channelId: 'canal-1',
    memberCount: 3,
    role: 'owner',
    calls,
    unread: 0,
    ...extra,
  };
}

export function criarPresenca(callId: string, quem: { id: string; nome: string; key?: string | null }[]): CallPresence {
  return {
    callId,
    participants: quem.map((p) => ({ userId: p.id, displayName: p.nome, avatarKey: p.key ?? null })),
  };
}

export function jsonRes(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
}
