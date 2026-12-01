<script lang="ts">
  // Campo de "entrar com convite" usado na home: cola um link completo ou só o
  // código e resgata via `RodaStore.redeemLink` (aceita as duas formas).
  import type { RodaStore } from '../lib/rodas.svelte';
  import Icon from './Icon.svelte';

  let { rodas }: { rodas: RodaStore } = $props();

  let valor = $state('');
  let enviando = $state(false);
  let sucesso = $state(false);
  let campo: HTMLInputElement | undefined = $state();

  async function enviar(event: SubmitEvent) {
    event.preventDefault();
    if (enviando || !valor.trim()) return;
    enviando = true;
    sucesso = false;
    const ok = await rodas.redeemLink(valor);
    enviando = false;
    if (ok) {
      sucesso = true;
      valor = '';
    } else {
      campo?.focus();
    }
  }
</script>

<form class="entrar-convite" onsubmit={enviar}>
  <label class="sr-only" for="campo-convite">Link ou código de convite</label>
  <input
    bind:this={campo}
    id="campo-convite"
    class="campo"
    type="text"
    placeholder="Link ou código de convite"
    autocomplete="off"
    spellcheck="false"
    bind:value={valor}
    aria-invalid={rodas.error ? 'true' : undefined}
    aria-describedby={rodas.error ? 'convite-erro' : undefined}
  />
  <button type="submit" class="botao botao-primario" disabled={enviando || !valor.trim()} aria-busy={enviando}>
    {enviando ? 'Entrando…' : 'Entrar com convite'}
  </button>
  {#if rodas.error}
    <p class="erro" id="convite-erro" role="alert">
      <Icon name="alert" size={14} />
      {rodas.error}
    </p>
  {/if}
  {#if sucesso}
    <p class="ok" role="status">Você entrou na roda!</p>
  {/if}
</form>

<style>
  .entrar-convite {
    display: grid;
    gap: 8px;
  }

  .erro,
  .ok {
    display: flex;
    gap: 6px;
    align-items: flex-start;
    margin: 0;
    font-size: 13px;
  }

  .erro {
    color: var(--color-corte);
  }

  .ok {
    color: var(--color-sinal);
  }
</style>
