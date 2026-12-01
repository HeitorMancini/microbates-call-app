import { fireEvent, render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createMockBackend } from '../lib/mock';
import { RodaStore, type PresenceStore } from '../lib/rodas.svelte';
import type { RodaEvent } from '../lib/types';
import { RoomStore } from '../lib/room.svelte';
import { criarAuth, criarCall, criarChat, criarPresenca, criarRoda, jsonRes } from '../test/fabrica';
import HomeScreen from './HomeScreen.svelte';

afterEach(() => vi.restoreAllMocks());

function montar(opts: { rodas?: ReturnType<typeof criarRoda>[]; convites?: boolean } = {}) {
  const auth = criarAuth();
  const rodas = new RodaStore('wss://contas.teste', () => Promise.resolve('tok'), { fetchImpl: vi.fn() });
  rodas.rodas = opts.rodas ?? [criarRoda([criarCall('c1', 'Geral')])];
  if (opts.convites) {
    rodas.invitations = [
      { id: 'i1', rodaId: 'r9', rodaName: 'Outra', inviteeId: 'u-eu', invitedBy: 'u-9', invitedByName: 'Zé', status: 'pending' },
    ];
  }
  const parar = vi.fn();
  const presence = {
    byRoda: { 'roda-1': [criarPresenca('c1', [{ id: 'u-1', nome: 'Bia' }])] },
    unavailable: new Set<string>(),
    watchAll: vi.fn(() => parar),
    watchRoda: vi.fn(() => parar),
  } as unknown as PresenceStore;
  const store = new RoomStore(createMockBackend({ latencyMs: 0 }), () => Promise.resolve('tok'));
  const chatFetch = vi.fn(async (_url: RequestInfo | URL, _init?: RequestInit) => jsonRes([]));
  const chat = criarChat(rodas, chatFetch as unknown as typeof fetch);
  const props = { auth, rodas, presence, store, chat, onentrar: vi.fn(), onchat: vi.fn(), onvoltar: vi.fn() };
  const r = render(HomeScreen, props);
  return { ...r, ...props, parar, chatFetch };
}

