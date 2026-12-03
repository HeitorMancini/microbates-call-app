<script lang="ts">
  // Configurações de áudio/dispositivos: compartilhado entre a call e a home. Dentro de uma
  // roda também oferece convidar, sair (membros) ou excluir (dono).
  import type { RoomStore } from '../lib/room.svelte';
  import type { AuthStore } from '../lib/auth.svelte';
  import { preferenciasInterface, type PreferenciasInterface } from '../lib/preferencias-interface.svelte';
  import type { Roda } from '../lib/types';
  import Dialog from './Dialog.svelte';
  import DeviceSettings from './DeviceSettings.svelte';
  import CameraSettings from './CameraSettings.svelte';
  import AparenciaConfiguracoes from './AparenciaConfiguracoes.svelte';

  let {
    store,
    auth,
    preferencias = preferenciasInterface,
    open = $bindable(false),
    roda = null,
    erro = null,
    onconvidar,
    onsair,
    onexcluir,
    avulso = false,
    onfechar,
  }: {
    store: RoomStore;
    auth: AuthStore;
    preferencias?: PreferenciasInterface;
    open?: boolean;
    roda?: Roda | null;
    erro?: string | null;
    onconvidar?: () => void;
    onsair?: () => void;
    onexcluir?: () => void;
    avulso?: boolean;
    onfechar?: () => void;
  } = $props();

  let confirmando = $state<'sair' | 'excluir' | null>(null);

  $effect(() => {
    if (!open) confirmando = null;
  });

  const dono = $derived(roda?.role === 'owner');
</script>

{#snippet conteudo()}
  <div class="configuracoes">
    {#if roda}
      <section class="secao-configuracoes" aria-label="Roda {roda.name}">
        <h3><span>Roda · {roda.name}</span></h3>
        <div class="acoes">
          <button type="button" class="botao" onclick={() => onconvidar?.()}>Convidar</button>
          {#if dono}
            <button
              type="button"
              class="botao perigo"
              onclick={() => (confirmando === 'excluir' ? onexcluir?.() : (confirmando = 'excluir'))}
            >
              {confirmando === 'excluir' ? 'Confirmar: excluir para todos' : 'Excluir roda'}
            </button>
          {:else}
            <button
              type="button"
              class="botao perigo"
              onclick={() => (confirmando === 'sair' ? onsair?.() : (confirmando = 'sair'))}
            >
              {confirmando === 'sair' ? 'Confirmar: sair da roda' : 'Sair da roda'}
            </button>
          {/if}
        </div>
        {#if erro}
          <p class="erro" role="alert">{erro}</p>
        {/if}
      </section>
    {/if}
    <AparenciaConfiguracoes {auth} {preferencias} />
    {#if store.backend.camera}<CameraSettings {store} />{/if}
    <DeviceSettings {store} onDone={() => avulso ? onfechar?.() : (open = false)} />
  </div>
{/snippet}

{#if avulso}
  <main class="configuracoes-avulsas">
    <h1>Configurações</h1>
    {@render conteudo()}
  </main>
{:else}
  <Dialog bind:open id="dispositivos" title="Configurações" barraNaBorda>
    {@render conteudo()}
  </Dialog>
{/if}

<style>
  .configuracoes-avulsas { height: 100%; overflow: auto; padding: 24px; }
  h1 { margin: 0 0 24px; font-size: 1.35rem; font-weight: 700; }
  .configuracoes {
    display: grid;
    gap: 28px;
  }

  .configuracoes :global(.secao-configuracoes) {
    display: grid;
    min-width: 0;
    gap: 16px;
  }

  .configuracoes :global(.secao-configuracoes > h3) {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    font-size: 12px;
    font-weight: 600;
    letter-spacing: 0.05em;
    text-transform: uppercase;
    color: var(--color-nevoa);
    overflow-wrap: anywhere;
  }

  .configuracoes :global(.secao-configuracoes > h3)::before,
  .configuracoes :global(.secao-configuracoes > h3)::after {
    content: '';
    height: 1px;
    background: var(--color-trilho);
  }

  .configuracoes :global(.secao-configuracoes > h3)::before {
    flex: 0 0 8px;
  }

  .configuracoes :global(.secao-configuracoes > h3)::after {
    flex: 1 0 12px;
  }

  .acoes {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .perigo:hover:not(:disabled) {
    color: var(--color-corte);
    border-color: var(--color-corte);
  }

  .erro {
    margin: 0;
    font-size: 13px;
    color: var(--color-corte);
  }
</style>
