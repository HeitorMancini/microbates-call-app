<script lang="ts">
  import type { AuthStore } from '../lib/auth.svelte';
  import { untrack } from 'svelte';
  import type { ChatStore } from '../lib/chat.svelte';
  import type { RodaStore } from '../lib/rodas.svelte';
  import type { RoomStore } from '../lib/room.svelte';
  import { arrastavel } from '../lib/janela';
  import { preferenciasInterface, type PreferenciasInterface } from '../lib/preferencias-interface.svelte';
  import type { Call, ConnectionStatus } from '../lib/types';
  import ChatPanel from './ChatPanel.svelte';
  import ControlBar from './ControlBar.svelte';
  import ConvidarDialog from './ConvidarDialog.svelte';
  import DialogoConfiguracoes from './DialogoConfiguracoes.svelte';
  import Icon from './Icon.svelte';
  import IndicadorAtualizacao from './IndicadorAtualizacao.svelte';
  import Palco from './Palco.svelte';
  import SeletorSala from './SeletorSala.svelte';

  /** `onrodas`: volta à home sem sair da call (ela segue ativa, com a barra "Em call"). */
  let {
    store,
    auth,
    rodas,
    chat,
    preferencias = preferenciasInterface,
    onrodas,
    onmaximizar,
  }: { store: RoomStore; auth: AuthStore; rodas: RodaStore; chat: ChatStore; onrodas?: () => void; onmaximizar?: () => void; preferencias?: PreferenciasInterface } = $props();

  const STATUS_LABEL: Record<ConnectionStatus, string> = {
    connected: 'Conectado',
    connecting: 'Conectando…',
    reconnecting: 'Reconectando…',
    error: 'Sem conexão',
    disconnected: 'Desconectado',
  };

  let devicesOpen = $state(false);
  let convidarOpen = $state(false);
  let chatAberto = $state(false);
  let botaoChat: HTMLButtonElement | undefined = $state();

  // A roda "ao vivo" (calls e papel atualizados por WS) vence o instantâneo guardado na entrada.
  const roda = $derived(rodas.rodas.find((r) => r.id === store.roda?.id) ?? store.roda);
  const rodaId = $derived(roda?.id ?? null);
  const calls = $derived(roda?.calls ?? []);
  const dono = $derived(roda?.role === 'owner');
  const naoLidas = $derived(rodaId ? chat.unreadOf(rodaId) : 0);

  $effect(() => {
    if (rodaId) void rodas.loadMembers(rodaId);
  });

  // O chat aberto aqui zera o não lido; fechar (ou sair da tela) devolve o estado.
  $effect(() => {
    if (!rodaId || !chatAberto) return;
    const id = rodaId;
    untrack(() => chat.setOpen(id, true));
    return () => untrack(() => chat.setOpen(id, false));
  });

  const avatarKeyOf = (id: string) => (rodaId ? rodas.members[rodaId]?.find((m) => m.userId === id)?.avatarKey : null);
  const volumeOf = (id: string) => store.volumeOf(id);
  const onvolume = (id: string, percent: number) => void store.setParticipantVolume(id, percent);

  const onescolherCall = (call: Call) => {
    if (call.id !== store.call?.id) void store.trocarCall(call);
  };
  async function onadicionarCall(nome: string) {
    return !!rodaId && (await rodas.addCall(rodaId, nome)) !== null;
  }
  const onremoverCall = (call: Call) => void rodas.removeCall(call.id);

  function alternarChat() {
    if (!rodaId) return;
    chatAberto = !chatAberto;
  }

  function fecharChat() {
    chatAberto = false;
    botaoChat?.focus();
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape' && chatAberto && !e.defaultPrevented) {
      // O Esc de um dialog nativo ou do ajuste do Palco não deve fechar também o chat.
      if (document.querySelector('dialog[open]')) return;
      e.preventDefault();
      fecharChat();
      return;
    }
    if (!(e.ctrlKey && e.shiftKey)) return;
    const key = e.key.toLowerCase();
    if (key === 'm') {
      e.preventDefault();
      void store.toggleMute();
    } else if (key === 'd') {
      e.preventDefault();
      void store.toggleDeafen();
    } else if (key === 'c') {
      e.preventDefault();
      if (chatAberto) fecharChat();
      else alternarChat();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="sala">
  <main class="area-palco" aria-label="Sala {store.roomName}">
    <Palco participants={store.participants} backend={store.backend} {volumeOf} {onvolume} {auth} {avatarKeyOf} />
  </main>

  <header class="barra" use:arrastavel={{ maximizarComDuploClique: true, onmaximizar }}>
    <span class="marca"><b>μ</b>Chat</span>
    <IndicadorAtualizacao {store} />
    {#if store.status !== 'connected'}
      <span class="status">{STATUS_LABEL[store.status]}</span>
    {/if}
  </header>

  <div class="topo">
    <div class="titulo">
      {#if roda}<span class="roda-nome">{roda.name}</span>{/if}
      <h1 class="nome-sala">
        <SeletorSala
          atual={store.roomName}
          atualId={store.call?.id ?? ''}
          {calls}
          ocupado={store.trocando}
          podeGerenciar={dono}
          erro={rodas.error}
          onescolher={onescolherCall}
          onadicionar={onadicionarCall}
          onremover={onremoverCall}
        />
      </h1>
    </div>
    <div class="acoes">
      {#if onrodas}
        <button type="button" class="quad" aria-label="Ver rodas (a call continua)" onclick={onrodas}>
          <Icon name="roda" size={26} />
        </button>
      {/if}
      <button type="button" class="quad" aria-label="Configurações" onclick={() => (devicesOpen = true)}>
        <Icon name="settings" size={26} />
      </button>
      <button type="button" class="quad sair" aria-label="Sair da call" onclick={() => store.leave()}>
        <Icon name="phone-leave" size={26} />
      </button>
    </div>
  </div>

  {#if store.error}
    <div class="aviso" role="alert">
      <span>{store.error}</span>
      <button type="button" class="botao" onclick={() => store.dismissError()}>Entendi</button>
    </div>
  {/if}

  {#if chatAberto && rodaId}
    <div class="painel-chat">
      <ChatPanel {chat} {rodaId} onclose={fecharChat} />
    </div>
  {/if}

  <footer class="rodape">
    <ControlBar {store} />
    <button
      type="button"
      class="chat"
      class:ativo={chatAberto}
      bind:this={botaoChat}
      aria-label={chatAberto
        ? 'Fechar chat de texto'
        : naoLidas > 0
          ? `Abrir chat de texto, ${naoLidas} mensagens não lidas`
          : 'Abrir chat de texto'}
      aria-expanded={chatAberto}
      aria-keyshortcuts="Control+Shift+C"
      title="Chat de texto · Ctrl+Shift+C"
      onclick={alternarChat}
    >
      <Icon name="chat" size={34} />
      {#if naoLidas > 0 && !chatAberto}
        <span class="selo-chat" aria-hidden="true">{naoLidas > 99 ? '99+' : naoLidas}</span>
      {/if}
    </button>
  </footer>

  <div class="sr-only" aria-live="polite" aria-atomic="true">{store.announcement}</div>
</div>

<DialogoConfiguracoes
  {store}
  {auth}
  {preferencias}
  bind:open={devicesOpen}
  roda={roda ?? null}
  erro={rodas.error}
  onconvidar={() => {
    devicesOpen = false;
    convidarOpen = true;
  }}
  onsair={() => {
    devicesOpen = false;
    if (rodaId) void rodas.leave(rodaId);
  }}
  onexcluir={() => {
    devicesOpen = false;
    if (rodaId) void rodas.remove(rodaId);
  }}
/>
{#if roda}
  <ConvidarDialog {roda} {rodas} {auth} bind:open={convidarOpen} />
{/if}

<style>
  .sala {
    position: relative;
    height: 100%;
  }

  .area-palco {
    position: absolute;
    inset: 0;
  }

  .barra {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    height: 34px;
    z-index: 5;
    display: flex;
    align-items: center;
    gap: 0.75rem;
    padding: 0 12px 0 16px;
  }

  .marca {
    font-size: 13px;
    font-weight: 700;
    letter-spacing: 0.01em;
    color: var(--color-nevoa);
  }

  .marca b {
    color: #ff2e6e;
    font-weight: 800;
  }

  .status {
    font-size: 12px;
    font-weight: 600;
    color: var(--color-nevoa);
  }

  .topo {
    position: absolute;
    top: 44px;
    left: 40px;
    right: 40px;
    z-index: 4;
    display: flex;
    align-items: center;
    justify-content: space-between;
    /* Em modo palco os blobs pequenos (y≈37–108) ficam sob esta faixa; só os
       controles de verdade (filhos diretos) devem capturar clique. */
    pointer-events: none;
  }

  .topo > :global(*) {
    pointer-events: auto;
  }

  .nome-sala {
    margin: 0;
    min-width: 0;
  }

  .acoes {
    display: flex;
    gap: 12px;
  }

  .quad {
    width: 56px;
    height: 56px;
    display: grid;
    place-items: center;
    border-radius: 14px;
    background: var(--color-placa);
    border: 1px solid var(--color-trilho);
    color: var(--color-nevoa);
    transition:
      background-color 160ms ease,
      transform 160ms ease,
      color 160ms ease;
  }

  .quad:hover {
    background: var(--color-valvula-fundo);
    transform: translateY(-1px);
  }

  .quad.sair:hover {
    color: var(--color-corte);
  }

  .aviso {
    position: absolute;
    top: 112px;
    left: 40px;
    right: 40px;
    z-index: 4;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.6rem 0.6rem 0.6rem 1rem;
    border-radius: var(--radius-botao);
    background: var(--color-corte-fundo);
    border: 1px solid var(--color-corte);
  }

  .rodape {
    position: absolute;
    bottom: 36px;
    left: 40px;
    right: 40px;
    z-index: 4;
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    /* Mesma lógica do .topo: não cobrir blobs/tela do palco por baixo. */
    pointer-events: none;
  }

  .rodape > :global(*) {
    pointer-events: auto;
  }

  .chat {
    position: relative;
    width: 76px;
    height: 76px;
    display: grid;
    place-items: center;
    border-radius: 18px;
    background: var(--color-placa);
    border: 1px solid var(--color-trilho);
    color: var(--color-nevoa);
    transition:
      background-color 160ms ease,
      color 160ms ease;
  }

  .chat:hover,
  .chat.ativo {
    background: var(--color-valvula-fundo);
    color: var(--color-giz);
  }

  .chat:focus-visible {
    outline: 2px solid var(--color-giz);
    outline-offset: 3px;
  }

  .selo-chat {
    position: absolute;
    top: -6px;
    right: -6px;
    min-width: 24px;
    height: 24px;
    padding: 0 6px;
    display: grid;
    place-items: center;
    border-radius: 12px;
    background: #ff2e6e;
    color: #fff;
    font-size: 12px;
    font-weight: 700;
    box-shadow: 0 0 0 3px var(--color-placa);
  }

  .painel-chat {
    position: absolute;
    z-index: 6;
    top: 120px;
    right: 40px;
    bottom: 128px;
    width: min(380px, calc(100% - 80px));
    display: flex;
    flex-direction: column;
    border-radius: 18px;
    background: var(--color-placa);
    border: 1px solid var(--color-trilho);
    overflow: hidden;
  }

  .titulo {
    display: grid;
    gap: 2px;
    min-width: 0;
  }

  .roda-nome {
    font-size: 12px;
    font-weight: 700;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--color-nevoa);
  }
</style>
