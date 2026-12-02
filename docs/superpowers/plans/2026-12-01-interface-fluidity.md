# Refinamentos de interface e fluidez Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Dar mais respiro à alternância de cadastro, assinar as telas, internalizar o scroll dos modais e tornar o resize nativo responsivo.

**Architecture:** Reutilizar os componentes e stores atuais. O `Dialog` separa moldura e conteúdo rolável; um componente de crédito é ancorado à moldura de cada tela. A fluidez combina scheduler com backpressure, comando Windows de limites atômicos e consolidação das repinturas do fundo.

**Tech Stack:** Svelte 5, TypeScript, Vitest, Playwright, Tauri 2, Rust, Win32.

**Spec:** `docs\superpowers\specs\2026-12-01-interface-fluidity-design.md`

## Global Constraints

- Base: `feat/auth-home-appearance` em `0f730af`; não editar o checkout original ou seus protótipos não rastreados.
- Distância de **24 px** entre botão principal e alternância; alvo mínimo de **44 px**.
- Assinatura literal **`desenvolvido por Microbates "Company"`**, incluindo aspas, fonte **11 px**, linha **12 px**, borda inferior **8 px**, reserva de **24 px**.
- Modal externo sem scroll; `.dialogo-conteudo` rolável, cantos **22 px**, padding externo **24 px**, recuo vertical mínimo do trilho **16 px**.
- Entrada/compacta **400×700**, expandida **960×620**, call **1100×720**, mínimo expandida/call **720×520**, limitados ao monitor.
- Resize automático **280 ms**; formulário **420 ms**; movimento reduzido sem animação; no máximo **1** IPC em voo e **1** amostra pendente substituível.
- Consolidação do canvas em **120 ms**; animação decorativa retorna a **125 ms** por quadro, sem reiniciar cena/seed.
- Cada tarefa termina com commit incluindo `Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>`.

## Review Focus

- Erros de formulário e card compacto em viewport larga: crédito pertence à moldura e não cobre botões — testes da Tarefa 1.
- Modal curto, muito conteúdo e clique no padding: cabeçalho permanece visível, conteúdo rola e só backdrop fecha — testes da Tarefa 2.
- IPC atrasado, falha nativa ou cliques rápidos: não há backlog, política obsoleta nem flag de animação presa — testes da Tarefa 3.
- Monitores com coordenadas negativas/DPI fracionário: limites físicos preservam cliente e área útil — testes da Tarefa 3.
- Resize manual com ASCII e movimento reduzido: sem canvas vazio, reinicialização de seed ou animação residual — testes da Tarefa 3.

---

## File Structure

| Arquivo | Responsabilidade |
|---|---|
| `ui\src\components\CreditoMicrobates.svelte` | Assinatura visual reutilizável sem estado ou interação |
| `ui\src\components\AuthScreen.svelte`, `ui\src\App.svelte`, `ui\src\components\HomeScreen.svelte` | Posicionamento da assinatura, reserva inferior e respiro da alternância |
| `ui\src\components\Dialog.svelte`, `ui\src\app.css` | Moldura fixa e único contêiner interno rolável |
| `ui\src\lib\janela.ts` | Política atual e scheduler de limites com backpressure |
| `ui\src\lib\transicao-janela.svelte.ts` | Flag reativa da transição automática, sem dados de conta |
| `src-tauri\src\window_bounds.rs`, `src-tauri\src\lib.rs` | Comando nativo e conversão cliente/lógico→externo/físico |
| `src-tauri\Cargo.toml`, `Cargo.lock` | Dependência Windows direta apenas para o comando Win32 |
| `ui\src\components\FundoAscii.svelte` | Reaproveitamento de bitmap e flush das últimas medidas |
| Testes abaixo e `ui\e2e\app.spec.ts` | Regressões de layout, foco, fila e renderização |

Executar na worktree já existente. Não criar outra durante a escrita do plano; na execução confirmar isolamento com `using-git-worktrees`.

Todos os comandos partem da raiz dessa worktree. Neste checkout, entrar nela com `Set-Location .superpowers\worktrees\auth-home-appearance`.

### Task 1: Respiro e assinatura nas molduras

**Files:**
- Create: `ui\src\components\CreditoMicrobates.svelte`
- Modify: `ui\src\components\AuthScreen.svelte:209-238,280-305,473-505`
- Modify: `ui\src\App.svelte:185-235,240-275`, `ui\src\components\HomeScreen.svelte`
- Test: `ui\src\components\AuthScreen.test.ts`, `ui\src\App.test.ts`, `ui\e2e\app.spec.ts`

