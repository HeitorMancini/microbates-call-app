import { invoke } from '@tauri-apps/api/core';
import { tick } from 'svelte';
import type { AuthStore } from './auth.svelte';
import type { ChatStore } from './chat.svelte';
import { fundo } from './fundo.svelte';
import { preferenciasInterface, type PreferenciasInterface } from './preferencias-interface.svelte';
import type { RodaStore } from './rodas.svelte';
import type { RoomStore } from './room.svelte';

export type JanelaAuxiliar = 'call' | 'configuracoes';

export function janelaAuxiliar(tipo: JanelaAuxiliar, abrir: boolean) {
  return invoke<void>('auxiliar', { tipo, abrir });
}

interface Sessao {
  auth: AuthStore;
  chat: ChatStore;
  rodas: RodaStore;
  store: RoomStore;
  preferencias?: PreferenciasInterface;
}

function campos<T extends object, K extends keyof T>(objeto: T, chaves: readonly K[]): Pick<T, K> {
  return Object.fromEntries(chaves.map((chave) => [chave, objeto[chave]])) as Pick<T, K>;
}

function grupos(
  { auth, chat, rodas, store, preferencias = preferenciasInterface }: Sessao,
  configurar?: () => void,
) {
  return {
    auth: {
      alvo: auth,
      dados: () => campos(auth, ['status', 'user', 'busy', 'error', 'avatarVersion']),
      comandos: {
        updateProfile: auth.updateProfile.bind(auth),
        avatarUrl: auth.avatarBlob.bind(auth),
      },
    },
    chat: {
      alvo: chat,
      dados: () => campos(chat, ['chats']),
      comandos: {
        load: chat.load.bind(chat),
        loadOlder: chat.loadOlder.bind(chat),
        send: chat.send.bind(chat),
        retry: chat.retry.bind(chat),
        setOpen: (roda: string, open: boolean) => chat.setOpen(roda, open, 'janela-call'),
      },
    },
    rodas: {
      alvo: rodas,
      dados: () => campos(rodas, ['rodas', 'members', 'gone', 'error']),
      comandos: {
        loadMembers: rodas.loadMembers.bind(rodas),
        addCall: rodas.addCall.bind(rodas),
        removeCall: rodas.removeCall.bind(rodas),
        inviteUser: rodas.inviteUser.bind(rodas),
        createInviteLink: rodas.createInviteLink.bind(rodas),
        revokeInviteLink: rodas.revokeInviteLink.bind(rodas),
        leave: rodas.leave.bind(rodas),
        remove: rodas.remove.bind(rodas),
      },
    },
    store: {
      alvo: store,
      dados: () => campos(store, [
        'status', 'error', 'participants', 'deafened', 'roomName', 'roda', 'call',
        'devices', 'selectedInput', 'selectedOutput', 'micVolume', 'noiseSuppression', 'micSensitivity',
        'volumes', 'screenVolumes', 'screenViewerPaused', 'sharePreset', 'cameraActive', 'cameraBusy', 'cameras', 'selectedCamera',
        'cameraListError', 'cameraListBusy', 'busy', 'announcement', 'trocando', 'falhaTroca', 'update',
        'pendingUiVersion',
      ]),
      comandos: {
        leave: store.leave.bind(store),
        trocarCall: store.trocarCall.bind(store),
        installUpdate: store.installUpdate.bind(store),
        restartForUiUpdate: store.restartForUiUpdate.bind(store),
        toggleMute: store.toggleMute.bind(store),
        toggleDeafen: store.toggleDeafen.bind(store),
        loadDevices: store.loadDevices.bind(store),
        selectDevice: store.selectDevice.bind(store),
        setMicVolume: store.setMicVolume.bind(store),
        setNoiseSuppression: store.setNoiseSuppression.bind(store),
        setMicSensitivity: store.setMicSensitivity.bind(store),
        setParticipantVolume: store.setParticipantVolume.bind(store),
        setScreenVolume: store.setScreenVolume.bind(store),
        setScreenViewerPaused: store.setScreenViewerPaused.bind(store),
        loadScreenSources: store.loadScreenSources.bind(store),
        startShare: store.startShare.bind(store),
        stopShare: store.stopShare.bind(store),
        loadCameras: store.loadCameras.bind(store),
        selectCamera: store.selectCamera.bind(store),
        toggleCamera: store.toggleCamera.bind(store),
        dismissError: store.dismissError.bind(store),
      },
    },
    fontes: {
      alvo: store,
      dados: () => campos(store, ['screenSources']),
      comandos: {},
    },
    preferencias: {
      alvo: preferencias,
      dados: () => campos(preferencias, ['modo']),
      comandos: { setModo: preferencias.setModo.bind(preferencias) },
    },
    fundo: {
      alvo: fundo,
      dados: () => campos(fundo, ['ligado', 'abertura']),
      comandos: { alternar: fundo.alternar.bind(fundo), embaralhar: fundo.embaralhar.bind(fundo) },
    },
    janela: {
      alvo: {},
      dados: () => ({}),
      comandos: { configurar },
    },
  };
}

