# Login, home e aparência — especificação para integração

## 1. Intenção e estado atual

Transformar as telas construídas nesta conversa em interface real do μChat, mantendo o login aprovado e integrando a nova home aos recursos existentes. Este documento registra o modelo e as decisões de integração para revisão; não autoriza publicação.

Referências locais:

- `a8a0fe9`: login/cadastro já implementados e salvos, incluindo a janela de entrada de 400×700.
- `ui\src\previews\HomePreview.svelte`: home interativa de demonstração, ainda sem integração com a conta.
- `ui\home-preview.html` e `ui\src\previews\home-preview.ts`: entrada isolada dessa demonstração.
- `ui\src\components\HomeScreen.svelte`: home real, ainda com o layout anterior de duas metades.
- `ui\src\App.svelte`: navegação, sessão, fundo único e coreografia da janela reais.

O protótipo está em arquivos locais não rastreados na data deste levantamento. Não assumir que suas mensagens, pessoas, rodas ou preferências foram salvas na conta. Os valores e fluxos necessários estão descritos abaixo para o plano não depender de uma captura de tela ou de um servidor de prévia ativo.

## 2. Telas e comportamento visual

### Login e cadastro — conservar, não reconstruir

- Janela de entrada: **400×700**, não redimensionável, limitada à área útil do monitor.
- Login: logo acima, texto exatamente `Boas-vindas!` seguido de quebra de linha e `Seus amigos te esperam!`, fileira de cinco blobs, e-mail, senha, `Entrar` e `ou criar uma conta`.
- Catálogo de dez blobs, cinco visíveis. A troca escolhe uma posição diferente da anterior e um blob que não esteja visível, a cada **800–4400 ms**.
- Cadastro: boas-vindas e fileira desaparecem; pontilhado aguarda a geração do blob pelo nome de usuário, com debounce de **500 ms**. Limpar o nome restaura o pontilhado.
- Transição login/cadastro: **420 ms**, campo de usuário deslizando e logo redimensionando sem saltos; fade de apresentação de **180 ms**.
- `Entrar` mantém destaque **branco**, texto escuro e hover pixelado/dither; `Criar conta` mantém o destaque gerado pelo blob.
- Sem rolagem no formulário, inclusive com as mensagens de validação previstas em 400×700. Não ocultar campos para disfarçar overflow.
- Movimento reduzido desliga as trocas/animações decorativas e não esconde conteúdo.

### Home expandida

```text
μChat                                          controles da janela
──────────────────────────────────────────────────────────────────
blob + nome       Suas rodas [quantidade]             + Criar roda
@username         Encontre seus amigos. A conversa é de vocês.

                  Seus espaços                        Usar convite
                  [ símbolo | roda + presença | espiar | chat ]
                  [ ...                                       ]

Configurações
Sair da conta     convites pendentes / avisos, quando existirem
```

- Layout largo padrão, com perfil em lateral de **208 px** e conteúdo principal flexível.
- Em largura intermediária de até **820 px**, lateral de **176 px** e espaçamentos menores.
- Cabeçalho do conteúdo: título `Suas rodas`, quantidade real, texto `Encontre seus amigos. A conversa é de vocês.` e ação principal `Criar roda`.
- Cards largos, borda discreta, ações separadas para espiar e chat. Hover eleva o card em **2 px**, sem mover o perfil.
- Avatar do perfil de **80 px**, nome e lápis; foto real quando configurada e blob quando não houver foto.
- O antigo efeito de deslocar o avatar em direção ao card deixa de fazer parte da home. Não alterar animações do palco da call.

### Home compacta

```text
┌──────────────────────────────────────┐
│ μChat             controles da janela│
│ blob + nome                   ajustes│
│ @username                        sair│
├──────────────────────────────────────┤
│ Suas rodas [quantidade]              │
│ Encontre seus amigos…                │
│ [          + Criar roda           ]  │
│ Seus espaços           Usar convite  │
│ [ roda + presença | espiar | chat ]  │
│ ... lista com rolagem interna ...    │
└──────────────────────────────────────┘
```

- Referência: card vertical de **400×700**, como o formato do login.
- Perfil no topo em uma linha, avatar de **48 px** e botões compactados para ícones com nome acessível.
- Ação `Criar roda` ocupa a largura disponível. Lista e chat podem rolar; a proibição de scroll do login não se aplica a listas de conteúdo.
- Bordas arredondadas usam `--radius-painel`, atualmente **22 px**.
- A organização depende da largura do **contêiner**, não apenas da viewport: um card de 400 px dentro de um navegador largo também precisa empilhar o conteúdo.
- Abaixo de **600 px** de largura disponível, inclusive em modo expandido, usar a organização vertical para não cortar controles.

## 3. Mapa de funcionalidades e situação

