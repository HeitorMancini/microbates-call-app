<script lang="ts">
  import ConvidarDialog from './components/ConvidarDialog.svelte';
  import DialogoConfiguracoes from './components/DialogoConfiguracoes.svelte';
  import FundoAscii from './components/FundoAscii.svelte';
  import RoomScreen from './components/RoomScreen.svelte';
  import type { AuthStore } from './lib/auth.svelte';
  import type { ChatStore } from './lib/chat.svelte';
  import type { JanelaAuxiliar } from './lib/janelas-auxiliares.svelte';
  import { preferenciasInterface } from './lib/preferencias-interface.svelte';
  import type { RodaStore } from './lib/rodas.svelte';
  import type { RoomStore } from './lib/room.svelte';
  import { aplicarDestaque, destaqueDoPerfil } from './lib/tema';

  let { tipo, auth, chat, rodas, store, onintegrar, onconfiguracoes }: {
    tipo: JanelaAuxiliar; auth: AuthStore; chat: ChatStore; rodas: RodaStore; store: RoomStore;
    onintegrar: () => void; onconfiguracoes: () => void;
  } = $props();
  let convidando = $state(false);
  let maximizada = $state(false);
  const roda = $derived(store.presente ? (rodas.rodas.find(({ id }) => id === store.roda?.id) ?? store.roda) : null);
  const configAvulsa = $derived(preferenciasInterface.modo === 'compacta');
  const fechar = async () => {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    await getCurrentWindow().close();
  };
  const maximizar = async () => {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    await getCurrentWindow().toggleMaximize();
    await atualizarMaximizacao();
  };
  async function atualizarMaximizacao() {
    if (tipo !== 'call') return;
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    maximizada = await getCurrentWindow().isMaximized();
  }

  $effect(() => {
    const usuario = auth.user;
    aplicarDestaque(usuario ? destaqueDoPerfil(usuario.username, usuario.accentColor) : null);
  });
</script>

<svelte:window onresize={atualizarMaximizacao} />

{#if tipo === 'call'}
  <FundoAscii escuro />
  {#if store.presente}
    <RoomScreen {auth} {chat} {rodas} {store} {maximizada} onmaximizar={maximizar}
      onintegrar={configAvulsa ? undefined : onintegrar}
      onconfiguracoes={configAvulsa ? onconfiguracoes : undefined} />
  {/if}
{:else}
  <DialogoConfiguracoes {auth} {store} {roda} erro={rodas.error} avulso onfechar={fechar}
    onconvidar={() => (convidando = true)}
    onsair={() => { if (roda) void rodas.leave(roda.id); }}
    onexcluir={() => { if (roda) void rodas.remove(roda.id); }} />
  {#if roda}
    <ConvidarDialog {auth} {rodas} {roda} bind:open={convidando} />
  {/if}
{/if}
