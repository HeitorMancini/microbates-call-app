import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { criarCall } from '../test/fabrica';
import SeletorSala from './SeletorSala.svelte';

const calls = [criarCall('c1', 'Call 1', 0), criarCall('c2', 'Call 2', 1), criarCall('c3', 'Call 3', 2)];
const base = { calls, atual: 'Call 1', atualId: 'c1', ocupado: false, onescolher: () => {} };

describe('SeletorSala', () => {
  it('SeletorSala_lists_calls_of_current_roda_and_switches_keeping_chat_open', async () => {
    const user = userEvent.setup();
    const onescolher = vi.fn();
    render(SeletorSala, { ...base, onescolher });
    const botao = screen.getByRole('button', { name: 'Trocar chamada: Call 1' });
    expect(botao).toHaveAttribute('aria-haspopup', 'menu');
    expect(botao).toHaveAttribute('aria-expanded', 'false');

    await user.click(botao);
    expect(botao).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByRole('menuitemradio', { name: 'Call 1' })).toHaveAttribute('aria-checked', 'true');
    expect(screen.getByRole('menuitemradio', { name: 'Call 2' })).toHaveAttribute('aria-checked', 'false');
    expect(screen.getByRole('menuitemradio', { name: 'Call 3' })).toHaveAttribute('aria-checked', 'false');

    await user.click(screen.getByRole('menuitemradio', { name: 'Call 2' }));
    expect(onescolher).toHaveBeenCalledWith(calls[1]);
    expect(screen.queryByRole('menu')).toBeNull();
    expect(botao).toHaveFocus();
  });

  it('Escape fecha e devolve o foco ao botão', async () => {
    const user = userEvent.setup();
    render(SeletorSala, base);
    const botao = screen.getByRole('button', { name: 'Trocar chamada: Call 1' });
    await user.click(botao);
    expect(screen.getByRole('menu')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    expect(screen.queryByRole('menu')).toBeNull();
    expect(botao).toHaveFocus();
  });

  it('ocupado marca aria-disabled e ignora clique/teclado em vez de usar disabled (que tiraria o foco)', async () => {
    const user = userEvent.setup();
    const onescolher = vi.fn();
    render(SeletorSala, { ...base, ocupado: true, onescolher });
    const botao = screen.getByRole('button', { name: 'Trocar chamada: Call 1' });
    expect(botao).not.toBeDisabled();
    expect(botao).toHaveAttribute('aria-disabled', 'true');

    await user.click(botao);
    expect(screen.queryByRole('menu')).toBeNull();
    expect(onescolher).not.toHaveBeenCalled();
  });

  it('owner_sees_add_call_and_member_does_not', async () => {
    const user = userEvent.setup();
    const onadicionar = vi.fn().mockResolvedValue(true);
    const dono = render(SeletorSala, { ...base, podeGerenciar: true, onadicionar });
    await user.click(screen.getByRole('button', { name: 'Trocar chamada: Call 1' }));
    await user.click(screen.getByRole('menuitem', { name: /Adicionar call/ }));
    await user.type(screen.getByLabelText('Nome da nova call'), 'Estudo');
    await user.click(screen.getByRole('button', { name: 'Adicionar' }));
    expect(onadicionar).toHaveBeenCalledWith('Estudo');
    dono.unmount();

    render(SeletorSala, { ...base, podeGerenciar: false });
    await user.click(screen.getByRole('button', { name: 'Trocar chamada: Call 1' }));
    expect(screen.queryByRole('menuitem', { name: /Adicionar call/ })).toBeNull();
    expect(screen.queryByRole('menuitem', { name: /Remover/ })).toBeNull();
  });

  it('add_call_input_gets_focus_and_form_is_outside_the_menu_role', async () => {
    const user = userEvent.setup();
    render(SeletorSala, { ...base, podeGerenciar: true, onadicionar: vi.fn() });
    await user.click(screen.getByRole('button', { name: 'Trocar chamada: Call 1' }));
    await user.click(screen.getByRole('menuitem', { name: /Adicionar call/ }));
    const campo = screen.getByLabelText('Nome da nova call');
    expect(campo).toHaveFocus();
    expect(screen.getByRole('menu')).not.toContainElement(campo);
  });

  it('remover pede confirmação antes de chamar onremover', async () => {
    const user = userEvent.setup();
    const onremover = vi.fn();
    render(SeletorSala, { ...base, podeGerenciar: true, onremover });
    await user.click(screen.getByRole('button', { name: 'Trocar chamada: Call 1' }));
    await user.click(screen.getByRole('menuitem', { name: 'Remover Call 2' }));
    expect(onremover).not.toHaveBeenCalled();
    await user.click(screen.getByRole('menuitem', { name: 'Confirmar remoção de Call 2' }));
    expect(onremover).toHaveBeenCalledWith(calls[1]);
  });

  it('remove_hidden_for_last_call', async () => {
    const user = userEvent.setup();
    render(SeletorSala, { ...base, calls: [calls[0]], podeGerenciar: true, onremover: vi.fn() });
    await user.click(screen.getByRole('button', { name: 'Trocar chamada: Call 1' }));
    expect(screen.queryByRole('menuitem', { name: /Remover/ })).toBeNull();
    expect(screen.getByRole('menuitem', { name: /Adicionar call/ })).toBeInTheDocument();
  });
});
