<script lang="ts">
  // Lista as chamadas de uma roda com quem está em cada uma. Ancorado sob o cartão (o pai
  // posicionado), navegável por setas; Esc/clique fora fecham e devolvem o foco ao cartão.
  import type { AuthStore } from '../lib/auth.svelte';
  import type { Call, CallPresence } from '../lib/types';
  import Avatar from './Avatar.svelte';

  let {
    auth,
    calls,
    presence,
    callAtualId = null,
    onescolher,
    onfechar,
  }: {
    auth: AuthStore;
    calls: Call[];
    presence: CallPresence[] | undefined;
    /** Call em que o usuário já está (marcada com "Você está aqui"). */
    callAtualId?: string | null;
    onescolher: (call: Call) => void;
    onfechar: () => void;
  } = $props();

  const MAX_AVATARES = 5;

  const ordenadas = $derived([...calls].sort((a, b) => a.position - b.position));
  const pessoasDe = (call: Call) => presence?.find((p) => p.callId === call.id)?.participants ?? [];

  let raiz: HTMLDivElement | undefined = $state();

  $effect(() => {
    // Com uma única call sobrando o cartão passa a entrar direto: o menu não faz mais sentido.
    if (calls.length <= 1) onfechar();
  });

  $effect(() => {
    raiz?.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
  });

  function itens(): HTMLElement[] {
    return raiz ? [...raiz.querySelectorAll<HTMLElement>('[role="menuitem"]')] : [];
  }

  function aoTeclar(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      onfechar();
      return;
    }
    const lista = itens();
    if (lista.length === 0) return;
    const i = lista.indexOf(document.activeElement as HTMLElement);
    let alvo: number | null = null;
    if (e.key === 'ArrowDown') alvo = (i + 1) % lista.length;
    else if (e.key === 'ArrowUp') alvo = (i - 1 + lista.length) % lista.length;
    else if (e.key === 'Home') alvo = 0;
    else if (e.key === 'End') alvo = lista.length - 1;
    if (alvo !== null) {
      e.preventDefault();
      lista[alvo].focus();
    }
  }

  // "Fora" é fora do cartão inteiro (o pai), para o clique no próprio cartão só alternar o menu.
  function aoClicarFora(e: PointerEvent) {
    const ancora = raiz?.parentElement;
    if (ancora && !ancora.contains(e.target as Node)) onfechar();
  }
</script>

<svelte:window onpointerdown={aoClicarFora} />

<div class="menu" bind:this={raiz} role="menu" aria-label="Chamadas da roda" tabindex="-1" onkeydown={aoTeclar}>
  {#each ordenadas as call (call.id)}
    {@const pessoas = pessoasDe(call)}
    <button type="button" class="item" role="menuitem" onclick={() => onescolher(call)}>
      <span class="texto">
        <span class="nome">{call.name}</span>
        <span class="info">
          {pessoas.length > 0 ? `${pessoas.length} na call` : 'vazia'}
          {#if call.id === callAtualId}<span class="aqui"> · Você está aqui</span>{/if}
        </span>
      </span>
      <span class="avatares">
        {#each pessoas.slice(0, MAX_AVATARES) as p (p.userId)}
          <Avatar {auth} userId={p.userId} nome={p.displayName} avatarKey={p.avatarKey} tamanho={26} />
        {/each}
        {#if pessoas.length > MAX_AVATARES}
          <span class="mais">+{pessoas.length - MAX_AVATARES}</span>
        {/if}
      </span>
    </button>
  {/each}
</div>

<style>
  .menu {
    position: absolute;
    top: 100%;
    left: 0;
    right: 0;
    z-index: 15;
    display: grid;
    gap: 2px;
    margin-top: 6px;
    padding: 6px;
    border: 1px solid var(--color-trilho);
    border-radius: var(--radius-botao);
    background: var(--color-casco);
    box-shadow: 0 14px 32px rgb(0 0 0 / 0.5);
    animation: abrir-menu 180ms var(--ease-saida);
  }

  .menu:focus {
    outline: none;
  }

  .item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    min-height: 48px;
    padding: 6px 10px;
    border: 0;
    border-radius: 10px;
    background: transparent;
    text-align: left;
  }

  .item:hover,
  .item:focus-visible {
    background: var(--color-valvula-fundo);
  }

  .texto {
    display: grid;
    min-width: 0;
  }

  .nome {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .info {
    font-size: 12px;
    color: var(--color-nevoa);
  }

  .aqui {
    color: var(--color-sinal);
  }

  .avatares {
    display: flex;
    align-items: center;
  }

  .avatares > :global(*) + :global(*) {
    margin-left: -6px;
  }

  .avatares :global(.avatar) {
    box-shadow: 0 0 0 2px var(--color-casco);
  }

  .mais {
    margin-left: 4px;
    font-size: 12px;
    color: var(--color-nevoa);
  }

  @keyframes abrir-menu {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
</style>
