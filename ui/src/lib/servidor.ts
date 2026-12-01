/** Base HTTP do servidor de contas a partir da URL configurada (`ws(s)://` vira `http(s)://`). */
export function apiBase(serverUrl: string): string {
  const url = serverUrl.trim().replace(/\/+$/, '');
  return /^wss?:\/\//.test(url)
    ? url.replace(/^wss:\/\//, 'https://').replace(/^ws:\/\//, 'http://')
    : /^https?:\/\//.test(url)
      ? url
      : `http://${url}`;
}

/** Endpoint `POST /token` a partir da URL do servidor (mesma regra de `apiBase`). */
export function tokenEndpoint(serverUrl: string): string {
  return `${apiBase(serverUrl)}/token`;
}
