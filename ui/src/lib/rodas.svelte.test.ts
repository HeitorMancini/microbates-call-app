import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { extractInviteCode, PresenceStore, RodaStore } from './rodas.svelte';
import type { Call, CallPresence, Roda, RodaEvent } from './types';

function urlOf(input: RequestInfo | URL): string {
  return typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
}

const roda: Roda = {
  id: 'r1',
  name: 'Roda Teste',
  ownerId: 'u1',
  channelId: 'c1',
  memberCount: 2,
  role: 'member',
  calls: [{ id: 'call-1', rodaId: 'r1', name: 'Geral', position: 0 }],
  unread: 0,
};

describe('extractInviteCode', () => {
  it('accepts a full invite link or a bare code, rejects garbage', () => {
    expect(extractInviteCode('https://app.sheeshcord.com/#/convite/ABC123')).toBe('ABC123');
    expect(extractInviteCode('ABC123')).toBe('ABC123');
    expect(extractInviteCode('!!!')).toBeNull();
    expect(extractInviteCode('')).toBeNull();
  });
});

describe('PresenceStore', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('watchRoda_stops_polling_when_unsubscribed_and_pauses_when_hidden', async () => {
    let hidden = false;
    let calls = 0;
    const api = vi.fn(async () => {
      calls += 1;
      return { calls: [{ callId: 'call-1', participants: [] }] as CallPresence[] };
    });
    const store = new PresenceStore(api as never, () => hidden);
    const stop = store.watchRoda('r1', 1000);

    await vi.advanceTimersByTimeAsync(0);
    expect(calls).toBe(1);
    expect(store.byRoda.r1).toEqual([{ callId: 'call-1', participants: [] }]);

    hidden = true;
    await vi.advanceTimersByTimeAsync(1000);
    expect(calls).toBe(1); // pausado enquanto a aba está oculta: não bate de novo no servidor.

    hidden = false;
    await vi.advanceTimersByTimeAsync(1000);
    expect(calls).toBe(2);

    stop();
    await vi.advanceTimersByTimeAsync(5000);
    expect(calls).toBe(2); // parou de vez depois do unsubscribe.
  });

  it('presence_failure_marks_roda_unavailable_not_empty', async () => {
    let fail = false;
    const api = vi.fn(async () => {
      if (fail) throw new Error('rede caiu');
      return { calls: [{ callId: 'call-1', participants: [] }] as CallPresence[] };
    });
    const store = new PresenceStore(api as never, () => false);
    const stop = store.watchRoda('r1', 1000);

    await vi.advanceTimersByTimeAsync(0);
    expect(store.unavailable.has('r1')).toBe(false);

    fail = true;
    await vi.advanceTimersByTimeAsync(1000);
    expect(store.unavailable.has('r1')).toBe(true);
    // Os dados antigos continuam lá: uma falha não esvazia a presença já conhecida.
    expect(store.byRoda.r1).toEqual([{ callId: 'call-1', participants: [] }]);

    stop();
  });
});

describe('RodaStore', () => {
  it('redeemLink_accepts_full_url_and_bare_code_and_rejects_garbage', async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = urlOf(input);
      if (url.includes('/invites/ABC123/redeem')) {
        return new Response(JSON.stringify(roda), { status: 200, headers: { 'content-type': 'application/json' } });
      }
      return new Response(JSON.stringify({ error: 'Não encontrado.' }), {
        status: 404,
        headers: { 'content-type': 'application/json' },
      });
    });
    const store = new RodaStore('wss://h', async () => 'tok', { fetchImpl: fetchMock as unknown as typeof fetch });

    expect(await store.redeemLink('https://app.sheeshcord.com/#/convite/ABC123')).toBe(true);
    expect(store.rodas).toHaveLength(1);

    // Código já isolado (sem o link completo) resgata a mesma roda sem duplicar.
    expect(await store.redeemLink('ABC123')).toBe(true);
    expect(store.rodas).toHaveLength(1);

    expect(await store.redeemLink('!!!')).toBe(false);
    expect(store.error).toBeTruthy();
    const redeemCalls = fetchMock.mock.calls.filter(([u]) => urlOf(u).includes('/redeem'));
    expect(redeemCalls).toHaveLength(2); // a entrada inválida nunca chegou a bater na rede.
  });

  it('rodas_update_on_ws_events', () => {
    const store = new RodaStore('wss://h', async () => 'tok');
    store.rodas = [roda];

    const joined: RodaEvent = { type: 'MemberJoined', rodaId: 'r1', userId: 'u2', username: 'bia' };
    store.applyEvent(joined);
    expect(store.rodas[0].memberCount).toBe(3);

    const left: RodaEvent = { type: 'MemberLeft', rodaId: 'r1', userId: 'u2' };
    store.applyEvent(left);
    expect(store.rodas[0].memberCount).toBe(2);

    const deleted: RodaEvent = { type: 'RodaDeleted', rodaId: 'r1' };
    store.applyEvent(deleted);
    expect(store.rodas).toHaveLength(0);
  });

  it('CallAdded_event_updates_roda_calls_without_touching_messages', () => {
    const store = new RodaStore('wss://h', async () => 'tok');
    store.rodas = [roda];
    store.invitations = [];
    store.error = null;

    const newCall: Call = { id: 'call-2', rodaId: 'r1', name: 'Segunda call', position: 1 };
    const event: RodaEvent = { type: 'CallAdded', rodaId: 'r1', call: newCall };
    store.applyEvent(event);

    expect(store.rodas[0].calls).toEqual([roda.calls[0], newCall]);
    // Só `calls` muda: o resto do estado (convites, erro) fica intacto.
    expect(store.invitations).toEqual([]);
    expect(store.error).toBeNull();

    const removed: RodaEvent = { type: 'CallRemoved', rodaId: 'r1', callId: 'call-2' };
    store.applyEvent(removed);
    expect(store.rodas[0].calls).toEqual([roda.calls[0]]);
  });

  it('member_left_for_self_removes_the_roda_instead_of_decrementing', () => {
    const store = new RodaStore('wss://h', async () => 'tok', { selfUserId: () => 'u1' });
    store.rodas = [roda];
    store.applyEvent({ type: 'MemberLeft', rodaId: 'r1', userId: 'u1' });
    expect(store.rodas).toHaveLength(0);
  });
});
