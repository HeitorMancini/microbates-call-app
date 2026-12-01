<script lang="ts">
  import type { AuthStore } from '../lib/auth.svelte';
  import type { RodaStore } from '../lib/rodas.svelte';
  import type { InviteLink, Roda } from '../lib/types';
  import Dialog from './Dialog.svelte';
  import MembrosLista from './MembrosLista.svelte';

  let {
    roda,
    rodas,
    auth,
    open = $bindable(false),
  }: {
    roda: Roda;
    rodas: RodaStore;
    /** Quando presente, mostra também a lista de membros com avatares. */
    auth?: AuthStore;
    open?: boolean;
  } = $props();

  let usuario = $state('');
  let erroUsuario = $state<string | null>(null);
  let convidado = $state<string | null>(null);
  let enviando = $state(false);

  let convite = $state<InviteLink | null>(null);
  let erroLink = $state<string | null>(null);
  let gerando = $state(false);
  let copiado = $state(false);
  let campoLink: HTMLInputElement | undefined = $state();

  // Abrir de novo começa limpo (o link antigo continua válido no servidor até expirar).
  $effect(() => {
    if (open) {
      usuario = '';
      erroUsuario = null;
      convidado = null;
      convite = null;
      erroLink = null;
      copiado = false;
    }
  });

  async function convidar(event: SubmitEvent) {
    event.preventDefault();
    if (enviando) return;
    const nome = usuario.trim();
    convidado = null;
    if (!nome) {
      erroUsuario = 'Digite o nome de usuário de quem você quer convidar.';
      return;
    }
    enviando = true;
    const ok = await rodas.inviteUser(roda.id, nome);
    enviando = false;
    if (ok) {
      erroUsuario = null;
      convidado = nome;
      usuario = '';
    } else {
      erroUsuario = rodas.error ?? 'Não foi possível enviar o convite.';
    }
  }

  async function gerarLink() {
    if (gerando) return;
    gerando = true;
    copiado = false;
    const novo = await rodas.createInviteLink(roda.id);
    gerando = false;
    if (novo) {
      convite = novo;
      erroLink = null;
    } else {
      erroLink = rodas.error ?? 'Não foi possível gerar o link.';
    }
  }

  async function copiar() {
    if (!convite) return;
    try {
      await navigator.clipboard.writeText(convite.link);
      copiado = true;
    } catch {
      // Sem permissão de área de transferência: seleciona o texto para copiar à mão.
      campoLink?.focus();
      campoLink?.select();
      copiado = false;
    }
  }

  async function revogar() {
    if (!convite) return;
    if (await rodas.revokeInviteLink(convite.code)) {
      convite = null;
      erroLink = null;
    } else {
      erroLink = rodas.error ?? 'Não foi possível revogar o link.';
    }
  }

  const expira = (iso: string) =>
    new Date(iso).toLocaleString('pt-BR', { dateStyle: 'short', timeStyle: 'short' });
</script>

<Dialog bind:open id="convidar-roda" title="Convidar para {roda.name}">
  <div class="conteudo">
    <form class="bloco" onsubmit={convidar}>
      <label for="convidar-usuario">Nome de usuário</label>
      <div class="linha">
        <!-- svelte-ignore a11y_autofocus -->
        <input
          id="convidar-usuario"
          class="campo"
          type="text"
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
          autofocus
          bind:value={usuario}
          aria-invalid={erroUsuario ? 'true' : undefined}
          aria-describedby={erroUsuario ? 'convidar-erro' : undefined}
        />
        <button type="submit" class="botao botao-primario" disabled={enviando} aria-busy={enviando}>Convidar</button>
      </div>
      {#if erroUsuario}
        <p class="erro" id="convidar-erro" role="alert">{erroUsuario}</p>
      {/if}
      {#if convidado}
        <p class="ok" role="status">Convite enviado para {convidado}.</p>
      {/if}
    </form>

    <div class="bloco">
      <button type="button" class="botao" disabled={gerando} aria-busy={gerando} onclick={gerarLink}>Gerar link</button>
      {#if erroLink}
        <p class="erro" role="alert">{erroLink}</p>
      {/if}
      {#if convite}
        <div class="linha">
          <input
            class="campo"
            type="text"
            readonly
            aria-label="Link de convite"
            value={convite.link}
            bind:this={campoLink}
            onfocus={(e) => e.currentTarget.select()}
          />
          <button type="button" class="botao" onclick={copiar}>Copiar</button>
        </div>
        <p class="nota">Vale até {expira(convite.expiresAt)}.</p>
        {#if copiado}
          <p class="ok" role="status">Link copiado.</p>
        {/if}
        <button type="button" class="botao revogar" onclick={revogar}>Revogar link</button>
      {/if}
    </div>

    {#if auth}
      <MembrosLista {auth} {rodas} {roda} />
    {/if}
  </div>
</Dialog>

<style>
  .conteudo {
    display: grid;
    gap: 20px;
  }

  .bloco {
    display: grid;
    gap: 8px;
  }

  .linha {
    display: flex;
    gap: 8px;
  }

  .erro {
    margin: 0;
    font-size: 13px;
    color: var(--color-corte);
  }

  .ok {
    margin: 0;
    font-size: 13px;
    color: var(--color-sinal);
  }

  .nota {
    margin: 0;
    font-size: 13px;
    color: var(--color-nevoa);
  }

  .revogar {
    justify-self: start;
  }

  .revogar:hover:not(:disabled) {
    color: var(--color-corte);
  }
</style>
