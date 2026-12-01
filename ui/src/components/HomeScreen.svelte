<script lang="ts">
  import { blobatar } from 'blobatar';
  import type { AuthStore } from '../lib/auth.svelte';
  import { corDoBlob, destaqueDe } from '../lib/cor';
  import { arrastavel } from '../lib/janela';
  import { preferenciasInterface, type PreferenciasInterface } from '../lib/preferencias-interface.svelte';
  import type { PresenceStore, RodaStore } from '../lib/rodas.svelte';
  import type { RoomStore } from '../lib/room.svelte';
  import type { Call, Roda } from '../lib/types';
  import { aplicarDestaque } from '../lib/tema';
  import CriarRoda from './CriarRoda.svelte';
  import ChatRoda from './ChatRoda.svelte';
  import DialogoConfiguracoes from './DialogoConfiguracoes.svelte';
  import EntrarConvite from './EntrarConvite.svelte';
  import IndicadorAtualizacao from './IndicadorAtualizacao.svelte';
  import PeekRoda from './PeekRoda.svelte';
  import PerfilPainel from './PerfilPainel.svelte';
  import RodaCard from './RodaCard.svelte';
  import type { ChatStore } from '../lib/chat.svelte';

  let {
    auth,
    rodas,
    presence,
    store,
    chat,
    preferencias = preferenciasInterface,
    aviso = $bindable(null),
    onentrar,
    onchat,
    onvoltar,
  }: {
    auth: AuthStore;
    rodas: RodaStore;
    presence: PresenceStore;
    store: RoomStore;
    chat: ChatStore;
    preferencias?: PreferenciasInterface;
    /** Aviso informativo (ex.: "Esta roda foi excluída."), dispensável. */
    aviso?: string | null;
    /** Entra na call (o dono da navegação sai de outra call antes, se preciso). */
    onentrar: (roda: Roda, call: Call) => void;
    onchat?: (roda: Roda) => void;
    /** Volta para a tela da call que continua ativa. */
    onvoltar: () => void;
  } = $props();

  // Roda cujo chat está aberto na janela da home (guardada por valor: se a roda sumir, o
  // aviso ainda precisa do nome/estado até o chat se fechar).
  let chatRoda = $state<Roda | null>(null);

  function fecharChat(mensagem?: string) {
    chatRoda = null;
    if (mensagem) aviso = mensagem;
  }

  // A cor de destaque do usuário (ou a derivada do blob dele) vale para o app inteiro.
  $effect(() => {
    const u = auth.user;
    if (!u) return;
    aplicarDestaque(destaqueDe(u.accentColor ?? corDoBlob(blobatar(u.username))));
  });

  // Presença de todas as rodas enquanto a home está montada (o store pausa com a aba oculta).
  $effect(() => presence.watchAll());

  let criando = $state(false);
  let configuracoes = $state(false);
  let peekId = $state<string | null>(null);
  const peekRoda = $derived(rodas.rodas.find((r) => r.id === peekId) ?? null);

  let perfilEl: HTMLElement | undefined = $state();

  const reduzMovimento = () =>
    typeof matchMedia !== 'undefined' && matchMedia('(prefers-reduced-motion: reduce)').matches;

  // O avatar do perfil "olha" para o cartão: só `transform`, via `--alvo-y` no painel.
  function mirar(alvo: EventTarget | null) {
    if (!perfilEl || reduzMovimento()) return;
    const cartao = (alvo as Element | null)?.closest?.('[data-roda-id]');
    if (!cartao) return;
    const c = cartao.getBoundingClientRect();
    const p = perfilEl.getBoundingClientRect();
    const dy = (c.top + c.height / 2 - (p.top + p.height / 2)) * 0.35;
    perfilEl.style.setProperty('--alvo-y', `${Math.round(Math.max(-90, Math.min(90, dy)))}px`);
  }

  function soltar(proximo: EventTarget | null) {
    if (!(proximo as Element | null)?.closest?.('[data-roda-id]')) perfilEl?.style.removeProperty('--alvo-y');
  }

  const callAtualId = $derived(store.presente ? (store.call?.id ?? null) : null);
</script>

