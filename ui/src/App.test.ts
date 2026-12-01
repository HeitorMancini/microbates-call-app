import { fireEvent, render, screen } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
import App from './App.svelte';
import { createMockBackend } from './lib/mock';
import { PresenceStore, RodaStore } from './lib/rodas.svelte';
import { RoomStore } from './lib/room.svelte';
import type { RodaEvent } from './lib/types';
import { criarAuth, criarCall, criarChat, criarRoda } from './test/fabrica';

class ResizeObserverFalso {
  observe() {}
  unobserve() {}
  disconnect() {}
}
vi.stubGlobal('ResizeObserver', ResizeObserverFalso);

async function montar(entrar = true) {
  const auth = criarAuth();
  vi.spyOn(auth, 'restore').mockResolvedValue();
  const rodas = new RodaStore('wss://contas.teste', () => Promise.resolve('tok'), { fetchImpl: vi.fn() });
  vi.spyOn(rodas, 'load').mockResolvedValue(true);
  vi.spyOn(rodas, 'connect').mockReturnValue(() => {});
  const roda = criarRoda([criarCall('c1', 'Geral'), criarCall('c2', 'Estudo', 1)]);
  rodas.rodas = [roda];
  const presence = {
    byRoda: {},
    unavailable: new Set<string>(),
    watchAll: vi.fn(() => () => {}),
    watchRoda: vi.fn(() => () => {}),
  } as unknown as PresenceStore;
  const store = new RoomStore(createMockBackend({ latencyMs: 0, autoSpeak: false, frames: false }), () =>
    Promise.resolve('tok'),
  );
  const chat = criarChat(rodas);
  render(App, { auth, rodas, presence, store, chat });
  if (entrar) await store.join(roda, roda.calls[0], 'ws://h');
  return { rodas, store, roda };
}

describe('App', () => {
  it('RodaDeleted_returns_to_home_with_notice', async () => {
    const { rodas, store } = await montar();
    expect(await screen.findByRole('heading', { level: 1, name: 'Geral' })).toBeInTheDocument();

    rodas.applyEvent({ type: 'rodaDeleted', rodaId: 'roda-1' } as unknown as RodaEvent);

    expect(await screen.findByText('Esta roda foi excluída.')).toBeInTheDocument();
    await vi.waitFor(() => expect(store.presente).toBe(false));
    expect(screen.getByRole('heading', { name: 'Suas rodas' })).toBeInTheDocument();
  });

  it('call removida pelo dono manda quem está nela para a primeira que sobrar', async () => {
    const { rodas, store } = await montar();
    await screen.findByRole('heading', { level: 1, name: 'Geral' });

    rodas.applyEvent({ type: 'callRemoved', rodaId: 'roda-1', callId: 'c1' } as unknown as RodaEvent);

    await vi.waitFor(() => expect(store.call?.id).toBe('c2'));
    expect(await screen.findByRole('heading', { level: 1, name: 'Estudo' })).toBeInTheDocument();
  });

  it('duplo clique no cartão da call inicia uma única entrada', async () => {
    const { store, rodas } = await montar(false);
    rodas.rodas = [criarRoda([criarCall('c1', 'Geral')])];
    let liberar: (ok: boolean) => void = () => {};
    const join = vi.spyOn(store, 'join').mockReturnValue(new Promise<boolean>((r) => (liberar = r)));
    const cartao = await screen.findByRole('button', { name: /Roda Teste/ });
    await fireEvent.click(cartao);
    await fireEvent.click(cartao);
    expect(join).toHaveBeenCalledTimes(1);
    liberar(true);
  });
});
