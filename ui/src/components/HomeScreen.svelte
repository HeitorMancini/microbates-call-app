<script lang="ts">
  import { medirItens, moverItens } from "./transicaoCall";
  import { onDestroy, tick, untrack, type Snippet } from 'svelte';
  import { SvelteMap } from 'svelte/reactivity';
  import { fade } from 'svelte/transition';
  import { prefersReducedMotion } from 'svelte/motion';
  import type { AuthStore } from '../lib/auth.svelte';
  import type { ChatStore } from '../lib/chat.svelte';
  import { arrastavel } from '../lib/janela';
  import { preferenciasInterface, type ModoInterface, type PreferenciasInterface } from '../lib/preferencias-interface.svelte';
  import type { PresenceStore, RodaStore } from '../lib/rodas.svelte';
  import type { RoomStore } from '../lib/room.svelte';
  import type { Call, CallPresence, PresenceParticipant, Roda } from '../lib/types';
  import ChatRoda from './ChatRoda.svelte';
  import ControlBar from './ControlBar.svelte';
  import CriarRoda from './CriarRoda.svelte';
  import Dialog from './Dialog.svelte';
  import DialogoConfiguracoes from './DialogoConfiguracoes.svelte';
  import EntrarConvite from './EntrarConvite.svelte';
  import Icon from './Icon.svelte';
  import IndicadorAtualizacao from './IndicadorAtualizacao.svelte';
  import LogoMicro from './LogoMicro.svelte';
  import ParticipantesPrevia from './ParticipantesPrevia.svelte';
  import PeekRoda from './PeekRoda.svelte';
  import PerfilPainel from './PerfilPainel.svelte';
  import RodaCard from './RodaCard.svelte';

  let {
    auth, rodas, presence, store, chat, preferencias = preferenciasInterface,
    aviso = $bindable(null), modoVisivel = preferencias.modo, onentrar, onchat, onvoltar, onmaximizar,
    callExpandida = false, callIntegrada, onconfiguracoes,
  }: {
    auth: AuthStore;
    rodas: RodaStore;
    presence: PresenceStore;
    store: RoomStore;
    chat: ChatStore;
    preferencias?: PreferenciasInterface;
    modoVisivel?: ModoInterface;
    onmaximizar?: () => void;
    callExpandida?: boolean;
    callIntegrada?: Snippet<[(() => void) | undefined]>;
    onconfiguracoes?: () => void;
    aviso?: string | null;
    onentrar: (roda: Roda, call: Call) => void | Promise<void>;
    onchat?: (roda: Roda) => void;
    onvoltar: () => void;
  } = $props();

  let chatRoda = $state<Roda | null>(null);
  let criando = $state(false);
  let configuracoes = $state(false);
  let usandoConvite = $state(false);
  let recarregando = $state(false);
  let painelCall: HTMLElement | undefined = $state();
  let painelAtivo: HTMLElement | undefined = $state();
  let area: HTMLDivElement | undefined = $state();
  let conteudoHome: HTMLDivElement | undefined = $state();
  let superficie: HTMLDivElement | undefined = $state();
  let voltar: HTMLButtonElement | undefined = $state();
  let tituloRodas: HTMLHeadingElement | undefined = $state();
  let alternarOcupadas: HTMLButtonElement | undefined = $state();
  let ocupadasRecolhidas = $state(false);
  let selecoes = $state.raw<ReadonlyMap<string, string>>(new Map());
  let animando = $state(false);
  let manterPalco = $state(false);
  let entradaDaLista = $state(false);
  let estavaExpandida = false;
  let origemEntrada: HTMLElement | undefined;
  let medidasEntrada: ReturnType<typeof medirOrigem>;
  let entrando = false;
  let cancelarMovimento: (() => void) | undefined;
  let ultimaCall: { rodaId: string } | null = null;
  let presencaSaida = $state.raw<{ rodaId: string; base: CallPresence[] | undefined; call: CallPresence }>();
  let peekId = $state<string | null>(null);
  const peekRoda = $derived(rodas.rodas.find((r) => r.id === peekId) ?? null);
  const callAtualId = $derived(store.presente ? (store.call?.id ?? null) : null);
  const expandida = $derived(modoVisivel === 'expandida');
  const rodasComPresenca = $derived(rodas.rodas.map((roda) => {
    const presencas = presencaDaRoda(roda.id);
    const indisponivel = presence.allUnavailable || presence.unavailable.has(roda.id);
    const ocupadas = [...roda.calls].sort((a, b) => a.position - b.position).flatMap((call) => {
      const participantes = presencas?.find((p) => p.callId === call.id)?.participants;
      return participantes?.length ? [{ call, participantes }] : [];
    });
    const selecionada = ocupadas.find(({ call }) => call.id === selecoes.get(roda.id))
      ?? ocupadas.reduce<(typeof ocupadas)[number] | undefined>((maior, atual) =>
        !maior || atual.participantes.length > maior.participantes.length ? atual : maior, undefined);
    return { roda, presencas, indisponivel, ocupadas, selecionada };
  }));
  const callNaHome = $derived(expandida && store.presente && store.roda && store.call && !entradaDaLista);
  const rodasOcupadas = $derived(rodasComPresenca.filter((item) => !item.indisponivel && item.selecionada));
  const gradeCompacta = $derived(callNaHome
    ? rodasComPresenca.filter(({ roda }) => roda.id !== store.roda?.id)
    : rodasComPresenca.filter((item) => item.indisponivel || !item.selecionada));

  $effect(() => {
    if (!expandida) return;
    const novas = new SvelteMap<string, string>();
    for (const { roda, selecionada } of rodasComPresenca) {
      if (selecionada) novas.set(roda.id, selecionada.call.id);
    }
    untrack(() => {
      if (novas.size !== selecoes.size || [...novas].some(([id, call]) => selecoes.get(id) !== call)) selecoes = novas;
    });
  });

  function selecionar(rodaId: string, callId: string) {
    selecoes = new SvelteMap(selecoes).set(rodaId, callId);
  }

  const participantesAtivos = $derived(store.participants.map((p) => {
    const id = p.isLocal ? (auth.user?.id ?? p.id) : p.id;
    const membro = store.roda && rodas.members[store.roda.id]?.find((m) => m.userId === id);
    return { userId: id, displayName: p.name, avatarKey: membro?.avatarKey ?? null };
  }));

  $effect(() => presence.watchAll());
  onDestroy(() => cancelarMovimento?.());

  $effect.pre(() => {
    const aberta = callExpandida;
    const modoExpandido = expandida;
    const presente = store.presente;
    const atual = presente && store.call && store.roda
      ? { rodaId: store.roda.id }
      : null;
    const reduziu = prefersReducedMotion.current;
    untrack(() => {
      const anterior = ultimaCall;
      const recolhendo = estavaExpandida && !aberta;
      const saiuDaHome = !aberta && !estavaExpandida && !presente && !!anterior && !!painelAtivo && !entrando;
      const mudou = aberta !== estavaExpandida;
      ultimaCall = atual ?? (aberta ? anterior : null);
      estavaExpandida = aberta;
      if (!modoExpandido || reduziu) cancelarMovimento?.();
      if (modoExpandido && (mudou || saiuDaHome)) {
        const origem = aberta ? origemEntrada : recolhendo ? painelCall : painelAtivo;
        const medidas = aberta ? medidasEntrada : undefined;
        if (aberta) {
          origemEntrada = undefined;
          medidasEntrada = undefined;
        }
        void moverCall(aberta, origem, atual ?? anterior, medidas);
      } else if (!modoExpandido && mudou) {
        void tick().then(() => {
          if (aberta !== callExpandida) return;
          const alvo = aberta ? painelCall?.querySelector<HTMLElement>('h1') : voltar ?? tituloRodas;
          alvo?.focus({ preventScroll: true });
        });
      }
    });
  });

  function linhaDaRoda(id: string) {
    return Array.from(area?.querySelectorAll<HTMLElement>('[data-roda-id]') ?? []).find((cartao) => cartao.dataset.rodaId === id);
  }

  function presencaDaRoda(rodaId: string) {
    const base = presence.byRoda[rodaId];
    if (!expandida || store.presente) return base;
    // O palco sabe quem ficou na call até chegar o próximo resultado do polling.
    const saida = presencaSaida?.rodaId === rodaId && presencaSaida.base === base ? presencaSaida.call : null;
    const outras = base?.filter((p) => p.callId !== saida?.callId).map((p) => ({
      ...p,
      participants: p.participants.filter((pessoa) => pessoa.userId !== auth.user?.id),
    }));
    return saida ? [...(outras ?? []), saida] : outras;
  }

  function sairDaCall() {
    if (store.roda && store.call && store.local) {
      const rodaId = store.roda.id;
      const localId = auth.user?.id ?? store.local.id;
      const participantes: PresenceParticipant[] = participantesAtivos.filter((p) => p.userId !== localId);
      presencaSaida = {
        rodaId,
        base: presence.byRoda[rodaId],
        call: { callId: store.call.id, participants: participantes },
      };
    }
    void store.leave();
  }

  async function entrar(roda: Roda, call: Call, origem?: HTMLElement) {
    if (entrando) return;
    if (!expandida) {
      void onentrar(roda, call);
      return;
    }
    entrando = true;
    origemEntrada = origem ?? linhaDaRoda(roda.id);
    medidasEntrada = medirOrigem(origemEntrada);
    entradaDaLista = true;
    try {
      await onentrar(roda, call);
      await tick();
      if (!callExpandida && store.error) {
        focarAcao(linhaDaRoda(roda.id));
      }
    } finally {
      origemEntrada = undefined;
      medidasEntrada = undefined;
      entrando = false;
      if (!animando) entradaDaLista = false;
    }
  }

  function abrirCallAtiva() {
    origemEntrada = painelAtivo;
    onvoltar();
  }

  function focarAcao(cartao: HTMLElement | undefined) {
    const acao = cartao?.querySelector<HTMLElement>('[data-abrir-call], [data-entrar]:not(:disabled), button.cartao:not(:disabled)');
    const alternativa = cartao?.closest('#previas-call') ? alternarOcupadas : tituloRodas;
    const alvo = acao?.getClientRects().length ? acao : alternativa;
    alvo?.focus();
    return alvo;
  }

  function medirOrigem(origem: HTMLElement | undefined) {
    if (!origem?.isConnected || !area) return;
    const estilo = getComputedStyle(origem);
    return { caixa: origem.getBoundingClientRect(), limites: area.getBoundingClientRect(),
      canto: estilo.borderRadius, cor: estilo.backgroundColor };
  }

  async function moverCall(aberta: boolean, origem: HTMLElement | undefined, call: typeof ultimaCall,
    medidasEntrada?: ReturnType<typeof medirOrigem>) {
    const itens = medirItens(origem);
    const atual = cancelarMovimento ? superficie?.getBoundingClientRect() : undefined;
    cancelarMovimento?.();
    const destinoHome = () => store.presente ? painelAtivo
      : call ? linhaDaRoda(call.rodaId) : undefined;
    const janela = area;
    const { caixa: inicial, limites: limitesIniciais, canto: cantoInicial, cor: corInicial }
      = medirOrigem(origem) ?? medidasEntrada ?? {};
    const caixaInicial = atual ?? inicial;
    const podeAnimar = !!(janela && caixaInicial?.width && caixaInicial.height && !prefersReducedMotion.current);
    const manter = !aberta && origem === painelCall && store.presente;
    animando = podeAnimar;
    manterPalco = podeAnimar && manter;
    const animacoes: Animation[] = [];
    let observarTamanho: ResizeObserver | undefined;
    let observarDestino: MutationObserver | undefined;

    function focarDestino() {
      if (!area?.isConnected || aberta !== callExpandida || cancelarMovimento) return;
      if (!aberta) {
        const foco = focarAcao(destinoHome());
        return foco && document.activeElement !== foco;
      }
      const foco = painelCall?.querySelector<HTMLElement>('h1') ?? tituloRodas;
      foco?.focus({ preventScroll: true });
      return foco && document.activeElement !== foco;
    }

    function concluir() {
      if (cancelarMovimento !== concluir) return;
      cancelarMovimento = undefined;
      observarTamanho?.disconnect();
      observarDestino?.disconnect();
      window.removeEventListener('resize', concluir);
      for (const animacao of animacoes) animacao.cancel();
      animando = false;
      manterPalco = false;
      if (!entrando) entradaDaLista = false;
      void tick().then(() => {
        if (focarDestino()) requestAnimationFrame(focarDestino);
      });
    }

    cancelarMovimento = concluir;
    await tick();
    if (cancelarMovimento !== concluir) return;
    const destino = aberta ? painelCall : destinoHome();
    if (!podeAnimar || !janela || !limitesIniciais || !caixaInicial || !superficie?.animate || !destino?.isConnected) {
      concluir();
      return;
    }
    if (!aberta) destino.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    const caixaFinal = destino.getBoundingClientRect();
    const limites = janela.getBoundingClientRect();
    if (!caixaFinal.width || !caixaFinal.height || limites.width !== limitesIniciais.width || limites.height !== limitesIniciais.height) {
      concluir();
      return;
    }
    const corPalco = getComputedStyle(janela).getPropertyValue('--fundo-call-expandida');
    const estiloFinal = getComputedStyle(destino);
    const cantoFinal = estiloFinal.borderRadius;
    const quadro = (caixa: DOMRect, borderRadius: string | undefined, backgroundColor: string | undefined) => ({
      left: `${caixa.left - limites.left}px`,
      top: `${caixa.top - limites.top}px`,
      width: `${caixa.width}px`,
      height: `${caixa.height}px`,
      borderRadius,
      backgroundColor,
    });
    const tempo: KeyframeAnimationOptions = { duration: itens.size ? 400 : 280, easing: 'cubic-bezier(0.22, 1, 0.36, 1)', fill: 'both' };
    function contorno({ left, top, right, bottom, width, height }: DOMRect, canto: string | undefined) {
      const x = left - limites.left;
      const y = top - limites.top;
      const direita = right - limites.left;
      const base = bottom - limites.top;
      const raio = Math.min(Number.parseFloat(canto ?? '') || 0, width / 2, height / 2);
      const arco = `A ${raio} ${raio} 0 0 1`;
      return `M ${x + raio} ${y} H ${direita - raio} ${arco} ${direita} ${y + raio}
        V ${base - raio} ${arco} ${direita - raio} ${base}
        H ${x + raio} ${arco} ${x} ${base - raio}
        V ${y + raio} ${arco} ${x + raio} ${y} Z`.replace(/\s+/g, ' ');
    }
    const contornos = [contorno(caixaInicial, cantoInicial), contorno(caixaFinal, cantoFinal)];
    animacoes.push(superficie.animate([
      quadro(caixaInicial, cantoInicial, origem === painelCall ? corPalco : corInicial),
      quadro(caixaFinal, cantoFinal, aberta ? corPalco : estiloFinal.backgroundColor),
    ], tempo));
    if (itens.size && painelCall && conteudoHome && (aberta || destino === painelAtivo)) {
      moverItens(itens, destino, aberta, tempo, animacoes);
      const saida = aberta ? conteudoHome : painelCall;
      animacoes.push(saida.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 140, fill: 'both' }));
      animacoes.push((aberta ? painelCall : conteudoHome).animate(
        [{ opacity: 0 }, { opacity: 1 }], { duration: 140, fill: 'both' }));
    } else {
    if (painelCall) {
      animacoes.push(painelCall.animate(contornos.map((caminho) => ({ clipPath: `path('${caminho}')` })), tempo));
    }
    if (conteudoHome) {
      // O recorte deixa o ASCII visível através da call sem mostrar a home atrás dela.
      const moldura = `M 0 0 H ${limites.width} V ${limites.height} H 0 Z`;
      animacoes.push(conteudoHome.animate(contornos.map((caminho) => ({
        clipPath: `path(evenodd, '${moldura} ${caminho}')`,
      })), tempo));
    }
    }
    window.addEventListener('resize', concluir);
    observarTamanho = new ResizeObserver(() => {
      const atual = janela.getBoundingClientRect();
      if (atual.width !== limites.width || atual.height !== limites.height || !destino.getClientRects().length) concluir();
    });
    observarTamanho.observe(janela);
    observarTamanho.observe(destino);
    observarDestino = new MutationObserver(() => {
      if (!destino.isConnected || !destino.getClientRects().length) concluir();
    });
    observarDestino.observe(janela, { childList: true, subtree: true });
    void animacoes[0].finished.then(concluir, concluir);
  }

  function abrirConfiguracoes() {
    if (onconfiguracoes) onconfiguracoes();
    else configuracoes = true;
  }

  function fecharChat(mensagem?: string) {
    chatRoda = null;
    if (mensagem) aviso = mensagem;
  }

  async function recarregar() {
    if (recarregando || rodas.busy) return;
    recarregando = true;
    try { await rodas.load(); } finally { recarregando = false; }
  }

  function atalhosAudio(evento: KeyboardEvent) {
    if (!expandida || !store.presente || !evento.ctrlKey || !evento.shiftKey || evento.defaultPrevented) return;
    const tecla = evento.key.toLowerCase();
    if (tecla !== 'm' && tecla !== 'd') return;
    evento.preventDefault();
    if (evento.repeat) return;
    if (tecla === 'm') void store.toggleMute();
    else void store.toggleDeafen();
  }
