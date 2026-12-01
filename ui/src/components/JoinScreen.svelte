<script lang="ts">
  // Placeholder mínimo: a tela de entrada de verdade (cadastro/login + convite) é a Tarefa 8.
  // Esta versão só existe para o app compilar sem o formulário antigo de nome/senha da sala.
  import { arrastavel } from '../lib/janela';
  import type { RoomStore } from '../lib/room.svelte';
  import LogoMicro from './LogoMicro.svelte';

  let { store: _store, saindo = false }: { store: RoomStore; saindo?: boolean } = $props();
</script>

<main class="entrada" class:saindo use:arrastavel>
  <div class="card">
    <h1 id="titulo-app" class="titulo">
      <span class="sr-only">μChat</span>
      <LogoMicro tamanho={130} />
    </h1>
    <p class="aviso">A tela de entrada com conta está chegando.</p>
  </div>
</main>

<style>
  .entrada {
    position: relative;
    height: 100%;
    overflow: hidden;
  }

  .card {
    position: relative;
    height: 100%;
    box-sizing: border-box;
    padding: 40px 32px 32px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 16px;
    transition:
      opacity 300ms ease,
      transform 380ms var(--ease-saida);
  }

  .saindo .card {
    opacity: 0;
    transform: scale(1.06);
  }

  .titulo {
    margin: 0;
    line-height: 0;
  }

  .aviso {
    margin: 0;
    color: var(--color-nevoa);
    font-size: 14px;
    text-align: center;
  }
</style>
