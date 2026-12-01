<script lang="ts">
  // Espiar uma roda: vê quem está em cada call sem entrar. Só lê a presença (polling da
  // roda enquanto aberto); nada aqui importa `RoomStore` nem pede token de LiveKit.
  import type { AuthStore } from '../lib/auth.svelte';
  import type { PresenceStore, RodaStore } from '../lib/rodas.svelte';
  import type { Call, Roda } from '../lib/types';
  import Avatar from './Avatar.svelte';
  import Dialog from './Dialog.svelte';

  let {
    auth,
    roda,
    rodas,
    presence,
    onclose,
    onentrar,
  }: {
    auth: AuthStore;
    roda: Roda;
    rodas: RodaStore;
    presence: PresenceStore;
    onclose: () => void;
    onentrar: (call: Call) => void;
  } = $props();

  let aberto = $state(true);
  let fechado = false;

  // Segue as calls da roda ao vivo (WS); a prop só vale até a lista local ter a roda.
  const atual = $derived(rodas.rodas.find((r) => r.id === roda.id) ?? roda);
  const calls = $derived([...atual.calls].sort((a, b) => a.position - b.position));
  const indisponivel = $derived(presence.unavailable.has(roda.id));

  const pessoasDe = (call: Call) => presence.byRoda[roda.id]?.find((p) => p.callId === call.id)?.participants ?? [];

  // Anel em px dentro da caixa do call: mesmo desenho da roda da call (começa à esquerda, sentido horário).
  function disposicao(n: number): { x: number; y: number }[] {
    if (n === 1) return [{ x: 0, y: 0 }];
    if (n === 2) return [{ x: -58, y: 0 }, { x: 58, y: 0 }];
    return Array.from({ length: n }, (_, i) => {
      const a = Math.PI + (i * 2 * Math.PI) / n;
      return { x: Math.round(104 * Math.cos(a)), y: Math.round(58 * Math.sin(a)) };
    });
  }

  function fechar() {
    if (fechado) return;
    fechado = true;
    onclose();
  }

  $effect(() => {
    if (!aberto) fechar();
  });

  $effect(() => {
    if (!aberto) return;
    return presence.watchRoda(roda.id);
  });

  // A roda sumiu da lista (excluída ou o usuário saiu): fecha em vez de espiar um fantasma.
  $effect(() => {
    if (rodas.rodas.length > 0 && !rodas.rodas.some((r) => r.id === roda.id)) fechar();
  });

  function aoTeclar(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      aberto = false;
    }
  }
</script>

<svelte:window onkeydown={aoTeclar} />

<Dialog bind:open={aberto} id="peek" title={atual.name} largo>
  <p class="rotulo">
    <span class="olho" aria-hidden="true">●</span> Espiando — sem áudio
  </p>
  {#if indisponivel}
    <p class="falha" role="status">Presença indisponível no momento.</p>
  {/if}
  <div class="calls">
    {#each calls as call (call.id)}
      {@const pessoas = pessoasDe(call)}
      {@const pontos = disposicao(pessoas.length)}
      <section class="call" aria-label={call.name}>
        <header class="cabeca">
          <div>
            <h3>{call.name}</h3>
            <p class="contagem">{pessoas.length > 0 ? `${pessoas.length} na call` : 'vazia'}</p>
          </div>
          <button type="button" class="botao botao-primario" aria-label="Entrar em {call.name}" onclick={() => onentrar(call)}>
            Entrar
          </button>
        </header>
        <ul class="anel" aria-label="Pessoas em {call.name}">
          {#each pessoas as p, i (p.userId)}
            {@const ponto = pontos[i]}
            {#if ponto}
              <li class="pessoa" style:--dx="{ponto.x}px" style:--dy="{ponto.y}px">
                <Avatar {auth} userId={p.userId} nome={p.displayName} avatarKey={p.avatarKey} tamanho={48} />
                <span class="nome">{p.displayName}</span>
              </li>
            {/if}
          {/each}
        </ul>
      </section>
    {/each}
  </div>
</Dialog>

<style>
  .rotulo {
    margin: -0.5rem 0 1rem;
    font-size: 13px;
    font-weight: 600;
    color: var(--color-nevoa);
  }

  .olho {
    color: var(--color-sinal);
  }

  .falha {
    margin: 0 0 1rem;
    font-size: 13px;
    color: var(--color-corte);
  }

  .calls {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
    gap: 14px;
  }

  .call {
    padding: 12px;
    border: 1px solid var(--color-trilho);
    border-radius: var(--radius-botao);
    background: var(--color-placa);
  }

  .cabeca {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  h3 {
    margin: 0;
    font-size: 16px;
    font-weight: 700;
  }

  .contagem {
    margin: 0;
    font-size: 12px;
    color: var(--color-nevoa);
  }

  .anel {
    position: relative;
    height: 190px;
    margin: 8px 0 0;
    padding: 0;
    list-style: none;
  }

  .pessoa {
    position: absolute;
    display: grid;
    justify-items: center;
    gap: 2px;
    left: 50%;
    top: 50%;
    transform: translate(calc(-50% + var(--dx)), calc(-50% + var(--dy)));
    animation: aparecer 300ms var(--ease-mola);
  }

  .nome {
    max-width: 84px;
    font-size: 11px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  @keyframes aparecer {
    from {
      opacity: 0;
      transform: translate(calc(-50% + var(--dx)), calc(-50% + var(--dy))) scale(0.8);
    }
  }
</style>
