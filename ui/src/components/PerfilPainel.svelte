<script lang="ts">
  // Metade esquerda da home: só avatar, nome e o lápis; tudo que edita vive no popover.
  import type { AuthStore } from '../lib/auth.svelte';
  import Avatar from './Avatar.svelte';
  import PerfilEditar from './PerfilEditar.svelte';

  let { auth, onconfiguracoes = () => {} }: { auth: AuthStore; onconfiguracoes?: () => void } = $props();

  const usuario = $derived(auth.user);
  let aberto = $state(false);
  let lapis: HTMLButtonElement | undefined = $state();
  let raiz: HTMLDivElement | undefined = $state();
  let popover: HTMLDivElement | undefined = $state();

  $effect(() => {
    if (aberto) popover?.focus();
  });

  function fechar(devolverFoco: boolean) {
    aberto = false;
    if (devolverFoco) lapis?.focus();
  }

  function aoTeclar(e: KeyboardEvent) {
    if (aberto && e.key === 'Escape') {
      e.preventDefault();
      fechar(true);
    }
  }

  function aoClicarFora(e: PointerEvent) {
    if (aberto && raiz && !raiz.contains(e.target as Node)) fechar(false);
  }

  function abrirConfiguracoes() {
    aberto = false;
    onconfiguracoes();
  }
</script>

<svelte:window onpointerdown={aoClicarFora} />

{#if usuario}
  <div class="perfil" bind:this={raiz} onkeydown={aoTeclar} role="presentation">
    <div class="avatar-alvo" data-testid="perfil-avatar">
      <Avatar
        {auth}
        userId={usuario.id}
        nome={usuario.username}
        avatarKey={usuario.hasAvatar ? `eu-${auth.avatarVersion}` : null}
        tamanho={150}
      />
    </div>
    <div class="linha-nome">
      <strong class="nome">{usuario.displayName}</strong>
      <button
        bind:this={lapis}
        type="button"
        class="lapis"
        aria-label="Editar perfil"
        aria-expanded={aberto}
        aria-controls="perfil-popover"
        onclick={() => (aberto = !aberto)}
      >
        <svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true">
          <path
            d="M4 20h4L19 9l-4-4L4 16v4zM14 6l4 4"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </svg>
      </button>
    </div>

    {#if aberto}
      <div
        bind:this={popover}
        id="perfil-popover"
        class="popover"
        role="dialog"
        aria-label="Editar perfil"
        tabindex="-1"
      >
        <PerfilEditar {auth} onconfiguracoes={abrirConfiguracoes} />
      </div>
    {/if}
  </div>
{/if}

<style>
  .perfil {
    position: relative;
    display: grid;
    justify-items: center;
    gap: 14px;
  }

  /* O home move este wrapper com `--alvo-y` (só transform) quando um cartão recebe hover/foco. */
  .avatar-alvo {
    transform: translateY(var(--alvo-y, 0px));
    transition: transform 450ms var(--ease-saida);
  }

  @media (prefers-reduced-motion: reduce) {
    .avatar-alvo {
      transform: none;
      transition: none;
    }
  }

  .linha-nome {
    display: flex;
    align-items: center;
    gap: 4px;
    max-width: 100%;
  }

  .nome {
    min-width: 0;
    font-size: 22px;
    font-weight: 700;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .lapis {
    flex: none;
    width: 44px;
    height: 44px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    border: 1px solid var(--color-trilho);
    background: var(--color-placa);
    color: var(--color-nevoa);
    transition:
      color 160ms ease,
      background-color 160ms ease;
  }

  .lapis:hover,
  .lapis[aria-expanded='true'] {
    color: var(--color-giz);
    background: var(--color-valvula-fundo);
  }

  .popover {
    position: absolute;
    top: 100%;
    left: 50%;
    z-index: 20;
    width: min(320px, calc(100vw - 32px));
    margin-top: 8px;
    padding: 16px;
    transform: translateX(-50%);
    border: 1px solid var(--color-trilho);
    border-radius: var(--radius-painel);
    background: var(--color-casco);
    box-shadow: 0 18px 40px rgb(0 0 0 / 0.5);
    animation: abrir-popover 200ms var(--ease-saida);
  }

  .popover:focus {
    outline: none;
  }

  @keyframes abrir-popover {
    from {
      opacity: 0;
      transform: translateX(-50%) translateY(-6px);
    }
  }
</style>
