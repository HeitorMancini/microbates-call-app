// Convite por link/código (`https://chat.microbates.com/#/convite/<code>`): extrai o
// código tanto de um link completo quanto de um código isolado, e lê o hash de
// navegação (`#/convite/<code>`) lido pelo app ao iniciar.

/** Mesmo formato aceito pelo servidor (Crockford base32-ish, mas o cliente só checa a
 * forma geral; a validação de verdade é sempre do servidor). */
const CODE_RE = /^[0-9A-Za-z]{6,16}$/;

/** Extrai o código de um link de convite (qualquer host) ou aceita um código já
 * isolado; devolve `null` para entradas vazias/garbage. */
export function parseConvite(input: string): string | null {
  const trimmed = input.trim();
  if (!trimmed) return null;
  const match = /\/convite\/([^/?#\s]+)/.exec(trimmed);
  const code = match ? match[1] : trimmed;
  return CODE_RE.test(code) ? code : null;
}

/** Lê `#/convite/<code>` do hash de navegação (`location.hash`); `null` se o hash não
 * for um link de convite ou o código for inválido. */
export function conviteDoHash(hash: string): string | null {
  const match = /^#\/convite\/([^/?#\s]+)/.exec(hash.trim());
  if (!match) return null;
  return parseConvite(match[1]);
}
