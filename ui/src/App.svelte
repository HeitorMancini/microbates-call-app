<script lang="ts">
  import { untrack } from 'svelte';
  import { isTauri } from '@tauri-apps/api/core';
  import AuthScreen from './components/AuthScreen.svelte';
  import ConviteRecebido from './components/ConviteRecebido.svelte';
  import ControlesJanela from './components/ControlesJanela.svelte';
  import CreditoMicrobates from './components/CreditoMicrobates.svelte';
  import FundoAscii from './components/FundoAscii.svelte';
  import HomeScreen from './components/HomeScreen.svelte';
  import LogoMicro from './components/LogoMicro.svelte';
  import RoomScreen from './components/RoomScreen.svelte';
  import type { AuthStore } from './lib/auth.svelte';
  import type { ChatStore } from './lib/chat.svelte';
  import { conviteDoHash } from './lib/convite';
  import { animarPara, configuracaoHome, MINIMO_SALA, TAMANHO_ENTRADA, TAMANHO_SALA } from './lib/janela';
  import { preferenciasInterface, type PreferenciasInterface } from './lib/preferencias-interface.svelte';
  import type { PresenceStore, RodaStore } from './lib/rodas.svelte';
  import type { RoomStore } from './lib/room.svelte';
  import type { Call, Roda } from './lib/types';
  import { aplicarDestaque, destaqueDoPerfil } from './lib/tema';
  import { estadoTransicao } from './lib/transicao-janela.svelte';

  let {
    auth,
    rodas,
    presence,
    store,
    chat,
    preferencias = preferenciasInterface,
  }: { auth: AuthStore; rodas: RodaStore; presence: PresenceStore; store: RoomStore; chat: ChatStore; preferencias?: PreferenciasInterface } = $props();

  type FaseSala = 'entrada' | 'abrindo' | 'sala' | 'fechando';
  const DISSOLVER_MS = 380;
  const nativa = isTauri();

  let faseSala = $state<FaseSala>('entrada');
  let rodada = 0;

  /** Com uma call ativa, o usuário pode estar vendo a home (a call segue rodando). */
  let naHome = $state(false);

  /** Aviso informativo mostrado na home (roda excluída, saída da roda…). */
  let aviso = $state<string | null>(null);

  /** Código de convite pendente (`#/convite/<code>`), lido uma vez no início e mantido
   * em memória até ser resolvido — sobrevive à troca entre login e cadastro. */
  let conviteCodigo = $state<string | null>(null);

  const esperar = (ms: number) => new Promise((r) => setTimeout(r, ms));

  $effect(() => {
    const usuario = auth.status === 'signedIn' ? auth.user : null;
    aplicarDestaque(usuario ? destaqueDoPerfil(usuario.username, usuario.accentColor) : null);
  });

  $effect(() => {
    void store.start();
    return () => store.stop();
  });

  // Lê o convite da URL uma única vez (ao montar) e restaura a sessão salva.
  $effect(() => {
    untrack(() => {
      const code = typeof location !== 'undefined' ? conviteDoHash(location.hash) : null;
      if (code) {
        conviteCodigo = code;
        if (typeof history !== 'undefined') history.replaceState(null, '', location.pathname + location.search);
      }
      void auth.restore();
    });
  });

  // Assim que a conta loga: carrega as rodas e conecta o WS de eventos; ao deslogar
  // (ou nunca ter logado), desfaz a conexão.
  $effect(() => {
    if (auth.status !== 'signedIn') return;
    untrack(() => void rodas.load());
    const disconnect = rodas.connect(auth.serverUrl, (force) => auth.accessToken(force), () => void auth.signOut());
    return () => disconnect();
  });

  function conviteResolvido() {
    conviteCodigo = null;
  }

  // Coreografia: entrar dissolve a home e expande a janela até a chamada;
  // sair (ou ir para a home com a call ativa) escurece a chamada e volta ao tamanho da home.
  $effect(() => {
    if (!store.presente) naHome = false;
  });

  // Sessão revogada com uma call aberta: não deixa call fantasma.
  $effect(() => {
    if (auth.status === 'signedOut' && store.presente) untrack(() => void store.leave());
  });

  // Roda excluída/abandonada com a call dela ativa: sai da call e volta à home com aviso.
  $effect(() => {
    const id = store.roda?.id;
    if (!store.presente || !id || !rodas.gone[id]) return;
    const nota = rodas.noticeFor(id);
    untrack(() => {
      aviso = nota;
      naHome = false;
      void store.leave();
    });
  });

  // Call removida pelo dono enquanto estou nela: cai para a primeira que sobrar.
  $effect(() => {
    const atual = store.call;
    const viva = store.roda ? rodas.rodas.find((r) => r.id === store.roda?.id) : undefined;
    if (!store.inRoom || !atual || !viva || viva.calls.some((c) => c.id === atual.id)) return;
    untrack(() => void store.applyCallRemoved(atual.id, viva.calls));
  });

  const dentro = $derived(store.presente && !naHome);

  $effect(() => {
    const d = dentro;
    untrack(() => coreografar(d));
  });

  function tamanhoFora(modo = preferencias.modo) {
    if (auth.status !== 'signedIn') return animarPara(TAMANHO_ENTRADA, { minimo: null, redimensionavel: false });
    const { alvo, opcoes } = configuracaoHome(modo);
    return animarPara(alvo, opcoes);
  }

  // Entrar/sair da conta fora da call troca a janela entre o card de entrada e a home.
  $effect(() => {
    const status = auth.status;
    const modo = preferencias.modo;
    const fase = faseSala;
    untrack(() => {
      if (fase === 'entrada' && status !== 'checking') void tamanhoFora(modo);
    });
  });

  function coreografar(dentro: boolean) {
    const atual = ++rodada;
    void (async () => {
      if (dentro && (faseSala === 'entrada' || faseSala === 'fechando')) {
        faseSala = 'abrindo';
        await esperar(DISSOLVER_MS);
        if (rodada !== atual) return;
        await animarPara(TAMANHO_SALA, { minimo: MINIMO_SALA, redimensionavel: true });
        if (rodada === atual) faseSala = 'sala';
      } else if (!dentro && (faseSala === 'sala' || faseSala === 'abrindo')) {
        faseSala = 'fechando';
        await esperar(DISSOLVER_MS);
        if (rodada !== atual) return;
        await tamanhoFora();
        if (rodada === atual) faseSala = 'entrada';
      }
    })();
  }

  // Abrir uma call a partir de um cartão: se já há outra call ativa, sai dela antes
  // (o LiveKit é uma sala por vez).
  let entrando = false;

  async function entrarNaCall(roda: Roda, call: Call) {
    if (entrando || store.busy || store.trocando) return;
    entrando = true;
    try {
      if (store.presente) {
        if (store.call?.id === call.id) {
          naHome = false;
          return;
        }
        await store.leave();
      }
      naHome = false;
      await store.join(roda, call, auth.serverUrl);
    } finally {
      entrando = false;
    }
  }

  const naSala = $derived(faseSala === 'sala' || faseSala === 'fechando');
