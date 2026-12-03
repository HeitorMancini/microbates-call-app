// Janela sem a barra nativa: controles próprios, arrastar e a transição de
// tamanho entre o card de entrada e a tela da chamada. Fora do Tauri, nada faz.
import { invoke, isTauri } from '@tauri-apps/api/core';
import type { ModoInterface } from './preferencias-interface.svelte';
import { estadoTransicao } from './transicao-janela.svelte';

export interface Tamanho {
  width: number;
  height: number;
}

export const TAMANHO_ENTRADA: Tamanho = { width: 400, height: 700 };
export const TAMANHO_SALA: Tamanho = { width: 1100, height: 720 };
export const TAMANHO_HOME: Tamanho = { width: 960, height: 620 };
export const TAMANHO_HOME_COMPACTA: Tamanho = { width: 400, height: 700 };
export const MINIMO_SALA: Tamanho = { width: 720, height: 520 };

export interface OpcoesJanela {
  duracao?: number;
  curva?: 'suave';
  minimo?: Tamanho | null;
  redimensionavel: boolean;
}

export const TRANSICAO_INTERFACE = { duracao: 380, curva: 'suave' } as const;

export function configuracaoHome(modo: ModoInterface): { alvo: Tamanho; opcoes: OpcoesJanela } {
  return modo === 'compacta'
    ? { alvo: TAMANHO_HOME_COMPACTA, opcoes: { duracao: 280, minimo: null, redimensionavel: false } }
    : { alvo: TAMANHO_HOME, opcoes: { duracao: 280, minimo: MINIMO_SALA, redimensionavel: true } };
}

const ativa = isTauri();
const OBSOLETO = Symbol('pedido obsoleto');

async function atual() {
  const { getCurrentWindow } = await import('@tauri-apps/api/window');
  return getCurrentWindow();
}

/** Deslocamento relativo em pixels CSS, sem consultas por quadro durante o arraste. */
export function acompanharMovimento(aoMover: (dx: number, dy: number) => void) {
  if (!ativa) return;
  let ativo = true;
  const cancelar: Array<() => void> = [];
  void tentar(async () => {
    const janela = await atual();
    if (!ativo) return;
    let fator = devicePixelRatio || 1;
    let anterior: { x: number; y: number } | null = null;
    const guardar = (parar: () => void) => {
      if (ativo) cancelar.push(parar);
      else parar();
    };
    const observarEscala = janela.onScaleChanged(({ payload }) => {
      fator = payload.scaleFactor;
    }).then(guardar);
    const observarPosicao = janela.onMoved(({ payload: posicao }) => {
      if (!ativo) return;
      if (anterior) aoMover((posicao.x - anterior.x) / fator, (posicao.y - anterior.y) / fator);
      anterior = posicao;
    }).then(guardar);
    await Promise.all([observarEscala, observarPosicao]);
    if (ativo && !anterior) {
      const posicao = await janela.outerPosition();
      anterior ??= posicao;
    }
  });
  return () => {
    ativo = false;
    cancelar.forEach((parar) => parar());
  };
}

async function tentar(acao: () => Promise<unknown>) {
  if (!ativa) return;
  try {
    await acao();
  } catch (err) {
    if (err !== OBSOLETO) console.error('janela:', err);
  }
}

export const minimizar = () => tentar(async () => (await atual()).minimize());
export const alternarMaximizar = () => {
  const numero = pedido;
  fila = fila.then(async () => {
    if (numero === pedido && permiteMaximizar) {
      await tentar(async () => {
        const w = await atual();
        if (numero !== pedido) return;
        estadoTransicao.ativa = true;
        try {
          await w.toggleMaximize();
          if (!matchMedia('(prefers-reduced-motion: reduce)').matches && !document.hidden) {
            await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
          }
        } finally {
          estadoTransicao.ativa = false;
        }
      });
    }
  });
  return fila;
};
export const fechar = () => tentar(async () => (await atual()).close());

const INTERATIVO = 'input, button, select, textarea, a, [role="button"], [data-sem-arrasto]';

/** Ação Svelte: arrastar a janela por áreas vazias do elemento. */
export function arrastavel(no: HTMLElement, opcoes: { maximizarComDuploClique?: boolean; onmaximizar?: () => void } = {}) {
  const baixo = (e: MouseEvent) => {
    if (e.button !== 0 || (e.target as Element).closest(INTERATIVO)) return;
    if (e.detail === 2 && opcoes.maximizarComDuploClique) void (opcoes.onmaximizar ?? alternarMaximizar)();
    else void tentar(async () => (await atual()).startDragging());
  };
  no.addEventListener('mousedown', baixo);
  return {
    update: (novas: typeof opcoes) => { opcoes = novas; },
    destroy: () => no.removeEventListener('mousedown', baixo),
  };
}

const desacelerar = (t: number) => 1 - (1 - t) ** 4;
const acelerarEDesacelerar = (t: number) => t * t * (3 - 2 * t);

/**
 * Leva a janela ao tamanho `alvo`, mantendo o mesmo centro (dentro do monitor).
 * Anima quadro a quadro; com movimento reduzido, troca direto.
 */
