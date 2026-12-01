import { describe, expect, it } from 'vitest';
import { conviteDoHash, parseConvite } from './convite';

describe('parseConvite', () => {
  it('aceita uma URL completa com o hash de convite', () => {
    expect(parseConvite('https://chat.microbates.com/#/convite/ABC123XYZ0')).toBe('ABC123XYZ0');
  });

  it('aceita um código isolado', () => {
    expect(parseConvite('ABC123XYZ0')).toBe('ABC123XYZ0');
  });

  it('ignora espaços em volta', () => {
    expect(parseConvite('  ABC123XYZ0  ')).toBe('ABC123XYZ0');
    expect(parseConvite('  https://chat.microbates.com/#/convite/ABC123XYZ0  ')).toBe('ABC123XYZ0');
  });

  it('aceita o código mesmo com um host diferente (a forma do código é o que importa)', () => {
    expect(parseConvite('https://outro-host.exemplo/#/convite/ABC123XYZ0')).toBe('ABC123XYZ0');
  });

  it('devolve null para entradas inválidas', () => {
    expect(parseConvite('')).toBeNull();
    expect(parseConvite('   ')).toBeNull();
    expect(parseConvite('!!!')).toBeNull();
    expect(parseConvite('https://chat.microbates.com/')).toBeNull();
    expect(parseConvite('a'.repeat(32))).toBeNull();
  });
});

describe('conviteDoHash', () => {
  it('lê o código de `#/convite/<code>`', () => {
    expect(conviteDoHash('#/convite/ABC123XYZ0')).toBe('ABC123XYZ0');
  });

  it('devolve null para um hash que não é um convite', () => {
    expect(conviteDoHash('')).toBeNull();
    expect(conviteDoHash('#/qualquer-outra-coisa')).toBeNull();
  });

  it('devolve null se o código embutido no hash for inválido', () => {
    expect(conviteDoHash('#/convite/!!!')).toBeNull();
  });
});
