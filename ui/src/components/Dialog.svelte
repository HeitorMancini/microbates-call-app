<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';

  let {
    open = $bindable(false),
    title,
    id,
    largo = false,
    barraNaBorda = false,
    children,
  }: { open?: boolean; title: string; id: string; largo?: boolean; barraNaBorda?: boolean; children: Snippet } = $props();

  let dialog: HTMLDialogElement | undefined = $state();

  $effect(() => {
    if (!dialog) return;
    if (open && !dialog.open) dialog.showModal();
    else if (!open && dialog.open) dialog.close();
  });
</script>

<dialog
  bind:this={dialog}
  class="painel-dialogo"
  class:largo
  aria-labelledby="{id}-titulo"
  onclose={() => (open = false)}
  onclick={(e) => {
    if (e.target !== dialog) return;
    const r = dialog.getBoundingClientRect();
    if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) open = false;
  }}
>
  <div class="topo">
    <h2 id="{id}-titulo">{title}</h2>
    <button type="button" class="fechar" aria-label="Fechar" onclick={() => (open = false)}>
      <Icon name="close" size={20} />
    </button>
  </div>
  {#if open}
    <div class="dialogo-conteudo" class:barra-na-borda={barraNaBorda}>
      {@render children()}
    </div>
  {/if}
</dialog>

<style>
  .dialogo-conteudo {
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  .barra-na-borda {
    margin-inline: -6px -1rem;
    padding-inline: 6px 1rem;
    padding-block: 6px;
  }

  .painel-dialogo.largo {
    width: min(720px, calc(100vw - 2rem));
  }

  .topo {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 1.25rem;
  }

  h2 {
    margin: 0;
    font-size: 1.35rem;
    font-weight: 700;
  }

  .fechar {
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    margin-right: -0.5rem;
    border: 0;
    border-radius: 50%;
    background: transparent;
    color: var(--color-nevoa);
  }

  .fechar:hover {
    color: var(--color-giz);
    background: var(--color-placa);
  }
</style>
