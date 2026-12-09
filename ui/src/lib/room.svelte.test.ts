import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createMockBackend } from './mock';
import { RoomStore } from './room.svelte';
import type { Backend, Call, Roda } from './types';

const roda: Roda = {
  id: 'roda-1',
  name: 'Roda Teste',
  ownerId: 'user-1',
  channelId: 'channel-1',
  memberCount: 2,
  role: 'owner',
  calls: [],
  unread: 0,
};
const call1: Call = { id: 'call-1', rodaId: roda.id, name: 'Call 1', position: 0 };
const call2: Call = { id: 'call-2', rodaId: roda.id, name: 'Call 2', position: 1 };
const call3: Call = { id: 'call-3', rodaId: roda.id, name: 'Call 3', position: 2 };
roda.calls = [call1, call2, call3];

const getAccessToken = () => Promise.resolve('access-token-de-teste');

function makeStore(backend?: Backend) {
  return new RoomStore(backend ?? createMockBackend({ latencyMs: 0, autoSpeak: false, frames: false }), getAccessToken);
}

beforeEach(() => localStorage.clear());

describe('RoomStore: processamento do microfone', () => {
  it('começa com supressão ligada e sensibilidade 100 (gate aberto)', () => {
    const store = makeStore();
    expect(store.noiseSuppression).toBe(true);
    expect(store.micSensitivity).toBe(100);
  });

  it('limita a sensibilidade a 0–100 e arredonda', async () => {
    const store = makeStore();
    await store.setMicSensitivity(42.6);
    expect(store.micSensitivity).toBe(43);
    await store.setMicSensitivity(250);
    expect(store.micSensitivity).toBe(100);
    await store.setMicSensitivity(-3);
    expect(store.micSensitivity).toBe(0);
  });

  it('só muda o estado quando o backend aceita', async () => {
    const backend = createMockBackend({ latencyMs: 0, autoSpeak: false, frames: false });
    backend.setNoiseSuppression = vi.fn().mockRejectedValue('falhou');
    backend.setMicSensitivity = vi.fn().mockRejectedValue('falhou');
    const store = makeStore(backend);
    await store.setNoiseSuppression(false);
    await store.setMicSensitivity(10);
    expect(store.noiseSuppression).toBe(true);
    expect(store.micSensitivity).toBe(100);
    expect(store.error).toBe('falhou');
  });

  it('persiste os ajustes e os reenvia ao backend ao iniciar', async () => {
    const first = makeStore();
    await first.setNoiseSuppression(false);
    await first.setMicSensitivity(40);
    await first.setMicVolume(130);

    const backend = createMockBackend({ latencyMs: 0, autoSpeak: false, frames: false });
    backend.setNoiseSuppression = vi.fn().mockResolvedValue(undefined);
    backend.setMicSensitivity = vi.fn().mockResolvedValue(undefined);
    backend.setMicVolume = vi.fn().mockResolvedValue(undefined);
    const second = makeStore(backend);
    await second.start();
    expect(backend.setNoiseSuppression).toHaveBeenCalledWith(false);
    expect(backend.setMicSensitivity).toHaveBeenCalledWith(40);
    expect(backend.setMicVolume).toHaveBeenCalledWith(130);
    expect(second.noiseSuppression).toBe(false);
    expect(second.micSensitivity).toBe(40);
    expect(second.micVolume).toBe(130);
    second.stop();
  });

  it('JSON corrompido ou valores inválidos caem nos padrões sem lançar', async () => {
    localStorage.setItem('sheeshcord:audio', '{nao e json');
    const a = makeStore();
    await a.start();
    expect(a.micSensitivity).toBe(100);
    a.stop();

    localStorage.setItem(
      'sheeshcord:audio',
      JSON.stringify({ noiseSuppression: 'sim', micSensitivity: 'x', micVolume: null }),
    );
    const b = makeStore();
    await b.start();
    expect(b.noiseSuppression).toBe(true);
    expect(b.micSensitivity).toBe(100);
    expect(b.micVolume).toBe(100);
    b.stop();
  });
});

