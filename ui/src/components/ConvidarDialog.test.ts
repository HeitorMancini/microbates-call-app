import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { RodaStore } from '../lib/rodas.svelte';
import { criarCall, criarRoda, jsonRes } from '../test/fabrica';
import ConvidarDialog from './ConvidarDialog.svelte';

afterEach(() => vi.restoreAllMocks());

const link = { code: 'abc123', link: 'https://micro.test/#/convite/abc123', expiresAt: '2026-12-31T12:00:00Z' };

function montar(rota: (url: string, init?: RequestInit) => Response) {
  const fetchImpl = vi.fn(async (url: RequestInfo | URL, init?: RequestInit) => rota(String(url), init));
  const rodas = new RodaStore('wss://contas.teste', () => Promise.resolve('tok'), {
    fetchImpl: fetchImpl as unknown as typeof fetch,
  });
  const roda = criarRoda([criarCall('c1', 'Geral')]);
  render(ConvidarDialog, { roda, rodas, open: true });
  return { fetchImpl, user: userEvent.setup() };
}

describe('ConvidarDialog', () => {
  it('convida por nome de usuário e mostra o erro do servidor', async () => {
    let status = 404;
    const { fetchImpl, user } = montar(() =>
      status === 404 ? jsonRes({ error: 'user not found' }, 404) : jsonRes({}, 201),
    );
    await user.type(await screen.findByLabelText('Nome de usuário'), 'zeca');
    await user.click(screen.getByRole('button', { name: 'Convidar' }));
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    const [url, init] = fetchImpl.mock.calls[0];
    expect(String(url)).toContain('/rodas/roda-1/invitations');
    expect(JSON.parse(String(init!.body))).toEqual({ username: 'zeca' });

    status = 201;
    await user.click(screen.getByRole('button', { name: 'Convidar' }));
    expect(await screen.findByText('Convite enviado para zeca.')).toBeInTheDocument();
  });

  it('gera o link, copia para a área de transferência e revoga', async () => {
    const { fetchImpl, user } = montar((url, init) =>
      init?.method === 'DELETE' ? new Response(null, { status: 204 }) : url.endsWith('/invites') ? jsonRes(link, 201) : jsonRes({}),
    );
    const escrever = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText: escrever }, configurable: true });
    await user.click(await screen.findByRole('button', { name: 'Gerar link' }));
    expect(await screen.findByLabelText('Link de convite')).toHaveValue(link.link);

    await user.click(screen.getByRole('button', { name: 'Copiar' }));
    expect(escrever).toHaveBeenCalledWith(link.link);
    expect(await screen.findByText('Link copiado.')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Revogar link' }));
    await vi.waitFor(() => expect(screen.queryByLabelText('Link de convite')).toBeNull());
    expect(fetchImpl.mock.calls.some(([u, i]) => String(u).endsWith('/invites/abc123') && i?.method === 'DELETE')).toBe(
      true,
    );
  });
});
