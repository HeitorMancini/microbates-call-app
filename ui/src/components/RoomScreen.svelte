<script lang="ts">
  import type { AuthStore } from '../lib/auth.svelte';
  import { untrack } from 'svelte';
  import type { ChatStore } from '../lib/chat.svelte';
  import type { CameraTracks } from '../lib/camera';
  import type { RodaStore } from '../lib/rodas.svelte';
  import type { RoomStore } from '../lib/room.svelte';
  import { arrastavel } from '../lib/janela';
  import { preferenciasInterface, type PreferenciasInterface } from '../lib/preferencias-interface.svelte';
  import type { Call, ConnectionStatus } from '../lib/types';
  import ChatPanel from './ChatPanel.svelte';
  import ControlBar from './ControlBar.svelte';
  import ControlesJanela from './ControlesJanela.svelte';
  import ConvidarDialog from './ConvidarDialog.svelte';
  import DialogoConfiguracoes from './DialogoConfiguracoes.svelte';
  import Icon from './Icon.svelte';
  import IndicadorAtualizacao from './IndicadorAtualizacao.svelte';
  import LogoMicro from './LogoMicro.svelte';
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
    onsair,
    onmaximizar,
    maximizada = false,
    onconfiguracoes,
    embutida = false,
    expandida = false,
  }: {
    store: RoomStore; auth: AuthStore; rodas: RodaStore; chat: ChatStore;
    onrodas?: () => void; onsair?: () => void; onmaximizar?: () => void; maximizada?: boolean; preferencias?: PreferenciasInterface;
    onconfiguracoes?: () => void; embutida?: boolean; expandida?: boolean;
  } = $props();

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
  let cameras = $state.raw<CameraTracks>({});
  const chamadaVideo = $derived(
    store.status === 'connected' && !store.busy && !store.trocando && !store.falhaTroca
      ? (store.call?.id ?? null)
      : null,
  );

  $effect(() => {
    if (!chamadaVideo) return;
    const show = (tracks: CameraTracks) => (cameras = tracks);
    const stop = store.backend.watchCameras?.(show);
    return () => {
      stop?.();
      cameras = {};
    };
  });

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
  const screenVolumeOf = (id: string) => store.screenVolumeOf(id);
  const onScreenVolume = (id: string, percent: number) => void store.setScreenVolume(id, percent);
  const onPausarTela = (paused: boolean) => {
    if (chamadaVideo) void store.setScreenViewerPaused(chamadaVideo, paused).catch((error: unknown) => {
      console.warn('Não foi possível alterar a visualização da transmissão:', error);
    });
  };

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
      if (expandida) return;
      e.preventDefault();
      void store.toggleMute();
    } else if (key === 'd') {
      if (expandida) return;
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

<div class="sala" class:embutida class:expandida>
  <main class="area-palco" aria-label="Sala {store.roomName}">
    <Palco participants={store.participants} backend={store.backend} {chamadaVideo} {cameras}
      {volumeOf} {onvolume} {screenVolumeOf} {onScreenVolume} pausaTela={store.screenViewerPaused}
      {onPausarTela} {auth} {avatarKeyOf} />
  </main>

  {#if !embutida}
  <header class="barra" use:arrastavel={{ maximizarComDuploClique: !!onmaximizar, onmaximizar }}>
    <span class="marca" role="img" aria-label="μChat"><LogoMicro tamanho={36} /></span>
    <IndicadorAtualizacao {store} />
    {#if store.status !== 'connected'}
      <span class="status">{STATUS_LABEL[store.status]}</span>
    {/if}
    {#if onmaximizar}
      <ControlesJanela ancorado {maximizada} {onmaximizar} />
    {/if}
  </header>
  {/if}

  <div class="topo">
    {#if embutida && onrodas}
      <button type="button" class="voltar-home" data-obstaculo-controles onclick={onrodas}>
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor"
          stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M13 8H3m4-4L3 8l4 4" />
        </svg>
        Voltar à home
      </button>
    {/if}
    {#if embutida && store.status !== 'connected'}
      <span class="status" role="status" data-obstaculo-controles>{STATUS_LABEL[store.status]}</span>
    {/if}
  </div>

  <ControlBar {store} {chatAberto} alvosMaiores={expandida}>
    {#snippet chamada()}
      <div data-flip="titulo" class="identidade-call">
        <h1 class="sr-only" tabindex="-1">{store.roomName}</h1>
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
        {#if roda}<span class="roda-nome" title={roda.name}>{roda.name}</span>{/if}
      </div>
      {#if rodaId}
        <button type="button" class="controle-call convidar" aria-label="Convidar" title="Convidar"
          aria-haspopup="dialog" onclick={() => (convidarOpen = true)}>
          <Icon name="user-plus" size={21} />
        </button>
      {/if}
    {/snippet}
    {#snippet acoes()}
      <button type="button" class="controle-call" aria-label="Configurações" title="Configurações"
        onclick={() => onconfiguracoes ? onconfiguracoes() : (devicesOpen = true)}>
        <Icon name="settings" size={18} />
        <span>Configurações</span>
      </button>
      <button type="button" data-flip="sair" class="controle-call sair" aria-label="Sair da call" title="Sair da call" onclick={onsair ?? (() => store.leave())}>
        <Icon name="phone-leave" size={18} />
        <span>Sair</span>
      </button>
    {/snippet}
  </ControlBar>

  {#if store.error}
    <div class="aviso" role="alert" data-obstaculo-controles>
      <span>{store.error}</span>
      <button type="button" class="botao" onclick={() => store.dismissError()}>Entendi</button>
    </div>
  {/if}

  {#if chatAberto && rodaId}
    <div class="painel-chat" data-obstaculo-controles>
      <ChatPanel {chat} {rodaId} onclose={fecharChat} />
    </div>
  {/if}

  <button
      type="button"
      class="chat"
      data-obstaculo-controles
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
    --topo-controles: 56px;
    --margem-chat: 16px;
    --tamanho-chat: 52px;
    position: relative;
    height: 100%;
    container-type: inline-size;
  }

  .embutida { --topo-controles: 44px; }
  .embutida .topo { top: 8px; }
  .embutida .aviso { top: auto; bottom: 90px; }
  .area-palco {
    position: absolute;
    inset: 0;
  }

  .barra {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    height: 56px;
    z-index: 7;
    display: flex;
    align-items: center;
    gap: 0.75rem;
    padding: 0 112px 0 28px;
    border-bottom: 1px solid #ffffff0e;
    background: rgb(11 11 13 / 0.5);
  }

  .marca {
    display: flex;
    align-items: center;
    color: var(--color-nevoa);
  }

  .status {
    font-size: 12px;
    font-weight: 600;
    color: var(--color-nevoa);
  }

  .topo {
    position: absolute;
    top: 68px;
    left: 40px;
    right: 40px;
    z-index: 4;
    display: grid;
    justify-items: start;
    gap: 4px;
    pointer-events: none;
  }

  .voltar-home {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 36px;
    padding: 0 8px;
    margin-left: -8px;
    border: 0;
    border-radius: 8px;
    background: transparent;
    color: var(--color-nevoa);
    font-size: 13px;
    font-weight: 650;
    pointer-events: auto;
  }
  .voltar-home:hover { background: var(--color-valvula-fundo); color: var(--color-giz); }
  .expandida .voltar-home { min-height: 44px; }

  .aviso {
    position: absolute;
    top: 112px;
    left: 40px;
    right: 40px;
    z-index: 6;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 1rem;
    padding: 0.6rem 0.6rem 0.6rem 1rem;
    border-radius: var(--radius-botao);
    background: var(--color-corte-fundo);
    border: 1px solid var(--color-corte);
  }

  .chat {
    position: absolute;
    z-index: 8;
    top: 50%;
    right: var(--margem-chat);
    transform: translateY(-50%);
    width: var(--tamanho-chat);
    height: var(--tamanho-chat);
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
    z-index: 7;
    top: 120px;
    right: calc(var(--margem-chat) + var(--tamanho-chat) + 10px);
    bottom: 20px;
    width: min(380px, calc(100% - var(--margem-chat) - var(--tamanho-chat) - 22px));
    display: flex;
    flex-direction: column;
    border-radius: 18px;
    background: var(--color-placa);
    border: 1px solid var(--color-trilho);
    overflow: hidden;
  }

  .identidade-call { min-width: 0; }

  .roda-nome {
    display: block;
    margin: -3px 5px 4px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12px;
    color: var(--color-nevoa);
  }

  @container (max-width: 650px) {
    .sala { --margem-chat: 10px; --tamanho-chat: 44px; }
    .topo, .aviso { left: 12px; right: 12px; }
  }
</style>
