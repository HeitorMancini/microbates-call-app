import { mount } from 'svelte';
import { isTauri } from '@tauri-apps/api/core';
import './app.css';
import 'blobatar/motion.css';
import App from './App.svelte';
import JanelaAuxiliar from './JanelaAuxiliar.svelte';
import { createBackend } from './lib/api';
import { AuthStore } from './lib/auth.svelte';
import { ChatStore } from './lib/chat.svelte';
import { createMockServerApi } from './lib/mock';
import { PresenceStore, RodaStore } from './lib/rodas.svelte';
import { createAuthedRequest } from './lib/serverApi';
import { RoomStore } from './lib/room.svelte';
import { DEFAULT_SERVER_URL } from './lib/types';
import { espelharSessao } from './lib/janelas-auxiliares.svelte';

const backend = createBackend();
const serverUrl = DEFAULT_SERVER_URL;
// Em modo mock (`?mock=1` ou fora do Tauri), a conta também conversa com o fake em
// memória de `createMockServerApi` (mesma conta demo usada para o resto do app).
const fetchImpl: typeof fetch =
  backend.kind === 'mock' ? createMockServerApi(serverUrl) : (...a) => fetch(...a);

const auth = new AuthStore(serverUrl, fetchImpl);
const rodas = new RodaStore(serverUrl, (forceRefresh) => auth.accessToken(forceRefresh), {
  fetchImpl,
  selfUserId: () => auth.user?.id ?? null,
});
const presence = new PresenceStore(
  createAuthedRequest(serverUrl, (forceRefresh) => auth.accessToken(forceRefresh), fetchImpl),
);
const store = new RoomStore(backend, () => auth.accessToken());
const chat = new ChatStore(serverUrl, (forceRefresh) => auth.accessToken(forceRefresh), rodas, {
  fetchImpl,
  self: () => (auth.user ? { id: auth.user.id, displayName: auth.user.displayName } : null),
});

const target = document.getElementById('app')!;
const tipo = isTauri() ? (await import('@tauri-apps/api/window')).getCurrentWindow().label : 'main';
const sessao = { auth, rodas, store, chat };

if (tipo === 'call' || tipo === 'configuracoes') {
  const { inicio, integrar, configurar } = espelharSessao(sessao);
  void inicio.then(() => mount(JanelaAuxiliar, {
    target, props: { ...sessao, tipo, onintegrar: integrar, onconfiguracoes: configurar },
  }));
} else {
  mount(App, { target, props: { ...sessao, presence } });
}