let pedido = 0;
let fila = Promise.resolve();
let permiteMaximizar = false;

export function animarPara(alvo: Tamanho, opcoes: OpcoesJanela): Promise<void> {
  const numero = ++pedido;
  permiteMaximizar = opcoes.redimensionavel;
  const executar = async () => {
    if (numero !== pedido || !ativa) return;
    const passo = async <T>(acao: () => Promise<T>): Promise<T> => {
      if (numero !== pedido) throw OBSOLETO;
      const valor = await acao();
      if (numero !== pedido) throw OBSOLETO;
      return valor;
    };
    estadoTransicao.ativa = true;
    try {
    await tentar(async () => {
    const { LogicalSize } = await import('@tauri-apps/api/dpi');
    const { currentMonitor } = await import('@tauri-apps/api/window');
    const w = await passo(atual);
    if (await passo(() => w.isMaximized())) await passo(() => w.unmaximize());
    await passo(() => Promise.all([w.setMinSize(null), w.setResizable(true)]));

    const [fator, posicao, tamanho, monitor] = await passo(() => Promise.all([
      w.scaleFactor(), w.outerPosition(), w.innerSize(), currentMonitor(),
    ]));
    const pos = posicao.toLogical(fator);
    const ini = tamanho.toLogical(fator);
    const area = monitor
      ? {
          x: Math.ceil(monitor.workArea.position.x / fator),
          y: Math.ceil(monitor.workArea.position.y / fator),
          w: Math.floor((monitor.workArea.position.x + monitor.workArea.size.width) / fator) - Math.ceil(monitor.workArea.position.x / fator),
          h: Math.floor((monitor.workArea.position.y + monitor.workArea.size.height) / fator) - Math.ceil(monitor.workArea.position.y / fator),
        }
      : null;
    const fim = area
      ? { width: Math.min(alvo.width, area.w), height: Math.min(alvo.height, area.h) }
      : alvo;
    const cx = pos.x + ini.width / 2;
    const cy = pos.y + ini.height / 2;

    const limites = (width: number, height: number) => {
      width = Math.round(area ? Math.min(width, area.w) : width);
      height = Math.round(area ? Math.min(height, area.h) : height);
      let x = cx - width / 2;
      let y = cy - height / 2;
      if (area) {
        x = Math.min(Math.max(x, area.x), area.x + area.w - width);
        y = Math.min(Math.max(y, area.y), area.y + area.h - height);
      }
      return { x: Math.round(x), y: Math.round(y), width, height };
    };

    const mudaTamanho = Math.round(ini.width) !== fim.width || Math.round(ini.height) !== fim.height;
    const reduzirMovimento = matchMedia('(prefers-reduced-motion: reduce)').matches;
    const duracao = mudaTamanho && !reduzirMovimento ? (opcoes.duracao ?? 280) : 0;
    const interpolar = opcoes.curva === 'suave' ? acelerarEDesacelerar : desacelerar;
    const t0 = performance.now();
    await new Promise<void>((resolve, reject) => {
      let pendente: ReturnType<typeof limites> | null = null;
      let emVoo = false;
      let terminou = false;
      let concluido = false;
      let raf: number | undefined;
      const finalizar = (erro?: unknown) => {
        if (concluido) return;
        concluido = true;
        if (raf !== undefined) cancelAnimationFrame(raf);
        if (erro !== undefined) reject(erro);
        else resolve();
      };
      const enviar = () => {
        if (emVoo || concluido) return;
        if (numero !== pedido) { finalizar(OBSOLETO); return; }
        const bounds = pendente;
        if (!bounds) { if (terminou) finalizar(); return; }
        pendente = null;
        emVoo = true;
        void invoke<void>('set_window_bounds', { bounds }).then(() => {
          emVoo = false;
          enviar();
        }, (erro) => {
          emVoo = false;
          finalizar(erro);
        });
      };
      const amostrar = (agora: number) => {
        if (numero !== pedido) {
          pendente = null;
          terminou = true;
          if (!emVoo) finalizar(OBSOLETO);
          return;
        }
        const t = duracao ? Math.min(1, Math.max(0, (agora - t0) / duracao)) : 1;
        const e = interpolar(t);
        pendente = limites(ini.width + (fim.width - ini.width) * e, ini.height + (fim.height - ini.height) * e);
        terminou = t >= 1;
        if (!terminou) raf = requestAnimationFrame(amostrar);
        enviar();
      };
      if (duracao) raf = requestAnimationFrame(amostrar);
      else amostrar(t0);
    });

    if (opcoes.minimo) {
      await passo(() => w.setMinSize(new LogicalSize(
        area ? Math.min(opcoes.minimo!.width, area.w) : opcoes.minimo!.width,
        area ? Math.min(opcoes.minimo!.height, area.h) : opcoes.minimo!.height,
      )));
    }
    await passo(() => w.setResizable(opcoes.redimensionavel));
    });
    } finally {
      if (numero === pedido) {
        estadoTransicao.ativa = false;
      }
    }
  };
  fila = fila.then(executar);
  return fila;
}
