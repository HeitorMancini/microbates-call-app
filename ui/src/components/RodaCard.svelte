<script lang="ts" module>
  // Só um menu de chamadas aberto por vez: guarda qual cartão é o dono do menu aberto.
  const menu = $state<{ dono: symbol | null }>({ dono: null });
</script>

<script lang="ts">
  import { tick } from 'svelte';
  import { prefersReducedMotion } from 'svelte/motion';
  import type { AuthStore } from '../lib/auth.svelte';
  import type { Call, CallPresence, Roda } from '../lib/types';
  import Avatar from './Avatar.svelte';
  import ChamadasMenu from './ChamadasMenu.svelte';
  import Icon from './Icon.svelte';
  import ParticipantesPrevia from './ParticipantesPrevia.svelte';

  let {
    auth,
    roda,
    presence,
    unavailable,
    callAtualId = null,
    expandida = false,
    ocupadas = [],
    selecionada,
    onselecionar,
    ontrar,
    onespiar,
    onchat,
  }: {
    auth: AuthStore;
    roda: Roda;
    presence: CallPresence[] | undefined;
    unavailable: boolean;
    callAtualId?: string | null;
    expandida?: boolean;
    ocupadas?: { call: Call; participantes: CallPresence['participants'] }[];
    selecionada?: (typeof ocupadas)[number];
    onselecionar?: (id: string) => void;
    ontrar: (call: Call) => void;
    onespiar: () => void;
    onchat: () => void;
  } = $props();

  const MAX_AVATARES = 4;
  const eu = Symbol('cartao');

  const pessoas = $derived(
    (presence ?? [])
      .filter((c) => !expandida || roda.calls.some((call) => call.id === c.callId))
      .flatMap((c) => c.participants)
      .filter((p, i, todos) => todos.findIndex((q) => q.userId === p.userId) === i),
  );
  const total = $derived((presence ?? []).reduce((n, c) => n + c.participants.length, 0));
  const varias = $derived(roda.calls.length > 1);
  const status = $derived(unavailable ? 'Presença indisponível' : presence === undefined ? 'Carregando presença…' : total > 0 ? `${total} na call` : 'Ninguém na call');
  const statusGrade = $derived(unavailable || presence === undefined ? status
    : pessoas.length ? `${pessoas.length} em call` : roda.calls.length ? 'Ninguém na call' : 'Sem call');
  const rotuloAcao = $derived(varias && (selecionada || pessoas.length) ? 'Ver calls' : 'Iniciar call');
  const menuAberto = $derived(varias && menu.dono === eu);

  let botao: HTMLButtonElement | undefined = $state();

  let previa: HTMLDivElement | undefined = $state();

  async function alternar(direcao: -1 | 1) {
    const indice = ocupadas.findIndex(({ call }) => call.id === selecionada?.call.id);
    const proxima = ocupadas[(indice + direcao + ocupadas.length) % ocupadas.length];
    if (!proxima) return;
    onselecionar?.(proxima.call.id);
    await tick();
    if (prefersReducedMotion.current || selecionada?.call.id !== proxima.call.id) return;
    previa?.getAnimations?.().forEach((animacao) => animacao.cancel());
    previa?.animate?.([
      { transform: `translateX(${direcao * 100}%)`, opacity: 0.5 },
      { transform: 'translateX(0)', opacity: 1 },
    ], { duration: 220, easing: 'ease-out' });
  }

  function ativar() {
    if (roda.calls.length === 1) {
      ontrar(roda.calls[0]);
    } else if (varias) {
      menu.dono = menu.dono === eu ? null : eu;
    }
  }

  function fecharMenu() {
    if (menu.dono === eu) menu.dono = null;
    botao?.focus();
  }

  function escolher(call: Call) {
    if (menu.dono === eu) menu.dono = null;
    ontrar(call);
  }

  $effect(() => () => {
    if (menu.dono === eu) menu.dono = null;
  });
</script>

