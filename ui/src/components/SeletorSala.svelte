<script lang="ts">
  import { tick } from 'svelte';
  import { validateCallName } from '../lib/validation';
  import type { Call } from '../lib/types';
  import Icon from './Icon.svelte';

  let {
    calls,
    atualId,
    atual,
    ocupado,
    podeGerenciar = false,
    erro = null,
    onescolher,
    onadicionar,
    onremover,
  }: {
    calls: readonly Call[];
    atualId: string;
    /** Nome da call atual (o título do seletor). */
    atual: string;
    ocupado: boolean;
    /** Só o dono da roda adiciona/remove calls. */
    podeGerenciar?: boolean;
    /** Erro do servidor ao adicionar/remover (mostrado no menu). */
    erro?: string | null;
    onescolher: (call: Call) => void;
    onadicionar?: (nome: string) => Promise<boolean>;
    onremover?: (call: Call) => void;
  } = $props();

  let aberto = $state(false);
  let raiz: HTMLDivElement | undefined = $state();
  let botao: HTMLButtonElement | undefined = $state();
  let adicionando = $state(false);
  let novoNome = $state('');
  let erroNome = $state<string | null>(null);
  let removendoId = $state<string | null>(null);
  let posicao = $state({ x: 8, borda: 8, altura: 200, acima: false });

  let campoNome: HTMLInputElement | undefined = $state();

  async function comecarAdicionar() {
    adicionando = true;
    await tick();
    campoNome?.focus();
  }

  function abrir() {
    if (ocupado) return;
    posicionarMenu();
    aberto = true;
  }

  function posicionarMenu() {
    if (!botao) return;
    const rect = botao.getBoundingClientRect();
    const acima = rect.top > innerHeight - rect.bottom;
    const largura = Math.min(248, innerWidth - 16);
    posicao = {
      x: Math.max(8, Math.min(rect.left, innerWidth - largura - 8)),
      borda: acima ? innerHeight - rect.top + 8 : rect.bottom + 8,
      altura: (acima ? rect.top : innerHeight - rect.bottom) - 16,
      acima,
    };
  }

  function fechar(devolverFoco: boolean) {
    aberto = false;
    adicionando = false;
    removendoId = null;
    novoNome = '';
    erroNome = null;
    if (devolverFoco) botao?.focus();
  }

  function escolher(call: Call) {
    onescolher(call);
    fechar(true);
  }

  async function adicionar(e: SubmitEvent) {
    e.preventDefault();
    const invalido = validateCallName(novoNome);
    if (invalido) {
      erroNome = invalido;
      return;
    }
    erroNome = null;
    if (await onadicionar?.(novoNome.trim())) fechar(true);
  }

  function remover(call: Call) {
    if (removendoId !== call.id) {
      removendoId = call.id;
      return;
    }
    removendoId = null;
    onremover?.(call);
    fechar(true);
  }

  function aoClicarFora(e: MouseEvent) {
    if (aberto && raiz && !e.composedPath().includes(raiz)) fechar(false);
  }

  function aoTeclar(e: KeyboardEvent) {
    if (aberto && e.key === 'Escape') {
      e.preventDefault();
      fechar(true);
    }
  }

  const podeRemover = $derived(podeGerenciar && calls.length > 1);
</script>

<svelte:window onclick={aoClicarFora} onkeydown={aoTeclar} onresize={() => { if (aberto) posicionarMenu(); }} />

