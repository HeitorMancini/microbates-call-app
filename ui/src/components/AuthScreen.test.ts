import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { AuthStore } from '../lib/auth.svelte';
import AuthScreen from './AuthScreen.svelte';

vi.mock('svelte/motion', () => ({ prefersReducedMotion: { current: true } }));

const BASE = 'https://contas.teste';

class ResizeObserverFalso {
  observe() {}
  unobserve() {}
  disconnect() {}
}
vi.stubGlobal('ResizeObserver', ResizeObserverFalso);

function jsonRes(body: unknown, status = 200): Response {
  return new Response(body === undefined ? null : JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

function urlOf(input: RequestInfo | URL): string {
  return typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
}

beforeEach(() => {
  localStorage.clear();
});

describe('AuthScreen', () => {
  it('não tem campo de senha da sala nem de servidor (login só por conta)', () => {
    const auth = new AuthStore('wss://contas.teste', vi.fn());
    render(AuthScreen, { auth });
    expect(screen.queryByLabelText(/senha da sala|servidor/i)).toBeNull();
  });

  it('alterna entre entrar e criar conta, mostrando/escondendo o campo de usuário', async () => {
    const auth = new AuthStore('wss://contas.teste', vi.fn());
    render(AuthScreen, { auth });

    expect(screen.queryByLabelText('Nome de usuário')).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'criar uma conta' }));
    expect(screen.getByLabelText('Nome de usuário')).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('button', { name: 'já tenho uma conta' }));
    await waitFor(() => expect(screen.queryByLabelText('Nome de usuário')).toBeNull());
  });

  it('cadastro exige nome de usuário', async () => {
    const auth = new AuthStore('wss://contas.teste', vi.fn());
    render(AuthScreen, { auth });

    await fireEvent.click(screen.getByRole('button', { name: 'criar uma conta' }));
    await fireEvent.input(screen.getByLabelText('E-mail'), { target: { value: 'ana@exemplo.com' } });
    await fireEvent.input(screen.getByLabelText('Senha'), { target: { value: '12345678' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Criar conta' }));

    const username = screen.getByLabelText('Nome de usuário');
    expect(username).toHaveAttribute('aria-invalid', 'true');
    expect(username).toHaveFocus();
  });

  it('mostra o erro da API num role=alert', async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      if (urlOf(input) === `${BASE}/auth/login`) return jsonRes({ error: 'E-mail ou senha incorretos.' }, 401);
      return jsonRes({ error: 'inesperado' }, 500);
    });
    const auth = new AuthStore('wss://contas.teste', fetchMock);
    render(AuthScreen, { auth });

    await fireEvent.input(screen.getByLabelText('E-mail'), { target: { value: 'ana@exemplo.com' } });
    await fireEvent.input(screen.getByLabelText('Senha'), { target: { value: 'errada123' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Entrar' }));

    const alerta = await screen.findByRole('alert');
    expect(alerta).toHaveTextContent('E-mail ou senha incorretos.');
  });

  it('fechar_limpa_codigo_senha_e_token', async () => {
    let resolve!: (response:Response)=>void;
    const fetcher = vi.fn<typeof fetch>(()=>new Promise<Response>((done)=>{resolve=done;}));
    const auth = new AuthStore('wss://contas.teste',fetcher);
    render(AuthScreen,{auth});
    await fireEvent.click(screen.getByRole('button',{name:'criar uma conta'}));
    await fireEvent.input(screen.getByLabelText('Nome de usuário'),{target:{value:'ana'}});
    await fireEvent.input(screen.getByLabelText('E-mail'),{target:{value:'ana@example.test'}});
    await fireEvent.input(screen.getByLabelText('Senha'),{target:{value:'goodpass1'}});
    await fireEvent.click(screen.getByRole('button',{name:'Criar conta'}));
    expect(await screen.findByRole('dialog')).toBeVisible();
    await fireEvent.click(screen.getByRole('button',{name:'Fechar'}));
    expect(screen.getByLabelText('Senha')).toHaveValue('');
    await fireEvent.input(screen.getByLabelText('Senha'),{target:{value:'new-password'}});
    resolve(jsonRes({
      status:'verification_required',verificationId:'pending-1',verificationToken:'private-proof',generation:1,
      codeLength:6,expiresAt:new Date(Date.now()+600_000).toISOString(),
      resendAvailableAt:new Date(Date.now()+60_000).toISOString(),delivery:'sent',
    },202));
    await waitFor(()=>expect(auth.busy).toBe(false));
    expect(auth.pendingRegistration).toBeNull();
    expect(screen.getByLabelText('Senha')).toHaveValue('new-password');
    expect(localStorage.getItem('sheeshcord:conta')).toBeNull();
  });
});