{#snippet nomeRoda()}
  <span class="nome">{roda.name}</span>
  {#if roda.unread > 0}
    <span class="nao-lidas">
      <span aria-hidden="true">{roda.unread > 99 ? '99+' : roda.unread}</span>
      <span class="sr-only">{roda.unread} {roda.unread === 1 ? 'mensagem não lida' : 'mensagens não lidas'}</span>
    </span>
  {/if}
{/snippet}

<div class="cartao-wrap" class:grade={expandida} class:miniatura-call={!!selecionada} data-roda-id={roda.id}>
  {#if expandida}
    <h3 class="topo">{@render nomeRoda()}</h3>
    {#if selecionada}
      <div class="carrossel">
        <div class="janela-previa">
          <div class="previa-call" bind:this={previa}>
            <div class="nome-call" aria-live="polite">{selecionada.call.name} · {selecionada.participantes.length} {selecionada.participantes.length === 1 ? 'pessoa' : 'pessoas'}</div>
            <ParticipantesPrevia {auth} participantes={selecionada.participantes} />
          </div>
        </div>
        {#if ocupadas.length > 1}
          <button type="button" class="icone anterior" aria-label="Call anterior" onclick={() => void alternar(-1)}>
            <Icon name="chevron-down" size={18} />
          </button>
          <button type="button" class="icone proxima" aria-label="Próxima call" onclick={() => void alternar(1)}>
            <Icon name="chevron-down" size={18} />
          </button>
        {/if}
      </div>
    {:else}
      <div class="presenca">
        {#if pessoas.length && !unavailable}
          <span class="pilha" aria-hidden="true">
            {#each pessoas.slice(0, MAX_AVATARES) as p (p.userId)}
              <span><Avatar {auth} userId={p.userId} nome={p.displayName} avatarKey={p.avatarKey} tamanho={24} /></span>
            {/each}
          </span>
        {/if}
        <span class="status" class:ocupada={pessoas.length && !unavailable} class:indisponivel={unavailable}>{statusGrade}</span>
      </div>
    {/if}
    <div class="acoes-grade">
      {@render acoes()}
      {#if varias || (!selecionada && roda.calls.length === 1)}
        <button bind:this={botao} type="button" class="botao"
          data-entrar={!selecionada ? '' : undefined}
          aria-label={!selecionada ? `${roda.name} · ${rotuloAcao}` : undefined}
          aria-haspopup={varias ? 'menu' : undefined} aria-expanded={varias ? menuAberto : undefined}
          onclick={ativar}>
          {rotuloAcao}
        </button>
      {/if}
      {#if selecionada}
        <button type="button" class="botao botao-primario" data-entrar
          aria-label="Entrar em {selecionada.call.name} · {roda.name}"
          onclick={() => selecionada && ontrar(selecionada.call)}>Entrar</button>
      {/if}
    </div>
  {:else}
    <button bind:this={botao} type="button" class="cartao" disabled={roda.calls.length === 0}
      aria-haspopup={varias ? 'menu' : undefined} aria-expanded={varias ? menuAberto : undefined} onclick={ativar}>
      <span class="topo">{@render nomeRoda()}</span>
      <span class="status" class:indisponivel={unavailable}>{status}</span>
      <span class="avatares">
        {#each pessoas.slice(0, MAX_AVATARES) as p (p.userId)}
          <Avatar {auth} userId={p.userId} nome={p.displayName} avatarKey={p.avatarKey} tamanho={30} />
        {/each}
        {#if pessoas.length > MAX_AVATARES}<span class="mais">+{pessoas.length - MAX_AVATARES}</span>{/if}
      </span>
    </button>
    <div class="icones">{@render acoes()}</div>
  {/if}

  {#if menuAberto}
    <ChamadasMenu {auth} calls={roda.calls} {presence} {callAtualId} ancora={botao} onescolher={escolher} onfechar={fecharMenu} />
  {/if}
</div>

{#snippet acoes()}
  <button type="button" class="icone" aria-label="Espiar roda {roda.name}" title="Espiar (sem entrar na call)" onclick={onespiar}>
    <svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true">
      <path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" />
      <circle cx="12" cy="12" r="3" fill="none" stroke="currentColor" stroke-width="2" />
    </svg>
  </button>
  <button type="button" class="icone" aria-label="Abrir chat da roda {roda.name}" title="Chat da roda" onclick={onchat}>
    {#if expandida}<Icon name="chat" size={20} />{:else}<svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true">
      <path d="M4 5h16v11H9l-5 4V5z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" />
    </svg>{/if}
  </button>
{/snippet}

<style>
  .cartao-wrap {
    position: relative;
    border: 1px solid #ffffff17;
    border-radius: 16px;
    background: rgb(24 24 28 / 0.88);
    transition: transform 200ms var(--ease-saida), border-color 200ms, background 200ms;
  }

  .cartao-wrap:hover {
    transform: translateY(-2px);
    border-color: var(--color-valvula-legivel);
    background: rgb(29 29 33 / 0.95);
  }

  .cartao {
    width: 100%;
    min-height: 112px;
    display: grid;
    grid-template-columns: 1fr auto;
    grid-template-areas:
      'nome avatares'
      'status avatares';
    align-items: center;
    column-gap: 12px;
    padding: 20px 112px 20px 20px;
    border-radius: inherit;
    border: 0;
    background: transparent;
    text-align: left;
    transition:
      transform 220ms var(--ease-saida),
      border-color 160ms ease,
      background-color 160ms ease;
  }

  .cartao:hover,
  .cartao:focus-visible {
    background: var(--color-valvula-fundo);
  }

  .cartao:active {
    transform: scale(0.99);
  }

  .topo {
    grid-area: nome;
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .nome {
    font-weight: 700;
    font-size: 20px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .nao-lidas {
    flex: none;
    min-width: 20px;
    padding: 0 6px;
    border-radius: var(--radius-pill);
    background: #d81b45;
    color: #fff;
    font-size: 12px;
    font-weight: 800;
    line-height: 20px;
    text-align: center;
  }

  .status {
    grid-area: status;
    font-size: 13px;
    color: var(--color-nevoa);
  }

  .status.indisponivel {
    color: var(--color-corte);
  }

  .avatares {
    grid-area: avatares;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 4px;
  }

  .mais {
    font-size: 12px;
    font-weight: 600;
    color: var(--color-nevoa);
  }

  .icones {
    position: absolute;
    top: 50%;
    right: 6px;
    display: flex;
    gap: 0;
    transform: translateY(-50%);
  }

  .icone {
    width: 44px;
    height: 44px;
    display: grid;
    place-items: center;
    border: 0;
    border-radius: 50%;
    background: transparent;
    color: var(--color-nevoa);
    transition:
      color 160ms ease,
      background-color 160ms ease;
  }

  .icone:hover {
    color: var(--color-valvula-legivel);
    background: var(--color-casco);
  }

  @container (max-width: 820px) {
    .avatares { display: none; }
    .cartao { grid-template-columns: minmax(0, 1fr); grid-template-areas: 'nome' 'status'; }
  }
  @container (max-width: 600px) {
    .cartao { min-height: 100px; padding: 14px 100px 14px 12px; }
    .nome { font-size: 18px; }
    .status { font-size: 12px; overflow-wrap: anywhere; }
  }
  .grade {
    min-width: 0;
    padding: 12px 16px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .grade:hover { transform: none; background: rgb(24 24 28 / 0.88); }
  .grade .topo { margin: 0; }
  .grade .nome { font-size: 17px; }
  .miniatura-call, .miniatura-call:hover {
    border-radius: 21px;
    background: radial-gradient(ellipse at 50% 55%, #25213988, transparent 72%), rgb(24 24 28 / 0.92);
  }
  :global(li:nth-child(even)) > .miniatura-call {
    background: radial-gradient(ellipse at 50% 55%, #1e343488, transparent 72%), rgb(24 24 28 / 0.92);
  }
  .carrossel { position: relative; }
  .janela-previa { overflow: hidden; }
  .nome-call { color: var(--color-nevoa); font-size: 13px; overflow-wrap: anywhere; }
  .anterior, .proxima { position: absolute; top: 50%; translate: 0 -50%; background: var(--color-casco); }
  .anterior { left: 0; rotate: 90deg; }
  .proxima { right: 0; rotate: -90deg; }
  .carrossel:has(.anterior) .janela-previa { padding-inline: 44px; }
  .acoes-grade { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 4px; }
  .acoes-grade .botao { min-height: 44px; }
  .presenca { display: flex; align-items: center; gap: 8px; }
  .status.ocupada { color: var(--color-valvula-legivel); }
  .pilha { display: inline-flex; }
  .pilha > span { display: grid; place-items: center; border: 2px solid var(--color-placa); border-radius: 50%; background: var(--color-casco); }
  .pilha > span + span { margin-left: -8px; }
  @container (max-width: 600px) {
    .grade { padding-inline: 10px; }
    .carrossel:has(.anterior) .janela-previa { padding-inline: 32px; }
  }
</style>
