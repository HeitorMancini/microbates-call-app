<script lang="ts">
  import { onMount } from 'svelte';
  import type { RoomStore } from '../lib/room.svelte';

  let { store }: { store: RoomStore } = $props();
  const missing = $derived(store.selectedCamera && !store.cameras.some(({ id }) => id === store.selectedCamera));
  onMount(() => { void store.loadCameras(); });
</script>

<section class="secao-configuracoes" aria-labelledby="camera-config-titulo">
  <h3 id="camera-config-titulo">Câmera</h3>
  <label for="webcam">Câmera do PC</label>
  <select id="webcam" value={store.selectedCamera} disabled={store.cameraListBusy || store.cameraActive || store.cameraBusy}
    onchange={(event) => void store.selectCamera(event.currentTarget.value)}>
    <option value="">Padrão do Windows</option>
    {#if missing}<option value={store.selectedCamera} disabled>Webcam selecionada (indisponível)</option>{/if}
    {#each store.cameras as camera (camera.id)}
      <option value={camera.id}>{camera.name}</option>
    {/each}
  </select>
  {#if store.cameraListBusy}
    <p role="status">Buscando webcams…</p>
  {:else if store.cameraListError}
    <p role="alert">{store.cameraListError}</p>
  {:else if !store.cameras.length}
    <p>Nenhuma webcam encontrada.</p>
  {/if}
  {#if store.cameraActive}
    <p>Desligue a câmera na chamada para trocar de webcam.</p>
  {/if}
  <button type="button" class="botao" disabled={store.cameraListBusy}
    onclick={() => void store.loadCameras()}>Atualizar webcams</button>
</section>

<style>
  label, p { font-size: 13px; color: var(--color-nevoa); }
  p { margin: 0; }
  button { justify-self: start; }
</style>
