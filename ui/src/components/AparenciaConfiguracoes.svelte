<script lang="ts">
  import type { AuthStore } from '../lib/auth.svelte';
  import { fundo } from '../lib/fundo.svelte';
  import type { PreferenciasInterface } from '../lib/preferencias-interface.svelte';
  import CorDestaque from './CorDestaque.svelte';
  import Icon from './Icon.svelte';

  let { auth, preferencias }: { auth: AuthStore; preferencias: PreferenciasInterface } = $props();
</script>

<section class="aparencia" aria-label="Aparência">
  <h3>Aparência</h3>
  <fieldset>
    <legend>Interface</legend>
    <div class="formatos">
      <label class="formato">
        <input type="radio" name="formato-interface" value="compacta" checked={preferencias.modo === 'compacta'}
          onchange={() => preferencias.setModo('compacta')} />
        <span><strong>Compacta</strong><small>Card, como no login.</small></span>
      </label>
      <label class="formato">
        <input type="radio" name="formato-interface" value="expandida" checked={preferencias.modo === 'expandida'}
          onchange={() => preferencias.setModo('expandida')} />
        <span><strong>Expandida</strong><small>Janela mais ampla.</small></span>
      </label>
    </div>
  </fieldset>
  <CorDestaque {auth} />
  <fieldset>
    <legend>Fundo</legend>
    <div class="fundo">
      <label class="alternar">
        <input type="checkbox" checked={fundo.ligado} onchange={(e) => fundo.alternar(e.currentTarget.checked)} />
        Mostrar fundo ASCII
      </label>
      <button type="button" class="botao" disabled={!fundo.ligado} onclick={() => fundo.embaralhar()}>
        <Icon name="shuffle" size={18} /> Trocar fundo
      </button>
    </div>
  </fieldset>
</section>

<style>
  .aparencia { display: grid; gap: 20px; margin-bottom: 24px; padding-bottom: 24px; border-bottom: 1px solid var(--color-trilho); }
  h3 { margin: 0; color: var(--color-nevoa); font-size: 13px; font-weight: 600; letter-spacing: 0.04em; text-transform: uppercase; }
  fieldset { min-width: 0; padding: 0; margin: 0; border: 0; }
  legend { margin-bottom: 8px; padding: 0; font-size: 14px; font-weight: 600; }
  .formatos { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; }
  .formato { display: flex; align-items: flex-start; gap: 8px; min-width: 0; padding: 12px 10px; border: 1px solid var(--color-trilho); border-radius: 12px; cursor: pointer; }
  .formato:has(input:checked) { border-color: var(--color-valvula-legivel); background: var(--color-valvula-fundo); }
  .formato strong { font-size: 13px; font-weight: 600; }
  .formato small { display: block; margin-top: 4px; color: var(--color-nevoa); font-size: 12px; line-height: 1.4; }
  input { flex: none; width: 16px; height: 16px; margin: 3px 0 0; accent-color: var(--color-valvula-legivel); }
  .fundo { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; }
  .alternar { display: flex; align-items: center; gap: 8px; min-height: 44px; font-size: 14px; cursor: pointer; }
  .alternar input { margin: 0; }
</style>
