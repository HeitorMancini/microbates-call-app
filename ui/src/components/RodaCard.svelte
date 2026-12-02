<script lang="ts" module>
  // Só um menu de chamadas aberto por vez: guarda qual cartão é o dono do menu aberto.
  const menu = $state<{ dono: symbol | null }>({ dono: null });
</script>

<script lang="ts">
  import type { AuthStore } from '../lib/auth.svelte';
  import type { Call, CallPresence, Roda } from '../lib/types';
  import Avatar from './Avatar.svelte';
  import ChamadasMenu from './ChamadasMenu.svelte';

  let {
    auth,
    roda,
    presence,
    unavailable,
    callAtualId = null,
    ontrar,
    onespiar,
    onchat,
  }: {
    auth: AuthStore;
    roda: Roda;
    presence: CallPresence[] | undefined;
    unavailable: boolean;
    callAtualId?: string | null;
    ontrar: (call: Call) => void;
    onespiar: () => void;
    onchat: () => void;
  } = $props();

  const MAX_AVATARES = 4;
  const eu = Symbol('cartao');

  const pessoas = $derived(
    (presence ?? [])
      .flatMap((c) => c.participants)
      .filter((p, i, todos) => todos.findIndex((q) => q.userId === p.userId) === i),
  );
  const total = $derived((presence ?? []).reduce((n, c) => n + c.participants.length, 0));
  const status = $derived(unavailable ? 'Presença indisponível' : presence === undefined ? 'Carregando presença…' : total > 0 ? `${total} na call` : 'Ninguém na call');
  const varias = $derived(roda.calls.length > 1);
  const menuAberto = $derived(varias && menu.dono === eu);

  let botao: HTMLButtonElement | undefined = $state();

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

<div class="cartao-wrap" data-roda-id={roda.id}>
  <button
    bind:this={botao}
    type="button"
    class="cartao"
    disabled={roda.calls.length === 0}
    aria-haspopup={varias ? 'menu' : undefined}
    aria-expanded={varias ? menuAberto : undefined}
    onclick={ativar}
  >
    <span class="topo">
      <span class="nome">{roda.name}</span>
      {#if roda.unread > 0}
        <span class="nao-lidas">
          <span aria-hidden="true">{roda.unread > 99 ? '99+' : roda.unread}</span>
          <span class="sr-only">{roda.unread} {roda.unread === 1 ? 'mensagem não lida' : 'mensagens não lidas'}</span>
        </span>
      {/if}
    </span>
    <span class="status" class:indisponivel={unavailable}>{status}</span>
    <span class="avatares">
      {#each pessoas.slice(0, MAX_AVATARES) as p (p.userId)}
        <Avatar {auth} userId={p.userId} nome={p.displayName} avatarKey={p.avatarKey} tamanho={30} />
      {/each}
      {#if pessoas.length > MAX_AVATARES}
        <span class="mais">+{pessoas.length - MAX_AVATARES}</span>
      {/if}
    </span>
  </button>

  <div class="icones">
    <button type="button" class="icone" aria-label="Espiar roda {roda.name}" title="Espiar (sem entrar na call)" onclick={(e) => { e.stopPropagation(); onespiar(); }}>
      <svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true">
        <path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" />
        <circle cx="12" cy="12" r="3" fill="none" stroke="currentColor" stroke-width="2" />
      </svg>
    </button>
    <button type="button" class="icone" aria-label="Abrir chat da roda {roda.name}" title="Chat da roda" onclick={(e) => { e.stopPropagation(); onchat(); }}>
      <svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true">
        <path d="M4 5h16v11H9l-5 4V5z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" />
      </svg>
    </button>
  </div>

  {#if menuAberto}
    <ChamadasMenu {auth} calls={roda.calls} {presence} {callAtualId} ancora={botao} onescolher={escolher} onfechar={fecharMenu} />
  {/if}
</div>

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
  }

  .avatares > :global(*) + :global(*) {
    margin-left: -8px;
  }

  .avatares :global(.avatar) {
    box-shadow: 0 0 0 2px var(--color-placa);
  }

  .mais {
    margin-left: 6px;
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
</style>
