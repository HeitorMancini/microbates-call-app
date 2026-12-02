import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
import { RodaStore } from '../lib/rodas.svelte';
import EntrarConvite from './EntrarConvite.svelte';

describe('EntrarConvite', () => {
  it.each(['codigo-curto', 'https://chat.exemplo/#/convite/codigo'])('envia %s ao store real', async (valor) => {
    const rodas = new RodaStore('wss://contas.teste', async () => 'token', { fetchImpl: vi.fn() });
    const redeem = vi.spyOn(rodas, 'redeemLink').mockResolvedValue(true);
    render(EntrarConvite, { rodas });
    expect(screen.getByRole('button')).toBeDisabled();
    await fireEvent.input(screen.getByRole('textbox'), { target: { value: valor } });
    await fireEvent.click(screen.getByRole('button'));
    expect(redeem).toHaveBeenCalledWith(valor);
    expect(await screen.findByRole('status')).toHaveTextContent('Você entrou na roda!');
    expect(screen.getByRole('textbox')).toHaveValue('');
  });

  it('não envia vazio nem duplica requisição pendente', async () => {
    const rodas = new RodaStore('wss://contas.teste', async () => 'token', { fetchImpl: vi.fn() });
    let liberar!: (ok: boolean) => void;
    const redeem = vi.spyOn(rodas, 'redeemLink').mockReturnValue(new Promise((resolve) => { liberar = resolve; }));
    render(EntrarConvite, { rodas });
    const form = screen.getByRole('textbox').closest('form')!;
    await fireEvent.submit(form);
    expect(redeem).not.toHaveBeenCalled();
    await fireEvent.input(screen.getByRole('textbox'), { target: { value: 'codigo' } });
    await fireEvent.submit(form);
    await fireEvent.submit(form);
    expect(redeem).toHaveBeenCalledTimes(1);
    liberar(false);
    await waitFor(() => expect(screen.getByRole('button')).toBeEnabled());
  });
});
