// Janela sem a barra nativa: controles próprios, arrastar e a transição de
// tamanho entre o card de entrada e a tela da chamada. Fora do Tauri, nada faz.
import { isTauri } from '@tauri-apps/api/core';
import type { ModoInterface } from './preferencias-interface.svelte';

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
  minimo?: Tamanho | null;
  redimensionavel: boolean;
}

export function configuracaoHome(modo: ModoInterface): { alvo: Tamanho; opcoes: OpcoesJanela } {
  return modo === 'compacta'
    ? { alvo: TAMANHO_HOME_COMPACTA, opcoes: { duracao: 420, minimo: null, redimensionavel: false } }
    : { alvo: TAMANHO_HOME, opcoes: { duracao: 420, minimo: MINIMO_SALA, redimensionavel: true } };
}

const ativa = isTauri();
const OBSOLETO = Symbol('pedido obsoleto');

async function atual() {
  const { getCurrentWindow } = await import('@tauri-apps/api/window');
  return getCurrentWindow();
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
      await tentar(async () => (await atual()).toggleMaximize());
    }
  });
  return fila;
};
export const fechar = () => tentar(async () => (await atual()).close());

const INTERATIVO = 'input, button, select, textarea, a, [role="button"], [data-sem-arrasto]';

/** Ação Svelte: arrastar a janela por áreas vazias do elemento. */
export function arrastavel(no: HTMLElement, opcoes: { maximizarComDuploClique?: boolean } = {}) {
  const baixo = (e: MouseEvent) => {
    if (e.button !== 0 || (e.target as Element).closest(INTERATIVO)) return;
    if (e.detail === 2 && opcoes.maximizarComDuploClique) void alternarMaximizar();
    else void tentar(async () => (await atual()).startDragging());
  };
  no.addEventListener('mousedown', baixo);
  return {
    update: (novas: typeof opcoes) => { opcoes = novas; },
    destroy: () => no.removeEventListener('mousedown', baixo),
  };
}

const suave = (t: number) => 1 - (1 - t) ** 4;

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
    if (numero !== pedido) return;
    const passo = async <T>(acao: () => Promise<T>): Promise<T> => {
      if (numero !== pedido) throw OBSOLETO;
      const valor = await acao();
      if (numero !== pedido) throw OBSOLETO;
      return valor;
    };
    await tentar(async () => {
    const { LogicalPosition, LogicalSize } = await import('@tauri-apps/api/dpi');
    const { currentMonitor } = await import('@tauri-apps/api/window');
    const w = await passo(atual);
    if (await passo(() => w.isMaximized())) await passo(() => w.unmaximize());
    await passo(() => w.setMinSize(null));
    await passo(() => w.setResizable(true));

    const fator = await passo(() => w.scaleFactor());
    const pos = (await passo(() => w.outerPosition())).toLogical(fator);
    const ini = (await passo(() => w.innerSize())).toLogical(fator);
    const monitor = await passo(currentMonitor);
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

    const aplicar = async (width: number, height: number) => {
      width = Math.round(area ? Math.min(width, area.w) : width);
      height = Math.round(area ? Math.min(height, area.h) : height);
      let x = cx - width / 2;
      let y = cy - height / 2;
      if (area) {
        x = Math.min(Math.max(x, area.x), area.x + area.w - width);
        y = Math.min(Math.max(y, area.y), area.y + area.h - height);
      }
      await passo(() => w.setSize(new LogicalSize(width, height)));
      await passo(() => w.setPosition(new LogicalPosition(Math.round(x), Math.round(y))));
    };

    const duracao = matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : (opcoes.duracao ?? 460);
    const t0 = performance.now();
    for (;;) {
      const t = duracao ? Math.min(1, (performance.now() - t0) / duracao) : 1;
      const e = suave(t);
      await aplicar(ini.width + (fim.width - ini.width) * e, ini.height + (fim.height - ini.height) * e);
      if (t >= 1) break;
      await passo(() => new Promise<void>((resolve) => requestAnimationFrame(() => resolve())));
    }

    if (opcoes.minimo) {
      await passo(() => w.setMinSize(new LogicalSize(
        area ? Math.min(opcoes.minimo!.width, area.w) : opcoes.minimo!.width,
        area ? Math.min(opcoes.minimo!.height, area.h) : opcoes.minimo!.height,
      )));
    }
    await passo(() => w.setResizable(opcoes.redimensionavel));
    });
  };
  fila = fila.then(executar);
  return fila;
}
