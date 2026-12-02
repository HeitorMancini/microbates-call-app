import { render } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import * as motor from '../lib/cenas/motor';
import { fundo } from '../lib/fundo.svelte';
import FundoAscii from './FundoAscii.svelte';

let notificar: () => void;
let largura = 400;
let altura = 700;
const limpar = vi.fn();
const desconectar = vi.fn();

beforeEach(() => {
  vi.useFakeTimers();
  largura = 400;
  altura = 700;
  limpar.mockClear();
  desconectar.mockClear();
  fundo.ligado = true;
  vi.stubGlobal('ResizeObserver', class {
    constructor(callback: () => void) { notificar = callback; }
    observe() {}
    disconnect() { desconectar(); }
  });
  vi.spyOn(HTMLDivElement.prototype, 'getBoundingClientRect').mockImplementation(() => new DOMRect(0, 0, largura, altura));
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({
    clearRect: limpar, drawImage: vi.fn(), fillText: vi.fn(),
  } as unknown as CanvasRenderingContext2D);
});
afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks(); });

it('consolida resize manual sem apagar bitmap ou reiniciar cena e limpa timers ao desmontar', async () => {
  const cena = vi.spyOn(motor, 'prepararCena');
  const h = render(FundoAscii);
  await tick();
  const canvas = h.container.querySelector('canvas')!;
  const definirLargura = vi.spyOn(canvas, 'width', 'set');
  limpar.mockClear();
  largura = 960;
  altura = 620;
  for (let i = 0; i < 30; i++) notificar();
  await vi.advanceTimersByTimeAsync(119);
  expect(definirLargura).not.toHaveBeenCalled();
  expect(limpar).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(1);
  expect(definirLargura).toHaveBeenCalledTimes(1);
  expect(canvas.width).toBe(960);
  expect(canvas.height).toBe(620);
  expect(cena).toHaveBeenCalledTimes(1);
  h.unmount();
  expect(desconectar).toHaveBeenCalledTimes(1);
  expect(vi.getTimerCount()).toBe(0);
});

it('flush automático aplica a última medida ao terminar sem trocar seed ou cena', async () => {
  const cena = vi.spyOn(motor, 'prepararCena');
  const abertura = fundo.abertura;
  const h = render(FundoAscii, { redimensionando: false });
  await tick();
  const canvas = h.container.querySelector('canvas')!;
  await h.rerender({ redimensionando: true, tamanho: { width: 960, height: 620 } });
  expect(canvas.width).toBe(960);
  expect(canvas.height).toBe(700);
  largura = 800;
  notificar();
  await vi.advanceTimersByTimeAsync(500);
  expect(canvas.width).toBe(960);
  await h.rerender({ redimensionando: false });
  expect(canvas.width).toBe(800);
  expect(cena).toHaveBeenCalledTimes(1);
  expect(fundo.abertura).toBe(abertura);
  h.unmount();
});

it('movimento reduzido mantém decoração estática depois do resize', async () => {
  vi.stubGlobal('matchMedia', () => ({ matches: true }));
  const h = render(FundoAscii);
  await tick();
  largura = 800;
  notificar();
  await vi.advanceTimersByTimeAsync(120);
  limpar.mockClear();
  await vi.advanceTimersByTimeAsync(500);
  expect(limpar).not.toHaveBeenCalled();
  h.unmount();
});
