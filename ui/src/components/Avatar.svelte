<script lang="ts">
  // Avatar de uma pessoa: a foto (buscada com o Bearer da conta) quando há `avatarKey`;
  // senão, o blob geométrico gerado a partir do nome. Nunca usado nas bolhas de chat.
  import { Blobatar } from '@blobatar/svelte';
  import { prefersReducedMotion } from 'svelte/motion';
  import type { AuthStore } from '../lib/auth.svelte';

  let {
    auth,
    userId,
    nome,
    avatarKey,
    tamanho = 40,
  }: {
    auth: AuthStore;
    userId: string;
    /** Semente do blob de fallback (nome de usuário ou nome de exibição). */
    nome: string;
    avatarKey: string | null;
    tamanho?: number;
  } = $props();

  let foto = $state<string | null>(null);
  const semente = $derived(userId === auth.user?.id ? auth.user.username : nome);

  $effect(() => {
    const id = userId;
    const key = avatarKey;
    if (!key) {
      foto = null;
      return;
    }
    let vivo = true;
    auth
      .avatarUrl(id, key)
      .then((url) => {
        if (vivo) foto = url;
      })
      .catch(() => {
        if (vivo) foto = null;
      });
    return () => {
      vivo = false;
    };
  });
</script>

<span class="avatar" style:--tam="{tamanho}px" aria-hidden="true">
  {#if foto}
    <img data-testid="avatar-foto" class="imagem-avatar foto-avatar" src={foto} alt="" />
  {:else}
    <span class="blob" data-testid="avatar-blob"><Blobatar name={semente} animate={prefersReducedMotion.current ? undefined : 'always'} class="imagem-avatar" /></span>
  {/if}
</span>

<style>
  .avatar {
    flex: none;
    display: inline-block;
    width: var(--tam);
    height: var(--tam);
    overflow: visible;
  }

  .blob {
    display: block;
    width: 100%;
    height: 100%;
  }

  .avatar :global(.imagem-avatar) {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .foto-avatar { border-radius: 50%; }
</style>
