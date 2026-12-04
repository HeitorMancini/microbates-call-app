<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import type { AuthStore } from '../lib/auth.svelte';
  import type { CameraTracks } from '../lib/camera';
  import { TAMANHO_SALA } from '../lib/janela';
  import { ordemDeChegada, posicoes, type Modo } from '../lib/roda';
  import { criarEnvelope } from '../lib/voz';
  import type { Backend, Participant } from '../lib/types';
  import Blob from './Blob.svelte';
  import ScreenViewer from './ScreenViewer.svelte';
  import Slider from './Slider.svelte';

  let {
    participants,
    backend,
    chamadaVideo,
    volumeOf,
    onvolume,
    screenVolumeOf,
    onScreenVolume,
    pausaTela,
    onPausarTela,
    auth,
    avatarKeyOf,
    cameras,
    modo = $bindable<Modo>('roda'),
  }: {
    auth?: AuthStore;
    avatarKeyOf?: (id: string) => string | null | undefined;
    cameras?: CameraTracks;
    participants: Participant[];
    backend: Backend;
    /** null enquanto a call não aceita vídeo; omitido em palcos sem ciclo de conexão. */
    chamadaVideo?: string | null;
    volumeOf?: (id: string) => number;
    onvolume?: (id: string, percent: number) => void;
    screenVolumeOf?: (id: string) => number;
    onScreenVolume?: (id: string, percent: number) => void;
    pausaTela?: boolean;
    onPausarTela?: (paused: boolean) => void;
    modo?: Modo;
  } = $props();

  // Metade do corpo do avatar (96px/46px no Blob), para centrar no ponto da roda.
  const METADE_GRANDE = 48;
  const METADE_PEQUENA = 23;

  let raiz: HTMLDivElement | undefined = $state();
  let largura = $state(TAMANHO_SALA.width);
  let altura = $state(TAMANHO_SALA.height);

  $effect(() => {
    if (!raiz) return;
    const ro = new ResizeObserver((entradas) => {
      const retangulo = entradas[0]?.contentRect;
      if (!retangulo) return;
      largura = retangulo.width;
      altura = retangulo.height;
    });
    ro.observe(raiz);
    return () => ro.disconnect();
  });

  // Ordem estável: quem sai some, quem entra vai para o fim; o local vem primeiro.
  // `anteriorOrdem` é um detalhe de implementação não reativo: só guarda o
  // resultado anterior para alimentar a próxima chamada de `ordemDeChegada`.
  let anteriorOrdem: string[] = [];
  const ordem = $derived.by(() => {
    anteriorOrdem = ordemDeChegada(anteriorOrdem, participants);
    return anteriorOrdem;
  });

  const compartilhando = $derived(chamadaVideo === null ? [] : participants.filter((p) => p.sharingScreen));
  let assistindo = $state<string | null>(null);
  let pausaLocal = $state(false);
  const pausado = $derived(pausaTela ?? pausaLocal);
  // A tela começa no meio da roda; o palco maior só entra por ação explícita.
  $effect(() => {
    const lista = compartilhando;
    const atual = untrack(() => assistindo);
    if (pausado || lista.length === 0) {
      modo = 'roda';
      if (atual !== null) assistindo = null;
    } else if (!atual || !lista.some((p) => p.id === atual)) {
      assistindo = lista[0].id;
    }
  });

  const pequena = $derived(modo === 'roda');
  // Cai para o próximo que ainda compartilha em vez de passar por `null`
  // enquanto o efeito acima ainda não escolheu `assistindo`: sem isso o
  // ScreenViewer desmontava e remontava por um instante (vídeo reabria) toda
  // vez que a pessoa assistida parava de compartilhar.
  const sharer = $derived(pausado ? null : compartilhando.find((p) => p.id === assistindo) ?? compartilhando[0] ?? null);
  const layout = $derived(posicoes(ordem, { modo, temTela: sharer !== null, largura, altura }));
  const audioDaTela = $derived(sharer && !sharer.isLocal ? sharer.id : null);

  $effect(() => {
    void backend.selectScreenAudio(audioDaTela).catch((error: unknown) => {
      console.warn('Não foi possível selecionar o áudio da transmissão:', error);
    });
  });

  onDestroy(() => { void backend.selectScreenAudio(null).catch(() => {}); });

  function assistir(id: string) {
    if (onPausarTela) onPausarTela(false);
    else pausaLocal = false;
    assistindo = id;
    fecharAjuste();
  }

  function pararDeAssistir() {
    if (onPausarTela) onPausarTela(true);
    else pausaLocal = true;
    assistindo = null;
    modo = 'roda';
    fecharAjuste();
  }

  // Um envelope de voz compartilhado por todos os blobs do palco.
  const envelope = criarEnvelope();
  const nivel = () => envelope(performance.now());

  function estiloDoBlob(id: string): string {
    if (id === ajustando) {
      // Centro da janela, um pouco acima para sobrar espaço ao controle embaixo.
      return `z-index: 41; transform: translate(calc(${largura / 2}px - 50%), ${altura * 0.38 - METADE_GRANDE}px)`;
    }
    const ponto = layout.blobs.get(id);
    if (!ponto) return 'display: none';
    const metade = ponto.pequeno ? METADE_PEQUENA : METADE_GRANDE;
    // translateX usa calc(... - 50%) para centrar o item no ponto não importa a
    // largura real do <li> (varia com o tamanho do nome); translateY soma a
    // metade do avatar porque ele é a primeira linha do grid, alinhada ao topo.
    return `transform: translate(calc(${ponto.x}px - 50%), ${ponto.y - metade}px)`;
  }

  function aoClicarNaTela(e: MouseEvent) {
    if (!e.defaultPrevented && pequena && !ajustandoTela && !(e.target as Element).closest('button, input, label')) modo = 'palco';
  }


  // Ajuste de volume: o blob escolhido vai para o centro, o resto escurece.
  let ajustando = $state<string | null>(null);
  let ajusteTela = $state<string | null>(null);
  const ajustandoTela = $derived(sharer !== null && sharer.id === ajusteTela);
  $effect(() => {
    if (ajusteTela && !ajustandoTela) ajusteTela = null;
  });
  const alvoAjuste = $derived(participants.find((p) => p.id === ajustando) ?? null);

  function abrirAjuste(id: string) {
    ajusteTela = null;
    ajustando = id;
  }

  function fecharAjuste() {
    ajustando = null;
    ajusteTela = null;
  }

  function aoTeclar(e: KeyboardEvent) {
    if ((alvoAjuste || ajustandoTela) && e.key === 'Escape') {
      e.preventDefault();
      fecharAjuste();
    }
  }
