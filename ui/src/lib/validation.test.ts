import { describe, expect, it } from 'vitest';
import {
  hasErrors,
  normalizeJoin,
  validateCallName,
  validateJoin,
  validateLogin,
  validatePassword,
  validateRegister,
  validateRodaName,
  validateUsername,
} from './validation';

const ok = { serverUrl: 'ws://26.1.2.3:7880', room: 'call-id-123', accessToken: 'tok-abc' };

describe('validateJoin', () => {
  it('aceita entrada válida', () => {
    expect(hasErrors(validateJoin(ok))).toBe(false);
    expect(hasErrors(validateJoin({ ...ok, serverUrl: 'https://voz.exemplo' }))).toBe(false);
  });

  it('exige servidor, chamada e access token (ignorando espaços), nunca nome/senha', () => {
    const errors = validateJoin({ serverUrl: ' ', room: '', accessToken: '   ' });
    expect(Object.keys(errors).sort()).toEqual(['accessToken', 'room', 'serverUrl']);
    expect(errors).not.toHaveProperty('name');
    expect(errors).not.toHaveProperty('password');
  });

  it.each(['26.1.2.3:7880', 'ftp://x', 'ws://', 'ws:///x', 'ws://a b'])('rejeita servidor %s', (serverUrl) => {
    expect(validateJoin({ ...ok, serverUrl }).serverUrl).toMatch(/https:\/\/live\.microbates\.com/);
  });

  it('normaliza espaços', () => {
    expect(normalizeJoin({ serverUrl: ' ws://h ', room: ' s ', accessToken: ' t ' })).toEqual({
      serverUrl: 'ws://h',
      room: 's',
      accessToken: 't',
    });
  });
});

describe('validateUsername', () => {
  it('aceita de 3 a 32 letras/números/"_"/"."/"-"', () => {
    expect(validateUsername('ana')).toBeNull();
    expect(validateUsername('ana.silva_01')).toBeNull();
    expect(validateUsername('x'.repeat(32))).toBeNull();
  });

  it('rejeita fora do intervalo ou com caracteres não permitidos', () => {
    expect(validateUsername('an')).toMatch(/3 a 32/);
    expect(validateUsername('x'.repeat(33))).toMatch(/3 a 32/);
    expect(validateUsername('ana silva')).toMatch(/3 a 32/);
    expect(validateUsername('ana@silva')).toMatch(/3 a 32/);
  });
});

describe('validatePassword', () => {
  it('exige ao menos 8 caracteres', () => {
    expect(validatePassword('1234567')).toMatch(/8 caracteres/);
    expect(validatePassword('12345678')).toBeNull();
  });
});

describe('validateRegister/validateLogin', () => {
  it('valida cadastro completo', () => {
    expect(hasErrors(validateRegister({ username: 'ana', email: 'ana@exemplo.com', password: '12345678' }))).toBe(
      false,
    );
    const errors = validateRegister({ username: 'a', email: 'não é email', password: '123' });
    expect(Object.keys(errors).sort()).toEqual(['email', 'password', 'username']);
  });

  it('login só exige campos não vazios', () => {
    expect(hasErrors(validateLogin({ email: 'ana@exemplo.com', password: 'qualquer' }))).toBe(false);
    expect(Object.keys(validateLogin({ email: '', password: '' })).sort()).toEqual(['email', 'password']);
  });
});

describe('validateRodaName/validateCallName', () => {
  it('limita a 64 caracteres contando emoji como um (não bytes)', () => {
    expect(validateRodaName('x'.repeat(64))).toBeNull();
    expect(validateRodaName('x'.repeat(65))).toMatch(/64/);
    expect(validateRodaName('🎮'.repeat(64))).toBeNull();
    expect(validateCallName('🎮'.repeat(64))).toBeNull();
    expect(validateCallName('🎮'.repeat(65))).toMatch(/64/);
  });

  it('exige nome não vazio', () => {
    expect(validateRodaName('   ')).toMatch(/Informe/);
    expect(validateCallName('')).toMatch(/Informe/);
  });
});