</script>

{#if store.backend.kind === 'mock' && naSala}
  <p class="modo-teste">Modo de demonstração: participantes e imagens simulados.</p>
{/if}

<div class="camada-fundo" style:opacity={auth.status === 'signedIn' && !naSala && !conviteCodigo ? 0.42 : 1}>
  <FundoAscii escuro={naSala || faseSala === 'abrindo' || auth.status === 'signedIn'} redimensionando={estadoTransicao.ativa} />
</div>
{#if store.backend.kind !== 'web' && (naSala || auth.status !== 'signedIn' || conviteCodigo)}
  <ControlesJanela maximizar={naSala || (auth.status === 'signedIn' && preferencias.modo === 'expandida')} />
{/if}

{#if naSala}
  <div class="tela sala" class:fechando={faseSala === 'fechando'}>
    <RoomScreen {store} {auth} {rodas} {chat} {preferencias} onrodas={() => (naHome = true)} />
    <CreditoMicrobates />
  </div>
{:else if auth.status === 'checking'}
  <div class="tela">
    <main class="checando">
      <h1 class="sr-only">μChat</h1>
      <LogoMicro tamanho={90} />
      <p role="status">{auth.error ?? 'Carregando…'}</p>
    </main>
    <CreditoMicrobates />
  </div>
{:else if auth.status === 'signedOut'}
  <div class="tela">
    <AuthScreen {auth} saindo={faseSala === 'abrindo'} />
  </div>
{:else if conviteCodigo}
  <div class="tela">
    <ConviteRecebido {rodas} code={conviteCodigo} ondone={conviteResolvido} />
    <CreditoMicrobates />
  </div>
{:else}
  <div class="tela area-interface">
    <div class="janela-home" class:compacta={preferencias.modo === 'compacta'} class:nativa>
    {#if store.backend.kind !== 'web'}
      <ControlesJanela ancorado maximizar={preferencias.modo === 'expandida'} />
    {/if}
    <HomeScreen
      {auth}
      {rodas}
      {presence}
      {store}
      {chat}
      {preferencias}
      bind:aviso
      onentrar={(roda, call) => void entrarNaCall(roda, call)}
      onvoltar={() => (naHome = false)}
    />
    <CreditoMicrobates />
    </div>
  </div>
{/if}

<style>
  .camada-fundo { position: fixed; inset: 0; pointer-events: none; }

  .tela {
    position: relative;
    z-index: 1;
    height: 100%;
  }

  .area-interface { display: grid; place-items: center; }
  .janela-home {
    position: relative;
    container-type: inline-size;
    width: 100%;
    height: 100%;
    min-width: 0;
    box-sizing: border-box;
    border: 1px solid transparent;
    border-radius: 0;
    transition: width 420ms var(--ease-saida), height 420ms var(--ease-saida), border-radius 420ms var(--ease-saida);
  }
  .janela-home.compacta {
    width: min(400px, calc(100% - 24px));
    height: min(700px, calc(100% - 24px));
    overflow: hidden;
    border-color: #ffffff17;
    border-radius: var(--radius-painel);
    background: rgb(11 11 13 / 0.72);
  }
  .janela-home.compacta.nativa { width: 100%; height: 100%; border-radius: 8px; }

  .sala {
    animation: abrir 420ms var(--ease-saida);
    transition: opacity 360ms ease;
  }

  .fechando {
    opacity: 0;
  }

  @keyframes abrir {
    from {
      opacity: 0;
      transform: scale(0.96);
    }
  }

  .modo-teste {
    position: fixed;
    top: 0.5rem;
    left: 50%;
    z-index: 10;
    margin: 0;
    padding: 0.2rem 0.75rem;
    transform: translateX(-50%);
    border-radius: var(--radius-pill);
    background: var(--color-placa);
    color: var(--color-nevoa);
    font-size: 0.8rem;
    pointer-events: none;
  }

  @media (max-width: 900px) {
    .modo-teste {
      display: none;
    }
  }

  .checando {
    height: 100%;
    display: grid;
    place-items: center;
    gap: 12px;
    padding: 32px;
    box-sizing: border-box;
    text-align: center;
  }
</style>
