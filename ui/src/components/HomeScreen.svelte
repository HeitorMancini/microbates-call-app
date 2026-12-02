<script lang="ts">
  import { tick, type Snippet } from 'svelte';
  import { fade } from 'svelte/transition';
  import { prefersReducedMotion } from 'svelte/motion';
  import type { AuthStore } from '../lib/auth.svelte';
  import type { ChatStore } from '../lib/chat.svelte';
  import { arrastavel } from '../lib/janela';
  import { preferenciasInterface, type ModoInterface, type PreferenciasInterface } from '../lib/preferencias-interface.svelte';
  import type { PresenceStore, RodaStore } from '../lib/rodas.svelte';
  import type { RoomStore } from '../lib/room.svelte';
  import type { Call, Roda } from '../lib/types';
  import ChatRoda from './ChatRoda.svelte';
  import CriarRoda from './CriarRoda.svelte';
  import Dialog from './Dialog.svelte';
  import DialogoConfiguracoes from './DialogoConfiguracoes.svelte';
  import EntrarConvite from './EntrarConvite.svelte';
  import IndicadorAtualizacao from './IndicadorAtualizacao.svelte';
  import LogoMicro from './LogoMicro.svelte';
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
    callIntegrada?: Snippet;
    onconfiguracoes?: () => void;
    aviso?: string | null;
    onentrar: (roda: Roda, call: Call) => void;
    onchat?: (roda: Roda) => void;
    onvoltar: () => void;
  } = $props();

  let chatRoda = $state<Roda | null>(null);
  let criando = $state(false);
  let configuracoes = $state(false);
  let usandoConvite = $state(false);
  let recarregando = $state(false);
  let painelCall: HTMLElement | undefined = $state();
  let voltar: HTMLButtonElement | undefined = $state();
  let tituloRodas: HTMLHeadingElement | undefined = $state();
  let estavaExpandida = false;
  let peekId = $state<string | null>(null);
  const peekRoda = $derived(rodas.rodas.find((r) => r.id === peekId) ?? null);
  const callAtualId = $derived(store.presente ? (store.call?.id ?? null) : null);

  $effect(() => presence.watchAll());

  $effect(() => {
    const aberta = callExpandida;
    const recolhendo = estavaExpandida && !aberta;
    estavaExpandida = aberta;
    if (aberta || recolhendo) {
      void tick().then(() => {
        if (aberta !== callExpandida) return;
        if (aberta) painelCall?.querySelector<HTMLElement>('h1')?.focus({ preventScroll: true });
        else (voltar ?? tituloRodas)?.focus({ preventScroll: true });
      });
    }
  });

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
</script>

