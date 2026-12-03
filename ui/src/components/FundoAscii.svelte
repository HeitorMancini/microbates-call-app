<script lang="ts">
  import { prepararCena, semente, type Desenhar } from '../lib/cenas/motor';
  import { acompanharMovimento, TAMANHO_SALA } from '../lib/janela';
  import { fundo } from '../lib/fundo.svelte';

  const CW = 6;
  const CH = 9;
  const FOLGA = 192;

  let { escuro = false, suave = false, redimensionando = false }: {
    escuro?: boolean; suave?: boolean; redimensionando?: boolean;
  } = $props();
  let moldura = $state<HTMLDivElement>();
  let canvas = $state<HTMLCanvasElement>();

  function circular(valor: number, limite: number) {
    return ((valor % limite) + limite) % limite;
  }

  $effect(() => {
    const abertura = fundo.ligado ? fundo.abertura : null;
    if (!canvas || !moldura || !abertura) return;
    const { cena, seed } = abertura;
    const el = canvas;
    const viewport = moldura;
    const contexto = el.getContext('2d');
    if (!contexto) return;
    const ctx = contexto;
    const quieto = matchMedia('(prefers-reduced-motion: reduce)').matches;
    const larguraBase = Math.max(screen.width, TAMANHO_SALA.width) + FOLGA * 2;
    const alturaBase = Math.max(screen.height, TAMANHO_SALA.height) + FOLGA * 2;
    const cols = Math.ceil(larguraBase / CW);
    const rows = Math.ceil(alturaBase / CH);
    let desenhar: Desenhar;
    try {
      desenhar = prepararCena(cena, cols, rows, semente(seed));
    } catch (err) {
      console.error(`cenas.json, cena "${cena.nome}":`, err);
      return;
    }

    const glifos: string[] = new Array(cols * rows);
    const cores: string[] = new Array(cols * rows);
    // Cada par glifo+cor vira um bitmap pequeno uma vez.
    // eslint-disable-next-line svelte/prefer-svelte-reactivity
    const atlas = new Map<string, HTMLCanvasElement>();
    let pintados: string[] = [];
    let t = 0;
    let frame: number | undefined;
    let origemX = 0;
    let origemY = 0;
    let colunas = 0;
    let linhas = 0;
    let { width, height } = viewport.getBoundingClientRect();
    let recorteX = (cols * CW - width) / 2;
    let recorteY = (rows * CH - height) / 2;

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
      glifos.fill('');
      desenhar((x, y, ch, cor) => {
        if (x < 0 || y < 0 || x >= cols || y >= rows) return;
        const i = y * cols + x;
        glifos[i] = ch;
        cores[i] = cor;
      }, t);
      for (let y = 0; y < linhas; y++) {
        const linha = circular(origemY + y, rows) * cols;
        let xCena = circular(origemX, cols);
        for (let x = 0; x < colunas; x++) {
          const i = linha + xCena;
          if (++xCena === cols) xCena = 0;
          const ch = glifos[i];
          const chave = !ch || ch === ' ' ? '' : ch + cores[i];
          const k = y * colunas + x;
          if (pintados[k] === chave) continue;
          if (pintados[k]) ctx.clearRect(x * CW, y * CH, CW, CH);
          pintados[k] = chave;
          if (chave) ctx.drawImage(bitmap(ch, cores[i]), x * CW, y * CH);
        }
      }
    }

    function ajustar() {
      frame = undefined;
      const x = Math.round(recorteX);
      const y = Math.round(recorteY);
      const margemX = Math.ceil(FOLGA / CW);
      const margemY = Math.ceil(FOLGA / CH);
      const novasColunas = !colunas || width > colunas * CW
        ? Math.max(cols, Math.ceil(width / CW) + 2 * margemX)
        : colunas;
      const novasLinhas = !linhas || height > linhas * CH
        ? Math.max(rows, Math.ceil(height / CH) + 2 * margemY)
        : linhas;
      const foraX = x < origemX * CW || x + width > (origemX + colunas) * CW;
      const foraY = y < origemY * CH || y + height > (origemY + linhas) * CH;

      // Só reposiciona a superfície quando o recorte chega ao limite. As
      // células continuam nas mesmas coordenadas da cena, inclusive ao crescer.
      if (foraX) origemX = Math.floor((x + (width - novasColunas * CW) / 2) / CW);
      if (foraY) origemY = Math.floor((y + (height - novasLinhas * CH) / 2) / CH);
      if (foraX || foraY || novasColunas !== colunas || novasLinhas !== linhas) {
        colunas = novasColunas;
        linhas = novasLinhas;
        if (el.width !== colunas * CW) el.width = colunas * CW;
        if (el.height !== linhas * CH) el.height = linhas * CH;
        ctx.clearRect(0, 0, el.width, el.height);
        pintados = [];
        quadro();
      }
      el.style.transform = `translate(${origemX * CW - x}px, ${origemY * CH - y}px)`;
    }

    function agendar() {
      frame ??= requestAnimationFrame(ajustar);
    }

    const pararMovimento = acompanharMovimento((dx, dy) => {
      recorteX += dx;
      recorteY += dy;
      agendar();
    });
    const ro = new ResizeObserver(([entrada]) => {
      ({ width, height } = entrada?.contentRect ?? viewport.getBoundingClientRect());
      agendar();
    });
    ro.observe(viewport);
    ajustar();

    const timer = quieto
      ? undefined
      : setInterval(() => {
          if (document.hidden || redimensionando || frame !== undefined) return;
          t++;
          quadro();
        }, 125);

    return () => {
      pararMovimento?.();
      ro.disconnect();
      clearInterval(timer);
      if (frame !== undefined) cancelAnimationFrame(frame);
    };
  });
</script>

<div class="fundo-ascii" bind:this={moldura} aria-hidden="true">
  <div class="camada-fundo" class:suave>
    {#if fundo.ligado && fundo.abertura}
      <canvas bind:this={canvas}></canvas>
    {/if}
    <div class="veu" class:escuro={escuro || suave}></div>
  </div>
</div>

<style>
  .fundo-ascii, .camada-fundo, .veu {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }

  .fundo-ascii {
    position: fixed;
    z-index: 0;
    background: var(--color-breu);
    overflow: hidden;
  }

  .camada-fundo, .veu {
    transition: opacity 380ms ease;
  }

  .camada-fundo.suave { opacity: 0.42; }

  .veu {
    opacity: 0;
    backdrop-filter: blur(1.5px);
  }

  .veu.escuro { opacity: 1; }

  canvas {
    position: absolute;
    top: 0;
    left: 0;
    max-width: none;
    background: #060608;
  }

  @media (prefers-reduced-motion: reduce) {
    .camada-fundo, .veu { transition: none; }
  }
</style>
