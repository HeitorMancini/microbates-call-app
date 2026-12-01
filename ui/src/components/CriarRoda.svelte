<script lang="ts">
  import type { RodaStore } from '../lib/rodas.svelte';
  import { validateRodaName } from '../lib/validation';
  import Dialog from './Dialog.svelte';

  let { rodas, open = $bindable(false) }: { rodas: RodaStore; open?: boolean } = $props();

  let nome = $state('');
  let erro = $state<string | null>(null);
  let criando = $state(false);

  // Abrir de novo começa limpo.
  $effect(() => {
    if (open) {
      nome = '';
      erro = null;
    }
  });

  async function criar(event: SubmitEvent) {
    event.preventDefault();
    if (criando) return;
    const invalido = validateRodaName(nome);
    if (invalido) {
      erro = invalido;
      return;
    }
    criando = true;
    const roda = await rodas.create(nome.trim());
    criando = false;
    if (roda) open = false;
    else erro = rodas.error ?? 'Não foi possível criar a roda.';
  }
</script>

<Dialog bind:open id="criar-roda" title="Criar roda">
  <form class="form" onsubmit={criar}>
    <label for="roda-nome">Nome da roda</label>
    <!-- svelte-ignore a11y_autofocus -->
    <input
      id="roda-nome"
      class="campo"
      type="text"
      autocomplete="off"
      maxlength="64"
      autofocus
      bind:value={nome}
      aria-invalid={erro ? 'true' : undefined}
      aria-describedby={erro ? 'roda-erro' : undefined}
    />
    {#if erro}
      <p class="erro" id="roda-erro" role="alert">{erro}</p>
    {/if}
    <div class="acoes">
      <button type="button" class="botao" onclick={() => (open = false)}>Cancelar</button>
      <button type="submit" class="botao botao-primario" disabled={criando} aria-busy={criando}>
        {criando ? 'Criando…' : 'Criar'}
      </button>
    </div>
  </form>
</Dialog>

<style>
  .form {
    display: grid;
    gap: 10px;
  }

  .erro {
    margin: 0;
    font-size: 13px;
    color: var(--color-corte);
  }

  .acoes {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 6px;
  }
</style>
