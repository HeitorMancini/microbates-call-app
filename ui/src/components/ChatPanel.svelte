<script lang="ts">
  // Painel do chat de texto de uma roda: reaproveitado na call (sobre o palco) e na home.
  // O conteúdo das mensagens é sempre texto puro (`{content}`), nunca HTML.
  import { onMount, tick } from 'svelte';
  import { CONTADOR_A_PARTIR_DE, MAX_MENSAGEM, type ChatStore } from '../lib/chat.svelte';

  let {
    chat,
    rodaId,
    onclose,
  }: {
    chat: ChatStore;
    rodaId: string;
    /** Esc dentro do painel; quem o abriu devolve o foco. */
    onclose?: () => void;
  } = $props();

  let texto = $state('');
  let entrada: HTMLTextAreaElement | undefined = $state();
  let log: HTMLDivElement | undefined = $state();

  const dados = $derived(chat.chatOf(rodaId));
  const tamanho = $derived([...texto].length);
  const euId = $derived(chat.selfId());

  onMount(() => entrada?.focus());

  // Rola para a mensagem mais nova quando chega algo (ou ao carregar o histórico).
  $effect(() => {
    void dados.messages.length;
    void tick().then(() => {
      if (log) log.scrollTop = log.scrollHeight;
    });
  });

  async function enviar() {
    const valor = texto;
    if (valor.trim() === '' || tamanho > MAX_MENSAGEM) return;
    texto = '';
    await chat.send(rodaId, valor);
  }

  function aoTeclarNoCampo(e: KeyboardEvent) {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      void enviar();
    }
  }

  function aoTeclar(e: KeyboardEvent) {
    if (e.key === 'Escape' && onclose) {
      e.preventDefault();
      e.stopPropagation();
      onclose();
    }
  }

  const hora = (iso: string) =>
    new Date(iso).toLocaleTimeString('pt-BR', { hour: '2-digit', minute: '2-digit' });
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="painel" aria-label="Chat de texto" onkeydown={aoTeclar}>
  {#if dados.error && !dados.loaded}
    <div class="indisponivel" role="alert">
      <p>Chat indisponível</p>
      <button type="button" class="botao" onclick={() => chat.load(rodaId)}>Tentar de novo</button>
    </div>
  {:else}
    <div class="log" role="log" aria-live="polite" aria-label="Mensagens" bind:this={log}>
    <ol class="itens">
      {#if dados.hasMore}
        <li class="mais">
          <button type="button" class="botao" disabled={dados.loading} onclick={() => chat.loadOlder(rodaId)}>
            Carregar mensagens anteriores
          </button>
        </li>
      {/if}
      {#each dados.messages as m (m.id)}
        {@const minha = m.senderId !== null && m.senderId === euId}
        <li class="mensagem" class:minha class:falhou={m.status === 'failed'} class:pendente={m.status === 'pending'}>
          {#if !minha}<span class="autor">{m.senderName ?? 'Alguém'}</span>{/if}
          <p class="texto">{m.content}</p>
          <span class="meta">
            {hora(m.createdAt)}{#if m.editedAt} · editada{/if}{#if m.status === 'pending'} · enviando…{/if}
          </span>
          {#if m.status === 'failed'}
            <button type="button" class="tentar" onclick={() => chat.retry(rodaId, m.id)}>
              Falhou · tentar de novo
            </button>
          {/if}
        </li>
      {:else}
        {#if dados.loaded}
          <li class="vazio">Nenhuma mensagem ainda. Diga oi!</li>
        {:else if dados.loading}
          <li class="vazio">Carregando…</li>
        {/if}
      {/each}
    </ol>
    </div>

    {#if dados.sendError}
      <p class="erro" role="alert">{dados.sendError}</p>
    {/if}

    <form
      class="compor"
      onsubmit={(e) => {
        e.preventDefault();
        void enviar();
      }}
    >
      <textarea
        bind:this={entrada}
        bind:value={texto}
        class="campo-texto"
        rows="2"
        aria-label="Mensagem"
        placeholder="Escreva uma mensagem"
        onkeydown={aoTeclarNoCampo}
      ></textarea>
      {#if tamanho >= CONTADOR_A_PARTIR_DE}
        <span class="contador" class:estourou={tamanho > MAX_MENSAGEM} role="status">
          {tamanho}/{MAX_MENSAGEM}
        </span>
      {/if}
      <button
        type="submit"
        class="botao botao-primario enviar"
        disabled={texto.trim() === '' || tamanho > MAX_MENSAGEM}
      >
        Enviar
      </button>
    </form>
  {/if}
</section>

<style>
  .painel {
    display: flex;
    flex-direction: column;
    min-height: 0;
    height: 100%;
    box-sizing: border-box;
    gap: 8px;
  }

  .log {
    flex: 1;
    min-height: 0;
    padding: 4px 2px;
    overflow-y: auto;
  }

  .itens {
    min-height: 100%;
    box-sizing: border-box;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
    list-style: none;
  }

  .mais {
    display: grid;
    justify-items: center;
  }

  .vazio {
    margin: auto;
    color: var(--color-nevoa);
    text-align: center;
  }

  .mensagem {
    display: grid;
    gap: 2px;
    max-width: 85%;
    align-self: flex-start;
    padding: 8px 12px;
    border-radius: 14px;
    background: var(--color-placa);
    border: 1px solid var(--color-trilho);
  }

  .mensagem.minha {
    align-self: flex-end;
    background: var(--color-valvula-fundo);
    text-align: right;
  }

  .mensagem.pendente {
    opacity: 0.7;
  }

  .mensagem.falhou {
    border-color: var(--color-corte);
  }

  .autor {
    font-size: 12px;
    font-weight: 700;
    color: var(--color-nevoa);
  }

  .texto {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .meta {
    font-size: 11px;
    color: var(--color-nevoa);
  }

  .tentar {
    min-height: 44px;
    border: 0;
    background: none;
    color: var(--color-corte);
    font-weight: 700;
    text-decoration: underline;
  }

  .erro {
    margin: 0;
    padding: 8px 12px;
    border-radius: var(--radius-botao);
    border: 1px solid var(--color-corte);
    background: var(--color-corte-fundo);
    font-size: 14px;
  }

  .compor {
    position: relative;
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 8px;
    align-items: end;
  }

  .campo-texto {
    min-height: 48px;
    max-height: 140px;
    padding: 10px 12px;
    border-radius: var(--radius-botao);
    border: 1px solid var(--color-trilho);
    background: var(--color-casco);
    resize: none;
    font: inherit;
    color: inherit;
  }

  .campo-texto:hover {
    border-color: var(--color-nevoa);
  }

  .enviar {
    min-width: 44px;
  }

  .contador {
    grid-column: 1 / -1;
    justify-self: end;
    font-size: 12px;
    color: var(--color-nevoa);
  }

  .contador.estourou {
    color: var(--color-corte);
  }

  .indisponivel {
    margin: auto;
    display: grid;
    gap: 10px;
    justify-items: center;
    color: var(--color-nevoa);
  }
</style>
