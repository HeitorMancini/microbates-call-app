import { fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fundo } from '../lib/fundo.svelte';
import { PreferenciasInterface } from '../lib/preferencias-interface.svelte';
import { criarAuth } from '../test/fabrica';
import AparenciaConfiguracoes from './AparenciaConfiguracoes.svelte';

afterEach(() => { vi.restoreAllMocks(); fundo.alternar(true); });

function montar() {
  const auth = criarAuth();
  const preferencias = new PreferenciasInterface(null);
  render(AparenciaConfiguracoes, { auth, preferencias });
  return { auth, preferencias };
}

describe('AparenciaConfiguracoes', () => {
  it('troca os formatos na mesma preferência', async () => {
    const { preferencias } = montar();
    await fireEvent.click(screen.getByRole('radio', { name: /^Compacta/ }));
    expect(preferencias.modo).toBe('compacta');
    await fireEvent.click(screen.getByRole('radio', { name: /^Expandida/ }));
    expect(preferencias.modo).toBe('expandida');
  });

  it('fundo_usa_store_existente', async () => {
    montar();
    const alternar = vi.spyOn(fundo, 'alternar');
    const embaralhar = vi.spyOn(fundo, 'embaralhar');
    const botao = screen.getByRole('button', { name: 'Trocar fundo' });
    await fireEvent.click(botao);
    expect(embaralhar).toHaveBeenCalledOnce();
    await fireEvent.click(screen.getByRole('checkbox', { name: 'Mostrar fundo ASCII' }));
    expect(alternar).toHaveBeenCalledWith(false);
    expect(botao).toBeDisabled();
    expect(localStorage.getItem('sheeshcord:fundo-ascii')).toBe('off');
  });

  it('cor_usa_o_mesmo_perfil', async () => {
    const { auth } = montar();
    const salvar = vi.spyOn(auth, 'updateProfile').mockImplementation(async (patch) => {
      auth.user = { ...auth.user!, ...patch };
      return true;
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Azul' }));
    expect(salvar).toHaveBeenCalledWith({ accentColor: '#6fa8ff' });
    expect(auth.user?.accentColor).toBe('#6fa8ff');
  });
});
