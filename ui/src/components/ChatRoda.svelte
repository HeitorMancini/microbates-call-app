<script lang="ts">
  // Chat de uma roda na janela da home, sem entrar em nenhuma call: ler e enviar.
  import { untrack } from 'svelte';
  import type { ChatStore } from '../lib/chat.svelte';
  import type { Roda } from '../lib/types';
  import ChatPanel from './ChatPanel.svelte';

  let {
    roda,
    chat,
    onclose,
  }: {
    roda: Roda;
    chat: ChatStore;
    /** Volta à home; `aviso` vem preenchido quando a roda deixou de existir para o usuário. */
    onclose: (aviso?: string) => void;
  } = $props();

  // Abrir só marca o chat como visível (lê, zera não lidas): nunca mexe numa call ativa.
  $effect(() => {
    const id = roda.id;
    untrack(() => chat.setOpen(id, true));
    return () => untrack(() => chat.setOpen(id, false));
  });

  $effect(() => {
    const aviso = chat.noticeFor(roda.id);
    if (aviso) onclose(aviso);
  });

  function aoTeclar(e: KeyboardEvent) {
    if (e.key === 'Escape' && !e.defaultPrevented) {
      e.preventDefault();
      onclose();
    }
  }
</script>

<svelte:window onkeydown={aoTeclar} />

<section class="chat-roda" aria-label="Chat da roda {roda.name}">
  <header class="cabeca">
    <button type="button" class="botao voltar" aria-label="Voltar para as rodas" onclick={() => onclose()}>
      <span aria-hidden="true">←</span> Voltar
    </button>
    <h2>{roda.name}</h2>
  </header>
  <div class="corpo">
    <ChatPanel {chat} rodaId={roda.id} onclose={() => onclose()} />
  </div>
</section>

<style>
  .chat-roda {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 16px 28px 24px;
  }

  .cabeca {
    display: flex;
    align-items: center;
    gap: 14px;
  }

  h2 {
    margin: 0;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 20px;
    font-weight: 800;
  }

  .corpo {
    flex: 1;
    min-height: 0;
    max-width: 720px;
    width: 100%;
    margin: 0 auto;
  }
</style>