<div class="home">
  <header class="barra" use:arrastavel={{ maximizarComDuploClique: preferencias.modo === 'expandida' }}>
    <span class="marca"><b>μ</b>Chat</span>
    <IndicadorAtualizacao {store} />
  </header>

  {#if store.presente && store.roda && store.call}
    <div class="em-call" role="region" aria-label="Em call">
      <span class="em-call-texto"><span class="ponto" aria-hidden="true"></span>Em call: {store.roda.name} · {store.call.name}</span>
      <span class="em-call-acoes">
        <button type="button" class="botao" onclick={onvoltar}>Voltar</button>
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
      <span>{aviso}</span>
      <button type="button" class="botao" onclick={() => (aviso = null)}>Entendi</button>
    </div>
  {/if}

  {#if chatRoda}
    <ChatRoda roda={chatRoda} {chat} onclose={fecharChat} />
  {:else}
  <main class="metades">
    <h1 class="sr-only">μChat</h1>
    <section class="esquerda" bind:this={perfilEl} aria-label="Seu perfil">
      <PerfilPainel {auth} onconfiguracoes={() => (configuracoes = true)} />
    </section>

    <section class="direita" aria-labelledby="titulo-rodas">
      <div class="cabeca">
        <h2 id="titulo-rodas">Suas rodas</h2>
        {#if rodas.invitations.length > 0}
          <span class="selo">
            <span aria-hidden="true">{rodas.invitations.length}</span>
            <span class="sr-only"
              >{rodas.invitations.length} {rodas.invitations.length === 1 ? 'convite pendente' : 'convites pendentes'}</span
            >
          </span>
        {/if}
      </div>

      {#if rodas.rodas.length === 0 && !rodas.busy}
        <p class="vazio">Você ainda não está em nenhuma roda.</p>
      {/if}

      <div
        class="lista"
        role="presentation"
        onpointerover={(e) => mirar(e.target)}
        onpointerout={(e) => soltar(e.relatedTarget)}
        onfocusin={(e) => mirar(e.target)}
        onfocusout={(e) => soltar(e.relatedTarget)}
      >
        <ul class="rodas" aria-label="Rodas">
          {#each rodas.rodas as roda (roda.id)}
            <li>
              <RodaCard
                {auth}
                {roda}
                presence={presence.byRoda[roda.id]}
                unavailable={presence.unavailable.has(roda.id)}
                {callAtualId}
                ontrar={(call) => onentrar(roda, call)}
                onespiar={() => (peekId = roda.id)}
                onchat={() => {
                  chatRoda = roda;
                  onchat?.(roda);
                }}
              />
            </li>
          {/each}
        </ul>
      </div>

      <button type="button" class="criar" onclick={() => (criando = true)}>
        <span aria-hidden="true">+</span> Criar roda
      </button>

      {#if rodas.invitations.length > 0}
        <ul class="convites" aria-label="Convites pendentes">
          {#each rodas.invitations as convite (convite.id)}
            <li class="convite">
              <span class="convite-texto">
                <strong>{convite.invitedByName}</strong> convidou você para <strong>{convite.rodaName}</strong>
              </span>
              <span class="convite-acoes">
                <button type="button" class="botao botao-primario" disabled={rodas.busy} onclick={() => rodas.respond(convite.id, true)}>
                  Aceitar
                </button>
                <button type="button" class="botao" disabled={rodas.busy} onclick={() => rodas.respond(convite.id, false)}>
                  Recusar
                </button>
              </span>
            </li>
          {/each}
        </ul>
      {/if}

      <EntrarConvite {rodas} />
    </section>
  </main>
  {/if}
</div>

<CriarRoda {rodas} bind:open={criando} />
<DialogoConfiguracoes {store} bind:open={configuracoes} />

{#if peekRoda}
  <PeekRoda
    {auth}
    roda={peekRoda}
    {rodas}
    {presence}
    onclose={() => (peekId = null)}
    onentrar={(call) => {
      const roda = peekRoda;
      peekId = null;
      onentrar(roda, call);
    }}
  />
{/if}

<style>
  .home {
    position: relative;
    height: 100%;
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    padding-top: 34px;
  }

  .barra {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    height: 34px;
    z-index: 5;
    display: flex;
    align-items: center;
    gap: 0.75rem;
    padding: 0 12px 0 16px;
  }

  .marca {
    font-size: 13px;
    font-weight: 700;
    letter-spacing: 0.01em;
    color: var(--color-nevoa);
  }

  .marca b {
    color: #ff2e6e;
    font-weight: 800;
  }

  .em-call,
  .aviso {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin: 4px 24px 0;
    padding: 6px 8px 6px 16px;
    border-radius: var(--radius-botao);
    border: 1px solid var(--color-trilho);
    background: var(--color-placa);
    font-size: 14px;
    font-weight: 600;
  }

  .aviso {
    background: var(--color-corte-fundo);
    border-color: var(--color-corte);
  }

  .aviso.informativo {
    background: var(--color-placa);
    border-color: var(--color-trilho);
  }

  .em-call-texto {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ponto {
    flex: none;
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--color-sinal);
  }

  .em-call-acoes {
    display: flex;
    gap: 6px;
  }

  .sair:hover:not(:disabled) {
    color: var(--color-corte);
  }

  .metades {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: 1fr 1fr;
  }

  .esquerda {
    display: grid;
    place-items: center;
    padding: 24px;
    min-height: 0;
  }

  .direita {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-height: 0;
    overflow-y: auto;
    padding: 24px 28px 24px 8px;
  }

  .cabeca {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 700;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--color-nevoa);
  }

  .selo {
    min-width: 22px;
    padding: 0 7px;
    border-radius: var(--radius-pill);
    background: var(--color-valvula);
    color: var(--color-valvula-texto);
    font-size: 12px;
    font-weight: 800;
    line-height: 22px;
    text-align: center;
  }

  .vazio {
    margin: 0;
    color: var(--color-nevoa);
  }

  .rodas,
  .convites {
    display: grid;
    gap: 10px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .criar {
    min-height: 56px;
    border: 2px dashed var(--color-valvula);
    border-radius: var(--radius-botao);
    background: transparent;
    color: var(--color-giz);
    font-weight: 700;
    transition:
      background-color 160ms ease,
      transform 160ms var(--ease-saida);
  }

  .criar:hover {
    background: var(--color-valvula-fundo);
  }

  .criar:active {
    transform: scale(0.99);
  }

  .convite {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 10px 14px;
    border: 1px solid var(--color-trilho);
    border-radius: var(--radius-botao);
    background: var(--color-placa);
    font-size: 14px;
  }

  .convite-acoes {
    display: flex;
    gap: 6px;
  }

  @media (max-width: 719px) {
    .metades {
      grid-template-columns: 1fr;
      grid-template-rows: auto 1fr;
      overflow-y: auto;
    }

    .esquerda {
      padding: 12px;
    }

    .direita {
      overflow-y: visible;
      padding: 8px 20px 24px;
    }
  }
</style>
