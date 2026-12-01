import { beforeEach, describe, expect, it, vi } from 'vitest';

const nativo = vi.hoisted(() => ({
  ativo: true,
  janela: {} as Record<string, ReturnType<typeof vi.fn>>,
  monitor: { workArea: { position: { x: 0, y: 0 }, size: { width: 1920, height: 1200 } } },
}));
vi.mock('@tauri-apps/api/core', () => ({ isTauri: () => nativo.ativo }));
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => nativo.janela,
  currentMonitor: async () => nativo.monitor,
}));

beforeEach(() => {
  vi.resetModules();
  nativo.ativo = true;
  nativo.monitor = { workArea: { position: { x: 0, y: 0 }, size: { width: 1920, height: 1200 } } };
  nativo.janela = {
    isMaximized: vi.fn(async () => false),
    unmaximize: vi.fn(async () => {}),
    scaleFactor: vi.fn(async () => 1.5),
    outerPosition: vi.fn(async () => ({ toLogical: () => ({ x: 100, y: 50 }) })),
    innerSize: vi.fn(async () => ({ toLogical: () => ({ width: 960, height: 620 }) })),
    setMinSize: vi.fn(async () => {}),
    setResizable: vi.fn(async () => {}),
    setPosition: vi.fn(async () => {}),
    setSize: vi.fn(async () => {}),
    toggleMaximize: vi.fn(async () => {}),
    startDragging: vi.fn(async () => {}),
  };
  vi.stubGlobal('matchMedia', () => ({ matches: true }));
});

describe('janela', () => {
  it('aplica os contratos de home compacta e expandida', async () => {
    const api = await import('./janela');
    const compacta = api.configuracaoHome('compacta');
    await api.animarPara(compacta.alvo, compacta.opcoes);
    expect(nativo.janela.setSize).toHaveBeenLastCalledWith(expect.objectContaining({ width: 400, height: 700 }));
    expect(nativo.janela.setMinSize).toHaveBeenLastCalledWith(null);
    expect(nativo.janela.setResizable).toHaveBeenLastCalledWith(false);
    const expandida = api.configuracaoHome('expandida');
    expect(expandida.opcoes.duracao).toBe(420);
    await api.animarPara(expandida.alvo, expandida.opcoes);
    expect(nativo.janela.setSize).toHaveBeenLastCalledWith(expect.objectContaining({ width: 960, height: 620 }));
    expect(nativo.janela.setMinSize).toHaveBeenLastCalledWith(expect.objectContaining({ width: 720, height: 520 }));
    expect(nativo.janela.setResizable).toHaveBeenLastCalledWith(true);
  });

  it('ultimo_redimensionamento_vence inclusive mínimo e redimensionamento', async () => {
    const { animarPara } = await import('./janela');
    let liberar!: () => void;
    nativo.janela.setResizable.mockImplementationOnce(() => new Promise<void>((resolve) => { liberar = resolve; }));
    const primeira = animarPara({ width: 960, height: 620 }, { minimo: { width: 720, height: 520 }, redimensionavel: true });
    await vi.waitFor(() => expect(nativo.janela.setResizable).toHaveBeenCalled());
    const seguintes = [
      animarPara({ width: 400, height: 700 }, { minimo: null, redimensionavel: false }),
      animarPara({ width: 960, height: 620 }, { minimo: { width: 720, height: 520 }, redimensionavel: true }),
      animarPara({ width: 400, height: 700 }, { minimo: null, redimensionavel: false }),
    ];
    liberar();
    await Promise.all([primeira, ...seguintes]);
    expect(nativo.janela.setSize).toHaveBeenLastCalledWith(expect.objectContaining({ width: 400, height: 700 }));
    expect(nativo.janela.setMinSize).toHaveBeenLastCalledWith(null);
    expect(nativo.janela.setResizable).toHaveBeenLastCalledWith(false);
  });

  it('limita alvo, mínimo e posição à área útil lógica de outro monitor', async () => {
    nativo.monitor = { workArea: { position: { x: 150, y: 75 }, size: { width: 900, height: 750 } } };
    const api = await import('./janela');
    const configuracao = api.configuracaoHome('expandida');
    await api.animarPara(configuracao.alvo, configuracao.opcoes);
    expect(nativo.janela.setSize).toHaveBeenLastCalledWith(expect.objectContaining({ width: 600, height: 500 }));
    expect(nativo.janela.setMinSize).toHaveBeenLastCalledWith(expect.objectContaining({ width: 600, height: 500 }));
    expect(nativo.janela.setPosition).toHaveBeenLastCalledWith(expect.objectContaining({ x: 100, y: 50 }));
  });

  it('movimento reduzido aplica somente o tamanho final', async () => {
    const { animarPara } = await import('./janela');
    await animarPara({ width: 400, height: 700 }, { minimo: null, redimensionavel: false });
    expect(nativo.janela.setSize).toHaveBeenCalledTimes(1);
  });

  it('fora do Tauri não acessa a janela', async () => {
    nativo.ativo = false;
    const { animarPara } = await import('./janela');
    await animarPara({ width: 400, height: 700 }, { redimensionavel: false });
    expect(nativo.janela.setSize).not.toHaveBeenCalled();
  });

  it('arrasto reage a opções novas sem remontar o elemento', async () => {
    const { arrastavel } = await import('./janela');
    const no = document.createElement('header');
    const acao = arrastavel(no, { maximizarComDuploClique: true });
    acao.update({ maximizarComDuploClique: false });
    no.dispatchEvent(new MouseEvent('mousedown', { button: 0, detail: 2 }));
    await vi.waitFor(() => expect(nativo.janela.startDragging).toHaveBeenCalledTimes(1));
    expect(nativo.janela.toggleMaximize).not.toHaveBeenCalled();
    acao.update({ maximizarComDuploClique: true });
    no.dispatchEvent(new MouseEvent('mousedown', { button: 0, detail: 2 }));
    await vi.waitFor(() => expect(nativo.janela.toggleMaximize).toHaveBeenCalledTimes(1));
    acao.destroy();
  });
});
