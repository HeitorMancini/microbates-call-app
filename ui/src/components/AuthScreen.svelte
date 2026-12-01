<script lang="ts">
  // Tela de entrada com conta: cadastro/login (sem servidor/sala — isso é escolhido
  // depois, na home). Mesma identidade visual do antigo formulário de nome/senha da
  // sala (LogoMicro, blob de prévia, BotaoEntrar, fundo embaralhável).
  import { blobatar } from 'blobatar';
  import { Blobatar } from '@blobatar/svelte';
  import type { AuthStore } from '../lib/auth.svelte';
  import { corDoBlob, destaqueDe, type Destaque } from '../lib/cor';
  import { fundo } from '../lib/fundo.svelte';
  import { arrastavel } from '../lib/janela';
  import { aplicarDestaque } from '../lib/tema';
  import { hasErrors, validateLogin, validateRegister } from '../lib/validation';
  import BotaoEntrar from './BotaoEntrar.svelte';
  import Icon from './Icon.svelte';
  import LogoMicro from './LogoMicro.svelte';

  const ESPERA_MS = 500;

  type Modo = 'login' | 'register';

  let { auth, saindo = false }: { auth: AuthStore; saindo?: boolean } = $props();

  let modo = $state<Modo>('login');
  let username = $state('');
  let email = $state('');
  let password = $state('');
  let esperando = $state(false);
  let blob = $state<{ svg: string; name: string; destaque: Destaque } | null>(null);
  let erros = $state<Partial<Record<'username' | 'email' | 'password', string>>>({});
  let campoUsername: HTMLInputElement | undefined = $state();
  let campoEmail: HTMLInputElement | undefined = $state();
  let timer: ReturnType<typeof setTimeout> | undefined;

  function gerar(nome: string): { svg: string; name: string; destaque: Destaque } | null {
    const limpo = nome.trim();
    if (!limpo) return null;
    const svg = blobatar(limpo);
    return { svg, name: limpo, destaque: destaqueDe(corDoBlob(svg)) };
  }

  const destaque = $derived(esperando ? null : (blob?.destaque ?? null));
  const busy = $derived(auth.busy);

  $effect(() => aplicarDestaque(destaque));
  $effect(() => () => clearTimeout(timer));

  function confirmarUsername() {
    clearTimeout(timer);
    blob = gerar(username);
    esperando = false;
  }

  function digitouUsername() {
    esperando = true;
    clearTimeout(timer);
    timer = setTimeout(confirmarUsername, ESPERA_MS);
  }

  function alternarModo() {
    modo = modo === 'login' ? 'register' : 'login';
    erros = {};
    auth.error = null;
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    if (modo === 'register') {
      confirmarUsername();
      const v = validateRegister({ username, email, password });
      erros = v;
      if (hasErrors(v)) {
        (v.username ? campoUsername : campoEmail)?.focus();
        return;
      }
      await auth.signUp(username.trim(), email.trim(), password);
    } else {
      const v = validateLogin({ email, password });
      erros = v;
      if (hasErrors(v)) {
        campoEmail?.focus();
        return;
      }
      await auth.signIn(email.trim(), password);
    }
  }
</script>