describe('RoomStore', () => {
  it('assina a interface pronta antes da consulta e aceita a versão do evento', async () => {
    const backend = createMockBackend({ latencyMs: 0, autoSpeak: false, frames: false });
    const ordem: string[] = [];
    const consulta = Promise.withResolvers<string | null>();
    let updateReady: ((version: string) => void) | undefined;
    Object.assign(backend, {
      onUiUpdateReady: vi.fn(async (callback: (version: string) => void) => {
        ordem.push('evento');
        updateReady = callback;
        return () => {};
      }),
      getPendingUiUpdate: vi.fn(async () => {
        ordem.push('consulta');
        return consulta.promise;
      }),
      restartForUiUpdate: vi.fn().mockResolvedValue(undefined),
    });
    const store = makeStore(backend);

    const starting = store.start();
    await vi.waitFor(() => expect(ordem).toEqual(['evento', 'consulta']));
    expect(updateReady).toBeTypeOf('function');
    updateReady?.('0.3.2');
    consulta.resolve(null);
    await starting;

    expect(store.pendingUiVersion).toBe('0.3.2');
    store.stop();
  });

  it('recupera pela consulta a interface pronta emitida antes da assinatura', async () => {
    const backend = createMockBackend({ latencyMs: 0, autoSpeak: false, frames: false });
    Object.assign(backend, {
      onUiUpdateReady: vi.fn(async () => () => {}),
      getPendingUiUpdate: vi.fn().mockResolvedValue('0.3.2'),
      restartForUiUpdate: vi.fn().mockResolvedValue(undefined),
    });
    const store = makeStore(backend);

    await store.start();

    expect(store.pendingUiVersion).toBe('0.3.2');
    store.stop();
  });

  it('limpa uma assinatura que termina depois de stop', async () => {
    const backend = createMockBackend({ latencyMs: 0, autoSpeak: false, frames: false });
    const assinatura = Promise.withResolvers<() => void>();
    const assinaturaPendente = Promise.withResolvers<() => void>();
    const unlisten = vi.fn();
    const unlistenPendente = vi.fn();
    Object.assign(backend, {
      onRoomState: vi.fn(() => assinaturaPendente.promise),
      onUiUpdateReady: vi.fn(() => assinatura.promise),
      getPendingUiUpdate: vi.fn().mockResolvedValue(null),
      restartForUiUpdate: vi.fn().mockResolvedValue(undefined),
    });
    const store = makeStore(backend);

    const starting = store.start();
    await vi.waitFor(() => expect(backend.onUiUpdateReady).toHaveBeenCalledOnce());
    store.stop();
    assinatura.resolve(unlisten);

    await vi.waitFor(() => expect(unlisten).toHaveBeenCalledOnce());
    expect(backend.getPendingUiUpdate).not.toHaveBeenCalled();

    assinaturaPendente.resolve(unlistenPendente);
    await starting;
    expect(unlistenPendente).toHaveBeenCalledOnce();
  });

  it('falha de assinatura invalida callbacks e limpa listeners sem esperar outra assinatura', async () => {
    const backend = createMockBackend({ latencyMs: 0, autoSpeak: false, frames: false });
    const falha = Promise.withResolvers<() => void>();
    const pendenteParaSempre = new Promise<() => void>(() => {});
    const unlisten = vi.fn();
    let updateReady: ((version: string) => void) | undefined;
    Object.assign(backend, {
      onRoomState: vi.fn(() => pendenteParaSempre),
      onParticipants: vi.fn(() => falha.promise),
      onUiUpdateReady: vi.fn(async (callback: (version: string) => void) => {
        updateReady = callback;
        return unlisten;
      }),
      getPendingUiUpdate: vi.fn().mockResolvedValue(null),
      restartForUiUpdate: vi.fn().mockResolvedValue(undefined),
    });
    const store = makeStore(backend);

    const starting = store.start();
    await vi.waitFor(() => expect(updateReady).toBeTypeOf('function'));
    updateReady?.('0.3.2');
    expect(store.pendingUiVersion).toBe('0.3.2');
    store.pendingUiVersion = null;

    const erro = new Error('assinatura falhou');
    let recebido: unknown;
    const observado = starting.catch((error: unknown) => {
      recebido = error;
    });
    falha.reject(erro);

    await vi.waitFor(() => expect(recebido).toBe(erro));
    expect(unlisten).toHaveBeenCalledOnce();
    updateReady?.('0.4.0');
    expect(store.pendingUiVersion).toBeNull();
    expect(backend.getPendingUiUpdate).not.toHaveBeenCalled();
    await observado;

    backend.onRoomState = vi.fn(async () => () => {});
    backend.onParticipants = vi.fn(async () => () => {});
    await store.start();
    store.stop();
  });

  it('consulta antiga não sobrescreve o estado depois de reiniciar o store', async () => {
    const backend = createMockBackend({ latencyMs: 0, autoSpeak: false, frames: false });
    const consultaAntiga = Promise.withResolvers<string | null>();
    Object.assign(backend, {
      onUiUpdateReady: vi.fn(async () => () => {}),
      getPendingUiUpdate: vi.fn()
        .mockImplementationOnce(() => consultaAntiga.promise)
        .mockResolvedValueOnce('0.4.0'),
      restartForUiUpdate: vi.fn().mockResolvedValue(undefined),
    });
    const store = makeStore(backend);

    const primeiroStart = store.start();
    await vi.waitFor(() => expect(backend.getPendingUiUpdate).toHaveBeenCalledOnce());
    store.stop();
    await store.start();
    expect(store.pendingUiVersion).toBe('0.4.0');

    consultaAntiga.resolve('0.3.2');
    await primeiroStart;
    expect(store.pendingUiVersion).toBe('0.4.0');
    store.stop();
  });

  it('entra, expõe participantes e o local', async () => {
    const store = makeStore();
    expect(await store.join(roda, call1)).toBe(true);
    expect(store.status).toBe('connected');
    expect(store.inRoom).toBe(true);
    expect(store.roomName).toBe('Call 1');
    expect(store.roda).toEqual(roda);
    expect(store.call).toEqual(call1);
    expect(store.local?.name).toBe('Você');
    expect(store.participants.length).toBeGreaterThan(1);
    expect(store.announcement).toMatch(/entrou na sala Call 1/);
  });

  it('room_join_sends_access_token_and_call_id_not_name_or_password', async () => {
    const backend = createMockBackend({ latencyMs: 0, autoSpeak: false, frames: false });
    const joinRoom = vi.fn(backend.joinRoom.bind(backend));
    backend.joinRoom = joinRoom;
    const store = makeStore(backend);
    expect(await store.join(roda, call1, 'wss://live.microbates.com:8443')).toBe(true);
    expect(joinRoom).toHaveBeenCalledWith({
      serverUrl: 'wss://live.microbates.com:8443',
      room: call1.id,
      accessToken: 'access-token-de-teste',
    });
    const sent = joinRoom.mock.calls[0][0] as unknown as Record<string, unknown>;
    expect(sent).not.toHaveProperty('name');
    expect(sent).not.toHaveProperty('password');
  });

  it('erro de entrada vira mensagem e não entra', async () => {
    const store = makeStore();
    expect(await store.join(roda, call1, 'x')).toBe(false);
    expect(store.inRoom).toBe(false);
    expect(store.error).toMatch(/https:\/\/live\.microbates\.com/);
    store.dismissError();
    expect(store.error).toBeNull();
    expect(store.status).toBe('disconnected');
  });

  it('não entra se o provedor de access token falhar', async () => {
    const store = new RoomStore(
      createMockBackend({ latencyMs: 0, autoSpeak: false, frames: false }),
      () => Promise.reject(new Error('Sem conta logada.')),
    );
    expect(await store.join(roda, call1)).toBe(false);
    expect(store.error).toMatch(/Sem conta logada/);
  });

  it('alterna mudo e anuncia', async () => {
    const store = makeStore();
    await store.join(roda, call1);
    await store.toggleMute();
    expect(store.muted).toBe(true);
    expect(store.announcement).toBe('Microfone desligado.');
    await store.toggleMute();
    expect(store.muted).toBe(false);
  });

  it('ensurdecer também muta; desmutar tira o ensurdecer', async () => {
    const store = makeStore();
    await store.join(roda, call1);
    await store.toggleDeafen();
    expect(store.deafened).toBe(true);
    expect(store.muted).toBe(true);
    await store.toggleMute();
    expect(store.muted).toBe(false);
    expect(store.deafened).toBe(false);
  });

  it('carrega e seleciona dispositivos', async () => {
    const store = makeStore();
    await store.loadDevices();
    expect(store.devices.inputs.length).toBeGreaterThan(0);
    await store.selectDevice('output', 'headset');
    expect(store.selectedOutput).toBe('headset');
    await store.selectDevice('output', 'nada');
    expect(store.selectedOutput).toBe('headset');
    expect(store.error).toMatch(/não encontrado/);
  });

  it('ajusta o volume do microfone limitando a 0–200%', async () => {
    const store = makeStore();
    expect(store.micVolume).toBe(100);
    await store.setMicVolume(150);
    expect(store.micVolume).toBe(150);
    await store.setMicVolume(500);
    expect(store.micVolume).toBe(200);
    await store.setMicVolume(-5);
    expect(store.micVolume).toBe(0);
  });

  it('guarda o volume de cada pessoa (0–200) e assume 100 por padrão', async () => {
    const store = makeStore();
    expect(store.volumeOf('ana')).toBe(100);
    await store.setParticipantVolume('ana', 40);
    await store.setParticipantVolume('bia', 900);
    expect(store.volumeOf('ana')).toBe(40);
    expect(store.volumeOf('bia')).toBe(200);
    expect(store.volumeOf('caio')).toBe(100);
  });

  it('compartilha tela e aparece entre quem transmite', async () => {
    const store = makeStore();
    await store.join(roda, call1);
    await store.loadScreenSources();
    expect(await store.startShare(store.screenSources[0].id, '1080p60')).toBe(true);
    expect(store.sharing).toBe(true);
    expect(store.sharers.map((p) => p.isLocal)).toEqual([true]);
    expect(store.sharePreset).toBe('1080p60');
    await store.stopShare();
    expect(store.sharing).toBe(false);
  });

  it('sair limpa a sala', async () => {
    const store = makeStore();
    await store.join(roda, call1);
    await store.toggleDeafen();
    await store.leave();
    expect(store.status).toBe('disconnected');
    expect(store.participants).toEqual([]);
    expect(store.deafened).toBe(false);
    expect(store.inRoom).toBe(false);
    expect(store.roda).toBeNull();
    expect(store.call).toBeNull();
  });

  it('trocarCall_keeps_call_visible_and_roda', async () => {
    const store = makeStore();
    await store.join(roda, call1);
    const visto: boolean[] = [];
    const parar = $effect.root(() => {
      $effect(() => {
        visto.push(store.presente);
      });
    });
    expect(await store.trocarCall(call2)).toBe(true);
    parar();
    expect(store.roomName).toBe('Call 2');
    expect(store.roda).toEqual(roda);
    expect(store.call).toEqual(call2);
    expect(store.local?.name).toBe('Você');
    expect(visto.every(Boolean)).toBe(true);
    expect(store.trocando).toBe(false);
  });

  it('chega mudo na nova call se estava mudo', async () => {
    const store = makeStore();
    await store.join(roda, call1);
    await store.toggleMute();
    expect(await store.trocarCall(call2)).toBe(true);
    expect(store.muted).toBe(true);
  });

  it('chega ensurdecido e mudo se estava ensurdecido', async () => {
    const store = makeStore();
    await store.join(roda, call1);
    await store.toggleDeafen();
    expect(await store.trocarCall(call2)).toBe(true);
    expect(store.deafened).toBe(true);
    expect(store.muted).toBe(true);
  });

  it('compartilhamento para ao trocar e é anunciado', async () => {
    const store = makeStore();
    await store.join(roda, call1);
    await store.loadScreenSources();
    await store.startShare(store.screenSources[0].id, '1080p30');
    expect(await store.trocarCall(call2)).toBe(true);
    expect(store.sharing).toBe(false);
    expect(store.announcement).toMatch(/Compartilhamento encerrado ao trocar de chamada/);
  });

  it('falha do backend ao sair da chamada não propaga: resolve false e marca erro', async () => {
    const store = makeStore();
    await store.join(roda, call1);
    const original = store.backend.leaveRoom.bind(store.backend);
    store.backend.leaveRoom = () => Promise.reject(new Error('leave_room falhou'));
    expect(await store.trocarCall(call2)).toBe(false);
    expect(store.falhaTroca).toBe(true);
    expect(store.presente).toBe(true);
    expect(store.error).not.toBeNull();
    expect(store.trocando).toBe(false);
    store.backend.leaveRoom = original;
  });

  it('escolher a chamada atual não faz nada', async () => {
    const store = makeStore();
    await store.join(roda, call1);
    expect(await store.trocarCall(call1)).toBe(true);
    expect(store.status).toBe('connected');
  });

  it('troca durante troca é ignorada', async () => {
    const store = makeStore();
    await store.join(roda, call1);
    const a = store.trocarCall(call2);
    const b = store.trocarCall(call3);
    expect(await b).toBe(false);
    expect(await a).toBe(true);
    expect(store.roomName).toBe('Call 2');
  });

  it('CallRemoved_for_current_call_falls_back_to_first_remaining', async () => {
    const store = makeStore();
    await store.join(roda, call2);
    await store.applyCallRemoved(call2.id, [call1, call3]);
    expect(store.call).toEqual(call1);
    expect(store.roomName).toBe('Call 1');
    expect(store.inRoom).toBe(true);
  });

  it('CallRemoved sem chamadas restantes sai da sala', async () => {
    const store = makeStore();
    await store.join(roda, call1);
    await store.applyCallRemoved(call1.id, []);
    expect(store.inRoom).toBe(false);
    expect(store.call).toBeNull();
  });

  it('CallRemoved de outra chamada (não a atual) é ignorado pelo RoomStore', async () => {
    const store = makeStore();
    await store.join(roda, call1);
    await store.applyCallRemoved(call2.id, [call1, call3]);
    expect(store.call).toEqual(call1);
    expect(store.inRoom).toBe(true);
  });
});

