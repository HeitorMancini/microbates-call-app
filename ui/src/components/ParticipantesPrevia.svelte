<script lang="ts">
  import type { AuthStore } from '../lib/auth.svelte';
  import type { PresenceParticipant } from '../lib/types';
  import Avatar from './Avatar.svelte';

  let { auth, participantes, ativa = false }: {
    auth: AuthStore;
    participantes: PresenceParticipant[];
    ativa?: boolean;
  } = $props();

  const maximo = 6;
  const visiveis = $derived(participantes.slice(0, maximo));
  const triangulo = [[50, 31], [27, 70], [73, 70]];
  const losango = [[50, 17], [17, 49], [83, 49], [50, 81]];

  function coordenadas(indice: number, total: number) {
    if (total === 1) return [50, 50];
    if (total === 3) return triangulo[indice];
    if (total === 4) return losango[indice];
    if (total === 2) return [indice === 0 ? 32 : 68, 50];
    return [18 + (indice % 3) * 32, indice < 3 ? 28 : 74];
  }
</script>

<ul class="previa" class:ativa aria-label="Participantes">
  {#each visiveis as pessoa, i (pessoa.userId)}
    {@const [x, y] = coordenadas(i, visiveis.length)}
    <li data-participant-id={pessoa.userId} class="participante-previa" style:--x="{x}%" style:--y="{y}%">
      <Avatar {auth} userId={pessoa.userId} nome={pessoa.displayName} avatarKey={pessoa.avatarKey} tamanho={ativa ? 40 : 48} />
      <span title={pessoa.displayName}>{pessoa.displayName}</span>
    </li>
  {/each}
  {#if participantes.length > maximo}
    <li class="excedente" aria-label="{participantes.length - maximo} participantes adicionais">+{participantes.length - maximo}</li>
  {/if}
</ul>

<style>
  .previa {
    position: relative;
    width: min(100%, 310px);
    height: 168px;
    margin: 0 auto;
    padding: 0;
    list-style: none;
  }
  .previa.ativa {
    display: flex; flex-wrap: wrap; justify-content: flex-start; gap: 8px;
    width: 100%; height: auto; min-height: 40px; margin: 12px 0;
  }
  .participante-previa {
    position: absolute;
    left: var(--x); top: var(--y);
    display: grid;
    justify-items: center;
    gap: 1px;
    max-width: 31%;
    transform: translate(-50%, -50%);
    font-size: 12px;
  }
  .ativa .participante-previa { position: static; transform: none; max-width: 56px; width: 56px; }
  .participante-previa > span:last-child {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .excedente {
    position: absolute;
    top: 0;
    right: 0;
    border: 1px solid var(--color-trilho);
    border-radius: var(--radius-pill);
    padding: 2px 8px;
    background: var(--color-casco);
    color: var(--color-nevoa);
    font-size: 12px;
  }
  .ativa .excedente { position: static; align-self: center; }
  @container (max-width: 600px) {
    .previa:not(.ativa) { height: 144px; }
    .previa:not(.ativa) .participante-previa :global(.avatar) { width: 42px; height: 42px; }
    .ativa .participante-previa { max-width: 42px; width: 42px; }
    .ativa .participante-previa :global(.avatar) { width: 34px; height: 34px; }
  }
</style>