**Interfaces:**
- Consumes: `AuthScreen({auth, saindo?})` e ramos de tela atuais de `App`.
- Produces: `CreditoMicrobates` sem props, posicionado absolutamente no ancestral-moldura relativo; sem stores ou callbacks. Uma instância visível por tela.
- Não há dependência da Tarefa 2 ou 3.

- [ ] **Step 1: Acrescentar testes de respiro, reserva e âncora**

Em E2E, `assinatura: login e cadastro preservam campos e aumentam respiro` mede caixas reais em 400×700, após movimento reduzido:

```ts
expect(alternar.y - principal.y - principal.height).toBeCloseTo(24, 0);
expect(alternar.height).toBeGreaterThanOrEqual(44);
expect(form.scrollHeight).toBeLessThanOrEqual(form.clientHeight);
expect(creditos.textContent).toBe('desenvolvido por Microbates "Company"');
expect(creditos.bottom).toBeLessThanOrEqual(moldura.bottom - 8);
```

Repetir com cadastro inválido e erros atuais. `assinatura: segue a moldura compacta` usa viewport 1100×760/card compacto e verifica centro horizontal da assinatura igual ao centro do card (tolerância 1 px), não ao viewport por suposição. `assinatura: não cobre controles` verifica ausência de interseção com ações inferiores em home/call e uma única instância nos estados carregando/convite/autenticação.

- [ ] **Step 2: Observar RED**

Run: `pnpm -C ui exec vitest run src\components\AuthScreen.test.ts src\App.test.ts`
Run: `$env:CI='1'; pnpm -C ui exec playwright test --grep 'assinatura:' --workers=2`
Expected: falhas por assinatura ausente e espaçamento atual; não por seletor ou servidor indisponível.

- [ ] **Step 3: Implementar apenas o layout especificado**

Adicionar o componente de crédito com texto literal e tokens da spec. Em `AuthScreen`, renderizá-lo fora do `form` dentro de `.entrada`; usar `.alternar` flex centralizada e margem superior de 12 px sobre o gap existente de 12 px, botão com mínimo de 44 px. Em `App`, ancorar crédito a cada moldura real: dentro de `.janela-home` e dos demais ramos relativos, sem duplicá-lo na autenticação. Reservar os 24 px no conteúdo inferior, não encolher a borda externa nativa de 8 px nem o card de 22 px.

- [ ] **Step 4: Observar GREEN e inspecionar imagens**

Repetir os comandos da etapa 2; esperar todos os casos passarem. Inspecionar login/cadastro 400×700 e home compacta/expandida 320/400/960 px; manter acesso ao teclado e conteúdo sem sobreposição.

- [ ] **Step 5: Commit**

`git add ui\src\components\CreditoMicrobates.svelte ui\src\components\AuthScreen.svelte ui\src\App.svelte ui\src\components\HomeScreen.svelte ui\src\components\AuthScreen.test.ts ui\src\App.test.ts ui\e2e\app.spec.ts`

`git commit -m "feat(ui): adiciona assinatura e respiro na autenticacao" -m "Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>"`

### Task 2: Scroll interno dos modais

**Files:**
- Modify: `ui\src\components\Dialog.svelte:19-49`, `ui\src\app.css:177-207`
- Create: `ui\src\components\Dialog.test.ts`
- Modify/Test: `ui\e2e\app.spec.ts` — atualizar também o teste existente `refinos: scrollbars...`

**Interfaces:**
- Consumes: `Dialog({open?:boolean, title:string, id:string, largo?:boolean, children:Snippet})`, incluindo `bind:open`, sem mudar os chamadores.
- Produces: `dialog.painel-dialogo > .topo + .dialogo-conteudo`; o segundo elemento é o único scrollport. `children` continua dentro do modal e só monta quando aberto.
- Independente da Tarefa 1.

- [ ] **Step 1: Testar estrutura, comportamento e scroll real**

Adicionar `Dialog mantém foco e clique interno não fecha`, verificando Esc/fechar e restauração de foco. No navegador, `modal interno: cabeçalho e trilho respeitam os cantos` em 320×520 e 400×700:

