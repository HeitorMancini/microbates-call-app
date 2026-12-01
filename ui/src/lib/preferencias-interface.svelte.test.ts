import { describe, expect, it, vi } from 'vitest';
import { PreferenciasInterface } from './preferencias-interface.svelte';

describe('PreferenciasInterface', () => {
  it('persiste e restaura o formato escolhido, sem importar a prévia', () => {
    let valor: string | null = null;
    const storage = {
      getItem: vi.fn((key: string) => key === 'sheeshcord:interface' ? valor : 'compacta'),
      setItem: vi.fn((_key: string, novo: string) => { valor = novo; }),
    };
    const preferencias = new PreferenciasInterface(storage);
    expect(preferencias.modo).toBe('expandida');
    preferencias.setModo('compacta');
    expect(storage.setItem).toHaveBeenLastCalledWith('sheeshcord:interface', 'compacta');
    expect(new PreferenciasInterface(storage).modo).toBe('compacta');
    preferencias.setModo('expandida');
    expect(new PreferenciasInterface(storage).modo).toBe('expandida');
  });

  it.each(['mini', '', null])('ignora modo inválido %s', (valor) => {
    expect(new PreferenciasInterface({ getItem: () => valor, setItem: vi.fn() }).modo).toBe('expandida');
  });

  it('continua funcionando quando leitura e gravação são bloqueadas', () => {
    const preferencias = new PreferenciasInterface({
      getItem() { throw new DOMException('bloqueado', 'SecurityError'); },
      setItem() { throw new DOMException('cheio', 'QuotaExceededError'); },
    });
    expect(preferencias.modo).toBe('expandida');
    preferencias.setModo('compacta');
    expect(preferencias.modo).toBe('compacta');
    const memoria = new PreferenciasInterface(null);
    memoria.setModo('compacta');
    expect(memoria.modo).toBe('compacta');
  });
});
