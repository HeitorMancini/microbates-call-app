import { render } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import * as motor from '../lib/cenas/motor';
import { fundo } from '../lib/fundo.svelte';
import * as janela from '../lib/janela';
import FundoAscii from './FundoAscii.svelte';

let notificar: () => void;
let mover: (dx: number, dy: number) => void;
let largura = 400;
let altura = 700;
const limpar = vi.fn();
const desconectar = vi.fn();
const pararMovimento = vi.fn();

beforeEach(() => {
  vi.useFakeTimers();
  largura = 400;
  altura = 700;
  limpar.mockClear();
  desconectar.mockClear();
  pararMovimento.mockClear();
  fundo.ligado = true;
  vi.spyOn(janela, 'acompanharMovimento').mockImplementation((callback) => {
    mover = callback;
    return pararMovimento;
  });
  vi.stubGlobal('ResizeObserver', class {
    constructor(callback: ResizeObserverCallback) {
      notificar = () => callback(
        [{ contentRect: new DOMRect(0, 0, largura, altura) } as ResizeObserverEntry],
        this,
      );
    }
    observe() {}
    unobserve() {}
    disconnect() { desconectar(); }
  });
  vi.spyOn(HTMLDivElement.prototype, 'getBoundingClientRect').mockImplementation(() => new DOMRect(0, 0, largura, altura));
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({
    clearRect: limpar, drawImage: vi.fn(), fillText: vi.fn(),
  } as unknown as CanvasRenderingContext2D);
});
afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks(); });

it('ajusta o recorte no próximo quadro ao puxar a borda esquerda ou superior', async () => {
  const cena = vi.spyOn(motor, 'prepararCena');
  const h = render(FundoAscii);
  await tick();
  const canvas = h.container.querySelector('canvas')!;
  const definirLargura = vi.spyOn(canvas, 'width', 'set');
  const definirAltura = vi.spyOn(canvas, 'height', 'set');
  const transform = () => canvas.style.transform.match(/-?\d+/g)!.map(Number);
  const [x, y] = transform();
  limpar.mockClear();
  largura += 150;
  altura += 100;
  mover(-150, -100);
  for (let i = 0; i < 30; i++) notificar();
  expect(transform()).toEqual([x, y]);
  vi.advanceTimersToNextFrame();
  expect(transform()).toEqual([x + 150, y + 100]);

  // Crescer pela direita ou por baixo apenas revela mais da mesma superfície.
  largura += 150;
  altura += 100;
  notificar();
  vi.advanceTimersToNextFrame();
  expect(transform()).toEqual([x + 150, y + 100]);
  expect(definirLargura).not.toHaveBeenCalled();
  expect(definirAltura).not.toHaveBeenCalled();
  expect(limpar).not.toHaveBeenCalled();
  expect(cena).toHaveBeenCalledTimes(1);
  notificar();
  h.unmount();
  expect(desconectar).toHaveBeenCalledTimes(1);
  expect(pararMovimento).toHaveBeenCalledTimes(1);
  expect(vi.getTimerCount()).toBe(0);
});

it('expande a superfície durante uma transição que ultrapassa o tamanho inicial', async () => {
  const cena = vi.spyOn(motor, 'prepararCena');
  const abertura = fundo.abertura;
  const h = render(FundoAscii, { redimensionando: true });
  await tick();
  const canvas = h.container.querySelector('canvas')!;
  largura = canvas.width + 250;
  altura = canvas.height + 200;
  notificar();
  vi.advanceTimersToNextFrame();
  expect(canvas.width).toBeGreaterThan(largura);
  expect(canvas.height).toBeGreaterThan(altura);
  expect(cena).toHaveBeenCalledTimes(1);
  expect(fundo.abertura).toBe(abertura);
  h.unmount();
});

it('movimento reduzido só desativa a paralaxe: o recorte e a animação continuam', async () => {
  const preferencia = { matches: true };
  vi.spyOn(window, 'matchMedia').mockReturnValue(preferencia as MediaQueryList);
  const desenhar = vi.fn();
  vi.spyOn(motor, 'prepararCena').mockReturnValue(desenhar);
  const { container, unmount } = render(FundoAscii);
  await tick();
  const canvas = container.querySelector('canvas')!;
  const transform = canvas.style.transform;
  mover(50, 25);
  vi.advanceTimersToNextFrame();
  expect(canvas.style.transform).toBe(transform);

  largura = canvas.width + 250;
  notificar();
  vi.advanceTimersToNextFrame();
  expect(canvas.width).toBeGreaterThan(largura);
  await vi.advanceTimersByTimeAsync(125);
  expect(desenhar).toHaveBeenLastCalledWith(expect.any(Function), 1);

  const antes = canvas.style.transform;
  preferencia.matches = false;
  mover(50, 0);
  vi.advanceTimersToNextFrame();
  expect(canvas.style.transform).not.toBe(antes);
  unmount();
});
