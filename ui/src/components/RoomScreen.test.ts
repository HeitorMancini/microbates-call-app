import { render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { createMockBackend } from '../lib/mock';
import { RodaStore } from '../lib/rodas.svelte';
import { RoomStore } from '../lib/room.svelte';
import type { Call, Roda, VideoSession } from '../lib/types';
import { criarAuth, criarChat, jsonRes } from '../test/fabrica';
import RoomScreen from './RoomScreen.svelte';

// jsdom não tem ResizeObserver: o Palco (dentro do RoomScreen) usa a janela de referência 1100×720.
class ResizeObserverFalso {
  #cb: ResizeObserverCallback;
  constructor(cb: ResizeObserverCallback) {
    this.#cb = cb;
  }
  observe() {
    this.#cb([{ contentRect: { width: 1100, height: 720 } } as ResizeObserverEntry], this as unknown as ResizeObserver);
  }
  unobserve() {}
  disconnect() {}
}
vi.stubGlobal('ResizeObserver', ResizeObserverFalso);

const roda: Roda = {
  id: 'roda-1',
  name: 'Roda Teste',
  ownerId: 'user-1',
  channelId: 'channel-1',
  memberCount: 2,
  role: 'owner',
  calls: [],
  unread: 0,
};
const call1: Call = { id: 'call-1', rodaId: roda.id, name: 'Call 1', position: 0 };
const call2: Call = { id: 'call-2', rodaId: roda.id, name: 'Call 2', position: 1 };
const call3: Call = { id: 'call-3', rodaId: roda.id, name: 'Call 3', position: 2 };
roda.calls = [call1, call2, call3];

async function setup(kind?: 'web') {
  const backend = createMockBackend({ latencyMs: 0, autoSpeak: false, frames: false });
  if (kind) Object.defineProperty(backend, 'kind', { value: kind });
  const store = new RoomStore(backend, () => Promise.resolve('tok'));
  await store.join(roda, call1, 'ws://h');
  const auth = criarAuth();
  const fetchImpl = vi.fn(async () => jsonRes([]));
  const rodas = new RodaStore('wss://contas.teste', () => Promise.resolve('tok'), { fetchImpl });
  rodas.rodas = [{ ...roda }];
  const chat = criarChat(rodas, fetchImpl as unknown as typeof fetch);
  render(RoomScreen, { store, auth, rodas, chat });
  return { store, rodas, chat, user: userEvent.setup() };
}

describe('RoomScreen', () => {
  it('título é a sala atual', async () => {
    await setup();
    expect(screen.getByRole('heading', { level: 1, name: 'Call 1' })).toBeInTheDocument();
  });

  it('identifica palco, ilha de controles e chat separadamente', async () => {
    await setup();
    expect(screen.getByRole('main', { name: 'Sala Call 1' })).toBeInTheDocument();
    const ilha = screen.getByRole('group', { name: 'Controles da chamada' });
    expect(ilha).toBeInTheDocument();
    expect(ilha).not.toContainElement(screen.getByRole('button', { name: 'Abrir chat de texto' }));
  });

  it('Configurações abre Configurações', async () => {
    const { user } = await setup();
    await user.click(screen.getByRole('button', { name: 'Configurações' }));
    expect(await screen.findByRole('dialog', { name: 'Configurações' })).toBeVisible();
  });

  it('Configurações → mostra a versão e verifica atualizações', async () => {
    const { store, user } = await setup();
    vi.spyOn(store.backend, 'getAppVersion').mockResolvedValue('1.2.3');
    await user.click(screen.getByRole('button', { name: 'Configurações' }));
    expect(await screen.findByText('Versão 1.2.3')).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Verificar atualizações' }));
    expect(await screen.findByText('Você já está na versão mais recente.')).toBeVisible();
  });

  it('no navegador some o que só existe no desktop', async () => {
    const { user } = await setup('web');
    await user.click(screen.getByRole('button', { name: 'Configurações' }));
    await screen.findByRole('dialog', { name: 'Configurações' });
    expect(screen.queryByRole('button', { name: 'Verificar atualizações' })).toBeNull();
    expect(screen.queryByLabelText('Supressão de ruído')).toBeNull();
    expect(screen.queryByRole('button', { name: /Compartilhar tela/ })).toBeNull();
  });

  it('Configurações → seleciona dispositivo de saída', async () => {
    const { store, user } = await setup();
    await user.click(screen.getByRole('button', { name: 'Configurações' }));
    await screen.findByRole('dialog', { name: 'Configurações' });
    const output = await screen.findByRole('combobox', { name: 'Saída de áudio' });
    await screen.findByRole('option', { name: 'Headset' });
    await user.selectOptions(output, 'headset');
    expect(store.selectedOutput).toBe('headset');
  });

  it('atualização pronta: indicador pede confirmação antes de reiniciar', async () => {
    const { store, user } = await setup();
    const install = vi.spyOn(store.backend, 'installUpdate');
    expect(screen.queryByRole('button', { name: /Reiniciar/ })).toBeNull();

    store.update = { status: 'downloading', percent: 40 };
    expect(await screen.findByRole('status')).toHaveTextContent('Baixando atualização 40%');

    store.update = { status: 'ready', version: '0.6.0' };
    await user.click(await screen.findByRole('button', { name: 'Reiniciar para atualizar (v0.6.0)' }));
    expect(install).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: 'Isso encerra a call. Reiniciar?' }));
    expect(install).toHaveBeenCalledOnce();
  });

  it('interface pronta: indicador pede confirmação antes de reiniciar', async () => {
    const { store, user } = await setup();
    const reinicio = Promise.withResolvers<void>();
    const restart = vi.spyOn(store.backend, 'restartForUiUpdate').mockReturnValue(reinicio.promise);
    store.pendingUiVersion = '0.3.2';

    await user.click(await screen.findByRole('button', { name: 'Nova interface pronta (v0.3.2). Reiniciar?' }));
    expect(restart).not.toHaveBeenCalled();
    const confirmar = screen.getByRole('button', { name: 'Isso encerra a call. Reiniciar interface?' });
    await user.click(confirmar);
    await user.click(confirmar);

    expect(restart).toHaveBeenCalledOnce();
    expect(confirmar).toBeDisabled();
    expect(confirmar).toHaveAttribute('aria-busy', 'true');

    reinicio.resolve();
    await waitFor(() => expect(confirmar).not.toBeDisabled());
  });

  it('Sair da call desconecta', async () => {
    const { store, user } = await setup();
    await user.click(screen.getByRole('button', { name: 'Sair da call' }));
    expect(store.status).toBe('disconnected');
  });

  it('trocar no seletor muda de sala', async () => {
    const { user } = await setup();
    await user.click(screen.getByRole('button', { name: 'Trocar chamada: Call 1' }));
    await user.click(screen.getByRole('menuitemradio', { name: 'Call 2' }));
    expect(await screen.findByRole('heading', { level: 1, name: 'Call 2' })).toBeInTheDocument();
  });

  it('fecha a tela ao trocar de chamada e só reabre depois que o retorno termina', async () => {
    const { store } = await setup();
    const compartilhando = {
      ...store.participants[1],
      sharingScreen: true,
    };
    const close = vi.fn();
    const watch = vi.fn<VideoSession['watch']>().mockReturnValue(() => {});
    const abrir = vi.spyOn(store.backend, 'openVideo').mockResolvedValue({ close, watch });
    store.participants = [compartilhando];
    await waitFor(() => expect(watch).toHaveBeenCalledTimes(1));
    const sinalAnterior = abrir.mock.calls[0][0];

    expect(await store.trocarCall(call2)).toBe(true);
    expect(close).toHaveBeenCalledOnce();
    expect(sinalAnterior?.aborted).toBe(true);

    const entrada = Promise.withResolvers<void>();
    const joinRoom = store.backend.joinRoom.bind(store.backend);
    vi.spyOn(store.backend, 'joinRoom').mockImplementation(async (params) => {
      await joinRoom(params);
      store.participants = [compartilhando];
      await entrada.promise;
    });
    const retorno = store.trocarCall(call1);
    try {
      await waitFor(() => {
        expect(store.status).toBe('connected');
        expect(store.call?.id).toBe(call1.id);
        expect(store.participants).toEqual([compartilhando]);
      });
      expect(abrir).toHaveBeenCalledTimes(1);
      expect(screen.queryByTestId('screen-video')).toBeNull();
    } finally {
      entrada.resolve();
      await retorno;
    }
    await waitFor(() => expect(watch).toHaveBeenCalledTimes(2));
    expect(abrir.mock.calls[1][0]?.aborted).toBe(false);
  });

  it('chat_button_is_enabled_and_toggles_panel', async () => {
    const { chat, user } = await setup();
    const botao = screen.getByRole('button', { name: 'Abrir chat de texto' });
    expect(botao).not.toHaveAttribute('aria-disabled');
    expect(botao).toHaveAttribute('aria-expanded', 'false');

    await user.click(botao);
    expect(screen.getByRole('region', { name: 'Chat de texto' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Fechar chat de texto' })).toHaveAttribute('aria-expanded', 'true');
    expect(chat.openId).toBe('roda-1');

    await user.keyboard('{Escape}');
    expect(screen.queryByRole('region', { name: 'Chat de texto' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Abrir chat de texto' })).toHaveFocus();
    expect(chat.openId).toBeNull();
  });

  it('Ctrl+Shift+C alterna o chat sem mexer na call', async () => {
    const { store, user } = await setup();
    await user.keyboard('{Control>}{Shift>}c{/Shift}{/Control}');
    expect(screen.getByRole('region', { name: 'Chat de texto' })).toBeInTheDocument();
    await user.keyboard('{Control>}{Shift>}c{/Shift}{/Control}');
    expect(screen.queryByRole('region', { name: 'Chat de texto' })).toBeNull();
    expect(store.status).toBe('connected');
  });

  it('mostra o selo de não lidas no botão do chat fechado', async () => {
    const { rodas } = await setup();
    rodas.setUnread('roda-1', 3);
    expect(await screen.findByRole('button', { name: 'Abrir chat de texto, 3 mensagens não lidas' })).toBeInTheDocument();
  });

  it('Esc_closes_chat_even_when_focus_is_on_the_chat_button', async () => {
    const { user } = await setup();
    const botao = screen.getByRole('button', { name: 'Abrir chat de texto' });
    await user.click(botao);
    botao.focus();
    expect(botao).toHaveFocus();
    await user.keyboard('{Escape}');
    expect(screen.queryByRole('region', { name: 'Chat de texto' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Abrir chat de texto' })).toHaveFocus();
  });

  it('Esc_inside_a_dialog_does_not_also_close_the_chat', async () => {
    const { user } = await setup();
    await user.click(screen.getByRole('button', { name: 'Abrir chat de texto' }));
    await user.click(screen.getByRole('button', { name: /Configurações/ }));
    expect(screen.getByRole('region', { name: 'Chat de texto' })).toBeInTheDocument();
    await user.keyboard('{Escape}');
    expect(screen.getByRole('region', { name: 'Chat de texto' })).toBeInTheDocument();
  });

  it('chamadas novas do dono aparecem no seletor da roda ao vivo', async () => {
    const { rodas, user } = await setup();
    rodas.rodas = [{ ...roda, calls: [...roda.calls, { id: 'call-4', rodaId: roda.id, name: 'Call 4', position: 3 }] }];
    await user.click(screen.getByRole('button', { name: 'Trocar chamada: Call 1' }));
    expect(await screen.findByRole('menuitemradio', { name: 'Call 4' })).toBeInTheDocument();
  });

  it('mostra status só quando não está conectado', async () => {
    await setup();
    expect(screen.queryByText('Reconectando…')).toBeNull();
  });
});
