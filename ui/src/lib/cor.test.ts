import { blobatar } from 'blobatar';
import { describe, expect, it } from 'vitest';
import { contrasteEntre, corDoBlob, destaqueDe, destaqueExato, tom } from './cor';

describe('destaqueExato', () => {
  it('mantém o RGB manual e escolhe texto com contraste real', () => {
    expect(destaqueExato('#6fa8ff').cor).toBe('#6FA8FF');
    expect(destaqueExato('#000000').texto).toBe('#ffffff');
    expect(destaqueExato('#ffffff').texto).toBe('#0b0b0c');
    expect(destaqueExato('#777777').texto).toBe('#000000');
    for (const hex of ['#000000', '#ffffff', '#777777', '#ff5c8a', '#6fa8ff']) {
      const d = destaqueExato(hex);
      expect(contrasteEntre(d.cor, d.texto)).toBeGreaterThanOrEqual(4.5);
    }
  });
  it.each(['red', '#fff', '#ZZ0000'])('rejeita hex inválido %s', (hex) => {
    expect(() => destaqueExato(hex)).toThrow(TypeError);
  });
});

describe('destaqueDe', () => {
  it.each([
    ['heitor', '#FBB60B'],
    ['joao', '#0779FE'],
    ['gabi', '#B907FB'],
    ['lucas', '#FB5505'],
  ])('leva o tom do blob de %s ao ponto mais vivo do matiz', (nome, esperado) => {
    expect(destaqueDe(corDoBlob(blobatar(nome))).cor).toBe(esperado);
  });

  it('escolhe o texto pelo contraste', () => {
    expect(destaqueDe('#f0d441').texto).toBe('#0b0b0c');
    expect(destaqueDe('#3a2bd6').texto).toBe('#ffffff');
  });

  it('gera variações dentro do sRGB', () => {
    expect(tom(destaqueDe('#bad6ff'), 0.15, 0.6)).toMatch(/^#[0-9A-F]{6}$/);
  });
});
