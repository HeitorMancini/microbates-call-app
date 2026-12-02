<script lang="ts">
  import { Blobatar } from '@blobatar/svelte';
  import { blobatar } from 'blobatar';
  import { onMount } from 'svelte';
  import { prefersReducedMotion } from 'svelte/motion';
  import Dialog from '../components/Dialog.svelte';
  import FundoAscii from '../components/FundoAscii.svelte';
  import Icon from '../components/Icon.svelte';
  import LogoMicro from '../components/LogoMicro.svelte';
  import { fundo } from '../lib/fundo.svelte';
  import { corDoBlob, destaqueDe } from '../lib/cor';
  import { aplicarDestaque } from '../lib/tema';

  const CHAVE_COR = 'microchat:preview:accent';
  const CHAVE_INTERFACE = 'microchat:preview:interface';
  const CORES = [
    { nome: 'Rosa', hex: '#ff5c8a' },
    { nome: 'Âmbar', hex: '#ffb547' },
    { nome: 'Menta', hex: '#7fe0be' },
    { nome: 'Azul', hex: '#6fa8ff' },
    { nome: 'Coral', hex: '#ff8a7a' },
  ];

  onMount(() => {
    fundo.embaralhar();
    try {
      const salva = localStorage.getItem(CHAVE_COR);
      if (salva && /^#[0-9a-f]{6}$/i.test(salva)) corPersonalizada = salva;
      const interfaceSalva = localStorage.getItem(CHAVE_INTERFACE);
      if (interfaceSalva === 'compacta' || interfaceSalva === 'expandida') modoInterface = interfaceSalva;
    } catch {
      // Sem armazenamento, a escolha continua funcionando nesta página.
    }
    return () => aplicarDestaque(null);
  });

  // Protótipo isolado: nenhum dos controles faz requisições ao backend.
  let nome = $state('heitor');
  let nomeEditado = $state('heitor');
  let amigos = $state(false);
  let nomes = $state(['sheesh']);
  let novaRoda = $state('');
  let erro = $state('');
  let aviso = $state('');
  let aberta = $state(false);
  let painel = $state<'criar' | 'convite' | 'perfil' | 'call' | 'chat' | 'ajustes'>('criar');
  let selecionada = $state('sheesh');
  let mensagem = $state('');
  let mensagens = $state<string[]>([]);
  let mostrarFundo = $state(true);
  let modoInterface = $state<'compacta' | 'expandida'>('expandida');
  let corPersonalizada = $state<string | null>(null);
  const corAutomatica = $derived(destaqueDe(corDoBlob(blobatar(nome))));
  const destaque = $derived(corPersonalizada ? destaqueManual(corPersonalizada) : corAutomatica);
  $effect(() => aplicarDestaque(destaque));
  const participantes = ['ana', 'leo', 'bia'];
  const titulo = $derived(
    painel === 'criar' ? 'Criar roda'
      : painel === 'convite' ? 'Entrar com convite'
        : painel === 'perfil' ? 'Seu perfil'
          : painel === 'ajustes' ? 'Configurações'
            : painel === 'chat' ? `Chat · ${selecionada}` : selecionada,
  );

  function destaqueManual(cor: string) {
    const canais = cor.slice(1).match(/../g)!.map((hex) => {
      const valor = parseInt(hex, 16) / 255;
      return valor <= 0.04045 ? valor / 12.92 : ((valor + 0.055) / 1.055) ** 2.4;
    });
    const luminancia = 0.2126 * canais[0] + 0.7152 * canais[1] + 0.0722 * canais[2];
    return { cor, texto: luminancia > 0.179 ? '#0b0b0c' : '#ffffff' };
  }

  function escolherCor(cor: string | null) {
    corPersonalizada = cor;
    try {
      if (cor) localStorage.setItem(CHAVE_COR, cor);
      else localStorage.removeItem(CHAVE_COR);
    } catch {
      // A prévia não depende de acesso ao armazenamento.
    }
  }

  function escolherInterface(modo: typeof modoInterface) {
    modoInterface = modo;
    try {
      localStorage.setItem(CHAVE_INTERFACE, modo);
    } catch {
      // A prévia não depende de acesso ao armazenamento.
    }
  }

  function abrir(tipo: typeof painel, roda = selecionada) {
    painel = tipo;
    selecionada = roda;
    nomeEditado = nome;
    novaRoda = '';
    erro = '';
    aberta = true;
  }

  function criar(event: SubmitEvent) {
    event.preventDefault();
    const novo = novaRoda.trim();
    if (!novo) {
      erro = 'Dê um nome para sua roda.';
      return;
    }
    nomes = [...nomes, novo];
    aberta = false;
    aviso = 'Roda adicionada somente a esta prévia.';
  }

  function salvarPerfil(event: SubmitEvent) {
    event.preventDefault();
    if (!nomeEditado.trim()) return;
    nome = nomeEditado.trim();
    aberta = false;
  }

  function enviar(event: SubmitEvent) {
    event.preventDefault();
    if (!mensagem.trim()) return;
    mensagens = [...mensagens, mensagem.trim()];
    mensagem = '';
  }
</script>

<div class="cenario" class:sem-fundo={!mostrarFundo}><FundoAscii escuro /></div>

<div class="area-interface">
<div class="janela" class:compacta={modoInterface === 'compacta'}>
  <header class="barra">
    <a class="pular" href="#suas-rodas">Ir para suas rodas</a>
    <a class="marca" href="/?mock=1" aria-label="Voltar à prévia do login"><LogoMicro tamanho={36} /></a>
    <div class="barra-acoes">
      <span class="barra-nota">Bom ter você por aqui.</span>
      <button type="button" class="icone" aria-label="Trocar fundo" title="Trocar fundo" onclick={() => fundo.embaralhar()}>
        <Icon name="shuffle" size={17} />
      </button>
    </div>
  </header>

  <div class="corpo">
    <aside class="lateral" aria-label="Seu perfil">
      <div class="perfil">
        <div class="avatar">
          {#if prefersReducedMotion.current}
            <Blobatar name={nome} />
          {:else}
            <Blobatar name={nome} animate="always" />
          {/if}
        </div>
        <div class="identidade">
          <div class="linha-nome">
            <strong>{nome}</strong>
            <button type="button" class="icone editar" aria-label="Editar perfil" title="Editar perfil" onclick={() => abrir('perfil')}>
              <svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="m15 4 5 5M4 20l5-1L21 7a2.1 2.1 0 0 0-5-5L4 14v6Z" />
              </svg>
            </button>
          </div>
          <span class="disponivel"><span></span> Disponível</span>
        </div>
      </div>

      <div class="lateral-rodape">
        <button type="button" class="ajustes" aria-label="Configurações" onclick={() => abrir('ajustes')}>
          <Icon name="settings" size={18} /><span>Configurações</span>
        </button>
        <a class="ajustes voltar" href="/?mock=1"><Icon name="leave" size={18} /><span>Voltar ao login</span></a>
      </div>
    </aside>

    <main id="suas-rodas">
      <div class="cabecalho">
        <div>
          <h1>Suas rodas<span class="quantidade">{nomes.length}</span></h1>
          <p>Encontre seus amigos. A conversa é de vocês.</p>
        </div>
        <button type="button" class="botao-acao primario" onclick={() => abrir('criar')}>
          <span class="mais" aria-hidden="true">+</span> Criar roda
        </button>
      </div>

      <div class="linha-lista">
        <h2>Seus espaços</h2>
        <button type="button" class="convite" onclick={() => abrir('convite')}>
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" aria-hidden="true"><path d="m10 13 4-4M8 16l-2 2a4 4 0 0 1-6-6l5-5a4 4 0 0 1 6 0M16 8l2-2a4 4 0 0 1 6 6l-5 5a4 4 0 0 1-6 0" transform="translate(2 0) scale(.83)" /></svg>
          Usar convite
        </button>
      </div>

      <ul class="lista" aria-label="Rodas">
        {#each nomes as roda, i (i)}
          {@const ativa = amigos && i === 0}
          <li class="roda-card">
            <button type="button" class="roda-principal" aria-label={`${roda} ${ativa ? '3 amigos na call' : 'Ninguém na call'}. Abrir chamada`} onclick={() => abrir('call', roda)}>
              <span class="simbolo" class:ao-vivo={ativa}><Icon name="roda" size={25} /></span>
              <span class="roda-info">
                <strong>{roda}</strong>
                <span class="estado" class:online={ativa}>
                  <span class="ponto"></span>{ativa ? '3 amigos na call' : 'Ninguém na call'}
                </span>
              </span>
              {#if ativa}
                <span class="amigos" aria-hidden="true">
                  {#each participantes as pessoa (pessoa)}
                    <span><Blobatar name={pessoa} /></span>
                  {/each}
                </span>
              {/if}
            </button>
            <div class="roda-acoes">
              <button type="button" class="icone" aria-label={`Espiar roda ${roda}`} title="Espiar sem entrar na call" onclick={() => abrir('call', roda)}>
                <svg width="21" height="21" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" aria-hidden="true"><path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12Z" /><circle cx="12" cy="12" r="3" /></svg>
              </button>
              <button type="button" class="icone" aria-label={`Abrir chat da roda ${roda}`} title="Chat de texto" onclick={() => abrir('chat', roda)}>
                <Icon name="chat" size={20} />
              </button>
            </div>
          </li>
        {/each}
      </ul>

      {#if aviso}
        <p class="aviso" role="status">{aviso}</p>
      {/if}
    </main>
  </div>

  <footer class="previa">
    <span>Prévia visual · dados locais</span>
    <button type="button" aria-pressed={amigos} onclick={() => (amigos = !amigos)}>
      {amigos ? 'Mostrar rodas vazias' : 'Simular amigos online'} <span aria-hidden="true">↗</span>
    </button>
  </footer>
</div>
</div>

<Dialog bind:open={aberta} title={titulo} id="previa-dialogo" largo={painel === 'chat' || painel === 'call'}>
  {#if painel === 'criar'}
    <form class="formulario" onsubmit={criar}>
      <label for="nome-roda">Nome da roda</label>
      <input id="nome-roda" bind:value={novaRoda} maxlength="100" placeholder="O nome do seu grupo" aria-describedby={erro ? 'erro-roda' : undefined} aria-invalid={erro ? 'true' : undefined} />
      {#if erro}<p id="erro-roda" class="erro" role="alert">{erro}</p>{/if}
      <p class="nota">Nesta prévia, a roda é criada só nesta página, sem salvar no servidor.</p>
      <button class="botao-acao primario" type="submit">Criar roda</button>
    </form>
  {:else if painel === 'convite'}
    <div class="formulario">
      <label for="link-convite">Link ou código de convite</label>
      <input id="link-convite" placeholder="Cole seu convite aqui" />
      <p class="nota">Este é um protótipo visual. Convites reais não são aceitos nesta prévia.</p>
      <button type="button" class="botao-acao primario" disabled>Entrar na roda</button>
    </div>
  {:else if painel === 'perfil'}
    <form class="formulario" onsubmit={salvarPerfil}>
      <label for="nome-perfil">Nome de exibição</label>
      <input id="nome-perfil" bind:value={nomeEditado} required maxlength="64" />
      <p class="nota">Altera somente o perfil de demonstração.</p>
      <button type="submit" class="botao-acao primario">Visualizar alteração</button>
    </form>
  {:else if painel === 'ajustes'}
    <div class="formulario">
      <fieldset class="grupo-ajustes">
        <legend>Interface</legend>
        <div class="modos-interface">
          <label class="modo-interface">
            <input type="radio" name="interface" value="compacta" checked={modoInterface === 'compacta'} onchange={() => escolherInterface('compacta')} />
            <span><strong>Compacta</strong><small>Card vertical, como o login.</small></span>
          </label>
          <label class="modo-interface">
            <input type="radio" name="interface" value="expandida" checked={modoInterface === 'expandida'} onchange={() => escolherInterface('expandida')} />
            <span><strong>Expandida</strong><small>Janela larga, com painel lateral.</small></span>
          </label>
        </div>
      </fieldset>
      <fieldset class="grupo-ajustes">
        <legend>Cor de destaque</legend>
        <p class="nota">A cor automática acompanha seu blob. Você também pode escolher outra.</p>
        <button type="button" class="cor-automatica" aria-pressed={corPersonalizada === null} onclick={() => escolherCor(null)}>
          <span class="amostra" style:--amostra={corAutomatica.cor} aria-hidden="true"></span>
          Cor do blob
          {#if corPersonalizada === null}<span class="selecionada">Automática</span>{/if}
        </button>
        <div class="paleta" aria-label="Cores disponíveis">
          {#each CORES as cor (cor.hex)}
            <button type="button" class="cor-opcao" aria-label={cor.nome} title={cor.nome} aria-pressed={corPersonalizada?.toLowerCase() === cor.hex} style:--amostra={cor.hex} onclick={() => escolherCor(cor.hex)}>
              <span class="amostra" aria-hidden="true"></span>
            </button>
          {/each}
        </div>
        <div class="personalizada">
          <label for="cor-personalizada">Cor personalizada</label>
          <input id="cor-personalizada" type="color" value={destaque.cor} oninput={(event) => escolherCor(event.currentTarget.value)} />
          <output for="cor-personalizada">{destaque.cor.toUpperCase()}</output>
        </div>
      </fieldset>
      <label class="opcao"><input type="checkbox" bind:checked={mostrarFundo} /> Mostrar fundo ASCII</label>
      <p class="nota">Este ajuste vale só para a prévia. Suas configurações do app não serão alteradas.</p>
    </div>
  {:else if painel === 'call'}
    <p class="nota">Espiada de demonstração. Nenhum microfone ou áudio está conectado.</p>
    <div class="call-demo">
      {#if amigos}
        {#each participantes as pessoa (pessoa)}
          <div class="pessoa"><Blobatar name={pessoa} /><span>{pessoa}</span></div>
        {/each}
      {:else}
        <Icon name="roda" size={40} /><p>A roda está livre por enquanto.</p>
      {/if}
    </div>
  {:else if painel === 'chat'}
    <p class="nota">Chat de demonstração. Mensagens ficam apenas nesta prévia e não são enviadas a ninguém.</p>
    <div class="mensagens" role="log" aria-label="Mensagens de demonstração">
      {#each mensagens as texto, i (i)}
        <p><strong>{nome}</strong><span>{texto}</span></p>
      {:else}
        <p class="sem-mensagens">O papo pode começar por aqui.</p>
      {/each}
    </div>
    <form class="enviar" onsubmit={enviar}>
      <label class="sr-only" for="mensagem-previa">Mensagem de demonstração</label>
      <input id="mensagem-previa" bind:value={mensagem} placeholder="Escreva uma mensagem…" maxlength="2000" />
      <button class="botao-acao primario" type="submit">Enviar</button>
    </form>
  {/if}
</Dialog>

<style>
  .cenario { position: fixed; inset: 0; opacity: 0.42; transition: opacity 180ms; }
  .cenario.sem-fundo { opacity: 0; }
  .area-interface { position: relative; display: grid; place-items: center; width: 100%; height: 100dvh; }
  .janela { position: relative; container-type: inline-size; width: 100%; height: 100%; min-width: 0; box-sizing: border-box; display: grid; grid-template-rows: 56px minmax(0, 1fr) 44px; border: 1px solid transparent; border-radius: 0; transition: width 420ms var(--ease-saida), height 420ms var(--ease-saida), border-radius 420ms var(--ease-saida), border-color 420ms, background 420ms; }
  .janela.compacta { width: min(400px, calc(100% - 24px)); height: min(700px, calc(100dvh - 24px)); overflow: hidden; border-color: rgb(255 255 255 / 0.09); border-radius: var(--radius-painel); background: rgb(11 11 13 / 0.72); }
  .barra { display: flex; align-items: center; justify-content: space-between; padding: 0 28px; border-bottom: 1px solid rgb(255 255 255 / 0.055); }
  .marca { display: grid; align-items: center; min-height: 44px; text-decoration: none; }
  .barra-nota { font-size: 13px; color: #a5a5ad; }
  .barra-acoes { display: flex; align-items: center; gap: 12px; }
  .pular { position: fixed; left: 16px; top: -60px; z-index: 20; padding: 10px; background: #ececf0; color: #0b0b0d; }
  .pular:focus { top: 8px; }
  .corpo { min-height: 0; display: grid; grid-template-columns: 208px minmax(0, 1fr); }
  .lateral { min-height: 0; padding: 36px 24px 12px 28px; border-right: 1px solid rgb(255 255 255 / 0.055); display: flex; flex-direction: column; justify-content: space-between; gap: 24px; }
  .perfil { display: flex; flex-direction: column; align-items: flex-start; gap: 12px; }
  .avatar { width: 80px; height: 80px; margin-bottom: 4px; }
  .avatar :global(svg), .avatar :global(img) { width: 100%; height: 100%; display: block; }
  .linha-nome { display: flex; align-items: center; gap: 4px; }
  .linha-nome strong { font-size: 22px; font-weight: 650; letter-spacing: -0.5px; max-width: 116px; overflow: hidden; text-overflow: ellipsis; }
  .disponivel { display: inline-flex; align-items: center; gap: 7px; color: #a5a5ad; font-size: 13px; }
  .disponivel > span { width: 6px; height: 6px; background: #7fe0be; border-radius: 50%; }
  .lateral-rodape { display: grid; gap: 4px; margin-left: -10px; }
  .ajustes { display: flex; align-items: center; gap: 10px; min-height: 44px; padding: 0 10px; border: 0; border-radius: 8px; background: transparent; color: #a5a5ad; font-size: 13px; text-align: left; text-decoration: none; transition: color 160ms, background 160ms; }
  .ajustes:hover { background: rgb(255 255 255 / 0.04); color: #ececf0; }
  main { min-width: 0; min-height: 0; overflow-y: auto; padding: 36px 36px 24px; }
  .cabecalho { display: flex; justify-content: space-between; align-items: flex-start; gap: 24px; }
  h1 { margin: 0; display: flex; align-items: center; gap: 12px; font-size: 30px; font-weight: 650; line-height: 1.2; letter-spacing: -1px; }
  .quantidade { display: grid; place-items: center; width: 24px; height: 24px; border: 1px solid #343438; border-radius: 8px; font-size: 13px; letter-spacing: 0; color: #a5a5ad; font-weight: 500; }
  .cabecalho p { margin: 10px 0 0; color: #a5a5ad; font-size: 14px; }
  .botao-acao { display: inline-flex; align-items: center; justify-content: center; gap: 8px; min-height: 44px; padding: 0 16px; border: 1px solid #343438; border-radius: 10px; font-weight: 600; font-size: 14px; white-space: nowrap; transition: background 160ms, transform 160ms; }
  .primario { background: var(--color-valvula); color: var(--color-valvula-texto); border-color: var(--color-valvula); }
  .primario:hover:not(:disabled) { background: color-mix(in srgb, var(--color-valvula) 92%, var(--color-valvula-texto)); transform: translateY(-1px); }
  .primario:active:not(:disabled) { transform: scale(0.98); }
  .primario:disabled { opacity: 0.4; }
  .mais { font-size: 22px; font-weight: 400; line-height: 1; }
  .linha-lista { display: flex; justify-content: space-between; align-items: center; gap: 16px; margin: 28px 0 10px; }
  h2 { margin: 0; font-size: 13px; color: #a5a5ad; font-weight: 500; }
  .convite { display: inline-flex; align-items: center; justify-content: center; gap: 7px; min-height: 44px; padding: 0 8px; margin-right: -8px; color: #c4c4cb; background: transparent; border: 0; border-radius: 8px; font-size: 13px; transition: background 160ms, color 160ms; }
  .convite:hover { color: var(--color-valvula); background: var(--color-valvula-fundo); }
  .lista { display: grid; gap: 12px; padding: 0; margin: 0; list-style: none; }
  .roda-card { display: flex; align-items: center; min-width: 0; border: 1px solid rgb(255 255 255 / 0.09); border-radius: 16px; background: rgb(24 24 28 / 0.88); transition: transform 200ms var(--ease-saida), border-color 200ms, background 200ms; }
  .roda-card:hover { transform: translateY(-2px); background: rgb(29 29 33 / 0.95); border-color: color-mix(in srgb, var(--color-valvula) 50%, transparent); }
  .roda-principal { flex: 1; min-width: 0; min-height: 112px; display: flex; align-items: center; gap: 16px; padding: 20px; border: 0; background: transparent; border-radius: inherit; text-align: left; }
  .simbolo { flex: none; width: 44px; height: 44px; border: 1px solid rgb(255 255 255 / 0.08); border-radius: 14px; display: grid; place-items: center; color: #a5a5ad; background: rgb(255 255 255 / 0.025); }
  .simbolo.ao-vivo { color: #7fe0be; background: rgb(127 224 190 / 0.045); border-color: rgb(127 224 190 / 0.15); }
  .roda-info { display: grid; gap: 6px; min-width: 0; }
  .roda-info strong { font-size: 20px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .estado { display: flex; align-items: center; gap: 7px; color: #a5a5ad; font-size: 13px; }
  .ponto { flex: none; width: 5px; height: 5px; border-radius: 50%; background: #777780; }
  .online .ponto { background: #7fe0be; }
  .roda-acoes { display: flex; flex: none; gap: 4px; margin-right: 16px; padding-left: 12px; border-left: 1px solid rgb(255 255 255 / 0.07); }
  .icone { flex: none; display: grid; place-items: center; width: 44px; height: 44px; border: 0; border-radius: 10px; color: #a5a5ad; background: transparent; transition: background 160ms, color 160ms, transform 160ms; }
  .icone:hover { background: var(--color-valvula-fundo); color: var(--color-valvula); transform: translateY(-1px); }
  .icone:active { transform: scale(0.96); }
  .editar { margin-right: -10px; }
  .amigos { display: flex; padding-left: 12px; margin-left: auto; }
  .amigos > span { width: 30px; height: 30px; padding: 3px; margin-left: -8px; border-radius: 50%; background: #202024; }
  .amigos :global(img) { display: block; width: 100%; height: 100%; }
  .previa { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 0 28px; border-top: 1px solid rgb(255 255 255 / 0.055); color: #a5a5ad; font-size: 13px; }
  .previa button { min-height: 44px; padding: 0; border: 0; background: none; color: #bdbdc6; font-size: inherit; }
  .previa button:hover { color: white; }
  .previa button span { margin-left: 6px; }
  .nota, .aviso { margin: 0; font-size: 14px; color: #a5a5ad; line-height: 1.6; }
  .aviso { margin-top: 16px; }
  .formulario { display: grid; gap: 12px; }
  .formulario label { font-size: 14px; }
  .formulario input:where(:not([type='checkbox']):not([type='radio'])), .enviar input { width: 100%; box-sizing: border-box; min-height: 46px; border: 1px solid #343438; border-radius: 10px; background: #111114; color: #ececf0; padding: 10px 12px; }
  .formulario .primario { margin-top: 8px; }
  .erro { margin: 0; color: #ff8a7a; font-size: 14px; }
  .opcao { display: flex; align-items: center; gap: 12px; min-height: 44px; }
  .opcao input, .modo-interface input { accent-color: var(--color-valvula); }
  .grupo-ajustes { display: grid; gap: 12px; min-width: 0; margin: 0 0 8px; padding: 0 0 24px; border: 0; border-bottom: 1px solid var(--color-trilho); }
  .grupo-ajustes legend { padding: 0 0 12px; font-size: 15px; font-weight: 600; }
  .modos-interface { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; }
  .modo-interface { display: flex; align-items: flex-start; gap: 10px; padding: 12px; border: 1px solid #343438; border-radius: 10px; background: #111114; cursor: pointer; transition: border-color 160ms, background 160ms; }
  .modo-interface:hover { background: rgb(255 255 255 / 0.04); }
  .modo-interface:has(input:checked) { border-color: var(--color-valvula); background: var(--color-valvula-fundo); }
  .modo-interface input { flex: none; width: 16px; height: 16px; margin: 3px 0 0; }
  .modo-interface > span { display: grid; gap: 4px; }
  .modo-interface strong { font-weight: 600; }
  .modo-interface small { color: #a5a5ad; font-size: 12px; line-height: 1.5; }
  .cor-automatica { display: flex; align-items: center; gap: 10px; min-height: 48px; padding: 8px 12px; background: #111114; border: 1px solid #343438; border-radius: 10px; text-align: left; font-size: 14px; }
  .cor-automatica[aria-pressed='true'] { border-color: var(--color-valvula); }
  .selecionada { margin-left: auto; font-size: 13px; color: #a5a5ad; }
  .paleta { display: flex; flex-wrap: wrap; gap: 6px; }
  .cor-opcao { display: grid; place-items: center; width: 44px; height: 44px; padding: 0; border: 1px solid transparent; border-radius: 12px; background: transparent; transition: background 160ms, transform 160ms; }
  .cor-opcao:hover { transform: translateY(-2px); background: rgb(255 255 255 / 0.05); }
  .cor-opcao[aria-pressed='true'] { border-color: var(--color-valvula); background: var(--color-valvula-fundo); }
  .amostra { display: block; flex: none; width: 24px; height: 24px; border-radius: 8px; background: var(--amostra); border: 1px solid rgb(255 255 255 / 0.12); }
  .personalizada { display: flex; align-items: center; flex-wrap: wrap; gap: 10px; }
  .personalizada label { margin-right: auto; }
  .personalizada input[type='color'] { flex: none; width: 44px; height: 44px; min-height: 44px; padding: 4px; background: #111114; border: 1px solid #343438; border-radius: 10px; cursor: pointer; }
  .personalizada output { min-width: 76px; color: #a5a5ad; font-size: 13px; font-variant-numeric: tabular-nums; }
  .call-demo { min-height: 240px; display: flex; flex-wrap: wrap; align-content: center; align-items: center; justify-content: center; gap: 24px; color: #a5a5ad; }
  .pessoa { display: grid; justify-items: center; gap: 12px; font-size: 14px; }
  .pessoa :global(img) { width: 70px; height: 70px; }
  .mensagens { min-height: 180px; max-height: 240px; overflow-y: auto; padding: 20px 0; }
  .mensagens p { display: grid; gap: 4px; font-size: 14px; margin: 0 0 16px; overflow-wrap: anywhere; }
  .mensagens strong { font-size: 13px; color: #a5a5ad; }
  .sem-mensagens { color: #a5a5ad; }
  .enviar { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 8px; }
  @container (max-width: 820px) {
    .corpo { grid-template-columns: 176px minmax(0, 1fr); }
    .lateral { padding-left: 20px; padding-right: 16px; }
    main { padding: 28px 24px; }
    .cabecalho { flex-wrap: wrap; gap: 16px; }
    .roda-principal { gap: 12px; padding: 16px; }
    .amigos { display: none; }
  }
  @container (max-width: 600px) {
    .barra { padding: 0 20px; }
    .barra-nota { display: none; }
    .corpo { display: flex; flex-direction: column; }
    .lateral { flex: none; flex-direction: row; align-items: center; padding: 16px 20px; border-right: 0; border-bottom: 1px solid rgb(255 255 255 / 0.055); }
    .perfil { flex-direction: row; align-items: center; gap: 12px; }
    .avatar { width: 48px; height: 48px; margin: 0; }
    .linha-nome strong { font-size: 19px; }
    .linha-nome { height: 28px; }
    .disponivel { font-size: 13px; }
    .lateral-rodape { margin: 0; }
    .lateral-rodape .ajustes span, .voltar { display: none; }
    .ajustes { padding: 0 10px; }
    main { flex: 1; padding: 24px 20px; }
    h1 { font-size: 27px; }
    .cabecalho { gap: 20px; }
    .cabecalho > div { width: 100%; }
    .cabecalho > button { width: 100%; }
    .cabecalho p { font-size: 14px; }
    .linha-lista { margin-top: 16px; }
    .roda-principal { min-height: 100px; padding: 14px 12px; gap: 10px; }
    .simbolo { display: none; }
    .roda-info strong { font-size: 18px; }
    .roda-acoes { margin-right: 8px; padding-left: 8px; gap: 0; }
    .previa { padding: 0 12px; font-size: 13px; }
    .previa > span { max-width: 100px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  }
  @media (prefers-reduced-motion: reduce) {
    *, *::before, *::after { transition: none !important; }
  }
</style>
