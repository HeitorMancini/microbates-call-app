# Login, Home and Appearance Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Integrar a home aprovada, os formatos compacto/expandido e os ajustes de aparência ao aplicativo real, preservando o login já implementado e os fluxos de conta, roda, call e chat.

**Architecture:** Reaproveitar os componentes/stores reais, não promover `HomePreview` a tela de produção. Um pequeno store local controla o formato; `App.svelte` coordena a janela e o destaque global; configurações e editor compartilham um único seletor de cor que usa o perfil existente. Fundo ASCII continua com um único motor e a home apenas reduz sua intensidade.

**Tech Stack:** Svelte 5 runes, TypeScript, CSS container queries, Tauri 2, Vitest/Testing Library, Playwright/axe; dependências existentes.

**Spec:** `docs\superpowers\specs\2026-12-01-auth-home-appearance-design.md`. Ler integralmente; contém o mapa F01–F19, o inventário de controles, os valores visuais e as decisões propostas de integração.

## Global Constraints

- “Janela de entrada: **400×700**, não redimensionável, limitada à área útil do monitor.”
- “Catálogo de dez blobs, cinco visíveis.” Trocas a cada **800–4400 ms**, debounce de **500 ms**, transição login/cadastro de **420 ms**, fade de **180 ms**.
- “`Entrar` mantém destaque **branco**, texto escuro e hover pixelado/dither”.
- “Tipo: `'compacta' | 'expandida'`; padrão **expandida**”; chave **`sheeshcord:interface`**. Não importar preferências `microchat:preview:*`.
- “Desktop compacto: alvo **400×700**, mínimo nulo, não redimensionável.”
- “Desktop expandido: alvo **960×620**, mínimo **720×520**, redimensionável.”
- “Call continua no alvo existente **1100×720**, mínimo **720×520**.”
- “Transição de formato de **420 ms**, zero com movimento reduzido.”
- Home: opacidade de fundo **0.42**, lateral **208 px**/**176 px**, breakpoints de contêiner **820 px**/**600 px**, avatar **80 px**/**48 px**, raio **22 px**, hover **2 px**.
- Paleta: **#ff5c8a**, **#ffb547**, **#7fe0be**, **#6fa8ff**, **#ff8a7a**. Manual mantém RGB; automática mantém o algoritmo `destaqueDe`.
- Nome de roda real: **64** caracteres; chat real: **4000**. Não copiar limites e dados falsos do protótipo.
- Texto/UI em português, ações principais de toque com **44 px**, sem overflow horizontal a **320 px**; movimento reduzido e foco preservados.
- Não alterar backend, banco, autenticação, protocolo de mídia ou dependências. Não publicar release nem fazer push neste trabalho sem pedido explícito.

## Review Focus

- **Formato alterado rapidamente durante entrada/saída de call:** último estado vence também em mínimo, posição, maximizar e redimensionamento; não basta acertar apenas o tamanho final. Cobertura: Task 1.
- **Storage bloqueado/inválido e troca de conta:** home continua utilizável, a escolha local não vira dado de conta, preferências da prévia são ignoradas e nenhuma cor da sessão anterior vaza. Cobertura: Tasks 1 e 2.
- **Cor manual escura, tom médio e PATCH rejeitado/concorrente:** RGB exato, contraste real de texto/foco e retorno ao perfil confirmado sem sobrescrita tardia. Cobertura: Task 2.
- **Janela estreita/baixa ou monitor com DPI diferente:** layout responde ao contêiner, nenhum menu fica cortado e fechar um diálogo devolve foco a um controle visível. Cobertura: Tasks 1, 3 e 4.
- **Dados reais ausentes no mock visual:** zero/várias calls, presença indisponível, muitas rodas, convites, fotos, não lidas e call ativa continuam corretos; espiar/chat nunca entram em voz. Cobertura: Tasks 3 e 4.

---

## Mapa de arquivos e responsabilidades

| Unidade | Arquivos | Responsabilidade |
|---|---|---|
| Preferência local | Criar `ui\src\lib\preferencias-interface.svelte.ts` e teste | Ler/validar/gravar apenas o modo de interface |
| Janela e navegação | Modificar `ui\src\lib\janela.ts`, `ui\src\App.svelte`, `ui\src\App.test.ts`; criar `ui\src\lib\janela.test.ts` | Política por tela, transições concorrentes e área útil |
| Tema e cor | Modificar `ui\src\lib\cor.ts`, `cor.test.ts`, `tema.ts`; criar `tema.test.ts`, `ui\src\components\CorDestaque.svelte` e teste | Cor manual exata, contraste, seletor compartilhado e persistência de perfil |
| Home real | Modificar `HomeScreen.svelte`, `PerfilPainel.svelte`, `PerfilEditar.svelte`, `RodaCard.svelte`, `ChamadasMenu.svelte` e testes correspondentes em `ui\src\components` | Layout aprovado com os dados e comportamentos reais |
| Diálogos | Reusar `CriarRoda`, `EntrarConvite`, `PeekRoda`, `ChatRoda`; ajustar `ui\src\app.css` e ancoragem de `ControlesJanela.svelte` | Não duplicar os fluxos; manter foco e conteúdo acessíveis |
| Aparência nos ajustes | Criar `AparenciaConfiguracoes.svelte` e teste; modificar `DialogoConfiguracoes.svelte`, `DeviceSettings.svelte`, `RoomScreen.svelte` e chamadores | Formato, cor e fundo juntos sem remover áudio |
| Regressões | Modificar `ui\e2e\app.spec.ts` e testes pontuais existentes | Exercitar a entrada real do app, não a HTML de demonstração |

O mapa F01–F19 e a tabela de todos os botões ficam na especificação, evitando uma segunda lista divergente aqui. `AuthScreen.svelte`, `RodaPrevia.svelte`, `auth.svelte.ts`, `rodas.svelte.ts` e o motor ASCII são referências/reuso; não precisam de nova implementação. Os arquivos da prévia continuam isolados.

### Task 1: Preferência de formato e política da janela real

**Files:**
- Create: `ui\src\lib\preferencias-interface.svelte.ts`, `ui\src\lib\preferencias-interface.svelte.test.ts`, `ui\src\lib\janela.test.ts`.
- Modify: `ui\src\lib\janela.ts` — constantes, `animarPara` e atualização da ação `arrastavel`; `ui\src\App.svelte` — `tamanhoFora`, controles, efeitos e props; `ui\src\App.test.ts` — fábrica `montar` e navegação; `ui\src\components\HomeScreen.svelte` — receber preferência e respeitá-la no duplo clique.

**Interfaces:**
- Produces `export type ModoInterface = 'compacta' | 'expandida'`.
- Produces `class PreferenciasInterface`: `constructor(storage?: Pick<Storage, 'getItem' | 'setItem'> | null)`, estado reativo `modo: ModoInterface`, `setModo(modo: ModoInterface): void`. `undefined` tenta usar localStorage dentro de try/catch; `null` desliga persistência.
- Produces singleton `preferenciasInterface`; exportar a classe para testes isolados.
- Produces `TAMANHO_HOME_COMPACTA: Tamanho`, `OpcoesJanela { duracao?: number; minimo?: Tamanho | null; redimensionavel: boolean }` e `configuracaoHome(modo: ModoInterface): { alvo: Tamanho; opcoes: OpcoesJanela }`.
- Preserves `animarPara(alvo: Tamanho, opcoes: OpcoesJanela): Promise<void>` e os helpers nativos existentes.
- `App` aceita `preferencias?: PreferenciasInterface`, padrão singleton. Nenhum chamador existente precisa passar a prop.
- `HomeScreen` aceita a mesma prop opcional; `App` encaminha sua instância. `arrastavel` acrescenta `update(opcoes: { maximizarComDuploClique?: boolean }): void` ao retorno da ação para reagir à mudança sem precisar remontar a home.

- [ ] **Step 1: Escrever testes de preferência e política.**

Em `preferencias-interface.svelte.test.ts`, cobrir storage ausente, bloqueado, inválido e chaves da prévia:

```ts
const storage = {
  getItem: vi.fn((key: string) => key === 'microchat:preview:interface' ? 'compacta' : null),
  setItem: vi.fn(),
};
const prefs = new PreferenciasInterface(storage);
expect(prefs.modo).toBe('expandida');
prefs.setModo('compacta');
expect(storage.setItem).toHaveBeenLastCalledWith('sheeshcord:interface', 'compacta');
```

Uma segunda instância com `getItem` retornando o valor persistido deve restaurar `compacta`. Valor `mini`, string vazia ou leitura que lança `SecurityError` restaura `expandida`. Escrita lançando `QuotaExceededError` não impede mudar o estado.

Em `janela.test.ts`, `configuracaoHome('compacta')` deve ser `{ alvo: { width: 400, height: 700 }, opcoes: { duracao: 420, minimo: null, redimensionavel: false } }`; expandida deve retornar alvo 960×620, mínimo 720×520, duração 420 e redimensionável.

- [ ] **Step 2: Escrever testes de concorrência nativa e navegação.**

Mockar `isTauri`, `getCurrentWindow`, `currentMonitor` e classes de DPI antes de importar `janela.ts`. O fake da janela expõe os métodos já usados no arquivo, `scaleFactor() = 1.5`, tamanho físico inicial 1440×930 e área útil padrão 1920×1200. Usar relógio/RAF controlados, não esperas reais para concluir animações.

Casos de `janela.test.ts`:

| Teste | Asserção concreta |
|---|---|
| `ultimo_redimensionamento_vence` | Enfileirar expandida → compacta → expandida → compacta com uma chamada nativa pendente; ao resolver todas, último `setSize` = 400×700, `setMinSize` = null, `setResizable` = false; nenhum comando antigo vem depois |
| `limita_alvo_e_minimo_a_area_util` | Monitor físico 900×750 com escala 1.5: área lógica 600×500; alvo expandido e mínimo nunca excedem 600×500; posição final permanece dentro da área |
| `movimento_reduzido_nao_interpela` | `matchMedia` reduzido: apenas o alvo final é aplicado, sem quadros intermediários |
| `fora_do_tauri_nao_invoca_janela` | `isTauri() = false`: nenhum acesso a window/monitor nativo |
| `arrasto_reage_a_opcoes_novas` | Com ação montada, `update({ maximizarComDuploClique: false })` impede toggle maximize no duplo clique; `update(...true)` volta a permitir |

Estender `montar` de `App.test.ts` para receber uma instância de preferências e devolvê-la com `auth` e `store`. Usar spy de `animarPara`:

| Teste | Asserção concreta |
|---|---|
| `home_reage_ao_modo_e_logout_restaura_entrada` | Compacto pede 400×700 fixo e não mostra `Maximizar`; expandido mostra; logout pede entrada fixa sem maximizar; próxima home restaura preferência |
| `modo_escolhido_na_call_so_redimensiona_ao_voltar` | Dentro da call, selecionar compacto não chama `leave` nem pede 400×700; ao clicar `Ver rodas (a call continua)`, aplica compacto |
| `modo_alterado_durante_fechamento_nao_fica_obsoleto` | Mudar modo durante o fechamento: após entrar na fase `entrada`, último pedido corresponde ao modo atual |

- [ ] **Step 3: Rodar e confirmar RED.**

Run: `pnpm -C ui exec vitest run preferencias-interface.svelte.test.ts janela.test.ts App.test.ts`

Expected: novos testes falham por store/helper ausente ou política antiga, não por configuração quebrada.

- [ ] **Step 4: Implementar as interfaces acima em seus arquivos.**

Preferência usa apenas `sheeshcord:interface`. `configuracaoHome` determina os valores da especificação. Coordenar pedidos nativos em uma fila de execução única, com substituição do pedido pendente pelo mais recente; não executar duas animações de janela simultâneas. Interromper passos obsoletos entre awaits e não finalizar com mínimo/redimensionamento de pedido cancelado.

Em `App`, reagir explicitamente a modo, status de conta e fase de navegação. Call visível usa a política atual; home usa `configuracaoHome`; signed-out usa entrada. Ao terminar uma transição, reconciliar novamente com a preferência atual. Limitar também o mínimo à área útil após conversão por DPI.

Vincular a presença do botão `Maximizar` à mesma política e passar a preferência à home. O cabeçalho da home passa `maximizarComDuploClique` verdadeiro somente no modo expandido; atualizar as opções da ação existente quando o modo mudar.

- [ ] **Step 5: Reexecutar o comando da Step 3.**

Expected: todos os novos testes e os testes existentes de `App` passam, incluindo exclusão de roda e remoção de call.

- [ ] **Step 6: Commit.**

Adicionar somente os arquivos desta task. Mensagem `feat(ui): persiste formato da home e coordena janela` e trailer obrigatório `Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>`.

### Task 2: Cor manual exata e seletor compartilhado de perfil

**Files:**
- Create: `ui\src\components\CorDestaque.svelte`, `ui\src\components\CorDestaque.test.ts`, `ui\src\lib\tema.test.ts`.
- Modify: `ui\src\lib\cor.ts`, `ui\src\lib\tema.ts`, `ui\src\components\PerfilEditar.svelte`, `ui\src\components\HomeScreen.svelte`, `ui\src\App.svelte`, `ui\src\app.css`.
- Modify: `ui\src\components\Slider.svelte`, `ui\src\components\MedidorMicrofone.svelte`, `ui\src\components\ShareSettings.svelte` — apenas usos funcionais da cor que ficariam invisíveis com preto.
- Test/modify: `ui\src\lib\cor.test.ts`, `ui\src\components\PerfilPainel.test.ts`, `ui\src\lib\auth.svelte.test.ts`, `ui\e2e\app.spec.ts`.

**Interfaces:**
- Produces `destaqueExato(hex: string): Destaque` e `contrasteEntre(a: string, b: string): number` em `cor.ts`. Hex inválido lança `TypeError`; saída normaliza hex para maiúsculas sem mudar RGB.
- Produces `destaqueDoPerfil(username: string, accentColor: string | null): Destaque` em `tema.ts`. Hex válido usa `destaqueExato`; `null`/hex inválido usa o blob automático.
- Preserves `destaqueDe`, `tom` e `aplicarDestaque(d: Pick<Destaque, 'cor' | 'texto'> | null)`.
- `aplicarDestaque` passa a definir também `--color-valvula-legivel`: cor selecionada se seu contraste for ≥4.5 contra `#0b0b0d`, `#1c1c20`, `#2c2c32` e o fundo de destaque resultante da mistura sRGB de 22% da cor com 78% de `#0b0b0d`; caso contrário `#ececf0`. Reset neutro também atualiza esse token.
- `CorDestaque` recebe `{ auth: AuthStore }`; usa `auth.updateProfile({ accentColor })` e não produz outro store de perfil.
- Marcação do seletor: fieldset `Cor de destaque`, botões `type=button` com `aria-pressed` para `Cor do blob`/presets, input nativo `type=color` com label `Cor personalizada` e output hexadecimal.

- [ ] **Step 1: Escrever testes de cor e tema.**

```ts
expect(destaqueExato('#6fa8ff').cor).toBe('#6FA8FF');
expect(destaqueExato('#000000').texto).toBe('#ffffff');
expect(destaqueExato('#ffffff').texto).toBe('#0b0b0c');
expect(destaqueExato('#777777').texto).toBe('#000000');
for (const hex of ['#000000', '#ffffff', '#777777', '#ff5c8a', '#6fa8ff']) {
  const d = destaqueExato(hex);
  expect(contrasteEntre(d.cor, d.texto)).toBeGreaterThanOrEqual(4.5);
}
```

Asserir que `destaqueDoPerfil('ana', null)` equivale ao algoritmo automático existente e que trocar somente `displayName`/foto não altera essa entrada. `aplicarDestaque` com preto mantém `--color-valvula = #000000`, mas foco/ícones recebem um token legível. Testar também `#808080`, que pode contrastar com o fundo base e ainda falhar em uma superfície de hover; reset não mantém tokens do usuário anterior.

- [ ] **Step 2: Escrever testes do seletor e restauração de conta.**

Usar `criarAuth` e spies em `updateProfile`; quando sucesso for simulado, atualizar `auth.user` como o store real faz. Em `CorDestaque.test.ts`:

| Teste | Asserção concreta |
|---|---|
| `preset_e_automatico_persistem_no_perfil` | Azul envia `{ accentColor: '#6fa8ff' }`; `Cor do blob` envia `{ accentColor: null }` |
| `input_previsualiza_change_confirma` | Vários eventos `input` mudam tokens/output sem PATCH; evento `change` grava uma seleção |
| `erro_restaura_cor_confirmada` | PATCH falso mantém `auth.user`, restaura tokens e exibe `role=alert`; tentar novamente funciona |
| `nao_dispara_gravacoes_concorrentes` | Enquanto primeira promessa está pendente, controles desabilitados e chamada única |
| `fechar_ou_deslogar_descarta_rascunho` | Unmount restaura cor confirmada da conta atual ou neutro se não houver conta; nunca reaplica usuário antigo |

Em `auth.svelte.test.ts`, estender o fake já usado em `signUp_then_restore_uses_stored_refresh_only`: PATCH altera o perfil guardado no fake e GET `/me` devolve esse perfil; uma segunda instância restaurada recebe a mesma `accentColor`. Nenhum valor de `microchat:preview:accent` participa.

- [ ] **Step 3: Rodar e confirmar RED.**

Run: `pnpm -C ui exec vitest run cor.test.ts tema.test.ts CorDestaque.test.ts PerfilPainel.test.ts auth.svelte.test.ts`

Expected: novos testes falham pela ausência da interface/componente ou pela transformação indevida da cor, mantendo os testes antigos identificáveis.

- [ ] **Step 4: Implementar as interfaces e substituir o seletor duplicado do perfil.**

`destaqueExato` usa `hexToOklch` para completar `Destaque`; escolhe texto pelo contraste real, incluindo fallback preto para tons médios. Presets e input compartilham a gravação, desabilitada enquanto pendente. Input faz apenas preview; change confirma; erro/unmount descarta o rascunho. Antes de aplicar tokens após um await, confirmar que o seletor continua montado na mesma conta autenticada.

Mover aplicação do destaque autenticado de `HomeScreen` para `App`; não alterar o `DESTAQUE_LOGIN` branco nem a lógica de cor de `AuthScreen`. Atualizar foco e usos de cor em texto/ícone sobre fundo escuro para o token legível, mantendo o fundo dos botões com RGB exato.

No slider, barra de microfone cortado e borda de opção selecionada de compartilhamento, usar o token legível para a informação continuar visível. Não alterar valores, eventos ou processamento de áudio desses componentes.

`PerfilEditar` mantém nome/foto/logout, mas renderiza `CorDestaque`; não manter uma segunda lista com Violeta. Ajustar somente as asserções de cor afetadas em `PerfilPainel.test.ts`. No E2E existente de cadastro/perfil, mudar a busca de Azul para botão com `aria-pressed`, sem alterar ainda o teste de hover do layout anterior.

- [ ] **Step 5: Reexecutar o comando unitário da Step 3.**

Expected: todos os testes unitários selecionados passam.

- [ ] **Step 6: Verificar ausência de regressão do login e do perfil.**

Run: `pnpm -C ui exec playwright test --grep "entrar usa destaque branco|cadastro, criar roda"`

Expected: login continua branco com hover dither; cadastro/perfil e novo seletor passam no layout ainda vigente.

- [ ] **Step 7: Commit.**

Mensagem `feat(ui): compartilha seletor e preserva cor de destaque exata`, com o trailer obrigatório e somente os arquivos desta task.

### Task 3: Integrar a home aprovada sem perder os fluxos reais

**Files:**
- Modify: `ui\src\components\HomeScreen.svelte`, `ui\src\components\PerfilPainel.svelte`, `ui\src\components\RodaCard.svelte`, `ui\src\components\ChamadasMenu.svelte`, `ui\src\components\ControlesJanela.svelte`.
- Modify: `ui\src\App.svelte`, `ui\src\app.css`, `ui\e2e\app.spec.ts`.
- Test/modify: `ui\src\components\HomeScreen.test.ts`, `ui\src\components\PerfilPainel.test.ts`, `ui\src\components\RodaCard.test.ts`, `ui\src\components\ChamadasMenu.test.ts`.
- Create: `ui\src\components\EntrarConvite.test.ts` para o contrato do formulário reutilizado.
- Reference only: `ui\src\previews\HomePreview.svelte`, `Avatar.svelte`, `CriarRoda.svelte`, `EntrarConvite.svelte`, `PeekRoda.svelte`, `ChatRoda.svelte`.

**Interfaces:**
- Consumes Task 1: `preferenciasInterface`, `PreferenciasInterface` e política da janela; Task 2: destaque global e seletor do perfil.
- Preserves todos os props e callbacks de `HomeScreen`, `PerfilPainel`, `RodaCard` e `ChamadasMenu`, incluindo a prop opcional `preferencias` produzida na Task 1.
- Preserves `RodaCard.ontrar(call)` — o nome existente é esse; não renomear silenciosamente.
- `HomeScreen` mantém `presence.watchAll()` e seu cancelamento, `ChatRoda`, barra de call e diálogos existentes.
- `ChamadasMenu` acrescenta `ancora?: HTMLElement`, passada por `RodaCard` com o botão existente; mantém teclado/menu único, mas usa Popover API/top layer para não ser cortado pelo scroll. Sem prop nos testes antigos, usar o contêiner pai como fallback.

- [ ] **Step 1: Atualizar testes da home e dos controles reais antes do markup.**

Reusar a fábrica `montar` de `HomeScreen.test.ts`. Adicionar/atualizar:

| Teste | Asserção concreta |
|---|---|
| `home_mostra_quantidade_e_acoes_reais` | Quantidade = `rodas.rodas.length`; `Configurações`, `Criar roda`, `Usar convite` e logout acessíveis; nenhum rodapé/controle de simulação |
| `carregamento_erro_e_retry_nao_viram_vazio` | `busy=true` não mostra estado vazio; falha inicial mostra alerta e `Tentar novamente`; clicar chama `rodas.load()` e impede clique duplicado enquanto ocupado |
| `convite_fica_no_dialogo` | Campo não existe antes de `Usar convite`; aparece após clique; erro de `redeemLink` mantém diálogo aberto e foco no campo |
| `convite_link_e_codigo_usam_store_real` | Formulário chama `redeemLink` com link/código digitado; não envia vazio nem duplica envio pendente |
| `nome_longo_foto_e_username_sao_distintos` | Foto existente usa `Avatar`; mostrar `displayName` e `@username`; editar displayName não altera username nem chamada de blob |
| `call_convites_nao_lidas_e_avisos_sobrevivem` | Manter os testes existentes de aceitar/recusar, barra `Em call`, não lidas e exclusão com chat aberto |

Remover os dois testes de deslocamento `--alvo-y` por comportamento explicitamente substituído. O novo perfil não deve se mover quando o card ganha hover/foco. Manter teste de abrir editor, Esc e devolver foco.

Em `RodaCard.test.ts`, manter uma/várias calls, olho/balão independentes e fotos. Acrescentar zero calls com ação principal desabilitada e sem join; presença indefinida mostra `Carregando presença…`, vazia mostra `Ninguém na call`, falha mostra `Presença indisponível` sem inventar vazio. Dar nomes acessíveis específicos por roda aos botões de espiar/chat e atualizar seletores afetados.

Em `ChamadasMenu.test.ts`, fornecer stubs locais de `showPopover`/`hidePopover` ausentes no jsdom; não simular geometria/top layer como prova visual. Os testes de navegador abaixo exercitam a implementação real.

- [ ] **Step 2: Escrever regressões de navegador desta entrega.**

No `ui\e2e\app.spec.ts`, atualizar o título `home dividida` e substituir a asserção de hover do avatar. Reusar `signIn` e `expectNoA11yViolations`; não criar outro arquivo de helpers.

Adicionar grupo `home redesenhada:` com testes para:

1. Compacto inicial sem UI de ajustes: `page.addInitScript` define `sheeshcord:interface=compacta`; após login, contêiner ≤400×700, perfil acima da lista, sem scroll horizontal.
2. Expandida com roda real e duas ações: espiar/chat não causam entrada em voz; o card principal ainda entra na call.
3. Último card de lista longa com várias calls: criar rodas pela UI e uma call extra pelo seletor de chamadas do dono, voltar à home, abrir o último card; menu permanece dentro da viewport, setas/Enter funcionam e Esc devolve foco ao card. Não expor stores globais só para montar esse teste.
4. Perfil com nome longo e editor aberto em 320×760 e 390×844: lápis/fechar/campos alcançáveis; axe sem violações.
5. Link inválido no novo diálogo: erro visível, entrada preservada, Esc fecha e devolve foco a `Usar convite`.

- [ ] **Step 3: Rodar unitários e confirmar RED.**

Run: `pnpm -C ui exec vitest run HomeScreen.test.ts PerfilPainel.test.ts RodaCard.test.ts ChamadasMenu.test.ts EntrarConvite.test.ts`

Expected: novos controles/estado/markup ainda falham. Falhas dos antigos testes removidos de hover não contam como prova do novo comportamento.

- [ ] **Step 4: Rodar E2E e confirmar RED.**

Run: `pnpm -C ui exec playwright test --grep "home redesenhada:"`

Expected: comportamento novo falha por moldura/controles ausentes, não por servidor ou fixtures quebrados.

- [ ] **Step 5: Aplicar o layout nos componentes reais.**

Usar o mapa visual da especificação: perfil 208/176 px no expandido; compacto/contêiner ≤600 px empilha, com avatar 48 px e criar em largura total. Criar moldura de home no `App`, centralizada e limitada a 400×700 no navegador compacto; no Tauri ela preenche a janela que a Task 1 redimensiona. Call e login não recebem essa moldura.

Ancorar os controles próprios da janela à moldura, sem habilitar decorações nativas. Reservar espaço no cabeçalho para que trocar fundo não cubra minimizar/maximizar/fechar. Maximizar e duplo clique para maximizar ficam disponíveis só na home expandida ou na call.

Manter o perfil/editor usando `AuthStore` e `Avatar`; usar `Dialog` para o editor não ficar cortado pela lateral. Logout chama `auth.signOut`, nunca navega a `/?mock=1`. Logo da home é estático. `Usar convite` abre `Dialog` envolvendo o `EntrarConvite` real. Criar continua usando `CriarRoda`, com limite 64.

Cards usam IDs reais como keys e conservam menu/peek/chat/não lidas. Falha inicial com lista vazia oferece `Tentar novamente` → `rodas.load()`; não mostrar estado vazio durante carregamento. Listas longas rolam internamente. Menu usa popover manual em top layer, posição fixa calculada pelo retângulo da âncora e limitada à viewport; recalcular ao abrir, rolar ou redimensionar. Em `app.css`, limitar altura de diálogo à viewport e permitir scroll interno.

- [ ] **Step 6: Reexecutar os unitários da Step 3.**

Expected: testes selecionados passam; confirmar que zero/várias calls, fotos, convites e chat não perderam contratos.

- [ ] **Step 7: Verificar o navegador e fluxos existentes afetados.**

Run: `pnpm -C ui exec playwright test --grep "home redesenhada:|cadastro, criar roda|chat da roda na home"`

Expected: unitários e testes selecionados passam sem relaxar axe nem esconder controles.

- [ ] **Step 8: Commit.**

Mensagem `feat(ui): integra nova home aos fluxos reais de rodas`, com o trailer obrigatório. Não adicionar a prévia inteira por acidente com `git add .`; ela não é a implementação de produção.

### Task 4: Aparência nas configurações e fundo discreto sem perder áudio

**Files:**
- Create: `ui\src\components\AparenciaConfiguracoes.svelte`, `ui\src\components\AparenciaConfiguracoes.test.ts`, `ui\src\components\DialogoConfiguracoes.test.ts`.
- Modify: `ui\src\components\DialogoConfiguracoes.svelte`, `ui\src\components\DeviceSettings.svelte`, `ui\src\components\RoomScreen.svelte`, `ui\src\components\HomeScreen.svelte`, `ui\src\App.svelte`.
- Test/modify: `ui\src\components\DeviceSettings.test.ts`, `ui\e2e\app.spec.ts`.
- Reference only: `ui\src\lib\fundo.svelte.ts`, `ui\src\components\FundoAscii.svelte`.

**Interfaces:**
- Consumes Tasks 1–3: preferência, `CorDestaque` e home real.
- `AparenciaConfiguracoes` recebe `{ auth: AuthStore; preferencias: PreferenciasInterface }`, usa `fundo` existente e renderiza `CorDestaque`.
- `DialogoConfiguracoes` acrescenta `auth: AuthStore` e `preferencias?: PreferenciasInterface`, padrão singleton; conserva `store`, `open`, `roda`, `erro` e todos os callbacks.
- `HomeScreen`/`RoomScreen` aceitam `preferencias?: PreferenciasInterface`, padrão singleton; `App` encaminha sua instância aos dois e eles a encaminham ao diálogo junto com `auth`.

- [ ] **Step 1: Escrever testes dos ajustes compartilhados.**

Em `AparenciaConfiguracoes.test.ts`, renderizar com `criarAuth()` e `new PreferenciasInterface(null)`:

```ts
await user.click(screen.getByRole('radio', { name: /^Compacta/ }));
expect(preferencias.modo).toBe('compacta');
await user.click(screen.getByRole('radio', { name: /^Expandida/ }));
expect(preferencias.modo).toBe('expandida');
```

Adicionar testes nomeados `fundo_usa_store_existente` (checkbox chama `fundo.alternar`, botão chama `embaralhar`, botão desabilitado quando desligado) e `cor_usa_o_mesmo_perfil` (preset faz o PATCH via `auth.updateProfile`, sem localStorage de cor).

Em `DialogoConfiguracoes.test.ts`, provar que aparência, dispositivo de entrada e `Pronto` coexistem; dono ainda confirma excluir, membro confirma sair; erro aparece; callbacks são chamados apenas após confirmação. Em backend web, preservar os controles atualmente suportados, sem invocar APIs de áudio desktop.

- [ ] **Step 2: Escrever testes de integração/navegador.**

Adicionar grupo `aparência:` no E2E existente:

| Teste | Asserção concreta |
|---|---|
| `troca_formato_e_restaura_preferencia` | Ajustes seleciona Compacta, largura interpola até ≤400 px; reload e novo login demo quando necessário mantêm Compacta; Expandida restaura layout largo |
| `aparencia_na_call_nao_desconecta` | Entrar em voz, mudar formato/cor, fechar ajustes: call continua; voltar às rodas aplica formato escolhido |
| `cor_exata_e_reset_automatico` | Escolher Azul, preto, branco, #777777 e #808080; RGB do botão é exato, texto/foco legíveis; medidor/slider/seleção de compartilhamento mantêm contraste ≥3:1; automática restaura matiz do blob; navegar home/call preserva tokens |
| `fundo_sutil_e_unico_na_home` | Opacidade do único fundo na home = 0.42; trocar muda cena; ligar/desligar usa a mesma preferência; home→call→home não sorteia cena nova |
| `ajustes_cabem_e_sao_navegaveis` | Em 320×760, 390×844, 720×520 e 960×620, todas as opções/Pronto alcançáveis por teclado/scroll; axe sem violações |

Para a interpolação, aguardar fontes e medir um quadro intermediário sem movimento reduzido; não usar sleeps como única prova. Com movimento reduzido, assertar troca final sem transição. O mock de contas é em memória por página: após reload pode exigir login demo novamente; não usar isso para afirmar persistência de perfil no servidor.

- [ ] **Step 3: Rodar os unitários e confirmar RED.**

Run: `pnpm -C ui exec vitest run AparenciaConfiguracoes.test.ts DialogoConfiguracoes.test.ts DeviceSettings.test.ts`

Expected: componente/integrações faltantes falham antes da implementação.

- [ ] **Step 4: Rodar os E2E e confirmar RED.**

Run: `pnpm -C ui exec playwright test --grep "aparência:"`

Expected: novos controles ainda não existem; uma falha de servidor não conta como RED.

- [ ] **Step 5: Montar a seção de aparência e mover, não duplicar, os controles de fundo.**

Ordem: Interface (`Compacta`, `Expandida`), Cor de destaque (`CorDestaque`), Fundo (`Mostrar fundo ASCII`, `Trocar fundo`). Campo de cor mantém dimensão 44×44, sem herdar estilos de input textual. Inputs radio usam estilos próprios.

Remover de `DeviceSettings` apenas o bloco de fundo e imports que ficarem sem uso. Preservar microfone, saída, volume, supressão, sensibilidade/medidor, versão, atualização e `Pronto`. Passar auth/preferências em todos os chamadores de `DialogoConfiguracoes`.

No `App`, envolver o único `FundoAscii` em uma camada cuja opacidade seja 0.42 enquanto mostra home/chat da home, e 1 nas outras telas. `FundoStore` continua dono do cenário e de ligado/desligado; não adicionar `onMount(embaralhar)` à home nem duplicar canvas. Ajustes abertos na call não alteram sua geometria; Task 1 aplica a preferência quando voltar.

- [ ] **Step 6: Reexecutar o comando unitário da Step 3.**

Expected: testes selecionados verdes, áudio/callbacks preservados.

- [ ] **Step 7: Reexecutar o E2E da Step 4.**

Expected: todos os cenários `aparência:` passam, sem relaxar axe nem esconder controles.

- [ ] **Step 8: Commit.**

Mensagem `feat(ui): integra ajustes de aparência e fundo discreto`, com trailer obrigatório e somente arquivos desta task.

## Validação final e entrega

- [ ] Rodar `pnpm -C ui lint` → ESLint e svelte-check sem erros/avisos.
- [ ] Rodar `pnpm -C ui test` → unitários completos verdes; manter testes de autenticação, perfil, menu, chat e dispositivos.
- [ ] Rodar `pnpm -C ui exec playwright test --reporter=line` → testes habilitados verdes; não habilitar os skips preexistentes sem relação com a entrega.
- [ ] Rodar `pnpm -C ui build` → build de produção concluído; distinguir warnings preexistentes de regressões.
- [ ] Verificar visualmente login 400×700, home compacta 400×700, expandida 960×620 e mínimo 720×520, além de 390/320 px no navegador; conferir foco, conteúdo longo, modais e call ativa.
- [ ] Executar teste desktop com `pnpm tauri dev`: compacto/expandido reais, maximizar permitido só no formato correto, reduzir movimento, área útil menor, escala Windows 125%/150% e transição em monitor com outra escala. Confirmar posição visível, áudio contínuo e retorno à preferência.
- [ ] Com conta de teste no servidor real, confirmar cor por novo login/reabertura, convite válido/inválido, foto, várias calls, chat/não lidas e convites pendentes. Não registrar credenciais em código/docs.
- [ ] Fazer revisão do diff completo contra F01–F19 e cada linha do inventário da especificação. Nenhum controle de demo, endpoint inventado, preview-colour local ou alteração Rust/SQL deve entrar por engano.
- [ ] Registrar o que foi efetivamente verificado. Não declarar janela/DPI/áudio aprovados apenas com Playwright ou mocks; se o ambiente não permitir esse teste, a aprovação desktop permanece pendente.
- [ ] Entregar para revisão do usuário. Não fazer push, merge, instalador público ou release automaticamente.

## Dependências e método recomendado

Task 1 e Task 2 têm contratos independentes, mas ambas tocam `App.svelte`: executar sequencialmente evita colisões. Task 3 consome ambas; Task 4 consome todas as anteriores.

Recomendação: **Native**, quatro tarefas no mesmo contexto, com revisão independente da branch ao final. O trabalho é UI compartilhada e coordenação de estado/janela, sem subsistemas de backend independentes; não há ganho claro em abrir um contexto novo por tarefa. A execução só começa após revisão do plano e escolha/confirmação do método.
