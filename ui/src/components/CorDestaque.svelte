<script lang="ts">
  import { onDestroy } from 'svelte';
  import type { AuthStore } from '../lib/auth.svelte';
  import { destaqueExato } from '../lib/cor';
  import { aplicarDestaque, destaqueDoPerfil } from '../lib/tema';

  let { auth }: { auth: AuthStore } = $props();
  const cores = [
    { nome: 'Rosa', hex: '#ff5c8a' },
    { nome: 'Âmbar', hex: '#ffb547' },
    { nome: 'Menta', hex: '#7fe0be' },
    { nome: 'Azul', hex: '#6fa8ff' },
    { nome: 'Coral', hex: '#ff8a7a' },
  ];
  let rascunho = $state<string | null>(null);
  let salvando = $state(false);
  let erro = $state<string | null>(null);
  let montado = true;
  const usuario = $derived(auth.status === 'signedIn' ? auth.user : null);
  const automatica = $derived(destaqueDoPerfil(usuario?.username ?? '', null));
  const selecionada = $derived(rascunho ?? usuario?.accentColor ?? null);
  const hex = $derived((selecionada ?? automatica.cor).toUpperCase());

  function restaurar() {
    const atual = auth.status === 'signedIn' ? auth.user : null;
    aplicarDestaque(atual ? destaqueDoPerfil(atual.username, atual.accentColor) : null);
  }

  $effect(() => {
    restaurar();
    rascunho = null;
    erro = null;
  });
  onDestroy(() => {
    montado = false;
    restaurar();
  });

  function previsualizar(e: Event) {
    if (!usuario || salvando || auth.busy) return;
    rascunho = (e.currentTarget as HTMLInputElement).value;
    aplicarDestaque(destaqueExato(rascunho));
  }

  async function salvar(accentColor: string | null) {
    const conta = usuario;
    if (!conta || salvando || auth.busy) return;
    salvando = true;
    erro = null;
    const ok = await auth.updateProfile({ accentColor });
    if (!montado || auth.status !== 'signedIn' || auth.user?.id !== conta.id) return;
    salvando = false;
    rascunho = null;
    restaurar();
    if (!ok) erro = auth.error ?? 'Não foi possível salvar a cor.';
  }
</script>

<fieldset disabled={!usuario || salvando || auth.busy}>
  <legend>Cor de destaque</legend>
  <div class="cores">
    <button type="button" class="cor" aria-label="Cor do blob" aria-pressed={selecionada === null} onclick={() => salvar(null)}>
      <span class="amostra auto" style:--cor={automatica.cor} style:color={automatica.texto}>A</span>
    </button>
    {#each cores as c (c.hex)}
      <button type="button" class="cor" aria-label={c.nome} title={c.nome} aria-pressed={selecionada?.toLowerCase() === c.hex} onclick={() => salvar(c.hex)}>
        <span class="amostra" style:--cor={c.hex}></span>
      </button>
    {/each}
  </div>
  <label class="personalizada">
    Cor personalizada
    <input type="color" value={hex} oninput={previsualizar} onchange={(e) => salvar(e.currentTarget.value)} />
    <output aria-label="Cor selecionada">{hex}</output>
  </label>
</fieldset>
{#if erro}<p class="erro" role="alert">{erro}</p>{/if}

<style>
  fieldset { min-width: 0; margin: 0; padding: 0; border: 0; }
  legend { padding: 0; color: var(--color-nevoa); font-size: 13px; }
  .cores { display: flex; flex-wrap: wrap; gap: 2px; margin: 8px 0; }
  .cor { display: grid; place-items: center; width: 44px; height: 44px; padding: 0; border: 0; border-radius: 50%; background: none; }
  .amostra { display: grid; place-items: center; width: 28px; height: 28px; border: 1px solid #ffffff44; border-radius: 50%; background: var(--cor); font-size: 13px; font-weight: 800; transition: transform 160ms var(--ease-mola); }
  .auto { background: conic-gradient(from 0deg, var(--cor), #ffffff44, var(--cor)); }
  .cor:hover:not(:disabled) .amostra { transform: scale(1.12); }
  .cor[aria-pressed='true'] .amostra { outline: 2px solid var(--color-giz); outline-offset: 3px; }
  .personalizada { display: flex; align-items: center; flex-wrap: wrap; gap: 10px; font-size: 13px; }
  input { width: 44px; height: 36px; padding: 3px; border: 1px solid var(--color-trilho); border-radius: 8px; background: var(--color-placa); }
  output { color: var(--color-nevoa); font-variant-numeric: tabular-nums; }
  .erro { margin: 8px 0 0; color: var(--color-corte); font-size: 13px; }
</style>
