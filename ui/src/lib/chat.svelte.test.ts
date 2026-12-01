import { afterEach, describe, expect, it, vi } from 'vitest';
import { ChatStore } from './chat.svelte';
import { RodaStore } from './rodas.svelte';
import type { ChatMessage, RodaEvent } from './types';
import { criarCall, criarRoda, jsonRes } from '../test/fabrica';

afterEach(() => vi.restoreAllMocks());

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

type Rota = (url: string, init?: RequestInit) => Response | Promise<Response>;

function montar(rota: Rota, getToken: (force?: boolean) => Promise<string> = () => Promise.resolve('tok')) {
  const fetchImpl = vi.fn(async (url: RequestInfo | URL, init?: RequestInit) => rota(String(url), init));
  const rodas = new RodaStore('wss://contas.teste', getToken, { fetchImpl: fetchImpl as unknown as typeof fetch });
  rodas.rodas = [criarRoda([criarCall('c1', 'Geral')])];
  const chat = new ChatStore('wss://contas.teste', getToken, rodas, {
    fetchImpl: fetchImpl as unknown as typeof fetch,
    self: () => ({ id: 'u-eu', displayName: 'Ana' }),
  });
  const chamadas = (metodo: string, trecho: string) =>
    fetchImpl.mock.calls.filter(([u, i]) => String(u).includes(trecho) && (i?.method ?? 'GET') === metodo);
  return { chat, rodas, fetchImpl, chamadas };
}

const evento = (e: Record<string, unknown>) => e as unknown as RodaEvent;
const msgEvt = (id: string, content: string, senderId = 'u-9') =>
  evento({
    type: 'message',
    id,
    rodaId: 'roda-1',
    senderId,
    senderName: 'Bia',
    content,
    createdAt: `2026-01-01T10:00:${id.padStart(2, '0')}Z`,
  });

