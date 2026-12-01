import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { criarAuth, criarCall, criarPresenca } from '../test/fabrica';
import ChamadasMenu from './ChamadasMenu.svelte';

const calls = [criarCall('c1', 'Geral'), criarCall('c2', 'Jogos', 1)];
const presence = [criarPresenca('c1', [{ id: 'u-1', nome: 'Bia', key: 'k1' }, { id: 'u-2', nome: 'Caio' }]), criarPresenca('c2', [])];
beforeEach(() => {
  Object.defineProperties(HTMLElement.prototype, {
    showPopover: { configurable: true, value() {} },
    hidePopover: { configurable: true, value() {} },
  });
});

function montar(over: Record<string, unknown> = {}) {
  const props = { auth: criarAuth(), calls, presence, onescolher: vi.fn(), onfechar: vi.fn(), ...over };
  const r = render(ChamadasMenu, props as never);
  return { ...r, props };
}

describe('ChamadasMenu', () => {
  it('lista as calls com contagem e vazia', () => {
    montar();
    expect(screen.getAllByRole('menuitem')).toHaveLength(2);
    expect(screen.getByText('2 na call')).toBeInTheDocument();
    expect(screen.getByText('vazia')).toBeInTheDocument();
  });

  it('setas movem o foco, Enter escolhe e Esc fecha', async () => {
    const { props } = montar();
    const user = userEvent.setup();
    const itens = screen.getAllByRole('menuitem');
    expect(itens[0]).toHaveFocus();
    await user.keyboard('{ArrowDown}');
    expect(itens[1]).toHaveFocus();
    await user.keyboard('{Enter}');
    expect(props.onescolher).toHaveBeenCalledWith(expect.objectContaining({ id: 'c2' }));
    await user.keyboard('{Escape}');
    expect(props.onfechar).toHaveBeenCalled();
  });

  it('marca "Você está aqui" na call atual', () => {
    montar({ callAtualId: 'c1' });
    expect(screen.getByText(/Você está aqui/)).toBeInTheDocument();
  });

  it('photo_shown_outside_call: foto quando há avatarKey, blob caso contrário', async () => {
    montar();
    expect(await screen.findByTestId('avatar-foto')).toHaveAttribute('src', 'blob:u-1-k1');
    expect(screen.getAllByTestId('avatar-blob')).toHaveLength(1);
  });

  it('fecha sozinho quando sobra uma call', async () => {
    const { rerender, props } = montar();
    await rerender({ calls: [calls[0]] } as never);
    expect(props.onfechar).toHaveBeenCalled();
  });
});