<div class="home" style:--espaco-controles={store.backend.kind === 'web' ? '0px' : '100px'}>
  <header class="barra" use:arrastavel={{ maximizarComDuploClique: modoVisivel === 'expandida', onmaximizar }}>
    <span class="marca" role="img" aria-label="μChat"><LogoMicro tamanho={36} /></span>
    <div class="barra-acoes">
      <IndicadorAtualizacao {store} />
      <button type="button" class="modo-interface" role="switch" aria-label="Interface expandida"
        aria-checked={modoVisivel === 'expandida'}
        title={modoVisivel === 'expandida' ? 'Usar interface compacta' : 'Usar interface expandida'}
        onclick={() => preferencias.setModo(preferencias.modo === 'expandida' ? 'compacta' : 'expandida')}>
        <span class="modo-legenda" aria-hidden="true">{modoVisivel === 'expandida' ? 'Expandida' : 'Compacta'}</span>
        <span class="trilho-modo" aria-hidden="true"><span class="indicador-modo"></span></span>
      </button>
    </div>
  </header>

  <div class="home-conteudo" class:recolhido={callExpandida} inert={callExpandida} aria-hidden={callExpandida}>
  {#if store.presente && store.roda && store.call}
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
        <PerfilPainel {auth} onconfiguracoes={abrirConfiguracoes} />
      </section>
      <main class="principal" aria-labelledby="titulo-rodas">
        <div class="cabecalho">
          <div>
            <div class="titulo">
              <h1 id="titulo-rodas" tabindex="-1" bind:this={tituloRodas}>Suas rodas</h1>
              <span class="quantidade" aria-label="Quantidade de rodas">{rodas.rodas.length}</span>
            </div>
            <p>Encontre seus amigos. A conversa é de vocês.</p>
          </div>
          <button type="button" class="botao botao-primario criar" onclick={() => (criando = true)}>
            <span class="mais" aria-hidden="true">+</span> Criar roda
          </button>
        </div>
        <div class="linha-lista">
          <h2>Seus espaços</h2>
          <button type="button" class="convite-abrir" onclick={() => (usandoConvite = true)}>Usar convite <span aria-hidden="true">↗</span></button>
        </div>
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
        <ul class="rodas" aria-label="Rodas">
          {#each rodas.rodas as roda (roda.id)}
            <li>
              <RodaCard
                {auth} {roda} presence={presence.byRoda[roda.id]}
                unavailable={presence.allUnavailable || presence.unavailable.has(roda.id)} {callAtualId}
                ontrar={(call) => onentrar(roda, call)}
                onespiar={() => (peekId = roda.id)}
                onchat={() => { chatRoda = roda; onchat?.(roda); }}
              />
            </li>
          {/each}
        </ul>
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
  {#if callExpandida && callIntegrada}
    <section class="call-integrada" aria-label="Roda de conversa" bind:this={painelCall}
      transition:fade={{ duration: prefersReducedMotion.current ? 0 : 220 }}
      onintrostart={(e) => e.currentTarget.removeAttribute('aria-hidden')}
      onoutrostart={(e) => e.currentTarget.setAttribute('aria-hidden', 'true')}>
      {@render callIntegrada()}
    </section>
  {/if}
</div>

<CriarRoda {rodas} bind:open={criando} />
<DialogoConfiguracoes {store} {auth} {preferencias} bind:open={configuracoes} />
<Dialog id="usar-convite" title="Usar convite" bind:open={usandoConvite}>
  <EntrarConvite {rodas} />
</Dialog>
{#if peekRoda}
  <PeekRoda {auth} roda={peekRoda} {rodas} {presence} onclose={() => (peekId = null)}
    onentrar={(call) => { const roda = peekRoda; peekId = null; onentrar(roda, call); }} />
{/if}

<style>
  .home { position: relative; height: 100%; min-height: 0; display: flex; flex-direction: column; box-sizing: border-box; }
  .home-conteudo { flex: 1; min-height: 0; display: flex; flex-direction: column; transition: opacity 220ms ease; }
  .home-conteudo.recolhido { opacity: 0; }
  .call-integrada { position: absolute; inset: 56px 0 0; z-index: 2; background: rgb(11 11 13 / 0.23); }
  .barra { flex: none; height: 56px; display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 0 calc(20px + var(--espaco-controles)) 0 28px; border-bottom: 1px solid #ffffff0e; }
  .marca { display: flex; align-items: center; gap: 1px; color: var(--color-nevoa); font-size: 15px; font-weight: 700; }
  .barra-acoes { display: flex; align-items: center; gap: 8px; }
  .modo-interface { display: flex; align-items: center; justify-content: center; gap: 8px; min-width: 44px; min-height: 44px; padding: 0 4px; border: 0; border-radius: 8px; background: transparent; color: var(--color-nevoa); font-size: 12px; }
  .trilho-modo { position: relative; display: block; width: 36px; height: 22px; border: 1px solid var(--color-nevoa); border-radius: 11px; background: var(--color-placa); transition: background-color 180ms ease, border-color 180ms ease; }
  .indicador-modo { position: absolute; top: 3px; left: 3px; width: 14px; height: 14px; border-radius: 50%; background: var(--color-giz); transition: transform 180ms var(--ease-saida), background-color 180ms ease; }
  .modo-interface[aria-checked='true'] .trilho-modo { background: var(--color-valvula); border-color: var(--color-valvula-legivel); }
  .modo-interface[aria-checked='true'] .indicador-modo { transform: translateX(14px); background: var(--color-valvula-texto); }
  .modo-interface:hover .trilho-modo { outline: 1px solid var(--color-valvula-legivel); outline-offset: 3px; }
  @container (max-width: 600px) { .modo-legenda { display: none; } }
  .corpo { flex: 1; min-height: 0; display: grid; grid-template-columns: 208px minmax(0, 1fr); }
  .lateral { min-height: 0; min-width: 0; padding: 28px 28px 20px; border-right: 1px solid #ffffff0e; }
  .principal { min-width: 0; min-height: 0; overflow-y: auto; padding: 36px; }
  .cabecalho { display: flex; justify-content: space-between; align-items: flex-start; gap: 24px; }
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
  }
</style>
