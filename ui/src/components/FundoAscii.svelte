<script lang="ts">
  import { prepararCena, semente, type Desenhar } from '../lib/cenas/motor';
  import { TAMANHO_SALA, type Tamanho } from '../lib/janela';
  import { fundo } from '../lib/fundo.svelte';

  const CW = 6;
  const CH = 9;

  let { escuro = false, redimensionando = false, tamanho = null }: {
    escuro?: boolean; redimensionando?: boolean; tamanho?: Tamanho | null;
  } = $props();
  let moldura = $state<HTMLDivElement>();
  let canvas = $state<HTMLCanvasElement>();
  let controlarResize = $state<((ativo: boolean, alvo: Tamanho | null) => void) | null>(null);

  $effect(() => controlarResize?.(redimensionando, tamanho));

  $effect(() => {
    const abertura = fundo.ligado ? fundo.abertura : null;
    if (!canvas || !moldura || !abertura) return;
    const { cena, seed } = abertura;
    const el = canvas;
    const viewport = moldura;
    const ctx = el.getContext('2d');
    if (!ctx) return;
    const quieto = matchMedia('(prefers-reduced-motion: reduce)').matches;
    // A cena é gerada uma vez numa grade do tamanho da maior janela e a janela
    // só mostra o recorte central: ao crescer, revela mais cenário sem esticar.
    const cols = Math.ceil(Math.max(screen.width, TAMANHO_SALA.width) / CW);
    const rows = Math.ceil(Math.max(screen.height, TAMANHO_SALA.height) / CH);
    let visCols = 0;
    let visRows = 0;
    let desenhar: Desenhar | null = null;
    try {
      desenhar = prepararCena(cena, cols, rows, semente(seed));
    } catch (err) {
      console.error(`cenas.json, cena "${cena.nome}":`, err);
    }
    const glifos: string[] = new Array(cols * rows).fill('');
    const cores: string[] = new Array(cols * rows).fill('');
    // Última célula desenhada na tela (visível): só redesenha o que mudou.
    let desenhados: string[] = [];
    // Cada par glifo+cor vira um bitmap pequeno uma vez; o quadro só faz drawImage.
    // Cache não reativo, local ao efeito.
    // eslint-disable-next-line svelte/prefer-svelte-reactivity
    const atlas = new Map<string, HTMLCanvasElement>();
    let t = 0;
    let automatico = false;
    let pendente = false;
    let esperaResize: ReturnType<typeof setTimeout> | undefined;

    function bitmap(ch: string, cor: string): HTMLCanvasElement {
      const chave = ch + cor;
      let b = atlas.get(chave);
      if (!b) {
        b = document.createElement('canvas');
        b.width = CW;
        b.height = CH;
        const c = b.getContext('2d')!;
        c.font = `${CH * 1.05}px ui-monospace, Consolas, monospace`;
        c.textBaseline = 'top';
        c.fillStyle = cor;
        c.fillText(ch, 0, 0);
        atlas.set(chave, b);
      }
      return b;
    }

    function quadro() {
      if (!desenhar || !ctx) return;
      glifos.fill('');
      desenhar((x, y, ch, cor) => {
        if (x < 0 || y < 0 || x >= cols || y >= rows) return;
        const i = y * cols + x;
        glifos[i] = ch;
        cores[i] = cor;
      }, t);
      const x0 = Math.floor((cols - visCols) / 2);
      const y0 = Math.floor((rows - visRows) / 2);
      const esquerda = (el.width - cols * CW) / 2 + x0 * CW;
      const topo = (el.height - rows * CH) / 2 + y0 * CH;
      for (let vy = 0; vy < visRows; vy++) {
        for (let vx = 0; vx < visCols; vx++) {
          const i = (y0 + vy) * cols + x0 + vx;
          const ch = glifos[i];
          const chave = !ch || ch === ' ' ? '' : ch + cores[i];
          const k = vy * visCols + vx;
          if (desenhados[k] === chave) continue;
          desenhados[k] = chave;
          const x = Math.floor(esquerda + vx * CW);
          const y = Math.floor(topo + vy * CH);
          ctx.clearRect(x, y, CW, CH);
          if (chave) ctx.drawImage(bitmap(ch, cores[i]), x, y);
        }
      }
    }

    function medir(alvo?: Tamanho) {
      const { width, height } = viewport.getBoundingClientRect();
      const novaLargura = Math.max(1, Math.round(width), alvo?.width ?? 0);
      const novaAltura = Math.max(1, Math.round(height), alvo?.height ?? 0);
      if (el.width === novaLargura && el.height === novaAltura && desenhados.length) return;
      // Resolução 1:1 (sem escala por dpr): o fundo é decorativo e o custo de
      // pintar em tela cheia/maximizada era o que travava o app.
      el.width = novaLargura;
      el.height = novaAltura;
      visCols = Math.min(cols, Math.ceil(novaLargura / CW) + 2);
      visRows = Math.min(rows, Math.ceil(novaAltura / CH) + 2);
      desenhados = new Array(visCols * visRows).fill('\0');
      quadro();
    }
    function consolidar() {
      clearTimeout(esperaResize);
      pendente = false;
      medir();
    }

    controlarResize = (ativo, alvo) => {
      const anterior = automatico;
      automatico = ativo;
      if (ativo) {
        clearTimeout(esperaResize);
        if (alvo) medir(alvo);
      }
      else if (anterior) consolidar();
    };
    const ro = new ResizeObserver((entradas) => {
      const medida = entradas?.[0]?.contentRect;
      if (medida && Math.round(medida.width) === el.width && Math.round(medida.height) === el.height) return;
      pendente = true;
      clearTimeout(esperaResize);
      if (!automatico) esperaResize = setTimeout(consolidar, 120);
    });
    ro.observe(viewport);
    medir();

    const timer = quieto
      ? undefined
      : setInterval(() => {
          if (document.hidden || automatico || pendente) return;
          t++;
          quadro();
        }, 125);

    return () => {
      ro.disconnect();
      clearInterval(timer);
      clearTimeout(esperaResize);
      controlarResize = null;
    };
  });
</script>

<div class="fundo-ascii" bind:this={moldura} aria-hidden="true">
  {#if fundo.ligado && fundo.abertura}
    <canvas bind:this={canvas}></canvas>
  {/if}
  <div class="veu" class:escuro></div>
</div>

<style>
  .fundo-ascii {
    position: fixed;
    inset: 0;
    z-index: 0;
    background: var(--color-breu);
    overflow: hidden;
  }

  .veu {
    position: absolute;
    inset: 0;
    /* Mesmo efeito do .fosco da tela de login. */
    opacity: 0;
    backdrop-filter: blur(1.5px);
    transition: opacity 380ms ease;
  }

  .veu.escuro {
    opacity: 1;
  }

  canvas {
    position: absolute;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
    max-width: none;
    background: #060608;
  }
</style>