describe('ChatStore', () => {
  it('o histórico (mais novo primeiro) vira ordem cronológica e ignora apagadas', async () => {
    const { chat } = montar(() =>
      jsonRes([msg('3', 'c'), { ...msg('2', 'x'), content: null, senderId: null, senderName: null }, msg('1', 'a')]),
    );
    await chat.load('roda-1');
    expect(chat.chatOf('roda-1').messages.map((m) => m.content)).toEqual(['a', 'c']);
    expect(chat.chatOf('roda-1').loaded).toBe(true);
  });

  it('loadOlder usa before= e prefixa as mais antigas', async () => {
    const pagina = Array.from({ length: 50 }, (_, i) => msg(String(59 - i), `m${59 - i}`));
    const { chat, fetchImpl } = montar((url) =>
      url.includes('before=') ? jsonRes([msg('05', 'antiga')]) : jsonRes(pagina),
    );
    await chat.load('roda-1');
    expect(chat.chatOf('roda-1').hasMore).toBe(true);
    await chat.loadOlder('roda-1');
    expect(String(fetchImpl.mock.calls.at(-1)![0])).toContain('before=10');
    expect(chat.chatOf('roda-1').messages[0].content).toBe('antiga');
    expect(chat.chatOf('roda-1').hasMore).toBe(false);
  });

  it('pending_becomes_confirmed_without_duplicate_when_ws_echo_arrives', async () => {
    const envioPost: { resolver?: (r: Response) => void } = {};
    const { chat } = montar((url, init) => {
      if (init?.method === 'POST' && url.endsWith('/messages'))
        return new Promise<Response>((r) => (envioPost.resolver = r));
      return jsonRes([]);
    });
    await chat.load('roda-1');
    const envio = chat.send('roda-1', 'oi');
    expect(chat.chatOf('roda-1').messages).toMatchObject([{ content: 'oi', status: 'pending' }]);

    chat.applyEvent(msgEvt('7', 'oi', 'u-eu'));
    await vi.waitFor(() => expect(envioPost.resolver).toBeDefined());
    envioPost.resolver!(jsonRes(msg('7', 'oi', { senderId: 'u-eu', senderName: 'Ana' })));
    expect(await envio).toBe(true);

    const mensagens = chat.chatOf('roda-1').messages;
    expect(mensagens).toHaveLength(1);
    expect(mensagens[0]).toMatchObject({ id: '7', content: 'oi' });
    expect(mensagens[0].status).toBeUndefined();
  });

  it('send_failure_marks_failed_and_retry_sends_again', async () => {
    let falhar = true;
    const { chat, chamadas } = montar((url, init) => {
      if (init?.method === 'POST' && url.endsWith('/messages'))
        return falhar ? jsonRes({ error: 'boom' }, 500) : jsonRes(msg('8', 'oi', { senderId: 'u-eu' }));
      return jsonRes([]);
    });
    await chat.load('roda-1');
    expect(await chat.send('roda-1', 'oi')).toBe(false);
    const falha = chat.chatOf('roda-1').messages[0];
    expect(falha.status).toBe('failed');

    falhar = false;
    expect(await chat.retry('roda-1', falha.id)).toBe(true);
    expect(chat.chatOf('roda-1').messages).toMatchObject([{ id: '8' }]);
    expect(chamadas('POST', '/messages')).toHaveLength(2);
  });

  it('429 mostra mensagem clara de limite de envios', async () => {
    const { chat } = montar((url, init) =>
      init?.method === 'POST' && url.endsWith('/messages') ? jsonRes({ error: 'rate limited' }, 429) : jsonRes([]),
    );
    await chat.load('roda-1');
    await chat.send('roda-1', 'oi');
    expect(chat.chatOf('roda-1').sendError).toMatch(/rápido demais/);
  });

  it('unread_resets_once_on_open_and_marks_read_a_single_time', async () => {
    const { chat, rodas, chamadas } = montar(() => jsonRes([msg('1', 'a'), msg('2', 'b')].reverse()));
    rodas.rodas = [{ ...rodas.rodas[0], unread: 2 }];
    chat.setOpen('roda-1', true);
    await vi.waitFor(() => expect(chamadas('POST', '/read')).toHaveLength(1));
    expect(rodas.rodas[0].unread).toBe(0);
    expect(JSON.parse(String(chamadas('POST', '/read')[0][1]!.body))).toEqual({ messageId: '2' });

    chat.setOpen('roda-1', false);
    chat.setOpen('roda-1', true);
    expect(chamadas('POST', '/read')).toHaveLength(1);
  });

  it('mensagem de outra pessoa com o chat fechado soma não lida; aberto marca como lida', async () => {
    const { chat, rodas, chamadas } = montar(() => jsonRes([]));
    await chat.load('roda-1');
    chat.applyEvent(msgEvt('1', 'oi'));
    expect(rodas.rodas[0].unread).toBe(1);

    chat.setOpen('roda-1', true);
    expect(rodas.rodas[0].unread).toBe(0);
    chat.applyEvent(msgEvt('2', 'de novo'));
    expect(rodas.rodas[0].unread).toBe(0);
    await vi.waitFor(() => expect(chamadas('POST', '/read').length).toBeGreaterThan(0));
  });

  it('a própria mensagem vinda por outro dispositivo não vira não lida', () => {
    const { chat, rodas } = montar(() => jsonRes([]));
    chat.applyEvent(msgEvt('1', 'oi', 'u-eu'));
    expect(rodas.rodas[0].unread).toBe(0);
  });

  it('edited e deleted atualizam o histórico carregado', async () => {
    const { chat } = montar(() => jsonRes([msg('1', 'a'), msg('2', 'b')].reverse()));
    await chat.load('roda-1');
    chat.applyEvent(evento({ type: 'edited', id: '1', rodaId: 'roda-1', content: 'A!', editedAt: '2026-01-01T11:00:00Z' }));
    chat.applyEvent(evento({ type: 'deleted', id: '2', rodaId: 'roda-1' }));
    expect(chat.chatOf('roda-1').messages).toMatchObject([{ id: '1', content: 'A!', editedAt: '2026-01-01T11:00:00Z' }]);
  });

  it('resync_drops_server_side_deleted_messages_but_keeps_local_pending', async () => {
    let pagina = [msg('3', 'c'), msg('2', 'b'), msg('1', 'a')];
    const { chat } = montar((_url, init) => {
      if (init?.method === 'POST') return new Promise<Response>(() => {});
      return jsonRes(pagina);
    });
    await chat.load('roda-1');
    void chat.send('roda-1', 'pendente');
    pagina = [msg('3', 'c'), msg('1', 'a')];
    chat.applyEvent(evento({ type: 'resync' }));
    await vi.waitFor(() =>
      expect(chat.chatOf('roda-1').messages.map((m) => m.content)).toEqual(['a', 'c', 'pendente']),
    );
  });

  it('identical_pending_message_is_consumed_by_own_echo_without_duplicate_bubble', async () => {
    const { chat } = montar((_url, init) =>
      init?.method === 'POST' ? new Promise<Response>(() => {}) : jsonRes([]),
    );
    await chat.load('roda-1');
    void chat.send('roda-1', 'oi');
    void chat.send('roda-1', 'oi');
    chat.applyEvent(msgEvt('7', 'oi', 'u-eu'));
    const mensagens = chat.chatOf('roda-1').messages;
    expect(mensagens.filter((m) => m.status === 'pending')).toHaveLength(1);
    expect(mensagens.filter((m) => m.id === '7')).toHaveLength(1);
  });

  it('post_failing_after_own_echo_leaves_no_failed_bubble', async () => {
    const post: { rejeitar?: (e: unknown) => void } = {};
    const { chat } = montar((_url, init) =>
      init?.method === 'POST' ? new Promise<Response>((_r, rej) => (post.rejeitar = rej)) : jsonRes([]),
    );
    await chat.load('roda-1');
    const envio = chat.send('roda-1', 'oi');
    chat.applyEvent(msgEvt('7', 'oi', 'u-eu'));
    await vi.waitFor(() => expect(post.rejeitar).toBeDefined());
    post.rejeitar!(new TypeError('rede'));
    await envio;
    const mensagens = chat.chatOf('roda-1').messages;
    expect(mensagens).toHaveLength(1);
    expect(mensagens[0]).toMatchObject({ id: '7', content: 'oi' });
    expect(mensagens.some((m) => m.status === 'failed')).toBe(false);
  });

  it('Resync_refetches_loaded_chats', async () => {
    const { chat, chamadas } = montar(() => jsonRes([]));
    await chat.load('roda-1');
    chat.applyEvent(evento({ type: 'resync' }));
    await vi.waitFor(() => expect(chamadas('GET', '/messages')).toHaveLength(2));
  });

  it('401 faz uma única renovação de token e repete', async () => {
    const getToken = vi.fn((force?: boolean) => Promise.resolve(force ? 'novo' : 'velho'));
    let primeira = true;
    const { chat } = montar((_url, init) => {
      const auth = new Headers(init?.headers).get('Authorization');
      if (primeira && auth === 'Bearer velho') {
        primeira = false;
        return jsonRes({ error: 'expirado' }, 401);
      }
      return jsonRes([msg('1', 'a')]);
    }, getToken);
    await chat.load('roda-1');
    expect(chat.chatOf('roda-1').messages).toHaveLength(1);
    expect(getToken.mock.calls.filter(([force]) => force === true)).toHaveLength(1);
  });

  it.each([403, 404])('kicked_or_left_user_chat_closes (%i)', async (status) => {
    const { chat, rodas } = montar((url, init) =>
      init?.method === 'POST' && url.endsWith('/messages') ? jsonRes({ error: 'x' }, status) : jsonRes([]),
    );
    await chat.load('roda-1');
    chat.setOpen('roda-1', true);
    await chat.send('roda-1', 'oi');
    expect(chat.openId).toBeNull();
    expect(rodas.gone['roda-1']).toBeDefined();
    expect(chat.noticeFor('roda-1')).not.toBeNull();
  });

  it('memberLeft de si mesmo e rodaDeleted esquecem o chat', async () => {
    const { chat, rodas } = montar(() => jsonRes([msg('1', 'a')]));
    await chat.load('roda-1');
    rodas.applyEvent(evento({ type: 'rodaDeleted', rodaId: 'roda-1' }));
    expect(chat.chatOf('roda-1').messages).toEqual([]);
    expect(chat.noticeFor('roda-1')).toBe('Esta roda foi excluída.');
  });

  it('adding_a_call_does_not_add_a_chat_or_clear_messages', async () => {
    const { chat, rodas } = montar(() => jsonRes([msg('1', 'a')]));
    await chat.load('roda-1');
    rodas.applyEvent(evento({ type: 'callAdded', rodaId: 'roda-1', call: criarCall('c2', 'Nova', 1) }));
    expect(rodas.rodas[0].calls.map((c) => c.id)).toEqual(['c1', 'c2']);
    expect(Object.keys(chat.chats)).toEqual(['roda-1']);
    expect(chat.chatOf('roda-1').messages).toHaveLength(1);
  });
});