```ts
expect(await dialog.evaluate(el => el.scrollTop)).toBe(0);
expect(await conteudo.evaluate(el => el.scrollTop)).toBeGreaterThan(0);
expect(topoDepois.y).toBeCloseTo(topoAntes.y, 0);
expect(scrollport.y - modal.y).toBeGreaterThanOrEqual(16);
expect(modal.y + modal.height - scrollport.y - scrollport.height).toBeGreaterThanOrEqual(16);
```

Rolar até `Pronto` e alcançá-lo por teclado. Clicar no padding e no conteúdo não fecha; clicar fora da caixa fecha. Manter teste de cores/7 px no `.dialogo-conteudo`, com `--hide-scrollbars` removido dos argumentos do Chromium como já feito na suíte.

- [ ] **Step 2: Observar RED**

Run: `pnpm -C ui exec vitest run src\components\Dialog.test.ts`
Run: `$env:CI='1'; pnpm -C ui exec playwright test --grep 'modal interno:' --workers=2`
Expected: scrollport ausente/cabeçalho rolando e clique no padding fechando no código atual.

- [ ] **Step 3: Separar moldura e conteúdo sem alterar a API**

Usar grid de duas linhas `auto minmax(0, 1fr)` no modal aberto, `overflow:hidden` na moldura, cabeçalho fixo em fluxo e `min-height:0; overflow-y:auto; overscroll-behavior:contain` no conteúdo. O padding de 24 px pertence à moldura; o scrollbar fica dentro dele. Evitar `display:grid` em `dialog` fechado, que tornaria modais fechados visíveis. Distinguir backdrop pelo ponto do clique fora do `getBoundingClientRect()`, não apenas `event.target === dialog`.

- [ ] **Step 4: Observar GREEN e preservar todos os consumidores**

Repetir a etapa 2 e rodar `pnpm -C ui exec vitest run src\components\DialogoConfiguracoes.test.ts src\components\ConvidarDialog.test.ts`. Revisar configurações, perfil, criar roda, convite e espiar; nenhum seletor/teste deve continuar rolando o `dialog` externo.

- [ ] **Step 5: Commit**

`git add ui\src\components\Dialog.svelte ui\src\app.css ui\src\components\Dialog.test.ts ui\e2e\app.spec.ts`

`git commit -m "fix(ui): mantem scroll dentro da moldura dos modais" -m "Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>"`

### Task 3: Fluidez real do resize, sem backlog nem repintura contínua

**Files:**
- Modify: `ui\src\lib\janela.ts:19-24,85-177`, `ui\src\App.svelte`
- Create: `ui\src\lib\transicao-janela.svelte.ts`, `src-tauri\src\window_bounds.rs`
- Modify: `src-tauri\src\lib.rs` (registro do comando), `src-tauri\Cargo.toml`, `Cargo.lock`
- Modify: `ui\src\components\FundoAscii.svelte:18-138`
- Test: `ui\src\lib\janela.test.ts`
- Create: `ui\src\components\FundoAscii.test.ts`

**Interfaces:**
- Consumes: `animarPara(alvo:Tamanho, opcoes:OpcoesJanela):Promise<void>` e `alternarMaximizar():Promise<void>` — assinaturas preservadas.
- Produces: `estadoTransicao.ativa:boolean` reativo em `transicao-janela.svelte.ts`; apenas `janela.ts` escreve, `App` lê.
- Produces: `FundoAscii({escuro?:boolean, redimensionando?:boolean})`; `App` passa a flag.
- Produces: comando `async fn set_window_bounds(window:tauri::WebviewWindow, bounds:LogicalBounds) -> Result<(), String>`, com `LogicalBounds {x:f64,y:f64,width:f64,height:f64}` desserializável. Invocação TS `invoke<void>('set_window_bounds', {bounds})`; nomes Rust/comando seguem o inglês já usado pelos comandos Tauri.
- Produces: função pura Rust `physical_window_bounds(bounds:LogicalBounds, scale:f64, insets:PhysicalInsets) -> Result<PhysicalBounds, String>`; `PhysicalInsets {left:i32,top:i32,right:i32,bottom:i32}`, `PhysicalBounds {x:i32,y:i32,width:i32,height:i32}`. Entrada é posição externa lógica + tamanho de cliente lógico; insets expandem somente dimensões.
- Não depende dos componentes das Tarefas 1/2; executar depois delas para a aceitação final conjunta.

- [ ] **Step 1: Registrar baseline e escrever os testes que falham**

Antes de mudar produto, medir dez alternâncias e resize manual, com ASCII ligado/desligado, no app nativo isolado. Guardar logs na pasta da sessão, sem dados da conta real.

