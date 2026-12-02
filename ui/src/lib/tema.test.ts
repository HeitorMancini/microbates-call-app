import { blobatar } from 'blobatar';
import { afterEach, describe, expect, it } from 'vitest';
import { corDoBlob, destaqueDe, destaqueExato } from './cor';
import { aplicarDestaque, destaqueDoPerfil } from './tema';

afterEach(() => aplicarDestaque(null));

describe('tema da conta', () => {
  it('usa o username estável no automático e preserva RGB manual', () => {
    const automatico = destaqueDe(corDoBlob(blobatar('ana')));
    expect(destaqueDoPerfil('ana', null)).toEqual(automatico);
    expect(destaqueDoPerfil('ana', 'inválido')).toEqual(automatico);
    expect(destaqueDoPerfil('ana', '#6fa8ff')).toEqual(destaqueExato('#6fa8ff'));
  });
  it.each(['#000000', '#808080'])('mantém botão %s mas torna foco e ícones legíveis', (hex) => {
    aplicarDestaque(destaqueExato(hex));
    const style = document.documentElement.style;
    expect(style.getPropertyValue('--color-valvula')).toBe(hex.toUpperCase());
    expect(style.getPropertyValue('--color-valvula-legivel')).toBe('#ececf0');
    aplicarDestaque(null);
    expect(style.getPropertyValue('--color-valvula')).toBe('#6a6a72');
    expect(style.getPropertyValue('--color-valvula-legivel')).toBe('#ececf0');
  });
  it('preserva como token legível uma cor que contrasta em todas as superfícies', () => {
    aplicarDestaque(destaqueExato('#ffffff'));
    expect(document.documentElement.style.getPropertyValue('--color-valvula-legivel')).toBe('#FFFFFF');
  });
});
