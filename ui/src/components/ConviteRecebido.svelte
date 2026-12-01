<script lang="ts">
  // Tela de convite recebido por link (`#/convite/<code>`): mostra a prévia
  // (`GET /invites/{code}`) e deixa aceitar (entra na roda) ou recusar (só descarta).
  import type { RodaStore } from '../lib/rodas.svelte';
  import LogoMicro from './LogoMicro.svelte';

  let {
    rodas,
    code,
    ondone,
  }: {
    rodas: RodaStore;
    code: string;
    /** Chamado ao sair desta tela, com a roda entrada (se aceita) ou `null` (recusada/erro). */
    ondone: (joined: boolean) => void;
  } = $props();

  let carregando = $state(true);
  let preview = $state<{ rodaName: string; memberCount: number } | null>(null);
  let erro = $state<string | null>(null);
  let aceitando = $state(false);
  let botaoAceitar: HTMLButtonElement | undefined = $state();

  $effect(() => {
    void carregar();
  });

  $effect(() => {
    if (!carregando && preview) botaoAceitar?.focus();
  });

  async function carregar() {
    carregando = true;
    erro = null;
    const p = await rodas.previewInvite(code);
    if (p) preview = p;
    else erro = rodas.error ?? 'Este convite não é mais válido.';
    carregando = false;
  }

  async function aceitar() {
    aceitando = true;
    const res = await rodas.acceptInviteCode(code);
    aceitando = false;
    if (res.ok) ondone(true);
    else erro = rodas.error ?? 'Não foi possível entrar na roda.';
  }

  function recusar() {
    ondone(false);
  }
</script>

<main class="convite">
  <div class="card">
    <h1 class="titulo">
      <span class="sr-only">μChat</span>
      <LogoMicro tamanho={90} />
    </h1>

    {#if carregando}
      <p class="status" role="status">Carregando convite…</p>
    {:else if erro}
      <p class="falha" role="alert">{erro}</p>
      <div class="acoes">
        <button type="button" class="botao botao-primario" onclick={recusar}>Entendi</button>
      </div>
    {:else if preview}
      <p class="pergunta">Entrar na roda <strong>{preview.rodaName}</strong>?</p>
      <p class="detalhe">
        {preview.memberCount}
        {preview.memberCount === 1 ? 'pessoa' : 'pessoas'} nessa roda.
      </p>
      <div class="acoes">
        <button type="button" class="botao" onclick={recusar} disabled={aceitando}>Agora não</button>
        <button
          bind:this={botaoAceitar}
          type="button"
          class="botao botao-primario"
          onclick={aceitar}
          disabled={aceitando}
          aria-busy={aceitando}
        >
          {aceitando ? 'Entrando…' : 'Entrar'}
        </button>
      </div>
    {/if}
  </div>
</main>

<style>
  .convite {
    display: grid;
    place-items: center;
    height: 100%;
    padding: 32px;
    box-sizing: border-box;
  }

  .card {
    display: grid;
    gap: 14px;
    justify-items: center;
    max-width: 320px;
    text-align: center;
  }

  .titulo {
    margin: 0 0 8px;
    line-height: 0;
  }

  .pergunta {
    margin: 0;
    font-size: 18px;
    font-weight: 700;
  }

  .detalhe,
  .status {
    margin: 0;
    color: var(--color-nevoa);
    font-size: 14px;
  }

  .falha {
    margin: 0;
    padding: 10px 14px;
    border-radius: 9px;
    background: rgb(20 8 10 / 0.75);
    color: var(--color-giz);
  }

  .acoes {
    display: flex;
    gap: 10px;
    margin-top: 6px;
  }
</style>