type Grupo = keyof ReturnType<typeof grupos>;
type Mensagem =
  | { tipo: 'sincronizar'; origem: string }
  | { tipo: 'dados'; grupo: Grupo; dados: object; destino?: string }
  | { tipo: 'pronta'; destino: string }
  | { tipo: 'comando'; origem: string; id: number; grupo: Grupo; comando: string; args: unknown[] }
  | { tipo: 'resposta'; destino: string; id: number; resultado?: unknown; erro?: string };

const CANAL = 'microchat:janelas-auxiliares';
const serializar = <T>(valor: T): T => JSON.parse(JSON.stringify(valor)) as T;

export function servirJanelas(sessao: Sessao, configurar: () => void) {
  const canal = new BroadcastChannel(CANAL);
  const lista = grupos(sessao, configurar);
  const entradas = Object.keys(lista) as Grupo[];
  const enviar = (msg: Mensagem) => canal.postMessage(msg);
  const parar = $effect.root(() => {
    for (const grupo of entradas) {
      $effect(() => enviar({ tipo: 'dados', grupo, dados: serializar(lista[grupo].dados()) }));
    }
  });

  canal.onmessage = async ({ data }: MessageEvent<Mensagem>) => {
    if (data.tipo === 'sincronizar') {
      for (const grupo of entradas) {
        enviar({ tipo: 'dados', grupo, dados: serializar(lista[grupo].dados()), destino: data.origem });
      }
      enviar({ tipo: 'pronta', destino: data.origem });
    } else if (data.tipo === 'comando' && Object.hasOwn(lista, data.grupo)) {
      const resposta = { tipo: 'resposta', destino: data.origem, id: data.id } as const;
      if (sessao.auth.status !== 'signedIn') {
        enviar({ ...resposta, erro: 'A sessão não está mais aberta.' });
        return;
      }
      const comandos = lista[data.grupo].comandos;
      if (!Object.hasOwn(comandos, data.comando)) return;
      const metodo = Reflect.get(comandos, data.comando);
      if (typeof metodo !== 'function') return;
      try {
        const resultado: unknown = await Reflect.apply(metodo, undefined, data.args);
        await tick();
        enviar({ ...resposta, resultado: resultado instanceof Blob || resultado === undefined
          ? resultado : serializar(resultado) });
      } catch (erro) {
        enviar({ ...resposta, erro: String(erro) });
      }
    }
  };

  return () => {
    parar();
    canal.close();
  };
}

export function espelharSessao(sessao: Sessao) {
  const canal = new BroadcastChannel(CANAL);
  const origem = crypto.randomUUID();
  const lista = grupos(sessao);
  // Os pedidos e URLs são caches internos, sem leitura reativa.
  // eslint-disable-next-line svelte/prefer-svelte-reactivity
  const pendentes = new Map<number, (resposta: Extract<Mensagem, { tipo: 'resposta' }>) => void>();
  // eslint-disable-next-line svelte/prefer-svelte-reactivity
  const fotos = new Map<string, string>();
  let id = 0;
  let pronta!: () => void;
  const inicio = new Promise<void>((resolve) => { pronta = resolve; });

  function executar(grupo: Grupo, comando: string, args: unknown[]) {
    return new Promise<unknown>((resolve, reject) => {
      const pedido = ++id;
      const timer = setTimeout(() => {
        pendentes.delete(pedido);
        reject(new Error('A janela principal não respondeu.'));
      }, 30_000);
      pendentes.set(pedido, (resposta) => {
        clearTimeout(timer);
        if (resposta.erro) reject(new Error(resposta.erro));
        else resolve(resposta.resultado);
      });
      canal.postMessage({ tipo: 'comando', origem, id: pedido, grupo, comando, args: serializar(args) } satisfies Mensagem);
    });
  }

  for (const grupo of Object.keys(lista) as Grupo[]) {
    for (const comando of Object.keys(lista[grupo].comandos)) {
      Object.defineProperty(lista[grupo].alvo, comando, {
        value: (...args: unknown[]) => executar(grupo, comando, args),
        configurable: true,
      });
    }
  }

  Object.defineProperty(sessao.auth, 'avatarUrl', {
    value: async (...args: Parameters<AuthStore['avatarUrl']>) => {
      const chave = JSON.stringify(args);
      if (fotos.has(chave)) return fotos.get(chave);
      const foto = await executar('auth', 'avatarUrl', args);
      if (!(foto instanceof Blob)) return null;
      const url = fotos.get(chave) ?? URL.createObjectURL(foto);
      fotos.set(chave, url);
      return url;
    },
  });
  canal.onmessage = ({ data }: MessageEvent<Mensagem>) => {
    if ('destino' in data && data.destino && data.destino !== origem) return;
    if (data.tipo === 'dados') Object.assign(lista[data.grupo].alvo, data.dados);
    if (data.tipo === 'pronta') pronta();
    if (data.tipo === 'resposta') {
      pendentes.get(data.id)?.(data);
      pendentes.delete(data.id);
    }
  };
  canal.postMessage({ tipo: 'sincronizar', origem } satisfies Mensagem);
  window.addEventListener('pagehide', () => {
    for (const url of fotos.values()) URL.revokeObjectURL(url);
    canal.close();
  }, { once: true });

  return {
    inicio,
    configurar: () => void executar('janela', 'configurar', []),
  };
}
