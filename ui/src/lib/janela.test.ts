import { beforeEach, describe, expect, it, vi } from 'vitest';

const nativo = vi.hoisted(() => ({
  ativo: true,
  invoke: vi.fn<(command: string, args: { bounds: Record<string, number> }) => Promise<void>>(),
  janela: {} as Record<string, ReturnType<typeof vi.fn>>,
  monitor: { workArea: { position: { x: 0, y: 0 }, size: { width: 1920, height: 1200 } } },
}));
vi.mock('@tauri-apps/api/core', () => ({ isTauri: () => nativo.ativo, invoke: nativo.invoke }));
const limites = () => nativo.invoke.mock.calls.at(-1)?.[1].bounds;
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => nativo.janela,
  currentMonitor: vi.fn(async () => nativo.monitor),
}));

beforeEach(() => {
  vi.resetModules();
  nativo.ativo = true;
  nativo.invoke.mockReset().mockResolvedValue(undefined);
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
  it('acompanha o deslocamento da janela em pixels CSS mesmo após mudar a escala', async () => {
    const pararPosicao = vi.fn();
    const pararEscala = vi.fn();
    nativo.janela.outerPosition.mockResolvedValue({ x: 100, y: 80 });
    nativo.janela.onMoved = vi.fn(async () => pararPosicao);
    nativo.janela.onScaleChanged = vi.fn(async () => pararEscala);
    const { acompanharMovimento } = await import('./janela');
    const aoMover = vi.fn();
    const parar = acompanharMovimento(aoMover);

    await vi.waitFor(() => expect(nativo.janela.outerPosition).toHaveBeenCalledOnce());
    const mover = nativo.janela.onMoved.mock.calls[0][0];
    const escala = nativo.janela.onScaleChanged.mock.calls[0][0];
    escala({ payload: { scaleFactor: 1.25 } });
    mover({ payload: { x: 75, y: 100 } });
    expect(aoMover).toHaveBeenLastCalledWith(-20, 16);
    escala({ payload: { scaleFactor: 2 } });
    mover({ payload: { x: 81, y: 90 } });
    expect(aoMover).toHaveBeenLastCalledWith(3, -5);
    parar?.();
    expect(pararPosicao).toHaveBeenCalledOnce();
    expect(pararEscala).toHaveBeenCalledOnce();
    mover({ payload: { x: 100, y: 100 } });
    expect(aoMover).toHaveBeenCalledTimes(2);
  });

  it('prepara políticas independentes sem somar latências de IPC', async () => {
    let liberar!: () => void;
    nativo.janela.setMinSize.mockImplementationOnce(() => new Promise<void>(resolve => { liberar = resolve; }));
    const { animarPara } = await import('./janela');
    const pedido = animarPara({ width: 400, height: 700 }, { redimensionavel: false });
    try {
      await vi.waitFor(() => expect(nativo.janela.setResizable).toHaveBeenCalledWith(true));
      expect(nativo.invoke).not.toHaveBeenCalled();
    } finally {
      liberar();
      await pedido;
    }
  });

  it('consulta geometria em paralelo antes do primeiro quadro', async () => {
    let liberar!: (value: number) => void;
    nativo.janela.scaleFactor.mockImplementationOnce(() => new Promise<number>(resolve => { liberar = resolve; }));
    const { animarPara } = await import('./janela');
    const pedido = animarPara({ width: 400, height: 700 }, { redimensionavel: false });
    try {
      await vi.waitFor(() => expect(nativo.janela.outerPosition).toHaveBeenCalled());
      expect(nativo.janela.innerSize).toHaveBeenCalled();
    } finally {
      liberar(1.5);
      await pedido;
    }
  });

  it('aplica os contratos de home compacta e expandida', async () => {
    const api = await import('./janela');
    const compacta = api.configuracaoHome('compacta');
    await api.animarPara(compacta.alvo, compacta.opcoes);
    expect(limites()).toMatchObject({ width: 400, height: 700 });
    expect(nativo.janela.setMinSize).toHaveBeenLastCalledWith(null);
    expect(nativo.janela.setResizable).toHaveBeenLastCalledWith(false);
    const expandida = api.configuracaoHome('expandida');
    expect(expandida.opcoes.duracao).toBe(280);
    await api.animarPara(expandida.alvo, expandida.opcoes);
    expect(limites()).toMatchObject({ width: 960, height: 620 });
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
    expect(limites()).toMatchObject({ width: 400, height: 700 });
    expect(nativo.janela.setMinSize).toHaveBeenLastCalledWith(null);
    expect(nativo.janela.setResizable).toHaveBeenLastCalledWith(false);
  });

  it('maximização atrasada termina antes da política compacta mais recente', async () => {
    vi.useFakeTimers();
    try {
      const api = await import('./janela');
      const expandida = api.configuracaoHome('expandida');
      await api.animarPara(expandida.alvo, expandida.opcoes);
      let maximizada = false;
      let liberar!: () => void;
      nativo.janela.isMaximized.mockImplementation(async () => maximizada);
      nativo.janela.unmaximize.mockImplementation(async () => { maximizada = false; });
      nativo.janela.toggleMaximize.mockImplementation(() => new Promise<void>((resolve) => {
        liberar = () => { maximizada = true; resolve(); };
      }));
      const maximizar = api.alternarMaximizar();
      await vi.waitFor(() => expect(liberar).toBeTypeOf('function'));
      const compacta = api.configuracaoHome('compacta');
      const compactar = api.animarPara(compacta.alvo, compacta.opcoes);
      await vi.advanceTimersByTimeAsync(0);
      liberar();
      await Promise.all([maximizar, compactar]);
      expect(maximizada).toBe(false);
      expect(limites()).toMatchObject({ width: 400, height: 700 });
      expect(nativo.janela.setMinSize).toHaveBeenLastCalledWith(null);
      expect(nativo.janela.setResizable).toHaveBeenLastCalledWith(false);
    } finally {
      vi.useRealTimers();
    }
  });

  it('descarta maximização enfileirada para formato antigo e recusa maximizar o compacto', async () => {
    const api = await import('./janela');
    let liberar!: () => void;
    nativo.janela.setResizable.mockImplementationOnce(() => new Promise<void>((resolve) => { liberar = resolve; }));
    const expandida = api.configuracaoHome('expandida');
    const expandir = api.animarPara(expandida.alvo, expandida.opcoes);
    await vi.waitFor(() => expect(liberar).toBeTypeOf('function'));
    const maximizar = api.alternarMaximizar();
    const compacta = api.configuracaoHome('compacta');
    const compactar = api.animarPara(compacta.alvo, compacta.opcoes);
    liberar();
    await Promise.all([expandir, maximizar, compactar]);
    await api.alternarMaximizar();
    expect(nativo.janela.toggleMaximize).not.toHaveBeenCalled();
  });

  it('limita alvo, mínimo e posição à área útil lógica de outro monitor', async () => {
    nativo.monitor = { workArea: { position: { x: 150, y: 75 }, size: { width: 900, height: 750 } } };
    const api = await import('./janela');
    const configuracao = api.configuracaoHome('expandida');
    await api.animarPara(configuracao.alvo, configuracao.opcoes);
    expect(limites()).toMatchObject({ width: 600, height: 500, x: 100, y: 50 });
    expect(nativo.janela.setMinSize).toHaveBeenLastCalledWith(expect.objectContaining({ width: 600, height: 500 }));
  });

  it('movimento reduzido aplica somente o tamanho final', async () => {
    const { animarPara } = await import('./janela');
    await animarPara({ width: 400, height: 700 }, { minimo: null, redimensionavel: false });
    expect(nativo.invoke).toHaveBeenCalledTimes(1);
    expect(limites()).toMatchObject({ width: 400, height: 700 });
  });

  it('aplica a política direto quando a janela já tem o tamanho de destino', async () => {
    vi.stubGlobal('matchMedia', () => ({ matches: false }));
    const quadro = vi.spyOn(window, 'requestAnimationFrame');
    try {
      const { animarPara, configuracaoHome, TRANSICAO_INTERFACE } = await import('./janela');
      const { alvo, opcoes } = configuracaoHome('expandida');
      await animarPara(alvo, { ...opcoes, ...TRANSICAO_INTERFACE });
      expect(quadro).not.toHaveBeenCalled();
      expect(nativo.janela.setResizable).toHaveBeenLastCalledWith(true);
    } finally {
      quadro.mockRestore();
    }
  });

  it('sem monitor conserva o centro e o alvo lógico solicitado', async () => {
    const { currentMonitor } = await import('@tauri-apps/api/window');
    vi.mocked(currentMonitor).mockResolvedValueOnce(null);
    const { animarPara } = await import('./janela');
    await animarPara({ width: 400, height: 700 }, { redimensionavel: false });
    expect(limites()).toEqual({ x: 380, y: 10, width: 400, height: 700 });
  });

  it('pedido novo aguarda IPC antigo sem reproduzir seus quadros', async () => {
    let liberar!: () => void;
    nativo.invoke.mockImplementationOnce(() => new Promise<void>(resolve => { liberar = resolve; }));
    const { animarPara } = await import('./janela');
    const antigo = animarPara({ width: 400, height: 700 }, { redimensionavel: false });
    await vi.waitFor(() => expect(nativo.invoke).toHaveBeenCalledTimes(1));
    const novo = animarPara({ width: 800, height: 600 }, { redimensionavel: true });
    await Promise.resolve();
    expect(nativo.invoke).toHaveBeenCalledTimes(1);
    liberar();
    await Promise.all([antigo, novo]);
    expect(nativo.invoke).toHaveBeenCalledTimes(2);
    expect(limites()).toMatchObject({ width: 800, height: 600 });
    expect(nativo.janela.setResizable).toHaveBeenLastCalledWith(true);
  });

  it('fora do Tauri não acessa a janela', async () => {
    nativo.ativo = false;
    const { animarPara } = await import('./janela');
    await animarPara({ width: 400, height: 700 }, { redimensionavel: false });
    expect(nativo.invoke).not.toHaveBeenCalled();
  });

  it('arrasto reage a opções novas sem remontar o elemento', async () => {
    const { arrastavel, animarPara, configuracaoHome } = await import('./janela');
    const expandida = configuracaoHome('expandida');
    await animarPara(expandida.alvo, expandida.opcoes);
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

  it('resize lento mantém uma operação em voo e substitui quadros pendentes', async () => {
    vi.useFakeTimers();
    try {
      vi.stubGlobal('matchMedia', () => ({ matches: false }));
      let liberar!: () => void;
      nativo.invoke.mockImplementationOnce(() => new Promise<void>(resolve => { liberar = resolve; }));
      const { animarPara } = await import('./janela');
      const pedido = animarPara({ width: 400, height: 700 }, { redimensionavel: false });
      await vi.waitFor(() => expect(nativo.invoke).toHaveBeenCalledTimes(1));
      await vi.advanceTimersByTimeAsync(500);
      expect(nativo.invoke).toHaveBeenCalledTimes(1);
      liberar();
      await pedido;
      expect(nativo.invoke).toHaveBeenCalledTimes(2);
      expect(limites()).toMatchObject({ width: 400, height: 700 });
      expect(nativo.janela.setResizable).toHaveBeenLastCalledWith(false);
    } finally { vi.useRealTimers(); }
  });

  it('falha nativa libera a fila e a flag de transição', async () => {
    const erro = vi.spyOn(console, 'error').mockImplementation(() => {});
    try {
      nativo.invoke.mockRejectedValueOnce(new Error('IPC indisponível'));
      const { animarPara } = await import('./janela');
      await animarPara({ width: 400, height: 700 }, { redimensionavel: false });
      expect(erro).toHaveBeenCalled();
      const { estadoTransicao } = await import('./transicao-janela.svelte');
      expect(estadoTransicao.ativa).toBe(false);
      await animarPara({ width: 960, height: 620 }, { redimensionavel: true });
      expect(limites()).toMatchObject({ width: 960, height: 620 });
      expect(estadoTransicao.ativa).toBe(false);
    } finally { erro.mockRestore(); }
  });
});
