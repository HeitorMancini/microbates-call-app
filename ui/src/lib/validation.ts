import type { JoinParams } from './types';

export const MAX_FIELD_LEN = 64;

export type JoinErrors = Partial<Record<keyof JoinParams, string>>;

const URL_RE = /^(wss?|https?):\/\/[^\s/]\S*$/i;

/** O servidor (CONTRACT.md) e a chamada (uuid) são exigidos; nunca nome/senha. */
export function validateJoin(params: JoinParams): JoinErrors {
  const errors: JoinErrors = {};
  const serverUrl = params.serverUrl.trim();
  if (!serverUrl) errors.serverUrl = 'Informe o endereço do servidor.';
  else if (!URL_RE.test(serverUrl))
    errors.serverUrl = 'Use um endereço como https://live.microbates.com:8443 (ws, wss, http ou https).';

  if (!params.room.trim()) errors.room = 'Escolha uma chamada.';
  if (!params.accessToken.trim()) errors.accessToken = 'Entre com sua conta.';
  return errors;
}

export function hasErrors(errors: Partial<Record<string, string>>): boolean {
  return Object.keys(errors).length > 0;
}

export function normalizeJoin(params: JoinParams): JoinParams {
  return {
    serverUrl: params.serverUrl.trim(),
    room: params.room.trim(),
    accessToken: params.accessToken.trim(),
  };
}

export type FieldErrors<T extends string> = Partial<Record<T, string>>;

/** `username` 3–32 chars `[A-Za-z0-9_.-]`, o identificador usado em convites. */
const USERNAME_RE = /^[A-Za-z0-9_.-]{3,32}$/;
/** E-mail bem simples: só o suficiente para pegar erros de digitação óbvios no cliente;
 * a validação de verdade (e a unicidade) é feita pelo servidor. */
const EMAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

export function validateUsername(username: string): string | null {
  if (!USERNAME_RE.test(username)) return 'Use de 3 a 32 letras, números, "_", "." ou "-".';
  return null;
}

export function validatePassword(password: string): string | null {
  if (password.length < 8) return 'Use uma senha com pelo menos 8 caracteres.';
  return null;
}

function validateEmail(email: string): string | null {
  if (!email.trim()) return 'Informe seu e-mail.';
  if (!EMAIL_RE.test(email.trim())) return 'Informe um e-mail válido.';
  return null;
}

export interface RegisterParams {
  username: string;
  email: string;
  password: string;
}

export type RegisterErrors = FieldErrors<keyof RegisterParams>;

export function validateRegister(params: RegisterParams): RegisterErrors {
  const errors: RegisterErrors = {};
  const username = validateUsername(params.username.trim());
  if (username) errors.username = username;
  const email = validateEmail(params.email);
  if (email) errors.email = email;
  const password = validatePassword(params.password);
  if (password) errors.password = password;
  return errors;
}

export interface LoginParams {
  email: string;
  password: string;
}

export type LoginErrors = FieldErrors<keyof LoginParams>;

/** O login não valida formato (o servidor nunca distingue e-mail desconhecido de senha
 * errada); só exige que os campos não estejam vazios. */
export function validateLogin(params: LoginParams): LoginErrors {
  const errors: LoginErrors = {};
  if (!params.email.trim()) errors.email = 'Informe seu e-mail.';
  if (!params.password) errors.password = 'Informe sua senha.';
  return errors;
}

/** Conta caracteres (`[...str].length`), não bytes: emoji contam como 1. */
function countChars(value: string): number {
  return [...value].length;
}

function validateName(value: string, label: string): string | null {
  const trimmed = value.trim();
  if (!trimmed) return `Informe ${label}.`;
  if (countChars(trimmed) > MAX_FIELD_LEN) return `Use no máximo ${MAX_FIELD_LEN} caracteres.`;
  return null;
}

/** Nome da roda: 1–64 caracteres (trimado). */
export function validateRodaName(name: string): string | null {
  return validateName(name, 'o nome da roda');
}

/** Nome de uma chamada de voz: 1–64 caracteres (trimado), mesma regra da roda. */
export function validateCallName(name: string): string | null {
  return validateName(name, 'o nome da chamada');
}
