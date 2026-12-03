import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createMockBackend } from '../lib/mock';
import { PreferenciasInterface } from '../lib/preferencias-interface.svelte';
import { RoomStore } from '../lib/room.svelte';
import { criarAuth, criarCall, criarRoda } from '../test/fabrica';
import DialogoConfiguracoes from './DialogoConfiguracoes.svelte';

afterEach(() => vi.useRealTimers());

function montar(role: 'owner' | 'member' = 'owner') {
  const store = new RoomStore(createMockBackend({ latencyMs: 0, frames: false, autoSpeak: false }));
  const props = {
    auth: criarAuth(), preferencias: new PreferenciasInterface(null), store, open: true,
    roda: criarRoda([criarCall('c1', 'Geral')], { role }),
    onconvidar: vi.fn(), onexcluir: vi.fn(), onsair: vi.fn(), erro: 'Falha ao atualizar a roda.',
  };
  return { ...render(DialogoConfiguracoes, props), ...props };
}

describe('DialogoConfiguracoes', () => {
  it('aparência, áudio, versão e Pronto coexistem', async () => {
    montar();
    expect(screen.getByRole('radio', { name: /^Compacta/ })).toBeInTheDocument();
    expect(screen.getByLabelText('Cor personalizada')).toBeInTheDocument();
    expect(screen.getByLabelText('Microfone')).toBeInTheDocument();
    expect(screen.getByLabelText('Saída de áudio')).toBeInTheDocument();
    expect(screen.getByRole('checkbox', { name: 'Supressão de ruído' })).toBeInTheDocument();
    expect(screen.getByRole('slider', { name: /Sensibilidade/ })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Verificar atualizações' })).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Pronto' }));
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('indica que o pacote MSIX é atualizado pela Microsoft Store', async () => {
    const { store } = montar();
    store.update = { status: 'managedByStore' };

    expect(await screen.findByText('Atualizações pela Microsoft Store.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Verificar atualizações' })).toBeNull();
  });

  it('dono ainda confirma exclusão, pode convidar e vê erro', async () => {
    const h = montar();
    await fireEvent.click(screen.getByRole('button', { name: 'Convidar' }));
    expect(h.onconvidar).toHaveBeenCalledOnce();
    await fireEvent.click(screen.getByRole('button', { name: 'Excluir roda' }));
    expect(h.onexcluir).not.toHaveBeenCalled();
    expect(screen.getByRole('alert')).toHaveTextContent(h.erro);
    await fireEvent.click(screen.getByRole('button', { name: 'Confirmar: excluir para todos' }));
    expect(h.onexcluir).toHaveBeenCalledOnce();
    expect(h.onsair).not.toHaveBeenCalled();
  });

  it('membro confirma saída sem receber exclusão', async () => {
    const h = montar('member');
    expect(screen.queryByRole('button', { name: 'Excluir roda' })).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Sair da roda' }));
    expect(h.onsair).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole('button', { name: 'Confirmar: sair da roda' }));
    expect(h.onsair).toHaveBeenCalledOnce();
    expect(h.onexcluir).not.toHaveBeenCalled();
  });

  it('web preserva microfone e aparência sem consultar medidor ou opções desktop', async () => {
    vi.useFakeTimers();
    const backend = {
      ...createMockBackend({ latencyMs: 0, frames: false, autoSpeak: false }),
      kind: 'web' as const,
      getMicLevel: vi.fn(async () => -30),
      listAudioDevices: vi.fn(async () => ({ inputs: [{ id: 'm', name: 'Microfone web' }], outputs: [] })),
    };
    render(DialogoConfiguracoes, { auth: criarAuth(), store: new RoomStore(backend), open: true });
    await vi.advanceTimersByTimeAsync(200);
    expect(screen.getByRole('radio', { name: /^Compacta/ })).toBeInTheDocument();
    expect(screen.getByLabelText('Microfone')).toBeEnabled();
    expect(screen.queryByLabelText('Saída de áudio')).toBeNull();
    expect(screen.queryByRole('slider')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Verificar atualizações' })).toBeNull();
    expect(backend.getMicLevel).not.toHaveBeenCalled();
    await waitFor(() => expect(screen.getByText('Microfone web')).toBeInTheDocument());
  });
});