</script>

{#snippet volumeDaTela(id: string, nome: string)}
  <label for="volume-tela-{id}">Volume da transmissão de {nome}: {screenVolumeOf?.(id) ?? 100}%</label>
  <Slider id="volume-tela-{id}" grande value={screenVolumeOf?.(id) ?? 100}
    oninput={(percent) => onScreenVolume?.(id, percent)} />
{/snippet}

<!-- Em captura, para o Esc do ajuste marcar o evento antes do handler do RoomScreen (que fecha o chat). -->
<svelte:window onkeydowncapture={aoTeclar} />

<div class="palco" bind:this={raiz}>
  {#if participants.length === 0}
    <p class="vazio">Ninguém por aqui ainda. Chame a turma para a sala.</p>
  {:else}
    <ul class="pessoas" aria-label="Pessoas na sala ({participants.length})">
      {#each ordem as id (id)}
        {@const participant = participants.find((p) => p.id === id)}
        {#if participant}
          <Blob
            {participant}
            camera={cameras && Object.hasOwn(cameras, id) ? cameras[id] : undefined}
            pequeno={id === ajustando ? false : (layout.blobs.get(id)?.pequeno ?? false)}
            assistindo={id === sharer?.id}
            onassistir={() => assistir(id)}
            {nivel}
            oncontexto={onvolume ? () => abrirAjuste(id) : undefined}
            {auth}
            avatarKey={avatarKeyOf?.(id)}
            estilo={estiloDoBlob(id)}
          />
        {/if}
      {/each}
    </ul>
  {/if}

  {#if alvoAjuste}
    <!-- Fixo e acima de tudo (barra, controles): clicar na área escurecida sai do ajuste. -->
    <div class="escuro" role="presentation" onpointerdown={fecharAjuste}></div>
    <div class="ajuste" role="group" aria-label="Volume de {alvoAjuste.name}">
      <label for="volume-{alvoAjuste.id}">Volume da voz de {alvoAjuste.name}: {volumeOf?.(alvoAjuste.id) ?? 100}%</label>
      <Slider
        id="volume-{alvoAjuste.id}"
        grande
        value={volumeOf?.(alvoAjuste.id) ?? 100}
        oninput={(percent) => onvolume?.(alvoAjuste.id, percent)}
      />
      <button type="button" class="botao" onclick={() => onvolume?.(alvoAjuste.id, 100)}>Restaurar 100%</button>
      {#if alvoAjuste.sharingScreen && onScreenVolume}
        {@render volumeDaTela(alvoAjuste.id, alvoAjuste.name)}
        <button type="button" class="botao" onclick={() => onScreenVolume?.(alvoAjuste.id, 100)}>Restaurar volume da transmissão</button>
      {/if}
    </div>
  {/if}

  {#if sharer && layout.tela}
    {@const telaAtual = sharer}
    <div
      class="tela"
      class:pequena
      role="presentation"
      data-testid="palco-tela"
      style="left: {layout.tela.x}px; top: {layout.tela.y}px; width: {layout.tela.w}px; height: {layout.tela.h}px"
      onclick={aoClicarNaTela}
    >
      {#key chamadaVideo}
        <ScreenViewer {backend} {sharer} {pequena}
          onalternar={() => (modo = pequena ? 'palco' : 'roda')}
          onparar={pararDeAssistir}
          oncontexto={onScreenVolume && !telaAtual.isLocal ? () => {
            ajustando = null;
            ajusteTela = telaAtual.id;
          } : undefined}>
          {#snippet ajuste()}
            {#if ajustandoTela}
              <div class="escuro escuro-tela" role="presentation" onclick={(e) => {
                e.preventDefault();
                fecharAjuste();
              }}></div>
              <div class="ajuste ajuste-tela" role="group" aria-label="Volume da transmissão">
                {@render volumeDaTela(telaAtual.id, telaAtual.name)}
                <button type="button" class="botao" onclick={() => onScreenVolume?.(telaAtual.id, 100)}>Restaurar 100%</button>
                <button type="button" class="botao" onclick={fecharAjuste}>Pronto</button>
              </div>
            {/if}
          {/snippet}
        </ScreenViewer>
      {/key}
    </div>
  {/if}
</div>

<style>
  .palco {
    position: absolute;
    inset: 0;
    /* Áreas vazias não capturam clique: a barra, o topo e o rodapé ficam por cima. */
    pointer-events: none;
  }

  .vazio {
    position: absolute;
    top: 50%;
    left: 50%;
    width: min(100%, 420px);
    margin: 0;
    transform: translate(-50%, -50%);
    color: var(--color-nevoa);
    text-align: center;
  }

  .pessoas {
    position: absolute;
    inset: 0;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  /* Alcança o <li> que o Blob renderiza na raiz (sem wrapper, ver controller ruling).
     Especificidade (li + .pessoas + .blob) de propósito, para vencer o
     `position: relative` do próprio Blob independente da ordem de bundling. */
  .pessoas :global(li.blob) {
    position: absolute;
    top: 0;
    left: 0;
    pointer-events: auto;
    transition: transform 650ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  .escuro {
    position: fixed;
    inset: 0;
    z-index: 30;
    background: rgb(3 3 5 / 0.8);
    pointer-events: auto;
    animation: aparecer 250ms ease;
  }

  .ajuste {
    position: fixed;
    left: 50%;
    bottom: 72px;
    z-index: 41;
    transform: translateX(-50%);
    width: min(440px, calc(100% - 80px));
    display: grid;
    gap: 14px;
    justify-items: center;
    pointer-events: auto;
  }

  @keyframes aparecer {
    from {
      opacity: 0;
    }
  }

  .ajuste label {
    font-weight: 600;
    font-size: 17px;
  }

  .ajuste :global(.slider) {
    width: 100%;
  }

  .escuro-tela { position: absolute; }

  .ajuste-tela {
    position: absolute;
    top: 50%;
    bottom: auto;
    transform: translate(-50%, -50%);
    width: min(440px, calc(100% - 24px));
    gap: 6px;
    text-align: center;
  }

  /* Abaixo de barra, topo, rodapé e do ajuste de volume (z-index 4+); nunca por cima deles. */
  .tela {
    position: absolute;
    z-index: 0;
    isolation: isolate;
    pointer-events: none;
    transition:
      left 650ms cubic-bezier(0.2, 0.8, 0.2, 1),
      top 650ms cubic-bezier(0.2, 0.8, 0.2, 1),
      width 650ms cubic-bezier(0.2, 0.8, 0.2, 1),
      height 650ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }
</style>
