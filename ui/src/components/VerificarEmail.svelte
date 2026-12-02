<script lang="ts">
  import type { AuthStore } from '../lib/auth.svelte';
  import CodigoEmail from './CodigoEmail.svelte';
  import Dialog from './Dialog.svelte';

  let { auth, onvoltar }: { auth:AuthStore; onvoltar:(destination:'login'|'register')=>void } = $props();
  let code = $state('');
  let now = $state(Date.now());
  let generation = '';
  const pending = $derived(auth.pendingRegistration);
  const busy = $derived(auth.registrationStep !== 'code');
  const resendSeconds = $derived(pending ? Math.max(0,Math.ceil((Date.parse(pending.resendAvailableAt)-now)/1000)) : 0);
  const expired = $derived(pending ? now>=Date.parse(pending.expiresAt) : false);

  $effect(()=>{
    const current = pending ? `${pending.verificationId}:${pending.generation}` : '';
    if (current !== generation) {
      generation = current;
      code = '';
    }
    if (!pending) return;
    now = Date.now();
    const timer = setInterval(()=>{now=Date.now();},250);
    return ()=>clearInterval(timer);
  });

  function close() {
    code = '';
    auth.cancelRegistration();
    onvoltar('register');
  }

  async function verify(event: SubmitEvent) {
    event.preventDefault();
    if (busy || !/^[0-9]{6}$/.test(code)) return;
    const outcome = await auth.verifyEmail(code);
    if (outcome === 'loginRequired' || outcome === 'restartRequired') {
      code = '';
      onvoltar(outcome === 'loginRequired'?'login':'register');
    }
  }

  async function resend() {
    if (busy || resendSeconds>0) return;
    const outcome = await auth.resendVerification();
    if (outcome === 'ready') code = '';
    else if (outcome === 'restartRequired') {
      code = '';
      onvoltar('register');
    }
  }
</script>

<div class="verificar-email" data-sem-arrasto>
  <Dialog
    title="Verifique seu e-mail"
    id="verificar-email"
    bind:open={() => auth.registrationStep !== 'idle', (open) => {
      if (!open && auth.registrationStep !== 'idle') close();
    }}
  >
    {#if pending}
      <form class="verificacao" onsubmit={verify} aria-busy={busy}>
        <p class="orientacao" role="status">
          {#if pending.delivery === 'sent'}
            Envio aceito. Confira sua caixa de entrada e o spam para encontrar o código de seis dígitos.
          {:else if pending.delivery === 'failed'}
            O envio não foi aceito. Aguarde para tentar reenviar o código.
          {:else}
            Não foi possível confirmar o envio. Se o código chegar, você pode usá-lo ou aguardar para reenviar.
          {/if}
        </p>
        <CodigoEmail value={code} disabled={busy} error={auth.registrationError} onchange={(value)=>{code=value;}} />
        {#if expired}<p class="prazo">Código expirado. Reenvie para continuar.</p>{/if}
        <button type="submit" class="botao botao-primario" disabled={busy || expired || !/^[0-9]{6}$/.test(code)}>OK</button>
        <div class="reenvio">
          <button type="button" class="botao" disabled={busy || resendSeconds>0} onclick={resend}>Reenviar código</button>
          {#if resendSeconds>0}<span>Disponível em {Math.floor(resendSeconds/60)}:{String(resendSeconds%60).padStart(2,'0')}</span>{/if}
        </div>
      </form>
    {:else}
      <p class="orientacao" role="status">Preparando verificação…</p>
    {/if}
  </Dialog>
</div>

<style>
  .verificar-email :global(.painel-dialogo) { background:var(--color-placa); }
  .verificacao { display:grid; gap:1.25rem; }
  .orientacao, .prazo { margin:0; color:var(--color-nevoa); line-height:1.6; font-size:.9375rem; }
  .reenvio { display:grid; gap:.625rem; text-align:center; }
  .reenvio span { color:var(--color-nevoa); font-size:.8125rem; font-variant-numeric:tabular-nums; }
  .botao { min-height:44px; width:100%; }
</style>