<main class="entrada" class:saindo use:arrastavel>
  <div class="fosco" aria-hidden="true"></div>

  <button type="button" class="embaralhar" aria-label="Trocar fundo" title="Trocar fundo" onclick={() => fundo.embaralhar()}>
    <Icon name="shuffle" size={16} />
  </button>

  <form class="card" novalidate onsubmit={submit} aria-labelledby="titulo-app">
    <h1 id="titulo-app" class="titulo">
      <span class="sr-only">μChat</span>
      <LogoMicro tamanho={110} />
    </h1>

    {#if modo === 'register'}
      <div class="palco">
        <div class="avatar" class:esperando aria-hidden="true">
          {#if blob}
            {#key blob.svg}
              <Blobatar class="blob-entrada" name={blob.name} animate="always" />
            {/key}
          {:else}
            <span class="vazio"></span>
          {/if}
        </div>
      </div>
    {/if}

    <div class="campos">
      {#if modo === 'register'}
        <label class="sr-only" for="campo-username">Nome de usuário</label>
        <input
          bind:this={campoUsername}
          id="campo-username"
          class="campo-entrada"
          name="username"
          type="text"
          placeholder="Nome de usuário"
          autocomplete="username"
          spellcheck="false"
          bind:value={username}
          oninput={digitouUsername}
          aria-invalid={erros.username ? 'true' : undefined}
          aria-describedby={erros.username ? 'username-erro' : undefined}
          required
        />
        {#if erros.username}
          <p class="erro" id="username-erro">
            <Icon name="alert" size={14} />
            {erros.username}
          </p>
        {/if}
      {/if}

      <label class="sr-only" for="campo-email">E-mail</label>
      <input
        bind:this={campoEmail}
        id="campo-email"
        class="campo-entrada"
        name="email"
        type="email"
        placeholder="E-mail"
        autocomplete="email"
        bind:value={email}
        aria-invalid={erros.email ? 'true' : undefined}
        aria-describedby={erros.email ? 'email-erro' : undefined}
        required
      />
      {#if erros.email}
        <p class="erro" id="email-erro">
          <Icon name="alert" size={14} />
          {erros.email}
        </p>
      {/if}

      <label class="sr-only" for="campo-password">Senha</label>
      <input
        id="campo-password"
        class="campo-entrada"
        name="password"
        type="password"
        placeholder="Senha"
        autocomplete={modo === 'register' ? 'new-password' : 'current-password'}
        bind:value={password}
        aria-invalid={erros.password ? 'true' : undefined}
        aria-describedby={erros.password ? 'password-erro' : undefined}
        required
      />
      {#if erros.password}
        <p class="erro" id="password-erro">
          <Icon name="alert" size={14} />
          {erros.password}
        </p>
      {/if}

      {#if auth.error}
        <p class="falha" role="alert">
          <Icon name="alert" size={16} />
          <span>{auth.error}</span>
        </p>
      {/if}

      <div class="acao">
        <BotaoEntrar
          {destaque}
          ocupado={busy}
          rotulo={busy ? (modo === 'register' ? 'Criando conta…' : 'Entrando…') : modo === 'register' ? 'Criar conta' : 'Entrar'}
        />
      </div>

      <button type="button" class="alternar" onclick={alternarModo}>
        {modo === 'register' ? 'Já tenho uma conta' : 'Criar uma conta'}
      </button>
    </div>
  </form>
</main>

<style>
  .entrada {
    position: relative;
    height: 100%;
    overflow: hidden;
  }

  .embaralhar {
    position: absolute;
    top: 10px;
    left: 12px;
    z-index: 6;
    width: 28px;
    height: 28px;
    display: grid;
    place-items: center;
    border-radius: 8px;
    border: 1px solid rgb(255 255 255 / 0.12);
    background: rgb(8 8 10 / 0.55);
    color: var(--color-nevoa);
    transition:
      background-color 160ms ease,
      color 160ms ease;
  }

  .embaralhar:hover {
    background: rgb(8 8 10 / 0.85);
    color: var(--color-giz);
  }

  .fosco {
    position: absolute;
    inset: 0;
    backdrop-filter: blur(1.5px);
    transition: opacity 380ms ease;
  }

  .saindo .fosco {
    opacity: 0;
  }

  .card {
    position: relative;
    height: 100%;
    box-sizing: border-box;
    padding: 40px 32px 32px;
    display: flex;
    flex-direction: column;
    align-items: center;
    overflow-y: auto;
    transition:
      opacity 300ms ease,
      transform 380ms var(--ease-saida);
  }

  .saindo .card {
    opacity: 0;
    transform: scale(1.06);
  }

  .titulo {
    margin: 0 0 8px;
    line-height: 0;
  }

  .palco {
    display: grid;
    place-items: center;
    min-height: 96px;
    padding-bottom: 12px;
  }

  .avatar {
    width: 80px;
    height: 80px;
    display: grid;
    place-items: center;
  }

  .campos {
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .avatar :global(.blob-entrada) {
    display: block;
    width: 80px;
    height: 80px;
    animation: brotar 350ms var(--ease-mola);
    transition:
      opacity 300ms,
      filter 300ms,
      transform 300ms;
  }

  .esperando :global(.blob-entrada) {
    opacity: 0.3;
    filter: grayscale(1);
    transform: scale(0.92);
  }

  @keyframes brotar {
    from {
      transform: scale(0.7);
      opacity: 0;
    }
  }

  .vazio {
    width: 68px;
    height: 68px;
    border-radius: 50%;
    border: 2px dashed #3a3a40;
  }

  .campo-entrada {
    width: 100%;
    min-height: 44px;
    padding: 0 14px;
    box-sizing: border-box;
    border-radius: 9px;
    border: 1px solid rgb(255 255 255 / 0.12);
    background: rgb(8 8 10 / 0.55);
    color: var(--color-giz);
    font-size: 15px;
    outline: none;
    transition:
      border-color 300ms,
      box-shadow 300ms;
  }

  .campo-entrada::placeholder {
    color: #85858d;
  }

  .campo-entrada:focus-visible {
    border-color: var(--color-valvula);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--color-valvula) 25%, transparent);
  }

  .campo-entrada[aria-invalid='true'] {
    border-color: var(--color-corte);
  }

  .erro,
  .falha {
    display: flex;
    gap: 6px;
    align-items: flex-start;
    align-self: stretch;
    margin: -6px 0 0;
    font-size: 13px;
    color: var(--color-corte);
  }

  .falha {
    margin: 0;
    padding: 8px 10px;
    border-radius: 9px;
    background: rgb(20 8 10 / 0.75);
    color: var(--color-giz);
  }

  .falha :global(svg),
  .erro :global(svg) {
    flex: none;
    margin-top: 2px;
    color: var(--color-corte);
  }

  .acao {
    margin-top: 8px;
    width: 100%;
  }

  .alternar {
    margin-top: 4px;
    padding: 6px;
    border: none;
    background: none;
    color: var(--color-nevoa);
    font-size: 13px;
    font-weight: 600;
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .alternar:hover {
    color: var(--color-giz);
  }
</style>
