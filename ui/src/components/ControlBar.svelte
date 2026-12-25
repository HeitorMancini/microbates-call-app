<script lang="ts">
  import { untrack, type Snippet } from 'svelte';
  import { posicionarCard, type Posicao } from '../lib/posicao-card';
  import type { RoomStore } from '../lib/room.svelte';
  import Dialog from './Dialog.svelte';
  import Icon from './Icon.svelte';
  import ShareSettings from './ShareSettings.svelte';

  let { store, acoes, chamada, chatAberto = false, fixa = false, alvosMaiores = fixa }: {
    store: RoomStore; acoes?: Snippet; chamada?: Snippet; chatAberto?: boolean; fixa?: boolean; alvosMaiores?: boolean;
  } = $props();

  const margemInicial = 12;
  let shareOpen = $state(false);
  let area = $state<HTMLDivElement>();
  let card = $state<HTMLDivElement>();
  let posicao = $state<Posicao>();
  let preferida: Posicao | undefined;
  let arrasto = $state<{ id: number; deslocamento: Posicao }>();

  function mover(alvo?: Posicao, livre = false) {
    if (fixa || !area || !card) return;
    const limites = area.getBoundingClientRect();
    const caixa = card.getBoundingClientRect();
    if (!limites.width || !limites.height) return;
    // A posição manual pode cobrir nomes do palco, mas preserva o acesso aos outros controles.
    const seletor = alvo
      ? '[data-obstaculo-controles]:not([data-obstaculo-controles="automatico"])'
      : '[data-obstaculo-controles]';
    const obstaculos = livre ? [] : Array.from(
      area.parentElement?.querySelectorAll(seletor) ?? [],
      (el) => el.getBoundingClientRect(),
    ).filter((r) => r.width > 0 && r.height > 0);
    posicao = posicionarCard(alvo ?? {
      x: margemInicial, y: limites.height - caixa.height - margemInicial,
    }, limites, caixa, obstaculos);
  }

  $effect(() => {
    if (fixa || !area || !card) return;
    const observar = new ResizeObserver(() => { if (!arrasto) mover(preferida); });
    observar.observe(area);
    observar.observe(card);
    untrack(() => mover(preferida));
    return () => observar.disconnect();
  });

  $effect(() => {
    // O chat e o vídeo podem ocupar uma área recém-liberada sem alterar o card.
    const painel = chatAberto;
    const transmissao = store.sharers.length > 0;
    if (!fixa && (painel || transmissao || preferida) && area) {
      const id = requestAnimationFrame(() => { if (!arrasto) mover(preferida); });
      return () => cancelAnimationFrame(id);
    }
  });

  function comecar(evento: PointerEvent) {
    if (evento.button !== 0 || arrasto || !card) return;
    const rect = card.getBoundingClientRect();
    (evento.currentTarget as HTMLElement).setPointerCapture(evento.pointerId);
    arrasto = { id: evento.pointerId, deslocamento: { x: evento.clientX - rect.left, y: evento.clientY - rect.top } };
  }

  function arrastar(evento: PointerEvent) {
    if (!arrasto || arrasto.id !== evento.pointerId || !area) return;
    const rect = area.getBoundingClientRect();
    mover({
      x: evento.clientX - rect.left - arrasto.deslocamento.x,
      y: evento.clientY - rect.top - arrasto.deslocamento.y,
    }, true);
  }

  function soltar(evento: PointerEvent) {
    if (evento.pointerId !== arrasto?.id) return;
    arrasto = undefined;
    preferida = posicao;
    mover(preferida);
  }

  function aoTeclar(evento: KeyboardEvent) {
    if (evento.altKey || evento.ctrlKey || evento.metaKey) return;
    const passo = evento.shiftKey ? 56 : 16;
    const setas: Record<string, Posicao> = {
      ArrowLeft: { x: -passo, y: 0 }, ArrowRight: { x: passo, y: 0 },
      ArrowUp: { x: 0, y: -passo }, ArrowDown: { x: 0, y: passo },
    };
    if (evento.key === 'Home') {
      evento.preventDefault();
      preferida = undefined;
      mover();
      return;
    }
    const delta = setas[evento.key];
    if (!delta || !posicao) return;
    evento.preventDefault();
    preferida = { x: posicao.x + delta.x, y: posicao.y + delta.y };
    mover(preferida);
  }