describe('HomeScreen', () => {
  it('lista as rodas e observa a presença enquanto montada', () => {
    const { presence, parar, unmount } = montar();
    expect(screen.getByRole('button', { name: /Roda Teste/ })).toBeInTheDocument();
    expect(presence.watchAll).toHaveBeenCalled();
    unmount();
    expect(parar).toHaveBeenCalled();
  });

  it('mostra o estado vazio sem rodas', () => {
    montar({ rodas: [] });
    expect(screen.getByText('Você ainda não está em nenhuma roda.')).toBeInTheDocument();
  });

  it('clicar no cartão com uma call entra nela', async () => {
    const { onentrar } = montar();
    await userEvent.setup().click(screen.getByRole('button', { name: /Roda Teste/ }));
    expect(onentrar).toHaveBeenCalledWith(expect.objectContaining({ id: 'roda-1' }), expect.objectContaining({ id: 'c1' }));
  });

  it('o balão chama onchat com a roda', async () => {
    const { onchat } = montar();
    await userEvent.setup().click(screen.getByRole('button', { name: 'Abrir chat da roda' }));
    expect(onchat).toHaveBeenCalledWith(expect.objectContaining({ id: 'roda-1' }));
  });

  it('passar o mouse no cartão define --alvo-y no perfil e sair remove', async () => {
    montar();
    const perfil = screen.getByRole('region', { name: 'Seu perfil' });
    const cartao = document.querySelector('[data-roda-id]') as HTMLElement;
    vi.spyOn(cartao, 'getBoundingClientRect').mockReturnValue({ top: 300, height: 100 } as DOMRect);
    vi.spyOn(perfil, 'getBoundingClientRect').mockReturnValue({ top: 100, height: 100 } as DOMRect);
    await fireEvent.pointerOver(cartao);
    expect(perfil.style.getPropertyValue('--alvo-y')).toBe('70px');
    await fireEvent.pointerOut(cartao, { relatedTarget: document.body });
    expect(perfil.style.getPropertyValue('--alvo-y')).toBe('');
  });

  it('com movimento reduzido o perfil não se move', async () => {
    vi.stubGlobal('matchMedia', (q: string) => ({ matches: true, media: q, addEventListener() {}, removeEventListener() {} }));
    montar();
    const perfil = screen.getByRole('region', { name: 'Seu perfil' });
    await fireEvent.pointerOver(document.querySelector('[data-roda-id]') as HTMLElement);
    expect(perfil.style.getPropertyValue('--alvo-y')).toBe('');
    vi.unstubAllGlobals();
  });

  it('criar roda: abre o diálogo e chama rodas.create', async () => {
    const h = montar();
    const criar = vi.spyOn(h.rodas, 'create').mockResolvedValue(criarRoda([criarCall('c9', 'Geral')], { id: 'nova', name: 'Nova' }));
    const user = userEvent.setup();
    await user.click(screen.getByRole('button', { name: /Criar roda/ }));
    await user.type(screen.getByLabelText('Nome da roda'), 'Nova');
    await user.click(screen.getByRole('button', { name: 'Criar' }));
    expect(criar).toHaveBeenCalledWith('Nova');
  });

  it('convites: aceitar e recusar', async () => {
    const h = montar({ convites: true });
    const resp = vi.spyOn(h.rodas, 'respond').mockResolvedValue(true);
    const user = userEvent.setup();
    expect(screen.getByText('Outra')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Aceitar' }));
    expect(resp).toHaveBeenLastCalledWith('i1', true);
    await user.click(screen.getByRole('button', { name: 'Recusar' }));
    expect(resp).toHaveBeenLastCalledWith('i1', false);
  });

  it('barra "Em call" aparece conectado e Voltar chama onvoltar', async () => {
    const h = montar();
    expect(screen.queryByRole('region', { name: 'Em call' })).toBeNull();
    await h.store.join(h.rodas.rodas[0], h.rodas.rodas[0].calls[0], 'wss://x');
    const barra = await screen.findByRole('region', { name: 'Em call' });
    expect(barra).toHaveTextContent('Roda Teste · Geral');
    await userEvent.setup().click(screen.getByRole('button', { name: 'Voltar' }));
    expect(h.onvoltar).toHaveBeenCalled();
  });

  it('chat_from_home_sends_without_calling_join', async () => {
    const h = montar();
    const join = vi.spyOn(h.store, 'join');
    const user = userEvent.setup();
    await user.click(screen.getByRole('button', { name: 'Abrir chat da roda' }));
    expect(await screen.findByRole('region', { name: 'Chat da roda Roda Teste' })).toBeInTheDocument();
    await user.type(screen.getByLabelText('Mensagem'), 'oi{Enter}');
    await vi.waitFor(() =>
      expect(h.chatFetch.mock.calls.some(([u, i]) => String(u).endsWith('/messages') && i?.method === 'POST')).toBe(true),
    );
    expect(join).not.toHaveBeenCalled();
    expect(h.store.presente).toBe(false);
  });

  it('active_call_survives_opening_and_closing_chat_from_home', async () => {
    const h = montar();
    await h.store.join(h.rodas.rodas[0], h.rodas.rodas[0].calls[0], 'wss://x');
    const user = userEvent.setup();
    await user.click(screen.getByRole('button', { name: 'Abrir chat da roda' }));
    await screen.findByRole('region', { name: 'Chat da roda Roda Teste' });
    expect(h.store.presente).toBe(true);
    await user.click(screen.getByRole('button', { name: 'Voltar para as rodas' }));
    expect(screen.queryByRole('region', { name: 'Chat da roda Roda Teste' })).toBeNull();
    expect(h.store.presente).toBe(true);
    expect(h.store.status).toBe('connected');
  });

  it('chat_view_closes_with_notice_when_roda_is_deleted_or_left', async () => {
    const h = montar();
    await userEvent.setup().click(screen.getByRole('button', { name: 'Abrir chat da roda' }));
    await screen.findByRole('region', { name: 'Chat da roda Roda Teste' });
    h.rodas.applyEvent({ type: 'rodaDeleted', rodaId: 'roda-1' } as unknown as RodaEvent);
    expect(await screen.findByText('Esta roda foi excluída.')).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'Chat da roda Roda Teste' })).toBeNull();
  });

  it('home_unread_badge_clears_after_reading_in_chat_view', async () => {
    const h = montar();
    h.rodas.rodas = [{ ...h.rodas.rodas[0], unread: 4 }];
    expect(await screen.findByText('4 mensagens não lidas')).toBeInTheDocument();
    await userEvent.setup().click(screen.getByRole('button', { name: 'Abrir chat da roda' }));
    await vi.waitFor(() => expect(h.rodas.rodas[0].unread).toBe(0));
  });
});
