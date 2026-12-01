import { fireEvent, render, screen } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
import { RodaStore } from '../lib/rodas.svelte';
import ConviteRecebido from './ConviteRecebido.svelte';

const BASE = 'https://contas.teste';

function jsonRes(body: unknown, status = 200): Response {
  return new Response(body === undefined ? null : JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

function urlOf(input: RequestInfo | URL): string {
  return typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
}

function makeRodas(fetchMock: typeof fetch): RodaStore {
  return new RodaStore(BASE, async () => 'token-teste', { fetchImpl: fetchMock });
}

describe('ConviteRecebido', () => {
  it('ao aceitar um convite comum, entra direto na roda', async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = urlOf(input);
      if (url === `${BASE}/invites/abc123`) return jsonRes({ rodaName: 'Roda dos Amigos', memberCount: 3 });
      if (url === `${BASE}/invites/abc123/redeem`) return jsonRes({ id: 'r1', name: 'Roda dos Amigos', calls: [] });
      return jsonRes({ error: 'inesperado' }, 500);
    });
    const rodas = makeRodas(fetchMock);
    const ondone = vi.fn();
    render(ConviteRecebido, { rodas, code: 'abc123', ondone });

    await fireEvent.click(await screen.findByRole('button', { name: 'Entrar' }));

    await vi.waitFor(() => expect(ondone).toHaveBeenCalledWith(true));
  });

  it('se já é membro (409 no redeem), mostra um aviso distinto antes de entrar', async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = urlOf(input);
      if (url === `${BASE}/invites/abc123`) return jsonRes({ rodaName: 'Roda dos Amigos', memberCount: 3 });
      if (url === `${BASE}/invites/abc123/redeem`) return jsonRes({ error: 'Você já é membro dessa roda.' }, 409);
      return jsonRes({ error: 'inesperado' }, 500);
    });
    const rodas = makeRodas(fetchMock);
    const ondone = vi.fn();
    render(ConviteRecebido, { rodas, code: 'abc123', ondone });

    await fireEvent.click(await screen.findByRole('button', { name: 'Entrar' }));

    const aviso = await screen.findByRole('status');
    expect(aviso).toHaveTextContent('Você já faz parte da roda Roda dos Amigos.');
    expect(ondone).not.toHaveBeenCalled();

    await fireEvent.click(screen.getByRole('button', { name: 'Continuar' }));
    expect(ondone).toHaveBeenCalledWith(true);
  });
});
