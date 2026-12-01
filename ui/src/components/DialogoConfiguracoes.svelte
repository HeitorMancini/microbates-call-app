<script lang="ts">
  // Configurações de áudio/dispositivos: compartilhado entre a call e a home.
  import type { RoomStore } from '../lib/room.svelte';
  import Dialog from './Dialog.svelte';
  import DeviceSettings from './DeviceSettings.svelte';

  let { store, open = $bindable(false) }: { store: RoomStore; open?: boolean } = $props();
</script>

<Dialog bind:open id="dispositivos" title="Configurações">
  <DeviceSettings {store} onDone={() => (open = false)} />
</Dialog>