| ID | Funcionalidade | Situação encontrada | Entrega planejada |
|---|---|---|---|
| F01 | Login/cadastro, validação e sessão | Real, salvo em `a8a0fe9` | Preservar e executar regressões |
| F02 | Boas-vindas, fileira aleatória, pontilhado e transições | Real no login | Preservar valores e movimento reduzido |
| F03 | Home com perfil menor e foco nas rodas | Apenas modelo novo | Aplicar aos componentes reais |
| F04 | Interface compacta/expandida | CSS e preferência locais da prévia | Preferência real local e redimensionamento Tauri |
| F05 | Destaque automático do blob | Real, aplicado pela home antiga | Centralizar para sobreviver à navegação |
| F06 | Paleta e seletor de cor personalizada nos ajustes | Apenas prévia; perfil real já aceita hex | Mesmo seletor no perfil e nos ajustes, persistido por `PATCH /me` |
| F07 | Fundo ASCII discreto na home | Opacidade **0.42** na prévia | Aplicar somente na home real, inclusive com chat aberto |
| F08 | Trocar/ligar/desligar fundo | Store e configurações reais já existem | Reutilizar, expor também no cabeçalho, sem segundo motor |
| F09 | Entrada direta para configurações | Nova na lateral da prévia; hoje fica no editor | Tornar acessível no perfil lateral e no perfil compacto |
| F10 | Criar roda e atualizar lista/quantidade | Modelo local; API/store reais existem | Reutilizar `CriarRoda` e `RodaStore.create` |
| F11 | Usar convite em diálogo | Prévia desabilitada; formulário real existe | Abrir formulário real em modal, preservar erros e sucesso |
| F12 | Entrar em call pelo card | Prévia abre simulação de espiada | Preservar entrada real; menu quando houver várias calls |
| F13 | Espiar sem conectar áudio | Apenas dados falsos na prévia; fluxo real existe | Reutilizar `PeekRoda` e presença autenticada |
| F14 | Abrir chat sem entrar em voz | Mensagens em memória na prévia; chat real existe | Reutilizar `ChatRoda`/`ChatStore`, não copiar a simulação |
| F15 | Editar perfil, foto e remover foto | Prévia só muda texto; editor real já existe | Reorganizar o acesso sem perder ações existentes |
| F16 | Convites pendentes, não lidas e avisos | Ausentes no modelo simplificado; reais no app | Preservar visualização e ações na nova home |
| F17 | Call continua ao voltar à home | Ausente no modelo; real no app | Preservar barra `Em call`, `Voltar` e `Sair` |
| F18 | Microfone, saída, volume, supressão, sensibilidade e atualização | Reais nas configurações | Conservar junto à nova seção de aparência |
| F19 | Teclado, foco, acessibilidade e adaptação ao monitor | Parcialmente exercitados no protótipo | Cobrir nos componentes reais, navegador e teste desktop |

## 4. Inventário de botões, campos e funções