Em `janela.test.ts`, adicionar `resize lento mantém uma operação em voo e substitui quadros pendentes`, atrasando a Promise nativa e avançando rAF de forma determinística: pico em voo 1, nenhuma fila de quadros antigos, último alvo/política corretos. Adicionar `erro nativo não prende flag nem fila` e preservar os testes de maximização atrasada.

Atualizar o mock de `@tauri-apps/api/core` para incluir `invoke` e observar os limites do comando novo; substituir somente as asserções antigas de `setSize` que verificavam implementação, mantendo todas as verificações de geometria, mínimo, resizabilidade, maximização, DPI e reduced motion.

No módulo Rust, testar geometria de cliente, insets não zero, DPI 1/1.25/1.5/2, coordenadas negativas, NaN/infinito/tamanho não positivo e overflow i32. No teste TS, variar área útil pequena e sem monitor.

Em `FundoAscii.test.ts`, simular 30 ResizeObserver notifications e 119/120 ms: nenhum clear/reset por notificação, uma medida final, `prepararCena` chamado uma vez, seed e atlas mantidos. Testar resize automático, manual, unmount e movimento reduzido.

- [ ] **Step 2: Observar RED**

Run: `pnpm -C ui exec vitest run src\lib\janela.test.ts src\components\FundoAscii.test.ts`
Run: `cargo test -p sheeshcord-app window_bounds`
Expected: comando/flag ausentes, chamadas por quadro e repinturas além do contrato. Guardar a evidência; não usar temporizações reais nos testes unitários.

- [ ] **Step 3: Implementar comando, scheduler e consolidação do canvas**

No Windows, despachar `SetWindowPos` para a thread de UI, com `SWP_NOACTIVATE | SWP_NOZORDER`, obtendo DPI/insets da janela atual. Usar dependência direta `windows` compatível com o `windows-core = "0.62"` já presente, features `Win32_Foundation`, `Win32_Graphics_Gdi` e `Win32_UI_WindowsAndMessaging`; atualizar lock pelo Cargo. Nas outras plataformas, manter implementação Tauri equivalente atrás do mesmo comando. Não aceitar um label arbitrário do cliente.

Em `janela.ts`, amostrar pelo relógio real de rAF com backpressure 1+1 e flush obrigatório do último quadro, sem uma cadeia de dois IPCs por quadro. Cancelamento aguarda o único comando antigo já iniciado e retoma dos limites atuais; nunca reproduz seus quadros pendentes. Políticas, maximização e cleanup continuam serializados. Aplicar 280 ms apenas ao resize e zerar a flag em `finally` do pedido atual.

No fundo, separar ciclo de vida da cena do estado de resize: alternar a flag não pode recriar o efeito gerador/atlas. Consolidar medidas por 120 ms durante resize manual; suspender o timer decorativo e manter o bitmap existente até o flush. Fazer flush ao fim do resize automático, liberar observer/timers no unmount e preservar reduced motion.

- [ ] **Step 4: Verificar comportamento, build e apresentação nativa**

Run: comandos da etapa 2; esperar GREEN.
Run: `pnpm -C ui lint`, `pnpm -C ui test`, `pnpm -C ui build`.
Run: `$env:CI='1'; pnpm -C ui exec playwright test --workers=2 --retries=0`.
Run: `cargo fmt --all -- --check` e `cargo clippy -p sheeshcord-app --all-targets --locked -- -D warnings`.

Compilar `pnpm tauri build --debug --no-bundle` com `CARGO_BUILD_JOBS=1` e target curto próprio. Não sobrescrever ou fechar o executável que o usuário estiver usando. No perfil isolado, repetir baseline, metas de 50/33,4/380 ms, resize manual, dez trocas rápidas, maximizada→compacta e home↔call. Exigir geometria estável e política correta; não confundir um quadro intermediário com conclusão. Em DPI/monitores não disponíveis, registrar limitação, não aprovação. Não usar contas ou mídia reais para esse teste.

- [ ] **Step 5: Commit**

Adicionar somente os arquivos desta tarefa e executar:

`git commit -m "perf(ui): torna resize nativo fluido e consolida fundo ascii" -m "Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>"`

## Handoff

Revisar esta proposta antes de executar. Recomenda-se execução **Native**: três entregas delimitadas, com teste desktop final obrigatório. A verificação de e-mail está no plano separado `2026-12-01-email-verification.md`; nenhum segredo, DNS, backend ou envio de e-mail é alterado por este plano.
