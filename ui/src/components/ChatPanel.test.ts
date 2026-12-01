import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { RodaStore } from '../lib/rodas.svelte';
import type { ChatMessage } from '../lib/types';
import { criarCall, criarChat, criarRoda, jsonRes } from '../test/fabrica';
import ChatPanel from './ChatPanel.svelte';

const msg = (id: string, content: string, extra: Partial<ChatMessage> = {}): ChatMessage => ({
  id,
  rodaId: 'roda-1',
  senderId: 'u-9',
  senderName: 'Bia',
  content,
  createdAt: `2026-01-01T10:00:${id.padStart(2, '0')}Z`,
  editedAt: null,
  ...extra,
});

function montar(historico: ChatMessage[] = [], onPost?: (corpo: unknown) => Response) {
  const fetchImpl = vi.fn(async (url: RequestInfo | URL, init?: RequestInit) => {
    if (init?.method === 'POST' && String(url).endsWith('/messages')) {
      const corpo = JSON.parse(String(init.body));
      return onPost ? onPost(corpo) : jsonRes(msg('50', corpo.content, { senderId: 'u-eu', senderName: 'Ana' }));
    }
    if (init?.method === 'POST') return jsonRes({});
    return jsonRes([...historico].reverse());
  });
  const rodas = new RodaStore('wss://contas.teste', () => Promise.resolve('tok'), {
    fetchImpl: fetchImpl as unknown as typeof fetch,
  });
  rodas.rodas = [criarRoda([criarCall('c1', 'Geral')])];
  const chat = criarChat(rodas, fetchImpl as unknown as typeof fetch);
  const onclose = vi.fn();
  render(ChatPanel, { chat, rodaId: 'roda-1', onclose });
  void chat.load('roda-1');
  return { chat, fetchImpl, onclose, user: userEvent.setup() };
}

describe('ChatPanel', () => {
  it('renders_html_as_text', async () => {
    montar([msg('1', '<img src=x onerror=alert(1)> <b>oi</b>')]);
    expect(await screen.findByText('<img src=x onerror=alert(1)> <b>oi</b>')).toBeInTheDocument();
    expect(document.querySelector('.texto img, .texto b')).toBeNull();
  });

  it('é um log com aria-live polite e mostra minhas mensagens sem nome e as dos outros com nome', async () => {
    montar([msg('1', 'oi'), msg('2', 'olá', { senderId: 'u-eu', senderName: 'Ana' })]);
    const log = await screen.findByRole('log');
    expect(log).toHaveAttribute('aria-live', 'polite');
    expect(await screen.findByText('Bia')).toBeInTheDocument();
    expect(screen.queryByText('Ana')).toBeNull();
  });

  it('Enter envia e Shift+Enter insere quebra de linha', async () => {
    const { fetchImpl, user } = montar();
    const campo = screen.getByLabelText('Mensagem');
    await user.type(campo, 'linha 1{Shift>}{Enter}{/Shift}linha 2');
    expect(campo).toHaveValue('linha 1\nlinha 2');
    expect(fetchImpl.mock.calls.filter(([, i]) => i?.method === 'POST')).toHaveLength(0);

    await user.keyboard('{Enter}');
    await vi.waitFor(() => expect(fetchImpl.mock.calls.filter(([, i]) => i?.method === 'POST')).not.toHaveLength(0));
    expect(JSON.parse(String(fetchImpl.mock.calls.find(([, i]) => i?.method === 'POST')![1]!.body))).toEqual({
      content: 'linha 1\nlinha 2',
    });
    expect(campo).toHaveValue('');
  });

  it('não envia texto vazio nem só espaços', async () => {
    const { user } = montar();
    const enviar = screen.getByRole('button', { name: 'Enviar' });
    expect(enviar).toBeDisabled();
    await user.type(screen.getByLabelText('Mensagem'), '   ');
    expect(enviar).toBeDisabled();
  });

  it('contador aparece a partir de 3800 e bloqueia acima de 4000', async () => {
    const { user } = montar();
    const campo = screen.getByLabelText('Mensagem');
    await user.click(campo);
    await user.paste('a'.repeat(3799));
    expect(screen.queryByText(/\/4000/)).toBeNull();
    await user.paste('a');
    expect(screen.getByText('3800/4000')).toBeInTheDocument();
    await user.paste('a'.repeat(201));
    expect(screen.getByText('4001/4000')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Enviar' })).toBeDisabled();
  });

  it('mensagem falha mostra "tentar de novo" e reenvia', async () => {
    let falhar = true;
    const { user } = montar([], (corpo) =>
      falhar
        ? jsonRes({ error: 'x' }, 500)
        : jsonRes(msg('51', (corpo as { content: string }).content, { senderId: 'u-eu' })),
    );
    await user.type(screen.getByLabelText('Mensagem'), 'oi{Enter}');
    const tentar = await screen.findByRole('button', { name: 'Falhou · tentar de novo' });
    falhar = false;
    await user.click(tentar);
    await vi.waitFor(() => expect(screen.queryByRole('button', { name: 'Falhou · tentar de novo' })).toBeNull());
    expect(screen.getAllByText('oi')).toHaveLength(1);
  });

  it('Esc dentro do painel chama onclose', async () => {
    const { onclose, user } = montar();
    await user.click(screen.getByLabelText('Mensagem'));
    await user.keyboard('{Escape}');
    expect(onclose).toHaveBeenCalledOnce();
  });

  it('erro ao carregar mostra "Chat indisponível" com nova tentativa', async () => {
    const fetchImpl = vi.fn(async () => jsonRes({ error: 'x' }, 500));
    const rodas = new RodaStore('wss://contas.teste', () => Promise.resolve('tok'), {
      fetchImpl: fetchImpl as unknown as typeof fetch,
    });
    rodas.rodas = [criarRoda([criarCall('c1', 'Geral')])];
    const chat = criarChat(rodas, fetchImpl as unknown as typeof fetch);
    render(ChatPanel, { chat, rodaId: 'roda-1' });
    await chat.load('roda-1');
    expect(await screen.findByText('Chat indisponível')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Tentar de novo' })).toBeInTheDocument();
  });
});