| Local/controle | Função real e contrato | Observação de integração |
|---|---|---|
| Login — `Entrar` | `auth.signIn(email, password)` | Manter ocupado, erros e validação; sem campo de servidor/sala |
| Login — `criar uma conta` | Alterna o modo local do formulário | Sem navegação externa ou recarregamento |
| Cadastro — nome de usuário | Identidade da conta e geração do blob | Não confundir com nome de exibição |
| Cadastro — `Criar conta` | `auth.signUp(username, email, password)` | Manter validação atual e pontilhado/debounce |
| Cadastro — `já tenho uma conta` | Retorna ao login | Restaura boas-vindas e fileira |
| Perfil — lápis `Editar perfil` | Abre editor real | Nome de exibição, foto, remoção e cor continuam disponíveis |
| Perfil — `Trocar foto` / `Remover` | `auth.uploadAvatar(file)` / `auth.removeAvatar()` | Manter preparação/validação existente e fallback para blob |
| Perfil — nome de exibição | `auth.updateProfile({ displayName })` | 1–64 caracteres; não muda `username` nem o blob automático |
| Lateral/topo compacto — `Configurações` | Abre `DialogoConfiguracoes` | Acesso direto, sem depender de abrir o lápis |
| Perfil/lateral — `Sair da conta` | `auth.signOut()` | Encerra sessão real; nunca apenas abre a URL da prévia |
| Home — `Criar roda` | Abre `CriarRoda`; `rodas.create(name)` | Limite real **64**, não os 100 do mock |
| Home — `Usar convite` | Abre modal com `EntrarConvite` | Aceita link completo ou código; erro não deve fechar o formulário |
| Convite — `Entrar com convite` | `rodas.redeemLink(linkOrCode)` | Desabilitado vazio/enviando; sucesso atualiza a lista real |
| Card — ação principal | `onentrar(roda, call)` | Uma call entra; várias abrem `ChamadasMenu`; zero não conecta |
| Card — olho `Espiar roda <nome>` | Abre `PeekRoda` | Não pede token LiveKit nem liga o microfone |
| Card — balão `Abrir chat da roda <nome>` | Abre `ChatRoda` | Nunca chama `store.join` por si só |
| Chat — `Enviar`, Enter, voltar/Esc | Operações atuais do `ChatStore` | Limite real **4000**, não os 2000 do mock; manter não lidas, falhas e renderização textual |
| Convites pendentes — `Aceitar` / `Recusar` | `rodas.respond(id, true/false)` | Não sumir com os convites ao aplicar o layout |
| Barra de call — `Voltar` / `Sair` | `onvoltar()` / `store.leave()` | Sair aqui é da chamada, não da conta ou da roda |
| Aparência — `Compacta` / `Expandida` | `PreferenciasInterface.setModo(modo)` | Mudança imediata da home, persistida neste dispositivo |
| Aparência — `Cor do blob` | `auth.updateProfile({ accentColor: null })` | Automática acompanha `username`, não foto ou nome de exibição |
| Aparência — Rosa/Âmbar/Menta/Azul/Coral | `auth.updateProfile({ accentColor: hex })` | Uma implementação compartilhada com o editor de perfil |
| Aparência — `Cor personalizada` | Prévia no `input`, confirmação no `change` | Persistir apenas a seleção confirmada; rollback se a API recusar |
| Aparência — `Mostrar fundo ASCII` | `fundo.alternar(checked)` | Usar preferência global existente, inclusive sua persistência |
| Configurações — `Pronto` / fechar / Esc | Fecha diálogo e devolve foco | Conteúdo pode rolar em janelas baixas |
| Configurações de roda — convidar/sair/excluir | Callbacks atuais de `DialogoConfiguracoes` | Preservar permissões e confirmação destrutiva |
| Janela — minimizar/maximizar/fechar/arrastar | Helpers atuais de `janela.ts` | Maximizar só quando o formato permitir |

**Exclusivos da demonstração; não publicar:** `Simular amigos online`, `Mostrar rodas vazias`, `Prévia visual · dados locais`, `Visualizar alteração`, links `/?mock=1`, retorno ao login pelo logo, nomes fixos `heitor`/`sheesh` e mensagens guardadas apenas no componente. O logo real é uma marca estática, não logout.

## 5. Contratos de aparência e persistência

### Interface

- Tipo: `'compacta' | 'expandida'`; padrão **expandida**, mantendo o comportamento inicial da home real.
- Nova chave local de produção: **`sheeshcord:interface`**. Não ler nem migrar `microchat:preview:interface` ou `microchat:preview:accent` automaticamente.
- LocalStorage indisponível, inválido ou com valor desconhecido: iniciar expandida, continuar funcionando em memória e não impedir login.
- Desktop compacto: alvo **400×700**, mínimo nulo, não redimensionável.
- Desktop expandido: alvo **960×620**, mínimo **720×520**, redimensionável.
- Call continua no alvo existente **1100×720**, mínimo **720×520**. A preferência de home não compacta o palco da call.
- Trocar a opção dentro da call salva a preferência; aplica o tamanho da home ao voltar, sem desconectar áudio ou fechar chat.
- Ao deslogar, o login volta a **400×700**, independentemente da escolha da home.
- Transição de formato de **420 ms**, zero com movimento reduzido. Pedidos concorrentes de tamanho não podem deixar tamanho, mínimo ou redimensionamento de um pedido antigo por último.
- Limitar tamanho e posição à área útil do monitor em unidades lógicas, respeitando DPI. Nunca restaurar um mínimo maior que a área útil.
- No navegador/PWA não chamar APIs nativas nem `window.resizeTo`: compacto é card centralizado de até 400×700, limitado à viewport; expandido usa o espaço disponível.

### Cor

- Automática: preservar `destaqueDe(corDoBlob(blobatar(username)))`, o matiz do blob com a vivacidade já usada no aplicativo. Não trocar o algoritmo aprovado do cadastro.
- Manual: aceitar `#rrggbb` sem alterar seu RGB pelo algoritmo de vivacidade. Maiúsculas/minúsculas são equivalentes.
- Paleta do modelo: Rosa **#ff5c8a**, Âmbar **#ffb547**, Menta **#7fe0be**, Azul **#6fa8ff**, Coral **#ff8a7a**.
- Persistência real já existe em `AccountUser.accentColor` e `PATCH /me`; não criar endpoint, tabela, chave local paralela ou migração SQL.
- Texto sobre o botão deve escolher a melhor razão de contraste entre **#0b0b0c** e **#ffffff**, usando as luminâncias reais dessas cores. Se ambas ficarem abaixo de **4.5:1**, usar **#000000** como fallback; isso importa em tons médios como **#777777**.
- Se a cor manual não for legível sobre as superfícies escuras, foco/ícones/texto de ação usam um token legível separado; a cor de fundo do botão continua exatamente a selecionada. Traços de slider, estado selecionado e medidor de microfone também não podem desaparecer ao escolher preto.
- Prévia da cor não pode gerar PATCH a cada movimento do seletor. Durante gravação, impedir submissões concorrentes do seletor; erro restaura o perfil confirmado, mostra mensagem e permite tentar de novo.
- Sair da conta ou trocar de usuário não pode reaplicar um rascunho de cor anterior.
- Cor global não pode depender de `HomeScreen` estar montado; call e chat mantêm o destaque. O botão branco de login não herda a cor manual da conta anterior.

