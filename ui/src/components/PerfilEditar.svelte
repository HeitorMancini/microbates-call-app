<script lang="ts">
  import { blobatar } from 'blobatar';
  import type { AuthStore } from '../lib/auth.svelte';
  import { corDoBlob, destaqueDe } from '../lib/cor';
  import { FOTO_TIPOS, prepararFoto } from '../lib/foto';

  let { auth, onconfiguracoes }: { auth: AuthStore; onconfiguracoes: () => void } = $props();

  const CORES = [
    { nome: 'Rosa', hex: '#ff5c8a' },
    { nome: 'Âmbar', hex: '#ffb547' },
    { nome: 'Menta', hex: '#7fe0be' },
    { nome: 'Azul', hex: '#6fa8ff' },
    { nome: 'Violeta', hex: '#b58cff' },
  ];

  const usuario = $derived(auth.user);
  const corAutomatica = $derived(usuario ? destaqueDe(corDoBlob(blobatar(usuario.username))).cor : '#6a6a72');

  let nome = $derived(auth.user?.displayName ?? '');
  let erro = $state<string | null>(null);
  let salvando = false;

  async function salvarNome() {
    const atual = auth.user;
    if (!atual || salvando) return;
    const novo = nome.trim();
    if (novo === atual.displayName) {
      nome = atual.displayName;
      return;
    }
    const tamanho = [...novo].length;
    if (tamanho < 1 || tamanho > 64) {
      erro = 'O nome deve ter de 1 a 64 caracteres.';
      return;
    }
    salvando = true;
    const ok = await auth.updateProfile({ displayName: novo });
    salvando = false;
    if (ok) erro = null;
    else erro = auth.error ?? 'Não foi possível salvar o nome.';
    nome = auth.user?.displayName ?? atual.displayName;
  }

  function aoTeclarNome(e: KeyboardEvent) {
    if (e.key === 'Enter') {
      e.preventDefault();
      void salvarNome();
    } else if (e.key === 'Escape') {
      nome = auth.user?.displayName ?? '';
      erro = null;
    }
  }

  async function escolherCor(cor: string | null) {
    if (!usuario || cor === usuario.accentColor) return;
    const ok = await auth.updateProfile({ accentColor: cor });
    erro = ok ? null : (auth.error ?? 'Não foi possível salvar a cor.');
  }

  async function aoEscolherFoto(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const arquivo = input.files?.[0];
    input.value = '';
    if (!arquivo) return;
    try {
      const preparada = await prepararFoto(arquivo);
      const ok = await auth.uploadAvatar(preparada);
      erro = ok ? null : (auth.error ?? 'Não foi possível enviar a foto.');
    } catch (err) {
      erro = err instanceof Error ? err.message : 'Não foi possível enviar a foto.';
    }
  }

  async function removerFoto() {
    const ok = await auth.removeAvatar();
    erro = ok ? null : (auth.error ?? 'Não foi possível remover a foto.');
  }
</script>

<div class="editar">
  <div class="foto">
    <label class="botao trocar">
      Trocar foto
      <input class="sr-only" type="file" accept={FOTO_TIPOS.join(',')} onchange={aoEscolherFoto} />
    </label>
    <button type="button" class="botao" disabled={!usuario?.hasAvatar || auth.busy} onclick={removerFoto}>
      Remover
    </button>
  </div>

  <div class="campo-grupo">
    <label for="perfil-nome">Nome de exibição</label>
    <input
      id="perfil-nome"
      class="campo"
      type="text"
      autocomplete="off"
      bind:value={nome}
      onblur={salvarNome}
      onkeydown={aoTeclarNome}
      aria-invalid={erro ? 'true' : undefined}
    />
  </div>

  <div class="campo-grupo">
    <span id="perfil-cor">Cor de destaque</span>
    <div class="cores" role="radiogroup" aria-labelledby="perfil-cor">
      <button
        type="button"
        class="cor"
        role="radio"
        aria-checked={usuario?.accentColor === null}
        aria-label="Automática"
        title="Automática (vem do seu avatar)"
        onclick={() => escolherCor(null)}
      >
        <span class="amostra auto" style:--cor={corAutomatica}>A</span>
      </button>
      {#each CORES as c (c.hex)}
        <button
          type="button"
          class="cor"
          role="radio"
          aria-checked={usuario?.accentColor?.toLowerCase() === c.hex}
          aria-label={c.nome}
          title={c.nome}
          onclick={() => escolherCor(c.hex)}
        >
          <span class="amostra" style:--cor={c.hex}></span>
        </button>
      {/each}
    </div>
  </div>

  {#if erro}
    <p class="erro" role="alert">{erro}</p>
  {/if}

  <div class="rodape">
    <button type="button" class="botao" onclick={onconfiguracoes}>Configurações completas</button>
    <button type="button" class="botao sair" onclick={() => auth.signOut()}>Sair da conta</button>
  </div>
</div>

<style>
  .editar {
    display: grid;
    gap: 14px;
  }

  .foto,
  .rodape {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .trocar:focus-within {
    outline: 3px solid var(--color-valvula);
    outline-offset: 3px;
  }

  .campo-grupo {
    display: grid;
    gap: 6px;
    font-size: 13px;
    color: var(--color-nevoa);
  }

  .cores {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
  }

  .cor {
    width: 44px;
    height: 44px;
    display: grid;
    place-items: center;
    padding: 0;
    border: 0;
    background: none;
    border-radius: 50%;
  }

  .amostra {
    width: 28px;
    height: 28px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background: var(--cor);
    color: #0b0b0c;
    font-size: 13px;
    font-weight: 800;
    transition: transform 160ms var(--ease-mola);
  }

  .auto {
    background: conic-gradient(from 0deg, var(--cor), #ffffff44, var(--cor));
  }

  .cor:hover .amostra {
    transform: scale(1.12);
  }

  .cor[aria-checked='true'] .amostra {
    outline: 3px solid var(--color-giz);
    outline-offset: 3px;
  }

  .erro {
    margin: 0;
    font-size: 13px;
    color: var(--color-corte);
  }

  .sair:hover:not(:disabled) {
    color: var(--color-corte);
  }
</style>
