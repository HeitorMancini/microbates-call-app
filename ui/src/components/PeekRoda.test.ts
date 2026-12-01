import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { createMockBackend } from '../lib/mock';
import { RoomStore } from '../lib/room.svelte';
import type { PresenceStore, RodaStore } from '../lib/rodas.svelte';
import { criarAuth, criarCall, criarPresenca, criarRoda } from '../test/fabrica';
import PeekRoda from './PeekRoda.svelte';

function montar(over: { unavailable?: boolean } = {}) {
  const roda = criarRoda([criarCall('c1', 'Geral'), criarCall('c2', 'Jogos', 1)]);
  const parar = vi.fn();
  const watchRoda = vi.fn(() => parar);
  const presence = {
    byRoda: {
      [roda.id]: [criarPresenca('c1', [{ id: 'u-1', nome: 'Bia', key: 'k1' }, { id: 'u-2', nome: 'Caio' }]), criarPresenca('c2', [])],
    },
    unavailable: new Set(over.unavailable ? [roda.id] : []),
    watchRoda,
  } as unknown as PresenceStore;
  const rodas = { rodas: [roda] } as unknown as RodaStore;
  const props = { auth: criarAuth(), roda, rodas, presence, onclose: vi.fn(), onentrar: vi.fn() };
  const r = render(PeekRoda, props);
  return { ...r, props, watchRoda, parar };
}

describe('PeekRoda', () => {
  it('mostra todas as calls e quem está em cada uma, sem áudio', async () => {
    montar();
    expect(screen.getByText(/sem áudio/i)).toBeInTheDocument();
    expect(screen.getByRole('region', { name: 'Geral' })).toBeInTheDocument();
    expect(screen.getByRole('region', { name: 'Jogos' })).toBeInTheDocument();
    expect(screen.getByRole('list', { name: 'Pessoas em Geral' }).children).toHaveLength(2);
    expect(await screen.findByTestId('avatar-foto')).toHaveAttribute('src', 'blob:u-1-k1');
  });

  it('peek_never_requests_token_or_joins: só observa e fecha o polling ao sair', async () => {
    const token = vi.fn().mockResolvedValue('tok');
    const store = new RoomStore(createMockBackend({ latencyMs: 0 }), token);
    const join = vi.spyOn(store, 'join');
    const { props, watchRoda, parar, unmount } = montar();
    expect(watchRoda).toHaveBeenCalledWith('roda-1');
    expect(join).not.toHaveBeenCalled();
    expect(token).not.toHaveBeenCalled();
    expect(props.onentrar).not.toHaveBeenCalled();
    unmount();
    expect(parar).toHaveBeenCalled();
  });

  it('"Entrar em <call>" chama onentrar com a call', async () => {
    const { props } = montar();
    await userEvent.setup().click(screen.getByRole('button', { name: 'Entrar em Jogos' }));
    expect(props.onentrar).toHaveBeenCalledWith(expect.objectContaining({ id: 'c2' }));
  });

  it('Esc fecha e para o polling', async () => {
    const { props, parar } = montar();
    await userEvent.setup().keyboard('{Escape}');
    expect(props.onclose).toHaveBeenCalledTimes(1);
    expect(parar).toHaveBeenCalled();
  });

  it('avisa quando a presença está indisponível', () => {
    montar({ unavailable: true });
    expect(screen.getByRole('status')).toHaveTextContent(/indisponível/i);
  });
});
