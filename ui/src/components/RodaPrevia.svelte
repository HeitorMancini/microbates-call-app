<script lang="ts">
  import { Blobatar } from '@blobatar/svelte';
  import { onMount } from 'svelte';

  const TOTAL = 10;
  const VISIVEIS = 5;

  let { fixo = null }: { fixo?: string | null } = $props();

  let fila = $state<string[]>([]);
  let reduz = $state(false);

  onMount(() => {
    reduz = matchMedia('(prefers-reduced-motion: reduce)').matches;
    const catalogo = Array.from({ length: TOTAL }, (_, i) => `demo-${i}-${Math.random().toString(36).slice(2)}`);
    fila = catalogo.slice(0, VISIVEIS);
    if (reduz) return;

    let ultimaPosicao = -1;
    let timer: ReturnType<typeof setTimeout>;

    function agendar() {
      timer = setTimeout(() => {
        const posicoes = fila.map((_, i) => i).filter((i) => i !== ultimaPosicao && !(fixo && i === 2));
        const posicao = posicoes[Math.floor(Math.random() * posicoes.length)];
        const disponiveis = catalogo.filter((nome) => !fila.includes(nome));
        fila[posicao] = disponiveis[Math.floor(Math.random() * disponiveis.length)];
        ultimaPosicao = posicao;
        agendar();
      }, 800 + Math.random() * 3600);
    }

    agendar();
    return () => clearTimeout(timer);
  });
</script>

<div class="roda" aria-hidden="true">
  {#each fila as nome, i (i)}
    {@const exibido = i === 2 ? (fixo ?? nome) : nome}
    <div class="membro">
      {#key exibido}
        {#if reduz}
          <Blobatar class="roda-blob" name={exibido} />
        {:else}
          <Blobatar class="roda-blob" name={exibido} animate="always" />
        {/if}
      {/key}
    </div>
  {/each}
</div>

<style>
  .roda {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: clamp(6px, 3vw, 14px);
    align-items: center;
    width: 100%;
    max-width: 290px;
  }

  .membro {
    width: 100%;
    aspect-ratio: 1;
  }

  .membro :global(.roda-blob) {
    display: block;
    width: 100%;
    height: 100%;
    animation: aparecer 420ms var(--ease-saida) both;
  }

  @keyframes aparecer {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .membro :global(.roda-blob) {
      animation: none;
    }
  }
</style>
