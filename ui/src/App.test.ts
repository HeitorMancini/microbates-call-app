import { fireEvent, render, screen } from '@testing-library/svelte';
import { tick } from 'svelte';
import { describe, expect, it, vi } from 'vitest';
import App from './App.svelte';
import { createMockBackend } from './lib/mock';
import { PresenceStore, RodaStore } from './lib/rodas.svelte';
import { RoomStore } from './lib/room.svelte';
import type { RodaEvent } from './lib/types';
import { criarAuth, criarCall, criarChat, criarRoda } from './test/fabrica';
import { PreferenciasInterface } from './lib/preferencias-interface.svelte';
import { animarPara, TRANSICAO_INTERFACE } from './lib/janela';
import { isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { janelaAuxiliar, servirJanelas } from './lib/janelas-auxiliares.svelte';

vi.mock('./lib/janela', async (original) => ({
  ...await original<typeof import('./lib/janela')>(),
  animarPara: vi.fn(async () => {}),
}));
vi.mock('svelte/motion', () => ({ prefersReducedMotion: { current: true } }));
vi.mock('@tauri-apps/api/core', async (original) => ({
  ...await original<typeof import('@tauri-apps/api/core')>(),
  isTauri: vi.fn(() => false),
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('./lib/janelas-auxiliares.svelte', () => ({
  janelaAuxiliar: vi.fn(async () => {}),
  servirJanelas: vi.fn(() => () => {}),
}));

class ResizeObserverFalso {
  observe() {}
  unobserve() {}
  disconnect() {}
}
vi.stubGlobal('ResizeObserver', ResizeObserverFalso);

async function montar(entrar = true, preferencias = new PreferenciasInterface(null)) {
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
  render(App, { auth, rodas, presence, store, chat, preferencias });
  if (entrar) await store.join(roda, roda.calls[0], 'ws://h');
  return { auth, rodas, store, roda, preferencias };
}

describe('App', () => {
  it('mostra a assinatura só na entrada ao trocar entre carregamento, entrada, home e call', async () => {
    const h = await montar(false);
    const assinaturas = () => screen.queryAllByText('desenvolvido por Microbates "Company"');
    expect(assinaturas()).toHaveLength(0);
    h.auth.status = 'checking';
    await screen.findByRole('status');
    expect(assinaturas()).toHaveLength(0);
    h.auth.status = 'signedOut';
    await screen.findByRole('button', { name: 'Entrar' });
    expect(assinaturas()).toHaveLength(1);
    h.auth.status = 'signedIn';
    await tick();
    await h.store.join(h.roda, h.roda.calls[0], 'ws://h');
    await screen.findByRole('heading', { level: 1, name: 'Geral' });
    expect(assinaturas()).toHaveLength(0);
  });

  it('home reage ao formato e logout restaura entrada sem maximizar', async () => {
    const h = await montar(false);
    expect(screen.getByRole('button', { name: 'Maximizar' })).toBeInTheDocument();
    h.preferencias.setModo('compacta');
    await vi.waitFor(() => expect(animarPara).toHaveBeenLastCalledWith(
      { width: 400, height: 700 }, { ...TRANSICAO_INTERFACE, minimo: null, redimensionavel: false },
    ));
    await vi.waitFor(() => expect(screen.queryByRole('button', { name: 'Maximizar' })).toBeNull());
    h.preferencias.setModo('expandida');
    await vi.waitFor(() => expect(animarPara).toHaveBeenLastCalledWith(
      { width: 960, height: 620 },
      { ...TRANSICAO_INTERFACE, minimo: { width: 720, height: 520 }, redimensionavel: true },
    ));
    const conta = h.auth.user;
    await h.auth.signOut();
    await screen.findByRole('button', { name: 'Entrar' });
    expect(animarPara).toHaveBeenLastCalledWith(
      { width: 400, height: 700 }, { ...TRANSICAO_INTERFACE, minimo: null, redimensionavel: false },
    );
    expect(screen.queryByRole('button', { name: 'Maximizar' })).toBeNull();
    h.auth.user = conta;
    h.auth.status = 'signedIn';
    await screen.findByRole('heading', { name: 'Suas rodas' });
    expect(animarPara).toHaveBeenLastCalledWith(
      { width: 960, height: 620 },
      { ...TRANSICAO_INTERFACE, minimo: { width: 720, height: 520 }, redimensionavel: true },
    );
  });

  it('recolhe a call e volta sem redimensionar nem sair da conversa', async () => {
    const h = await montar();
    await screen.findByRole('heading', { level: 1, name: 'Geral' });
    const sair = vi.spyOn(h.store, 'leave');
    vi.mocked(animarPara).mockClear();
    await fireEvent.click(screen.getByRole('button', { name: 'Voltar à home' }));
    await screen.findByRole('heading', { name: 'Suas rodas' });
    expect(sair).not.toHaveBeenCalled();
    expect(h.store.presente).toBe(true);
    await fireEvent.click(screen.getByRole('button', { name: 'Voltar' }));
    await screen.findByRole('heading', { level: 1, name: 'Geral' });
    expect(animarPara).not.toHaveBeenCalled();
  });

  it('modo alterado durante fechamento não fica obsoleto', async () => {
    const h = await montar();
    await screen.findByRole('heading', { level: 1, name: 'Geral' });
    await fireEvent.click(screen.getByRole('button', { name: 'Voltar à home' }));
    h.preferencias.setModo('compacta');
    await screen.findByRole('heading', { name: 'Suas rodas' });
    await vi.waitFor(() => expect(animarPara).toHaveBeenLastCalledWith(
      { width: 400, height: 700 }, { ...TRANSICAO_INTERFACE, minimo: null, redimensionavel: false },
    ));
  });

  it.each(['compacta', 'expandida'] as const)('fecha e reabre a janela de call sem sair no modo %s', async (modo) => {
    vi.mocked(isTauri).mockReturnValue(true);
    vi.mocked(janelaAuxiliar).mockClear();
    vi.mocked(listen).mockClear();
    vi.mocked(servirJanelas).mockClear();
    try {
      const preferencias = new PreferenciasInterface(null);
      preferencias.setModo(modo);
      const { store } = await montar(true, preferencias);
      const sair = vi.spyOn(store, 'leave');
      if (modo === 'expandida') {
        await fireEvent.click(await screen.findByRole('button', { name: 'Abrir em outra janela' }));
      }
      await vi.waitFor(() => expect(janelaAuxiliar).toHaveBeenCalledWith('call', true));
      const fechado = vi.mocked(listen).mock.lastCall?.[1];
      fechado?.({ event: 'auxiliar-fechada', id: 0, payload: 'call' });
      await tick();
      expect(sair).not.toHaveBeenCalled();
      vi.mocked(janelaAuxiliar).mockClear();
      await fireEvent.click(await screen.findByRole('button', { name: 'Voltar' }));
      await vi.waitFor(() => expect(janelaAuxiliar).toHaveBeenCalledWith('call', true));
      expect(store.presente).toBe(true);
      if (modo === 'expandida') {
        vi.mocked(servirJanelas).mock.lastCall?.[1].integrar();
        expect(await screen.findByRole('button', { name: 'Abrir em outra janela' })).toBeInTheDocument();
        expect(sair).not.toHaveBeenCalled();
      } else {
        await fireEvent.click(screen.getByRole('button', { name: 'Configurações' }));
        expect(janelaAuxiliar).toHaveBeenCalledWith('configuracoes', true);
      }
    } finally {
      vi.mocked(isTauri).mockReturnValue(false);
    }
  });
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
    const cartao = await screen.findByRole('button', { name: /^Roda Teste/ });
    await fireEvent.click(cartao);
    await fireEvent.click(cartao);
    expect(join).toHaveBeenCalledTimes(1);
    liberar(true);
  });
});
