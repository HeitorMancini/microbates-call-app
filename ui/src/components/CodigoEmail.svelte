<script lang="ts">
  let { value, disabled = false, error = null, onchange }: {
    value: string; disabled?: boolean; error?: string | null; onchange: (code:string)=>void;
  } = $props();
  let invalid = $state<string | null>(null);
  const inputs = $state<HTMLInputElement[]>([]);
  const message = $derived(invalid ?? error);
  const id = $props.id();

  function distribute(text: string): boolean {
    const digits = text.replace(/[\s-]/g,'');
    if (!/^[0-9]{6}$/.test(digits)) {
      invalid = 'Cole os seis dígitos do código, sem letras.';
      return false;
    }
    invalid = null;
    onchange(digits);
    inputs[5]?.focus();
    return true;
  }

  function change(index: number, event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    if (input.value.length>1) {
      distribute(input.value);
      input.value = value[index]?.trim() ?? '';
      return;
    }
    if (!/^[0-9]?$/.test(input.value)) {
      invalid = 'Use apenas dígitos de 0 a 9.';
      input.value = value[index]?.trim() ?? '';
      return;
    }
    invalid = null;
    const digits = value.padEnd(6,' ').split('');
    digits[index] = input.value || ' ';
    onchange(digits.join('').trimEnd());
    if (input.value && index<5) inputs[index+1]?.focus();
  }

  function keydown(index: number, event: KeyboardEvent) {
    if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
      event.preventDefault();
      inputs[Math.max(0,Math.min(5,index+(event.key==='ArrowLeft'?-1:1)))]?.focus();
    } else if (event.key === 'Backspace' || event.key === 'Delete') {
      event.preventDefault();
      const target = event.key==='Backspace' && !value[index]?.trim() ? Math.max(0,index-1) : index;
      const digits = value.padEnd(6,' ').split('');
      digits[target] = ' ';
      invalid = null;
      onchange(digits.join('').trimEnd());
      inputs[target]?.focus();
    }
  }
</script>

<fieldset disabled={disabled}>
  <legend class="sr-only">Código de verificação do e-mail</legend>
  <div class="digitos">
    {#each [0,1,2,3,4,5] as index (index)}
      <label class="sr-only" for="{id}-{index}">Dígito {index+1} de 6</label>
      <input
        bind:this={inputs[index]}
        id="{id}-{index}"
        type="text"
        inputmode="numeric"
        autocomplete={index===0?'one-time-code':'off'}
        maxlength={index===0?6:1}
        value={value[index]?.trim() ?? ''}
        aria-invalid={message?'true':undefined}
        aria-describedby={message?`${id}-erro`:undefined}
        oninput={(event)=>change(index,event)}
        onkeydown={(event)=>keydown(index,event)}
        onfocus={(event)=>event.currentTarget.select()}
        onpaste={(event)=>{
          event.preventDefault();
          distribute(event.clipboardData?.getData('text/plain') ?? '');
        }}
      />
    {/each}
  </div>
  {#if message}<p id="{id}-erro" class="erro" role="alert">{message}</p>{/if}
</fieldset>

<style>
  fieldset { border:0; padding:0; margin:0; min-inline-size:0; }
  .digitos { display:grid; grid-template-columns:repeat(6,minmax(0,1fr)); gap:clamp(4px,1.5vw,10px); }
  input { width:100%; min-width:0; height:54px; padding:0; border:1px solid var(--color-trilho);
    border-radius:var(--radius-botao); background:var(--color-casco); color:var(--color-giz);
    font:600 1.5rem/1 monospace; text-align:center; caret-color:var(--color-valvula); }
  input:focus-visible { outline:2px solid var(--color-valvula); outline-offset:2px; }
  input[aria-invalid='true'] { border-color:var(--color-corte); }
  input:disabled { opacity:.6; }
  .erro { color:var(--color-corte); font-size:.875rem; line-height:1.5; margin:.75rem 0 0; }
</style>