describe('RoomStore: token de acesso durante a call', () => {
  it('envia ao backend o token mais novo, só quando muda', async () => {
    const backend = createMockBackend({ latencyMs: 0, autoSpeak: false, frames: false });
    backend.updateAccessToken = vi.fn().mockResolvedValue(undefined);
    let token = 'tok-1';
    const store = new RoomStore(backend, () => Promise.resolve(token));
    await store.syncAccessToken();
    await store.syncAccessToken();
    token = 'tok-2';
    await store.syncAccessToken();
    expect(backend.updateAccessToken).toHaveBeenCalledTimes(2);
    expect(backend.updateAccessToken).toHaveBeenLastCalledWith('tok-2');
  });

  it('confere o token periodicamente enquanto conectado e para ao sair', async () => {
    vi.useFakeTimers();
    try {
      const backend = createMockBackend({ latencyMs: 0, autoSpeak: false, frames: false });
      backend.updateAccessToken = vi.fn().mockResolvedValue(undefined);
      let token = 'tok-1';
      const store = new RoomStore(backend, () => Promise.resolve(token));
      await store.start();
      const joining = store.join(roda, call1);
      await vi.advanceTimersByTimeAsync(10);
      await joining;
      token = 'tok-2';
      await vi.advanceTimersByTimeAsync(31_000);
      expect(backend.updateAccessToken).toHaveBeenCalledWith('tok-2');
      const calls = vi.mocked(backend.updateAccessToken).mock.calls.length;
      await store.leave();
      await vi.advanceTimersByTimeAsync(120_000);
      expect(vi.mocked(backend.updateAccessToken).mock.calls.length).toBe(calls);
      store.stop();
    } finally {
      vi.useRealTimers();
    }
  });
});
