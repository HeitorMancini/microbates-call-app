<script lang="ts">
  // Configurações de áudio/dispositivos: compartilhado entre a call e a home. Dentro de uma
  // roda também oferece convidar, sair (membros) ou excluir (dono).
  import type { RoomStore } from '../lib/room.svelte';
  import type { AuthStore } from '../lib/auth.svelte';
  import { preferenciasInterface, type PreferenciasInterface } from '../lib/preferencias-interface.svelte';
  import type { Roda } from '../lib/types';
  import Dialog from './Dialog.svelte';
  import DeviceSettings from './DeviceSettings.svelte';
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
  } = $props();

  let confirmando = $state<'sair' | 'excluir' | null>(null);

  $effect(() => {
    if (!open) confirmando = null;
  });

  const dono = $derived(roda?.role === 'owner');
</script>

<Dialog bind:open id="dispositivos" title="Configurações">
  {#if roda}
    <section class="roda" aria-label="Roda {roda.name}">
      <h3>Roda · {roda.name}</h3>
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
  <DeviceSettings {store} onDone={() => (open = false)} />
</Dialog>

<style>
  .roda {
    display: grid;
    gap: 10px;
    margin-bottom: 20px;
    padding-bottom: 16px;
    border-bottom: 1px solid var(--color-trilho);
  }

  h3 {
    margin: 0;
    font-size: 14px;
    font-weight: 700;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--color-nevoa);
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