<div class="seletor" class:aberto bind:this={raiz}>
  <button
    type="button"
    class="botao-sala controle-call"
    bind:this={botao}
    aria-disabled={ocupado}
    aria-haspopup="menu"
    aria-expanded={aberto}
    aria-label={`Trocar chamada: ${atual}`}
    title={`Trocar chamada: ${atual}`}
    onclick={() => {
      if (ocupado) return;
      if (aberto) fechar(false);
      else abrir();
    }}
  >
    <span class="chamada-atual" aria-hidden="true">{atual}</span>
    <Icon name="chevron-down" size={16} />
  </button>
  {#if aberto}
    <div class="menu" style:left={`${posicao.x}px`} style:max-height={`${posicao.altura}px`}
      style:bottom={posicao.acima ? `${posicao.borda}px` : undefined}
      style:top={posicao.acima ? undefined : `${posicao.borda}px`}>
      <div role="menu" aria-label="Calls da roda">
      {#each calls as call (call.id)}
        <div class="item">
          <button
            type="button"
            role="menuitemradio"
            aria-checked={call.id === atualId}
            class:atual={call.id === atualId}
            onclick={() => escolher(call)}
          >
            {call.name}
          </button>
          {#if podeRemover}
            <button
              type="button"
              role="menuitem"
              class="remover"
              class:confirmar={removendoId === call.id}
              aria-label={removendoId === call.id ? `Confirmar remoção de ${call.name}` : `Remover ${call.name}`}
              onclick={() => remover(call)}
            >
              {removendoId === call.id ? 'Confirmar' : '×'}
            </button>
          {/if}
        </div>
      {/each}
      {#if podeGerenciar && !adicionando}
        <button type="button" role="menuitem" class="adicionar" onclick={comecarAdicionar}> + Adicionar call </button>
      {/if}
      </div>
      {#if erro}
        <p class="erro" role="alert">{erro}</p>
      {/if}
      {#if podeGerenciar && adicionando}
          <form class="novo" onsubmit={adicionar}>
            <input
              class="campo"
              type="text"
              maxlength="64"
              autocomplete="off"
              aria-label="Nome da nova call"
              aria-invalid={erroNome ? 'true' : undefined}
              bind:value={novoNome}
              bind:this={campoNome}
            />
            <button type="submit" class="botao botao-primario">Adicionar</button>
            {#if erroNome}
              <p class="erro" role="alert">{erroNome}</p>
            {/if}
          </form>
      {/if}
    </div>
  {/if}
</div>

<style>
  .chamada-atual { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .botao-sala[aria-disabled='true'] {
    opacity: 0.6;
    cursor: default;
  }

  .botao-sala :global(svg) {
    transition: transform 250ms ease;
  }

  .seletor.aberto .botao-sala :global(svg) {
    transform: rotate(180deg);
  }

  .menu {
    position: fixed;
    z-index: 6;
    width: min(248px, calc(100vw - 16px));
    overflow-y: auto;
    padding: 6px;
    border-radius: 12px;
    background: var(--color-placa);
    border: 1px solid var(--color-trilho);
    box-shadow: 0 16px 40px rgb(0 0 0 / 0.5);
    animation: menu-entra 180ms var(--ease-saida);
  }

  @keyframes menu-entra {
    from {
      opacity: 0;
      transform: translateY(-6px) scale(0.98);
    }
  }

  .menu button {
    width: 100%;
    min-height: 44px;
    padding: 10px 12px;
    border: 0;
    border-radius: 8px;
    background: none;
    color: var(--color-nevoa);
    font-size: 15px;
    font-weight: 600;
    text-align: left;
  }

  .item {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .menu .item .remover {
    width: auto;
    min-width: 44px;
    text-align: center;
  }

  .menu .item .remover.confirmar,
  .menu .item .remover:hover {
    color: var(--color-corte);
  }

  .menu .adicionar {
    color: var(--color-giz);
  }

  .novo {
    display: grid;
    gap: 6px;
    padding: 6px;
  }

  .menu .novo button {
    background: var(--color-valvula);
    color: var(--color-valvula-texto);
    text-align: center;
  }

  .erro {
    margin: 4px 8px;
    font-size: 13px;
    color: var(--color-corte);
  }

  .menu button:hover {
    background: var(--color-trilho);
    color: var(--color-giz);
  }

  .menu button.atual {
    color: var(--color-giz);
  }
</style>
