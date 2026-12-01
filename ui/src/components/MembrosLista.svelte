<script lang="ts">
  // Membros da roda com o papel de cada um; entradas/saídas chegam pelo WS (RodaStore).
  import type { AuthStore } from '../lib/auth.svelte';
  import type { RodaStore } from '../lib/rodas.svelte';
  import type { Roda } from '../lib/types';
  import Avatar from './Avatar.svelte';

  let { auth, rodas, roda }: { auth: AuthStore; rodas: RodaStore; roda: Roda } = $props();

  const membros = $derived(rodas.members[roda.id] ?? []);

  $effect(() => {
    void rodas.loadMembers(roda.id);
  });

  const PAPEL: Record<string, string> = { owner: 'Dono', member: 'Membro' };
</script>

<section aria-labelledby="membros-titulo-{roda.id}">
  <h3 id="membros-titulo-{roda.id}">Membros ({membros.length})</h3>
  <ul>
    {#each membros as m (m.userId)}
      <li>
        <Avatar {auth} userId={m.userId} nome={m.displayName} avatarKey={m.avatarKey} tamanho={32} />
        <span class="nome">{m.displayName} <span class="usuario">@{m.username}</span></span>
        <span class="papel">{PAPEL[m.role] ?? m.role}</span>
      </li>
    {/each}
  </ul>
</section>

<style>
  h3 {
    margin: 0 0 8px;
    font-size: 14px;
    font-weight: 700;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--color-nevoa);
  }

  ul {
    display: grid;
    gap: 6px;
    margin: 0;
    padding: 0;
    max-height: 180px;
    overflow-y: auto;
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 44px;
  }

  .nome {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
  }

  .usuario,
  .papel {
    font-size: 13px;
    font-weight: 400;
    color: var(--color-nevoa);
  }
</style>
