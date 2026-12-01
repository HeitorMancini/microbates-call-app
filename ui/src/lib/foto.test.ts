import { afterEach, describe, expect, it, vi } from 'vitest';
import { prepararFoto } from './foto';

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function arquivo(type: string, tamanho = 10): File {
  return new File([new Uint8Array(tamanho)], 'foto', { type });
}

function stubCanvas() {
  const drawImage = vi.fn();
  const dims: { w: number; h: number }[] = [];
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({ drawImage } as unknown as CanvasRenderingContext2D);
  vi.spyOn(HTMLCanvasElement.prototype, 'toBlob').mockImplementation(function (this: HTMLCanvasElement, cb) {
    dims.push({ w: this.width, h: this.height });
    cb(new Blob(['x'], { type: 'image/webp' }));
  });
  return { drawImage, dims };
}

describe('prepararFoto', () => {
  it('reduz uma imagem de 2000×1000 para no máximo 512 px', async () => {
    vi.stubGlobal('createImageBitmap', vi.fn().mockResolvedValue({ width: 2000, height: 1000, close: vi.fn() }));
    const { drawImage, dims } = stubCanvas();
    const blob = await prepararFoto(arquivo('image/png'));
    expect(blob.type).toBe('image/webp');
    expect(dims).toEqual([{ w: 512, h: 256 }]);
    expect(drawImage).toHaveBeenCalledWith(expect.anything(), 0, 0, 512, 256);
  });

  it('não amplia imagens pequenas', async () => {
    vi.stubGlobal('createImageBitmap', vi.fn().mockResolvedValue({ width: 200, height: 100, close: vi.fn() }));
    const { dims } = stubCanvas();
    await prepararFoto(arquivo('image/jpeg'));
    expect(dims).toEqual([{ w: 200, h: 100 }]);
  });

  it('rejeita arquivos que não são imagem e acima de 10 MiB sem decodificar', async () => {
    const decode = vi.fn();
    vi.stubGlobal('createImageBitmap', decode);
    await expect(prepararFoto(arquivo('text/plain'))).rejects.toThrow(/png, jpeg ou webp/i);
    await expect(prepararFoto(arquivo('image/png', 10 * 1024 * 1024 + 1))).rejects.toThrow(/10 MiB/);
    expect(decode).not.toHaveBeenCalled();
  });
});
