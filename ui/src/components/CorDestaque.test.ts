import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { criarAuth } from '../test/fabrica';
import { aplicarDestaque } from '../lib/tema';
import CorDestaque from './CorDestaque.svelte';

afterEach(() => aplicarDestaque(null));
const cor = () => document.documentElement.style.getPropertyValue('--color-valvula');

function montar() {
  const auth = criarAuth({ accentColor: '#ffb547' });
  const salvar = vi.spyOn(auth, 'updateProfile').mockImplementation(async (patch) => {
    auth.user = { ...auth.user!, ...patch };
    return true;
  });
  return { auth, salvar, ...render(CorDestaque, { auth }) };
}

describe('CorDestaque', () => {
  it('preset e automático persistem no perfil', async () => {
    const { salvar } = montar();
    await fireEvent.click(screen.getByRole('button', { name: 'Azul' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Azul' })).toHaveAttribute('aria-pressed', 'true'));
    expect(salvar).toHaveBeenLastCalledWith({ accentColor: '#6fa8ff' });
    await fireEvent.click(screen.getByRole('button', { name: 'Cor do blob' }));
    expect(salvar).toHaveBeenLastCalledWith({ accentColor: null });
  });

  it('input pré-visualiza sem PATCH e change confirma uma seleção', async () => {
    const { salvar } = montar();
    const entrada = screen.getByLabelText('Cor personalizada');
    await fireEvent.input(entrada, { target: { value: '#000000' } });
    await fireEvent.input(entrada, { target: { value: '#123456' } });
    expect(cor()).toBe('#123456');
    expect(screen.getByLabelText('Cor selecionada')).toHaveTextContent('#123456');
    expect(salvar).not.toHaveBeenCalled();
    await fireEvent.change(entrada, { target: { value: '#123456' } });
    expect(salvar).toHaveBeenCalledTimes(1);
    expect(salvar).toHaveBeenLastCalledWith({ accentColor: '#123456' });
  });

  it('erro restaura a cor confirmada e permite tentar novamente', async () => {
    const { auth, salvar } = montar();
    salvar.mockImplementationOnce(async () => { auth.error = 'Sem conexão.'; return false; });
    await fireEvent.change(screen.getByLabelText('Cor personalizada'), { target: { value: '#000000' } });
    expect(await screen.findByRole('alert')).toHaveTextContent('Sem conexão.');
    expect(cor()).toBe('#FFB547');
    expect(screen.getByLabelText('Cor selecionada')).toHaveTextContent('#FFB547');
    await fireEvent.click(screen.getByRole('button', { name: 'Azul' }));
    await waitFor(() => expect(cor()).toBe('#6FA8FF'));
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('não dispara gravações concorrentes', async () => {
    const { salvar } = montar();
    let liberar!: (ok: boolean) => void;
    salvar.mockReturnValueOnce(new Promise((resolve) => { liberar = resolve; }));
    await fireEvent.click(screen.getByRole('button', { name: 'Azul' }));
    expect(screen.getByLabelText('Cor personalizada')).toBeDisabled();
    await fireEvent.click(screen.getByRole('button', { name: 'Rosa' }));
    expect(salvar).toHaveBeenCalledTimes(1);
    liberar(false);
    await waitFor(() => expect(screen.getByLabelText('Cor personalizada')).toBeEnabled());
  });

  it('fechar descarta o rascunho e uma resposta tardia não reintroduz a conta antiga', async () => {
    const { auth, salvar, unmount } = montar();
    await fireEvent.input(screen.getByLabelText('Cor personalizada'), { target: { value: '#000000' } });
    unmount();
    expect(cor()).toBe('#FFB547');
    const segunda = render(CorDestaque, { auth });
    let liberar!: (ok: boolean) => void;
    salvar.mockReturnValueOnce(new Promise((resolve) => { liberar = resolve; }));
    await fireEvent.click(screen.getByRole('button', { name: 'Azul' }));
    auth.user = null;
    auth.status = 'signedOut';
    await tick();
    segunda.unmount();
    liberar(true);
    await tick();
    expect(cor()).toBe('#6a6a72');
  });
});
