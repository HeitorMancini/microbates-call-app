import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { criarAuth, criarCall, criarPresenca, criarRoda } from '../test/fabrica';
import RodaCard from './RodaCard.svelte';

function montar(over: Record<string, unknown> = {}) {
  const props = {
    auth: criarAuth(),
    roda: criarRoda([criarCall('c1', 'Geral')]),
    presence: [criarPresenca('c1', [{ id: 'u-1', nome: 'Bia', key: 'k1' }, { id: 'u-2', nome: 'Caio' }])],
    unavailable: false,
    ontrar: vi.fn(),
    onespiar: vi.fn(),
    onchat: vi.fn(),
    ...over,
  };
  render(RodaCard, props as never);
  return props as typeof props & { ontrar: ReturnType<typeof vi.fn> };
}

describe('RodaCard', () => {
  it('com uma call, clicar entra direto e Enter também', async () => {
    const p = montar();
    const user = userEvent.setup();
    const cartao = screen.getByRole('button', { name: /^Roda Teste/ });
    await user.click(cartao);
    expect(p.ontrar).toHaveBeenCalledWith(expect.objectContaining({ id: 'c1' }));
    cartao.focus();
    await user.keyboard('{Enter}');
    expect(p.ontrar).toHaveBeenCalledTimes(2);
  });

  it('com duas calls, abre o menu em vez de entrar', async () => {
    const p = montar({
      roda: criarRoda([criarCall('c1', 'Geral'), criarCall('c2', 'Jogos', 1)]),
      presence: [criarPresenca('c1', [{ id: 'u-1', nome: 'Bia' }]), criarPresenca('c2', [])],
    });
    const user = userEvent.setup();
    await user.click(screen.getByRole('button', { name: /^Roda Teste/ }));
    expect(p.ontrar).not.toHaveBeenCalled();
    expect(screen.getByRole('menu')).toBeInTheDocument();
  });

  it('olho e balão chamam seus handlers sem entrar nem abrir menu', async () => {
    const p = montar({ roda: criarRoda([criarCall('c1', 'Geral'), criarCall('c2', 'Jogos', 1)]) });
    const user = userEvent.setup();
    await user.click(screen.getByRole('button', { name: 'Espiar roda Roda Teste' }));
    await user.click(screen.getByRole('button', { name: 'Abrir chat da roda Roda Teste' }));
    expect(p.onespiar).toHaveBeenCalledTimes(1);
    expect(p.onchat).toHaveBeenCalledTimes(1);
    expect(p.ontrar).not.toHaveBeenCalled();
    expect(screen.queryByRole('menu')).toBeNull();
  });

  it('status distingue "2 na call", "vazia" e "indisponível"', () => {
    montar();
    expect(screen.getByText('2 na call')).toBeInTheDocument();
  });

  it('mostra "vazia" sem ninguém', () => {
    montar({ presence: [criarPresenca('c1', [])] });
    expect(screen.getByText('Ninguém na call')).toBeInTheDocument();
  });

  it('mostra "indisponível" quando a presença falha', () => {
    montar({ unavailable: true, presence: undefined });
    expect(screen.getByText('Presença indisponível')).toBeInTheDocument();
  });

  it('distingue presença carregando de uma call vazia', () => {
    montar({ presence: undefined });
    expect(screen.getByText('Carregando presença…')).toBeInTheDocument();
    expect(screen.queryByText('Ninguém na call')).toBeNull();
  });

  it('zero calls desabilita o principal sem bloquear espiar e chat', async () => {
    const p = montar({ roda: criarRoda([]) });
    const principal = screen.getByRole('button', { name: /^Roda Teste/ });
    expect(principal).toBeDisabled();
    await userEvent.setup().click(principal);
    expect(p.ontrar).not.toHaveBeenCalled();
    expect(screen.getByRole('button', { name: 'Espiar roda Roda Teste' })).toBeEnabled();
  });

  it('photo_shown_outside_call: foto de quem está na call aparece no cartão', async () => {
    montar();
    expect(await screen.findByTestId('avatar-foto')).toHaveAttribute('src', 'blob:u-1-k1');
    expect(screen.getAllByTestId('avatar-blob').length).toBeGreaterThan(0);
  });
});
