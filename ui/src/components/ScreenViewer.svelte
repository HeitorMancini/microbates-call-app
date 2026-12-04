<script lang="ts">
  import { onDestroy, type Snippet } from 'svelte';
  import type { Backend, Participant, VideoSession, VideoStats, VideoStatus } from '../lib/types';
  import Icon from './Icon.svelte';

  let {
    backend,
    sharer,
    pequena,
    onalternar,
    onparar,
    oncontexto,
    ajuste,
  }: {
    backend: Backend;
    sharer: Participant;
    pequena: boolean;
    onalternar?: () => void;
    onparar?: () => void;
    oncontexto?: () => void;
    ajuste?: Snippet;
  } = $props();

  // Só o id: `sharer` é recriado a cada fala/mute e não pode religar o vídeo.
  const sharerId = $derived(sharer.id);

  let frame: HTMLElement | undefined = $state();
  let video: HTMLVideoElement | undefined = $state();
  let session = $state<VideoSession | null>(null);
  let status = $state<VideoStatus>('connecting');
  let message = $state('');
  let stats = $state<VideoStats | null>(null);
  let fullscreen = $state(false);
  let proporcao = $state(16 / 9);

  // Travada, a última imagem continua visível com um aviso por cima.
  const hasFrame = $derived(status === 'playing' || status === 'stalled');
  const resolution = $derived(stats ? `${stats.width}×${stats.height}` : '');
  const detail = $derived(stats ? `${stats.fps} fps · ${(stats.bitrateKbps / 1000).toFixed(1)} Mbps` : '');
  const mostraDados = $derived(!!stats && hasFrame && !pequena);

  function medirVideo() {
    if (video?.videoWidth && video.videoHeight) proporcao = video.videoWidth / video.videoHeight;
  }

  $effect(() => {
    const abertura = new AbortController();
    let opened: VideoSession | null = null;
    backend
      .openVideo(abertura.signal)
      .then((s) => {
        if (abertura.signal.aborted) s.close();
        else session = opened = s;
      })
      .catch((e: unknown) => {
        if (abertura.signal.aborted) return;
        status = 'error';
        message = typeof e === 'string' ? e : e instanceof Error ? e.message : 'Não foi possível abrir o vídeo.';
      });
    return () => {
      abertura.abort();
      session = null;
      opened?.close();
    };
  });

  // Troca de transmissão: liga o <video> à tela escolhida.
  $effect(() => {
    const id = sharerId;
    if (!session || !video) return;
    status = 'connecting';
    message = '';
    stats = null;
    proporcao = 16 / 9;
    let observando = true;
    const parar = session.watch(id, video, (u) => {
      if (!observando) return;
      status = u.status;
      message = u.message ?? '';
      if (u.stats) stats = u.stats;
    });
    return () => {
      observando = false;
      parar();
    };
  });

  onDestroy(() => {
    if (document.fullscreenElement && document.fullscreenElement === frame) void document.exitFullscreen();
  });

  async function toggleFullscreen() {
    if (!frame) return;
    try {
      if (document.fullscreenElement) await document.exitFullscreen();
      else await frame.requestFullscreen();
    } catch {
      // Sem permissão de tela cheia: continua no modo normal.
    }
  }

  function onKey(e: KeyboardEvent) {
    if (oncontexto && (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10'))) {
      e.preventDefault();
      oncontexto();
      return;
    }
    // Pequena (roda): sem tela cheia por teclado/duplo-clique, só "Ampliar tela".
    if (pequena) return;
    if (e.key === 'f' || e.key === 'F') {
      e.preventDefault();
      void toggleFullscreen();
    }
  }
</script>

<svelte:document onfullscreenchange={() => (fullscreen = !!document.fullscreenElement && document.fullscreenElement === frame)} />

<section class="visor" class:com-dados={mostraDados} aria-labelledby="visor-titulo"
  style:--proporcao={stats?.width && stats.height ? stats.width / stats.height : proporcao}>
  <h2 id="visor-titulo" class="sr-only">{sharer.isLocal ? 'Sua tela' : `Tela de ${sharer.name}`}</h2>
  <div class="quadro">

  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    class="moldura"
    class:cheia={fullscreen}
    class:pequena
    bind:this={frame}
    data-obstaculo-controles
    tabindex={pequena && !oncontexto ? -1 : 0}
    role="region"
    aria-label={pequena ? 'Transmissão de tela' : 'Transmissão de tela. Tecle F para tela cheia.'}
    onkeydown={onKey}
    oncontextmenu={(e) => {
      if (!oncontexto) return;
      e.preventDefault();
      oncontexto();
    }}
    ondblclick={pequena ? undefined : toggleFullscreen}
  >
    <video
      bind:this={video}
      class:visivel={hasFrame}
      data-testid="screen-video"
      onloadedmetadata={medirVideo}
      onresize={medirVideo}
      aria-hidden="true"
      autoplay
      muted
      playsinline
    ></video>
    {#if !hasFrame}
      <p class="espera" role="status">
        {#if message}
          {message}
        {:else if status === 'connecting'}
          Conectando ao vídeo…
        {:else}
          Aguardando a imagem…
        {/if}
      </p>
    {:else if status === 'stalled'}
      <p class="espera aviso" role="status">{message}</p>
    {/if}

    {#if onalternar && !fullscreen}
      <button type="button" class="botao icone alternar" onclick={onalternar}
        aria-label={pequena ? 'Ampliar tela' : 'Voltar à roda'}
        title={pequena ? 'Ampliar tela' : 'Voltar à roda'}>
        <Icon name={pequena ? 'expand' : 'roda'} size={18} />
      </button>
    {/if}
    {#if onparar}
      <button type="button" class="botao icone parar" onclick={onparar}
        aria-label="Parar de assistir" title="Parar de assistir">
        <Icon name="close" size={18} />
      </button>
    {/if}
    {#if !pequena}
      <div class="controles">
        <button
          type="button"
          class="botao icone"
          onclick={toggleFullscreen}
          aria-label={fullscreen ? 'Sair da tela cheia' : 'Tela cheia'}
          title={fullscreen ? 'Sair da tela cheia (F)' : 'Tela cheia (F)'}
        >
          <Icon name={fullscreen ? 'shrink' : 'expand'} size={20} />
        </button>
      </div>
    {/if}
    {@render ajuste?.()}
  </div>
  {#if mostraDados}
    <p class="resolucao">{resolution} · {detail}</p>
  {/if}
  </div>
</section>

<style>
  .visor {
    display: grid;
    place-items: center;
    container-type: size;
    min-height: 0;
    height: 100%;
  }

  .quadro {
    display: grid;
    width: min(100cqw, calc(100cqh * var(--proporcao)));
    max-width: 100%;
  }

  .com-dados .quadro {
    width: min(100cqw, calc(max(0px, 100cqh - 16px) * var(--proporcao)));
  }

  .moldura {
    position: relative;
    display: grid;
    place-items: center;
    min-height: 0;
    aspect-ratio: var(--proporcao);
    pointer-events: auto;
  }

  .moldura.cheia {
    aspect-ratio: auto;
    background: #000;
  }

  .parar {
    position: absolute;
    top: 6px;
    left: 6px;
    z-index: 2;
  }

  video {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: contain;
    opacity: 0;
    transition: opacity 240ms ease;
  }

  video.visivel {
    opacity: 1;
  }

  .espera {
    position: absolute;
    margin: 0;
    padding: 4px 8px;
    text-align: center;
    border-radius: 6px;
    background: rgb(15 26 30 / 0.85);
    color: var(--color-nevoa);
  }

  .moldura.pequena .espera {
    font-size: 0.8rem;
  }

  .aviso {
    padding: 0.4rem 0.9rem;
    border-radius: var(--radius-pill);
    background: rgb(15 26 30 / 0.85);
  }

  .controles {
    position: absolute;
    right: 0.75rem;
    bottom: 0.75rem;
    display: flex;
    align-items: center;
    gap: 0.5rem;
    opacity: 0.55;
    transition: opacity 160ms ease;
  }

  .alternar { position: absolute; top: 6px; right: 6px; }
  .pequena .alternar { width: 34px; min-height: 34px; }

  .moldura:hover .controles,
  .moldura:focus-within .controles {
    opacity: 1;
  }

  .resolucao {
    margin: 0;
    padding-top: 2px;
    color: var(--color-nevoa);
    font-size: 10px;
    line-height: 14px;
    font-variant-numeric: tabular-nums;
  }

  .icone {
    width: 44px;
    padding: 0;
    background: rgb(15 26 30 / 0.85);
  }
</style>