</script>

<svelte:window onkeydown={atalhosAudio} />

<div class="home" class:expandida style:--espaco-controles={store.backend.kind === 'web' ? '0px' : '100px'}>
  <header class="barra" use:arrastavel={{ maximizarComDuploClique: modoVisivel === 'expandida', onmaximizar }}>
    <span class="marca" role="img" aria-label="μChat"><LogoMicro tamanho={36} /></span>
    <div class="barra-acoes">
      <IndicadorAtualizacao {store} />
    </div>
  </header>

  <div class="area-home" bind:this={area}>
  <div class="home-conteudo" class:recolhido={callExpandida && !animando} bind:this={conteudoHome}
    inert={callExpandida || animando} aria-hidden={callExpandida || animando}>
  {#if !expandida && store.presente && store.roda && store.call}
    <div class="em-call" role="region" aria-label="Em call"
      out:fade={{ duration: prefersReducedMotion.current ? 0 : 180 }}>
      <span class="em-call-texto"><span class="ponto" aria-hidden="true"></span>Em call: {store.roda.name} · {store.call.name}</span>
      <span class="em-call-acoes">
        <button type="button" class="botao" bind:this={voltar} onclick={onvoltar}>Voltar</button>
        <button type="button" class="botao sair" onclick={() => store.leave()}>Sair</button>
      </span>
    </div>
  {/if}
  {#if store.error}
    <div class="aviso" role="alert">
      <span>{store.error}</span>
      <button type="button" class="botao" onclick={() => store.dismissError()}>Entendi</button>
    </div>
  {/if}
  {#if aviso}
    <div class="aviso informativo" role="status">
      <span>{aviso}</span><button type="button" class="botao" onclick={() => (aviso = null)}>Entendi</button>
    </div>
  {/if}

  {#if chatRoda}
    <ChatRoda roda={chatRoda} {chat} onclose={fecharChat} />
  {:else}
    <div class="corpo">
      <section class="lateral" aria-label="Seu perfil">
        <PerfilPainel {auth} {expandida} onconfiguracoes={abrirConfiguracoes} />
      </section>
      <main class="principal" aria-labelledby="titulo-rodas">
        <div class="cabecalho">
          <div>
            <div class="titulo">
              <h1 id="titulo-rodas" tabindex="-1" bind:this={tituloRodas}>Suas rodas</h1>
              {#if !expandida}<span class="quantidade" aria-label="Quantidade de rodas">{rodas.rodas.length}</span>{/if}
            </div>
            {#if !expandida}<p>Encontre seus amigos. A conversa é de vocês.</p>{/if}
          </div>
          <div class="acoes-rodas">
            {#if expandida}
              <button type="button" class="convite-abrir" onclick={() => (usandoConvite = true)}>Usar convite</button>
            {/if}
            <button type="button" class="botao criar" class:botao-primario={!expandida} onclick={() => (criando = true)}>
              <span class="mais" aria-hidden="true">+</span> Criar roda
            </button>
          </div>
        </div>
        {#if !expandida}
          <div class="linha-lista">
            <h2>Seus espaços</h2>
            <button type="button" class="convite-abrir" onclick={() => (usandoConvite = true)}>Usar convite <span aria-hidden="true">↗</span></button>
          </div>
        {/if}
        {#if rodas.busy || recarregando}
          <p class="estado" role="status">Carregando rodas…</p>
        {/if}
        {#if rodas.error && !usandoConvite && !criando}
          <div class="falha" role="alert">
            <p>{rodas.error}</p>
            <button type="button" class="botao" disabled={rodas.busy || recarregando} onclick={recarregar}>Tentar novamente</button>
          </div>
        {:else if rodas.rodas.length === 0 && !rodas.busy && !recarregando}
          <p class="estado">Você ainda não está em nenhuma roda.</p>
        {/if}
        {#if callNaHome && store.roda && store.call}
          <section class="calls-agora" aria-labelledby="titulo-calls-agora">
            <h2 id="titulo-calls-agora"><span class="ponto" aria-hidden="true"></span>Você está em call</h2>
            <article class="painel-call-ativa" bind:this={painelAtivo} aria-label="Chamada ativa">
              <div class="painel-ativo-topo">
                <div data-flip="titulo" class="nome-call">
                  <h3>{store.call.name}</h3>
                  <span>{store.roda.name}</span>
                </div>
                <button type="button" class="botao botao-primario" data-abrir-call onclick={abrirCallAtiva}>Abrir roda</button>
              </div>
              <ParticipantesPrevia {auth} participantes={participantesAtivos} ativa />
              <ControlBar {store} fixa>
                {#snippet acoes()}
                  <button type="button" data-flip="sair" class="controle-call sair" aria-label="Sair da call" onclick={sairDaCall}>
                    <Icon name="phone-leave" size={18} /> Sair
                  </button>
                {/snippet}
              </ControlBar>
            </article>
          </section>
        {:else if expandida && rodasOcupadas.length}
          <section class="calls-agora" aria-labelledby="titulo-calls-agora">
            <h2 id="titulo-calls-agora">
              <button type="button" class="alternar-ocupadas" aria-expanded={!ocupadasRecolhidas}
                aria-controls="previas-call" bind:this={alternarOcupadas}
                onclick={() => (ocupadasRecolhidas = !ocupadasRecolhidas)}>
                <span class="ponto" aria-hidden="true"></span>Em call agora <Icon name="chevron-down" size={18} />
              </button>
            </h2>
            <ul id="previas-call" class="rodas grade-rodas" hidden={ocupadasRecolhidas}>
              {#each rodasOcupadas as item (item.roda.id)}
                {@render cartao(item, true)}
              {/each}
            </ul>
          </section>
        {/if}
        {#if (expandida ? gradeCompacta : rodasComPresenca).length}
          <ul class="rodas" class:grade-rodas={expandida}
            class:divisoria={expandida && !callNaHome && rodasOcupadas.length > 0} aria-label="Rodas">
            {#each (expandida ? gradeCompacta : rodasComPresenca) as item (item.roda.id)}
              {@render cartao(item)}
            {/each}
          </ul>
        {/if}
        {#if rodas.invitations.length > 0}
          <h2 class="titulo-convites">Convites pendentes <span class="selo">{rodas.invitations.length}</span></h2>
          <ul class="convites" aria-label="Convites pendentes">
            {#each rodas.invitations as convite (convite.id)}
              <li class="convite">
                <span><strong>{convite.invitedByName}</strong> convidou você para <strong>{convite.rodaName}</strong></span>
                <span class="convite-acoes">
                  <button type="button" class="botao botao-primario" disabled={rodas.busy} onclick={() => rodas.respond(convite.id, true)}>Aceitar</button>
                  <button type="button" class="botao" disabled={rodas.busy} onclick={() => rodas.respond(convite.id, false)}>Recusar</button>
                </span>
              </li>
            {/each}
          </ul>
        {/if}
      </main>
    </div>
  {/if}
  </div>
  {#if expandida && animando}
    <div class="superficie-call" aria-hidden="true" bind:this={superficie}></div>
  {/if}
  {#if (callExpandida || manterPalco) && callIntegrada}
    <section class="call-integrada" class:animando aria-label="Roda de conversa" bind:this={painelCall}
      inert={expandida && (!callExpandida || animando)} aria-hidden={expandida && (!callExpandida || animando) ? 'true' : undefined}
      transition:fade={{ duration: expandida || prefersReducedMotion.current ? 0 : 220 }}
      onintrostart={(e) => { if (!expandida) e.currentTarget.removeAttribute('aria-hidden'); }}
      onoutrostart={(e) => e.currentTarget.setAttribute('aria-hidden', 'true')}>
      {@render callIntegrada(expandida ? sairDaCall : undefined)}
    </section>
  {/if}
  </div>
</div>

{#snippet cartao({ roda, presencas, indisponivel, ocupadas, selecionada }: (typeof rodasComPresenca)[number], miniatura = false)}
  <li>
    <RodaCard {auth} {roda} presence={presencas} unavailable={indisponivel} {callAtualId}
      {expandida} {ocupadas} selecionada={miniatura ? selecionada : undefined}
      onselecionar={(id) => selecionar(roda.id, id)}
      ontrar={(call) => void entrar(roda, call)}
      onespiar={() => (peekId = roda.id)}
      onchat={() => { chatRoda = roda; onchat?.(roda); }}
    />
  </li>
{/snippet}

<CriarRoda {rodas} bind:open={criando} />
<DialogoConfiguracoes {store} {auth} {preferencias} bind:open={configuracoes} />
<Dialog id="usar-convite" title="Usar convite" bind:open={usandoConvite}>
  <EntrarConvite {rodas} />
</Dialog>
{#if peekRoda}
  <PeekRoda {auth} roda={peekRoda} {rodas} {presence} onclose={() => (peekId = null)}
    onentrar={(call) => { const roda = peekRoda; peekId = null; void entrar(roda, call); }} />
{/if}

<style>
  .home { position: relative; height: 100%; min-height: 0; display: flex; flex-direction: column; box-sizing: border-box; }
  .home-conteudo { flex: 1; min-height: 0; display: flex; flex-direction: column; transition: opacity 220ms ease; }
  .home-conteudo.recolhido { opacity: 0; }
  .call-integrada { position: absolute; inset: 56px 0 0; z-index: 2; }
  .area-home { display: contents; }
  .expandida .area-home {
    --fundo-call-expandida: rgb(13 13 17 / 0.46);
    position: relative;
    display: flex;
    flex: 1;
    min-height: 0;
    overflow: clip;
  }
  .expandida .home-conteudo { min-width: 0; transition: none; }
  .expandida .call-integrada { inset: 0; }
  .expandida .call-integrada:not(.animando) { background: var(--fundo-call-expandida); }
  .superficie-call {
    position: absolute;
    z-index: 1;
    overflow: hidden;
    pointer-events: none;
    box-shadow: inset 0 0 0 1px #ffffff17;
  }
  .barra { flex: none; height: 56px; display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 0 calc(20px + var(--espaco-controles)) 0 28px; border-bottom: 1px solid #ffffff0e; }
  .marca { display: flex; align-items: center; gap: 1px; color: var(--color-nevoa); font-size: 15px; font-weight: 700; }
  .barra-acoes { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .expandida .barra {
    position: relative;
    z-index: 3;
    height: 60px;
    padding-inline: clamp(16px, 3.8cqw, 64px) calc(clamp(16px, 3.8cqw, 64px) + var(--espaco-controles));
  }
  .corpo { flex: 1; min-height: 0; display: grid; grid-template-columns: 208px minmax(0, 1fr); }
  .expandida .corpo {
    width: min(92%, 1220px);
    margin-inline: auto;
    padding-block: 32px 24px;
    grid-template-columns: 166px minmax(0, 1fr);
    gap: 30px;
  }
  .expandida .lateral { padding: 8px 18px 8px 8px; overflow-y: auto; scroll-padding: 8px; }
  .expandida .principal { padding: 8px; scroll-padding: 8px; }
  .lateral { min-height: 0; min-width: 0; padding: 28px 28px 20px; border-right: 1px solid #ffffff0e; }
  .principal { min-width: 0; min-height: 0; overflow-y: auto; padding: 36px; }
  .cabecalho { display: flex; justify-content: space-between; align-items: flex-start; gap: 24px; }
  .acoes-rodas { display: contents; }
  .expandida .cabecalho { align-items: center; gap: 8px; margin-bottom: 12px; }
  .expandida .acoes-rodas { display: flex; flex-wrap: wrap; gap: 8px; }
  .titulo { display: flex; align-items: center; gap: 12px; }
  h1 { margin: 0; font-size: 30px; font-weight: 650; line-height: 1.2; letter-spacing: -1px; }
  .quantidade { display: grid; place-items: center; min-width: 24px; height: 24px; padding: 0 4px; border: 1px solid var(--color-trilho); border-radius: 8px; font-size: 13px; color: var(--color-nevoa); }
  .cabecalho p { margin: 10px 0 0; color: var(--color-nevoa); font-size: 14px; }
  .criar { flex: none; min-height: 44px; white-space: nowrap; border-radius: 10px; font-size: 14px; }
  .criar:hover { transform: translateY(-1px); }
  .mais { font-size: 22px; font-weight: 400; line-height: 1; }
  .linha-lista { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin: 24px 0 10px; }
  h2 { margin: 0; font-size: 13px; font-weight: 500; color: var(--color-nevoa); }
  .convite-abrir { display: inline-flex; align-items: center; gap: 8px; min-height: 44px; padding: 0 8px; border: 0; border-radius: 8px; background: transparent; color: var(--color-nevoa); font-size: 13px; }
  .convite-abrir:hover { background: var(--color-valvula-fundo); color: var(--color-valvula-legivel); }
  .rodas, .convites { display: grid; gap: 12px; margin: 0; padding: 3px; list-style: none; }
  .grade-rodas { grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 16px; padding: 2px; }
  .grade-rodas[hidden] { display: none; }
  .rodas.divisoria { border-top: 1px solid #ffffff16; padding-top: 22px; }
  .estado { margin: 8px 0 16px; color: var(--color-nevoa); font-size: 14px; }
  .falha { margin-bottom: 16px; color: var(--color-corte); }
  .falha p { overflow-wrap: anywhere; }
  .titulo-convites { margin: 24px 0 12px; }
  .selo { margin-left: 6px; color: var(--color-valvula-legivel); }
  .convite { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 12px; padding: 14px; border: 1px solid var(--color-trilho); border-radius: 14px; background: var(--color-placa); font-size: 14px; overflow-wrap: anywhere; }
  .convite-acoes, .em-call-acoes { display: flex; flex: none; gap: 6px; }
  .em-call, .aviso { display: flex; flex: none; align-items: center; justify-content: space-between; gap: 12px; margin: 8px 20px 0; padding: 6px 8px 6px 14px; border: 1px solid var(--color-trilho); border-radius: 14px; background: var(--color-placa); font-size: 13px; }
  .em-call-texto { display: flex; align-items: center; gap: 8px; min-width: 0; overflow-wrap: anywhere; }
  .ponto { flex: none; width: 7px; height: 7px; border-radius: 50%; background: var(--color-sinal); }
  .aviso { background: var(--color-corte-fundo); border-color: var(--color-corte); overflow-wrap: anywhere; }
  .informativo { background: var(--color-placa); border-color: var(--color-trilho); }
  .sair:hover { color: var(--color-corte); }
  .calls-agora { margin-bottom: 26px; }
  .calls-agora > h2 {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 0 0 14px;
    color: var(--color-giz);
    font-size: 24px;
    font-weight: 650;
    letter-spacing: -0.6px;
  }
  .alternar-ocupadas {
    display: inline-flex; align-items: center; gap: 8px; min-height: 44px;
    padding: 0 8px; border: 0; border-radius: 8px; background: transparent; font: inherit;
  }
  .alternar-ocupadas:hover { background: var(--color-valvula-fundo); }
  .alternar-ocupadas[aria-expanded='false'] :global(svg) { rotate: -90deg; }
  .painel-call-ativa {
    min-width: 0;
    padding: 14px 20px;
    border: 1px solid var(--color-trilho);
    border-radius: 21px;
    background: rgb(17 17 21 / 0.8);
  }
  .painel-ativo-topo { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .nome-call h3 { margin: 0; font-size: 17px; overflow-wrap: anywhere; }
  .nome-call > span { color: var(--color-nevoa); font-size: 13px; }
  .painel-ativo-topo button { min-height: 44px; flex: none; }
  .nome-call { min-width: 0; overflow-wrap: anywhere; }
  @container (max-width: 800px) {
    .expandida .corpo { display: block; padding-block: 0 20px; overflow-y: auto; }
    .expandida .lateral { padding: 12px 8px; border-right: 0; border-bottom: 1px solid #ffffff16; overflow: visible; }
    .expandida .principal { padding-top: 18px; overflow: visible; }
    .grade-rodas { grid-template-columns: minmax(0, 1fr); gap: 12px; }
  }
  @container (max-width: 820px) {
    .corpo { grid-template-columns: 176px minmax(0, 1fr); }
    .lateral { padding-bottom: 16px; }
    .principal { padding: 28px 24px; }
    .cabecalho { flex-wrap: wrap; gap: 16px; }
  }
  @container (max-width: 600px) {
    .barra { padding-left: 20px; padding-right: calc(12px + var(--espaco-controles)); }
    .corpo { display: flex; flex-direction: column; }
    .lateral { flex: none; padding: 16px 20px; border-right: 0; border-bottom: 1px solid #ffffff0e; }
    .principal { flex: 1; padding: 24px 20px; }
    .cabecalho { gap: 20px; }
    .cabecalho > div, .criar { width: 100%; }
    h1 { font-size: 27px; }
    .linha-lista { margin-top: 16px; }
    .em-call, .aviso { flex-wrap: wrap; margin-inline: 12px; }
    .expandida .barra { padding-left: 12px; padding-right: calc(8px + var(--espaco-controles)); gap: 6px; }
    .expandida .cabecalho > div { width: auto; }
    .expandida .criar { width: auto; }
    .expandida .acoes-rodas { gap: 4px; }
    .expandida .titulo { gap: 6px; }
    .expandida .titulo h1 { font-size: 23px; }
    .painel-call-ativa { padding-inline: 12px; }
  }
</style>
