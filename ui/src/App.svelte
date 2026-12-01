<script lang="ts">
  import { untrack } from 'svelte';
  import AuthScreen from './components/AuthScreen.svelte';
  import ConviteRecebido from './components/ConviteRecebido.svelte';
  import ControlesJanela from './components/ControlesJanela.svelte';
  import EntrarConvite from './components/EntrarConvite.svelte';
  import FundoAscii from './components/FundoAscii.svelte';
  import LogoMicro from './components/LogoMicro.svelte';
  import RoomScreen from './components/RoomScreen.svelte';
  import type { AuthStore } from './lib/auth.svelte';
  import { conviteDoHash } from './lib/convite';
  import { animarPara, MINIMO_SALA, TAMANHO_ENTRADA, TAMANHO_SALA } from './lib/janela';
  import type { RodaStore } from './lib/rodas.svelte';
  import type { RoomStore } from './lib/room.svelte';

  let { auth, rodas, store }: { auth: AuthStore; rodas: RodaStore; store: RoomStore } = $props();

  type FaseSala = 'entrada' | 'abrindo' | 'sala' | 'fechando';
  const DISSOLVER_MS = 380;

  let faseSala = $state<FaseSala>('entrada');
  let rodada = 0;

  /** Código de convite pendente (`#/convite/<code>`), lido uma vez no início e mantido
   * em memória até ser resolvido — sobrevive à troca entre login e cadastro. */
  let conviteCodigo = $state<string | null>(null);

  const esperar = (ms: number) => new Promise((r) => setTimeout(r, ms));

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

  // Coreografia: entrar dissolve o card e expande a janela até a chamada;
  // sair escurece a chamada e encolhe a janela de volta ao card.
  $effect(() => {
    const dentro = store.presente;
    untrack(() => coreografar(dentro));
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
        await animarPara(TAMANHO_ENTRADA, { minimo: null, redimensionavel: false });
        if (rodada === atual) faseSala = 'entrada';
      }
    })();
  }

  const naSala = $derived(faseSala === 'sala' || faseSala === 'fechando');
</script>

{#if store.backend.kind === 'mock' && naSala}
  <p class="modo-teste">Modo de demonstração: participantes e imagens simulados.</p>
{/if}

<FundoAscii escuro={naSala || faseSala === 'abrindo'} />
{#if store.backend.kind !== 'web'}
  <ControlesJanela maximizar={naSala} />
{/if}

{#if naSala}
  <div class="tela sala" class:fechando={faseSala === 'fechando'}>
    <RoomScreen {store} />
  </div>
{:else if auth.status === 'checking'}
  <div class="tela">
    <main class="checando">
      <h1 class="sr-only">μChat</h1>
      <LogoMicro tamanho={90} />
      <p role="status">Carregando…</p>
    </main>
  </div>
{:else if auth.status === 'signedOut'}
  <div class="tela">
    <AuthScreen {auth} saindo={faseSala === 'abrindo'} />
  </div>
{:else if conviteCodigo}
  <div class="tela">
    <ConviteRecebido {rodas} code={conviteCodigo} ondone={conviteResolvido} />
  </div>
{:else}
  <!-- Home mínima: a tela de verdade (perfil, cartões de roda, peek) é a Tarefa 8A. -->
  <div class="tela">
    <main class="home-provisoria">
      <LogoMicro tamanho={70} />
      <p>
        Olá, <strong>{auth.user?.displayName ?? auth.user?.username}</strong>.
      </p>
      <p class="aviso">A home de verdade está chegando.</p>
      <EntrarConvite {rodas} />
      {#if rodas.rodas.length > 0}
        <ul class="rodas">
          {#each rodas.rodas as roda (roda.id)}
            <li>{roda.name}</li>
          {/each}
        </ul>
      {/if}
      <button type="button" class="botao" onclick={() => auth.signOut()}>Sair</button>
    </main>
  </div>
{/if}

<style>
  .tela {
    position: relative;
    z-index: 1;
    height: 100%;
  }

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

  .checando,
  .home-provisoria {
    height: 100%;
    display: grid;
    place-items: center;
    gap: 12px;
    padding: 32px;
    box-sizing: border-box;
    text-align: center;
  }

  .aviso {
    margin: 0;
    color: var(--color-nevoa);
    font-size: 13px;
  }

  .rodas {
    margin: 0;
    padding: 0;
    list-style: none;
    color: var(--color-nevoa);
  }
</style>
