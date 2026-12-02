<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { isTauri } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import AuthScreen from './components/AuthScreen.svelte';
  import ConviteRecebido from './components/ConviteRecebido.svelte';
  import ControlesJanela from './components/ControlesJanela.svelte';
  import FundoAscii from './components/FundoAscii.svelte';
  import HomeScreen from './components/HomeScreen.svelte';
  import LogoMicro from './components/LogoMicro.svelte';
  import RoomScreen from './components/RoomScreen.svelte';
  import type { AuthStore } from './lib/auth.svelte';
  import type { ChatStore } from './lib/chat.svelte';
  import { conviteDoHash } from './lib/convite';
  import { errorMessage } from './lib/api';
  import { janelaAuxiliar, servirJanelas } from './lib/janelas-auxiliares.svelte';
  import { alternarMaximizar, animarPara, configuracaoHome, TAMANHO_ENTRADA, TRANSICAO_INTERFACE } from './lib/janela';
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

  const nativa = isTauri();

  /** Com uma call ativa, o usuário pode estar vendo a home (a call segue rodando). */
  let naHome = $state(false);
  let destacada = $state(false);
  const avulsa = $derived(nativa && (preferencias.modo === 'compacta' || destacada));
  const mostrarCall = $derived(auth.status === 'signedIn' && store.presente && !naHome);
  let filaCall = Promise.resolve();

  /** Aviso informativo mostrado na home (roda excluída, saída da roda…). */
  let aviso = $state<string | null>(null);

  /** Código de convite pendente (`#/convite/<code>`), lido uma vez no início e mantido
   * em memória até ser resolvido — sobrevive à troca entre login e cadastro. */
  let conviteCodigo = $state<string | null>(null);
  let conviteAceito = $state(false);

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
    conviteAceito = true;
  }

  $effect(() => {
    if (!store.presente) {
      naHome = false;
      destacada = false;
    }
  });

  function configurar() {
    if (preferencias.modo !== 'compacta') return;
    void janelaAuxiliar('configuracoes', true).catch((erro) => { aviso = errorMessage(erro); });
  }

  function sincronizarJanela(abrir: boolean) {
    filaCall = filaCall.then(async () => {
      if (abrir !== (mostrarCall && avulsa)) return;
      if (!abrir) chat.fecharChatDaJanela();
      try {
        await janelaAuxiliar('call', abrir);
      } catch (erro) {
        aviso = errorMessage(erro);
        if (abrir) naHome = true;
      }
    });
  }

  function voltarCall() {
    if (avulsa && !naHome) sincronizarJanela(true);
    naHome = false;
  }

  $effect(() => {
    if (!nativa) return;
    const parar = servirJanelas({ auth, chat, rodas, store, preferencias }, {
      integrar: () => { destacada = false; naHome = false; },
      configurar,
    });
    const inscricao = listen<string>('auxiliar-fechada', ({ payload }) => {
      if (payload === 'call') {
        chat.fecharChatDaJanela();
        if (mostrarCall && avulsa) naHome = true;
      }
    }).catch((erro) => { aviso = errorMessage(erro); });
    return () => {
      parar();
      void inscricao.then((desinscrever) => desinscrever?.());
    };
  });

  $effect(() => {
    if (!nativa) return;
    const abrir = mostrarCall && avulsa;
    untrack(() => sincronizarJanela(abrir));
  });

  $effect(() => {
    if (nativa && (auth.status !== 'signedIn' || preferencias.modo !== 'compacta')) {
      void janelaAuxiliar('configuracoes', false).catch((erro) => { aviso = errorMessage(erro); });
    }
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

  const destino = $derived(
    auth.status === 'checking' ? 'checando'
      : auth.status === 'signedOut' ? 'entrada'
      : conviteCodigo && !conviteAceito ? 'convite'
      : preferencias.modo,
  );
  let telaVisivel = $state(untrack(() => destino));
  let cenarioVisivel = $state(untrack(() => destino));
  let modoVisivel = $state(untrack(() => preferencias.modo));
  let oculta = $state(false);
  let camada: HTMLDivElement;
  let moldura: HTMLDivElement | undefined = $state();
  let rodada = 0;
  let tamanhoSolicitado: 'entrada' | 'compacta' | 'expandida' | undefined;
  let redimensionamento: Promise<void> | undefined;

  function redimensionar(tela: typeof destino) {
    if (tela === 'checando') return;
    const tamanho = tela === 'convite' ? preferencias.modo : tela;
    if (tamanho === tamanhoSolicitado) return redimensionamento;
    tamanhoSolicitado = tamanho;
    const { alvo, opcoes } = tamanho === 'entrada'
      ? { alvo: TAMANHO_ENTRADA, opcoes: { minimo: null, redimensionavel: false } }
      : configuracaoHome(tamanho);
    redimensionamento = animarPara(alvo, { ...opcoes, ...TRANSICAO_INTERFACE });
    return redimensionamento;
  }

  async function aguardarMoldura() {
    await tick();
    const animacoes = moldura?.getAnimations?.() ?? [];
    await Promise.all(animacoes.filter((animacao) =>
      'transitionProperty' in animacao &&
      ['width', 'height', 'border-radius', 'border-color', 'background-color'].includes(String(animacao.transitionProperty)),
    ).map((animacao) => animacao.finished.catch(() => {})));
  }

  function elementosDaTela() {
    return camada.querySelectorAll<HTMLElement>('.tela-conteudo, dialog[open]');
  }

  async function coreografar(tela: typeof destino, maximizar = false) {
    const atual = ++rodada;
    if (!maximizar && telaVisivel === tela && !oculta) {
      await redimensionar(tela);
      return;
    }

    oculta = true;
    await tick();
    await Promise.all(Array.from(elementosDaTela()).flatMap((elemento) =>
      (elemento.getAnimations?.() ?? []).filter((animacao) =>
        'transitionProperty' in animacao && animacao.transitionProperty === 'opacity',
      ).map((animacao) => animacao.finished.catch(() => {}))));
    if (atual !== rodada) return;

    cenarioVisivel = tela;
    if (maximizar) {
      await alternarMaximizar();
    } else {
      const trocarModo = moldura && (tela === 'compacta' || tela === 'expandida');
      if (trocarModo) modoVisivel = tela;
      await Promise.all([
        redimensionar(tela),
        trocarModo ? aguardarMoldura() : undefined,
      ]);
    }

    if (atual !== rodada) return;
    telaVisivel = tela;
    if (tela === 'compacta' || tela === 'expandida') modoVisivel = tela;
    await tick();
    if (atual !== rodada) return;
    // Registra a opacidade inicial mesmo se a tela acabou de ser montada.
    for (const elemento of elementosDaTela()) void getComputedStyle(elemento).opacity;
    oculta = false;
  }

  function maximizarJanela() {
    if (nativa && !oculta) void coreografar(destino, true);
  }

  $effect(() => {
    const proxima = destino;
    untrack(() => void coreografar(proxima));
  });

  // Abrir uma call a partir de um cartão: se já há outra call ativa, sai dela antes
  // (o LiveKit é uma sala por vez).
  let entrando = false;

  async function entrarNaCall(roda: Roda, call: Call) {
    if (entrando || store.busy || store.trocando) return;
    entrando = true;
    try {
      if (store.presente) {
        if (store.call?.id === call.id) {
          voltarCall();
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

  const naHomeVisivel = $derived(telaVisivel === 'compacta' || telaVisivel === 'expandida');
  const cenarioHome = $derived(cenarioVisivel === 'compacta' || cenarioVisivel === 'expandida');
</script>

<div class="camada-fundo" style:opacity={cenarioHome && !(mostrarCall && !avulsa) ? 0.42 : 1}
  style:--duracao-interface="{TRANSICAO_INTERFACE.duracao}ms">
  <FundoAscii escuro={cenarioHome || cenarioVisivel === 'convite'}
    redimensionando={estadoTransicao.ativa} tamanho={estadoTransicao.tamanho} />
</div>

<div class="conteudo-tela" class:oculta class:nativa bind:this={camada}>
  {#if store.backend.kind !== 'web' && !naHomeVisivel}
    <div class="tela-conteudo controles-soltos">
      <ControlesJanela maximizar={telaVisivel === 'convite' && preferencias.modo === 'expandida'} onmaximizar={maximizarJanela} />
    </div>
  {/if}

  {#if telaVisivel === 'checando'}
    <div class="tela tela-conteudo">
      <main class="checando">
        <h1 class="sr-only">μChat</h1>
        <LogoMicro tamanho={90} />
        <p role="status">{auth.error ?? 'Carregando…'}</p>
      </main>
    </div>
  {:else if telaVisivel === 'entrada'}
    <div class="tela tela-conteudo">
      <AuthScreen {auth} />
    </div>
  {:else if telaVisivel === 'convite' && conviteCodigo}
    <div class="tela tela-conteudo">
      <ConviteRecebido {rodas} code={conviteCodigo} ondone={conviteResolvido} />
    </div>
  {:else}
    <div class="tela area-interface">
      <div class="janela-home" class:compacta={modoVisivel === 'compacta'} class:nativa bind:this={moldura}
        style:--duracao-interface="{TRANSICAO_INTERFACE.duracao}ms">
        <div class="tela-conteudo conteudo-home">
          {#if store.backend.kind !== 'web'}
            <ControlesJanela ancorado maximizar={modoVisivel === 'expandida'} onmaximizar={maximizarJanela} />
          {/if}
          <HomeScreen
            {auth}
            {rodas}
            {presence}
            {store}
            {chat}
            {preferencias}
            {modoVisivel}
            callExpandida={mostrarCall && !avulsa}
            onconfiguracoes={nativa && preferencias.modo === 'compacta' ? configurar : undefined}
            onmaximizar={maximizarJanela}
            bind:aviso
            onentrar={(roda, call) => void entrarNaCall(roda, call)}
            onvoltar={voltarCall}
          >
            {#snippet callIntegrada()}
              <RoomScreen {store} {auth} {rodas} {chat} {preferencias} embutida
                onrodas={() => (naHome = true)}
                ondestaque={nativa ? () => (destacada = true) : undefined} />
            {/snippet}
          </HomeScreen>
        </div>
      </div>
    </div>
  {/if}
</div>

<style>
  .camada-fundo {
    position: fixed;
    inset: 0;
    pointer-events: none;
    transition: opacity var(--duracao-interface) ease-in-out;
  }

  .conteudo-tela, .conteudo-home { height: 100%; }
  .controles-soltos { position: relative; z-index: 20; }

  .conteudo-tela.nativa::after {
    content: '';
    position: fixed;
    inset: 0;
    border: 1px solid rgb(255 255 255 / 0.10);
    pointer-events: none;
    z-index: 21;
  }

  .tela-conteudo,
  .conteudo-tela :global(dialog[open]),
  .conteudo-tela :global(dialog[open]::backdrop) {
    transition: opacity 200ms ease-out;
  }

  .oculta .tela-conteudo,
  .oculta :global(dialog[open]),
  .oculta :global(dialog[open]::backdrop) {
    opacity: 0;
    pointer-events: none;
    transition: opacity 120ms ease-in;
  }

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
    --ease-interface: cubic-bezier(0.333, 0, 0.667, 1);
    transition:
      width var(--duracao-interface) var(--ease-interface),
      height var(--duracao-interface) var(--ease-interface),
      border-radius var(--duracao-interface) var(--ease-interface),
      border-color var(--duracao-interface) ease-in-out,
      background-color var(--duracao-interface) ease-in-out;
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