</script>

<div class="area-controles" class:fixa class:alvosMaiores bind:this={area}>
  <div data-flip="barra" class="console" class:arrastando={!!arrasto} role="group" aria-label="Controles da chamada" bind:this={card}
    style:left={posicao ? `${posicao.x}px` : `${margemInicial}px`}
    style:top={posicao ? `${posicao.y}px` : undefined}
    style:bottom={posicao ? undefined : `${margemInicial}px`}>
    {#if !fixa}<button type="button" class="alca" aria-label="Mover controles da chamada"
      title="Arraste ou use as setas para mover. Home restaura a posição."
      onpointerdown={comecar} onpointermove={arrastar} onpointerup={soltar}
      onpointercancel={soltar} onlostpointercapture={soltar} onkeydown={aoTeclar}>
      <svg width="14" height="20" viewBox="0 0 14 20" fill="currentColor" aria-hidden="true">
        {#each [4, 10, 16] as y (y)}
          <circle cx="4" cy={y} r="1.5" /><circle cx="10" cy={y} r="1.5" />
        {/each}
      </svg>
    </button>{/if}
    {#if chamada}
      <div class="cabecalho" role="group" aria-label="Chamada">{@render chamada()}</div>
    {/if}
    <div class="miolo">
      <div class="audio" role="group" aria-label="Áudio">
        <button type="button" data-flip="mic" class="controle dispositivo" class:cortado={store.muted} aria-pressed={store.muted}
          aria-keyshortcuts="Control+Shift+M" aria-label="Mudo" title="Mudo (Ctrl+Shift+M)"
          onclick={() => store.toggleMute()}>
          <Icon name={store.muted ? 'mic-off' : 'mic'} size={22} />
        </button>
        <button type="button" data-flip="fone" class="controle dispositivo" class:cortado={store.deafened} aria-pressed={store.deafened}
          aria-keyshortcuts="Control+Shift+D" aria-label="Ensurdecer" title="Ensurdecer (Ctrl+Shift+D)"
          onclick={() => store.toggleDeafen()}>
          <Icon name={store.deafened ? 'headphones-off' : 'headphones'} size={22} />
        </button>
      </div>
      {#if store.backend.camera}
        <button type="button" data-flip="camera" class="controle dispositivo" class:ativo={store.cameraActive}
          aria-label="Câmera" aria-pressed={store.cameraActive} aria-busy={store.cameraBusy}
          title={store.cameraActive ? 'Desligar câmera' : 'Ligar câmera'}
          disabled={store.cameraBusy || store.busy || store.status !== 'connected' || store.trocando || !store.call}
          onclick={() => { if (store.call) void store.toggleCamera(store.call.id); }}>
          <Icon name={store.cameraActive ? 'camera' : 'camera-off'} size={22} />
        </button>
      {/if}
      {#if store.backend.kind !== 'web' && store.sharing}
        <button type="button" data-flip="share" class="controle compartilhar ativo" aria-label="Parar de compartilhar"
          title="Parar de compartilhar" onclick={() => store.stopShare()}>
          <Icon name="screen-off" size={22} />
          <span>Parar</span>
        </button>
      {:else if store.backend.kind !== 'web'}
        <button type="button" data-flip="share" class="controle compartilhar" aria-haspopup="dialog" aria-label="Compartilhar tela"
          title="Compartilhar tela" onclick={() => (shareOpen = true)}>
          <Icon name="screen" size={22} />
          <span>Compartilhar tela</span>
        </button>
      {/if}
    </div>
    {#if acoes}
      <div class="base">{@render acoes()}</div>
    {/if}
  </div>
</div>

<Dialog bind:open={shareOpen} id={fixa ? 'compartilhar-na-home' : 'compartilhar'} title="Compartilhar tela">
  <ShareSettings {store} onDone={() => (shareOpen = false)} />
</Dialog>

<style>
  .area-controles { position: absolute; inset: var(--topo-controles, 0) 0 0; z-index: 5; pointer-events: none; }

  .console {
    position: absolute;
    display: grid;
    gap: 0;
    width: 324px;
    max-width: calc(100% - 20px);
    padding: 3px 12px 5px;
    border-radius: 22px;
    background: linear-gradient(160deg, #ffffff0b, transparent 70%), var(--color-placa);
    border: 1px solid var(--color-trilho);
    box-shadow: 0 12px 28px rgb(0 0 0 / 0.38);
    pointer-events: auto;
  }
  .console.arrastando { user-select: none; }
  .fixa { position: static; }
  .fixa .console {
    position: static; display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between;
    gap: 6px 12px; width: 100%; max-width: 100%; padding: 6px 0 0;
    border: 0; border-top: 1px solid var(--color-trilho); border-radius: 0; background: transparent; box-shadow: none;
  }
  .fixa .base { border: 0; padding: 0; margin-left: auto; }
  .fixa .miolo { padding: 0; }
  .fixa .compartilhar { padding-inline: 10px; }

  .cabecalho, .base {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
  }
  .cabecalho { padding-bottom: 5px; border-bottom: 1px solid var(--color-trilho); }
  .miolo, .audio { display: flex; align-items: center; gap: 4px; }
  .miolo { padding: 6px 0 8px; }
  .base { border-top: 1px solid var(--color-trilho); padding-top: 3px; }

  .controle, .alca, .console :global(.controle-call) {
    display: flex;
    align-items: center;
    justify-content: center;
    min-width: 0;
    min-height: 36px;
    gap: 6px;
    padding: 0 9px;
    border: 0;
    border-radius: 7px;
    background: none;
    color: var(--color-nevoa);
    font-size: 12px;
    font-weight: 600;
    transition:
      background-color 160ms ease,
      color 160ms ease;
  }

  .controle:hover, .alca:hover, .console :global(.controle-call:hover) {
    background: var(--color-valvula-fundo);
  }

  .controle.cortado {
    color: var(--color-corte);
    background: var(--color-corte-fundo);
  }

  .controle.ativo {
    background: var(--color-valvula);
    color: var(--color-valvula-texto);
  }

  .alca { width: 58px; min-height: 19px; justify-self: center; cursor: grab; touch-action: none; }
  .alca svg { transform: rotate(90deg); }
  .arrastando .alca { cursor: grabbing; }
  .dispositivo { flex: none; width: 42px; height: 42px; padding: 0; }
  .compartilhar {
    flex: 1;
    min-height: 42px;
    padding-inline: 6px;
    border: 1px solid var(--color-trilho);
    border-radius: 999px;
    background: var(--color-casco);
    color: var(--color-giz);
  }
  .base :global(.controle-call.sair) { color: var(--color-corte); background: rgb(255 100 100 / 0.08); }
  .base :global(.controle-call.sair:hover) { background: var(--color-corte-fundo); }
  .cabecalho :global(.seletor) { min-width: 0; }
  .cabecalho :global(.seletor .controle-call) {
    max-width: 100%;
    padding-inline: 5px;
    font-size: 25px;
    font-weight: 750;
    color: var(--color-giz);
  }
  .cabecalho :global(.convidar) { flex: none; width: 38px; }
  .console :global(button svg) { flex: none; }
  .alvosMaiores .dispositivo { width: 44px; height: 44px; }
  .alvosMaiores .compartilhar, .alvosMaiores .console :global(.controle-call) { min-height: 44px; }
  .alvosMaiores .cabecalho :global(.convidar) { width: 44px; }
</style>
