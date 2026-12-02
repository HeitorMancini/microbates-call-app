<script lang="ts">
  import type { AuthStore } from '../lib/auth.svelte';
  import Avatar from './Avatar.svelte';
  import Dialog from './Dialog.svelte';
  import Icon from './Icon.svelte';
  import PerfilEditar from './PerfilEditar.svelte';

  let { auth, onconfiguracoes = () => {} }: { auth: AuthStore; onconfiguracoes?: () => void } = $props();
  let ultimoUsuario = $state<AuthStore['user']>(null);
  const usuario = $derived(auth.user ?? ultimoUsuario);
  $effect(() => {
    // Mantém o perfil visível até a home desaparecer na saída da conta.
    if (auth.user) ultimoUsuario = auth.user;
  });
  let aberto = $state(false);
  let lapis: HTMLButtonElement | undefined = $state();

  function abrirConfiguracoes() {
    aberto = false;
    onconfiguracoes();
  }

  function aoTeclar(e: KeyboardEvent) {
    if (aberto && e.key === 'Escape') {
      e.preventDefault();
      aberto = false;
      lapis?.focus();
    }
  }
</script>

{#if usuario}
  <div class="perfil" onkeydown={aoTeclar} role="presentation">
    <div class="identidade">
      <div class="avatar-perfil" data-testid="perfil-avatar">
        <Avatar {auth} userId={usuario.id} nome={usuario.username}
          avatarKey={usuario.hasAvatar ? `eu-${auth.avatarVersion}` : null} />
      </div>
      <div class="dados">
        <div class="linha-nome">
          <strong class="nome" title={usuario.displayName}>{usuario.displayName}</strong>
          <button bind:this={lapis} type="button" class="lapis" aria-label="Editar perfil" aria-haspopup="dialog"
            aria-expanded={aberto} onclick={() => (aberto = !aberto)}>
            <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">
              <path d="M4 20h4L19 9l-4-4L4 16v4zM14 6l4 4" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          </button>
        </div>
        <span class="username" title="@{usuario.username}">@{usuario.username}</span>
      </div>
    </div>
    <div class="acoes">
      <button type="button" class="ajustes" aria-label="Configurações" title="Configurações" onclick={abrirConfiguracoes}>
        <Icon name="settings" size={18} /><span>Configurações</span>
      </button>
      <button type="button" class="ajustes sair" aria-label="Sair da conta" title="Sair da conta" onclick={() => auth.signOut()}>
        <Icon name="leave" size={18} /><span>Sair da conta</span>
      </button>
    </div>
    <Dialog id="perfil-editar" title="Editar perfil" bind:open={aberto}>
      <PerfilEditar {auth} onconfiguracoes={abrirConfiguracoes} />
    </Dialog>
  </div>
{/if}

<style>
  .perfil { height: 100%; min-width: 0; display: flex; flex-direction: column; justify-content: space-between; gap: 24px; }
  .identidade { display: flex; flex-direction: column; align-items: flex-start; gap: 12px; min-width: 0; }
  .avatar-perfil { width: 100%; aspect-ratio: 1; flex: none; }
  .avatar-perfil :global(.avatar) { display: block; width: 100%; height: 100%; }
  .dados { width: 100%; min-width: 0; }
  .linha-nome { display: flex; align-items: center; gap: 2px; min-width: 0; }
  .nome { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 22px; font-weight: 650; letter-spacing: -0.5px; }
  .username { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--color-nevoa); font-size: 13px; }
  .lapis { flex: none; width: 44px; height: 44px; display: grid; place-items: center; padding: 0; border: 0; border-radius: 10px; background: transparent; color: var(--color-nevoa); }
  .lapis:hover, .lapis[aria-expanded='true'] { background: var(--color-valvula-fundo); color: var(--color-valvula-legivel); }
  .acoes { display: grid; gap: 4px; margin-left: -10px; }
  .ajustes { display: flex; align-items: center; gap: 10px; min-height: 44px; padding: 0 10px; border: 0; border-radius: 8px; background: transparent; color: var(--color-nevoa); font-size: 13px; text-align: left; }
  .ajustes:hover { background: var(--color-valvula-fundo); color: var(--color-valvula-legivel); }
  .sair:hover { color: var(--color-corte); }
  @container (max-width: 600px) {
    .perfil { flex-direction: row; align-items: center; gap: 8px; }
    .identidade { flex: 1; flex-direction: row; align-items: center; gap: 12px; }
    .avatar-perfil { width: 48px; }
    .nome { font-size: 19px; }
    .linha-nome { height: 32px; }
    .acoes { flex: none; margin: 0; }
    .ajustes { width: 44px; padding: 0; justify-content: center; }
    .ajustes span { display: none; }
  }
</style>