### Fundo e configurações

- Usar o único `FundoAscii` e `FundoStore` reais. Na home e no chat aberto pela home, opacidade **0.42**; login/call mantêm a intensidade existente.
- Preservar as chaves existentes `sheeshcord:fundo-ascii` e `sheeshcord:ultima-cena`.
- Não embaralhar novamente a cada montagem da home; a cena escolhida deve sobreviver a home → call → home.
- Reunir interface, cor e fundo na seção de aparência das configurações; não deixar dois checkboxes concorrentes de fundo.
- Áudio/dispositivos, permissões por backend e atualizações permanecem acessíveis. O modelo não elimina essas funções.

## 6. Regras de dados, navegação e acessibilidade

- Reutilizar os stores e componentes reais; nenhum pedido exige alteração do backend Rust, do protocolo LiveKit, de autenticação ou de criptografia.
- Presença dos cards vem de `PresenceStore`, com distinção entre carregando, vazio e indisponível. Falha de presença não inventa zero participantes.
- `Disponível` no perfil é um texto fixo do mock, não presença global implementada. **Decisão proposta de integração:** usar `@username` abaixo do nome até existir um recurso real de disponibilidade; não criar uma rede de amigos/status neste trabalho.
- Manter fotos reais, contagem de não lidas, menu de várias calls, estado vazio, carregamento, erros, convites pendentes e exclusão/saída de rodas.
- Call em andamento não cai ao abrir ajustes, espiar, ler chat ou alternar o formato. Entrar em outra call continua saindo da anterior antes.
- Nomes longos são truncados no card, mas identificáveis pelo nome acessível; conteúdo de mensagem continua escapado, nunca `{@html}`.
- Menus e editor não podem ficar cortados pelo scroll da lista. Usar modal/top layer para editor e top layer para menu de chamadas, preservando teclado e clique fora.
- Alvos principais de toque com **44 px**, rótulos em ícones, foco perceptível, ordem de Tab e retorno de foco ao acionador após fechar.
- A nova home precisa funcionar em **320 px** de largura sem rolagem horizontal; em janelas baixas, lista/chat/ajustes rolam internamente, mantendo ações acessíveis.
- Respeitar movimento reduzido e descarte dos timers/observers existentes.

## 7. Decisões de implementação propostas para revisão

1. Integrar sobre os componentes reais, em vez de montar `HomePreview` como tela de produção. Isso conserva autenticação, presença, áudio, chat e permissões.
2. Preferência de formato é local ao dispositivo; cor é atributo da conta; fundo reutiliza a preferência local já existente. Sincronizar formato entre dispositivos fica fora do escopo.
3. `Expandida` mantém a barra própria existente, com maximizar e arrastar; não habilitar decorações nativas do sistema operacional. Essa é uma escolha técnica para preservar a coreografia existente, não uma decisão já confirmada sobre uma nova titlebar.
4. Consolidar a paleta em um componente usado pelo perfil e pelas configurações, substituindo a divergência Violeta/Coral entre implementações.
5. Se o carregamento inicial de rodas falhar, oferecer `Tentar novamente` usando `rodas.load()`; é complemento funcional de erro, não botão já desenhado no modelo.

## 8. Fora do escopo e aceite

Fora do escopo: novas telas de call, OAuth, reset de senha, 2FA, status global de amigos, novos canais, notificações novas, temas claro/escuro adicionais, slider de intensidade do ASCII, sincronização de formato na conta, mudanças no banco, push e publicação automática.

Aceite:

- Login permanece igual ao aprovado, com seus testes existentes.
- Nova home funciona com dados reais e não contém controles ou avisos de demonstração.
- Todos os controles de produção do inventário têm destino real, erro/ocupado quando aplicável e testes no plano.
- Dois formatos, cor e fundo persistem no local correto e não se contradizem entre telas.
- Call ativa, chat, não lidas, convites, fotos e controles de áudio continuam funcionando.
- Navegador valida layout, teclado, contraste e animações; teste desktop valida janela real, monitor/DPI e áudio preservado.
- Nenhum release é publicado antes de teste e aprovação do usuário.
