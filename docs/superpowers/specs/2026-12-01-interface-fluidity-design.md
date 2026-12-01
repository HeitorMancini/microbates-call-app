# Interface: respiro, assinatura, modais e fluidez

Status: proposta para revisão; não autoriza implementação ou publicação.
Base inspecionada: `feat/auth-home-appearance`, commit `0f730af`.

## Intenção

Refinar o resultado já aprovado, sem reconstruir o login ou a home. A primeira imagem destaca a linha `ou criar uma conta`: aumentar o espaço dessa linha em relação ao botão principal, não voltar aos grandes vazios entre logo, blobs e campos.

## Abordagens

- Apenas aumentar durações/easing: não resolve custo de IPC nem redesenhos do canvas; descartado.
- Animar só um card CSS: fluido no navegador, mas não redimensiona a janela real; descartado como solução desktop.
- Manter a janela real, agrupar limites nativos e adiar repinturas decorativas durante resize: abordagem proposta. Preserva os fluxos e atua nos custos encontrados, que ainda precisam de medição antes/depois.

## Requisitos visuais

1. Em login e cadastro, distância de **24 px** entre a caixa do botão principal e a caixa do botão de alternar formulário; hoje a composição usa gap de 12 px e margem superior de 4 px. Proposta: margem de 12 px, linha flex centralizada e alvo mínimo de **44 px**. Não aumentar os intervalos dos campos nem a apresentação dos blobs.
2. Assinatura literal **`desenvolvido por Microbates "Company"`**, incluindo aspas, centralizada a **8 px** da borda inferior da moldura visível. Fonte **11 px**, altura de linha **12 px**, cor `--color-nevoa`, sem link, hover ou captura de ponteiro.
3. Uma assinatura por tela: autenticação, carregamento, convite, home compacta/expandida e call. No navegador compacto, ancorar ao card, não à borda da viewport larga. Reservar **24 px** onde existirem controles inferiores; não reduzir o tamanho nativo contratado nem cobrir ações.
4. Login/cadastro continuam inteiros, sem scroll em **400×700**, inclusive com os erros atuais. Conservar botões, cores, fileira, pontilhado, debounce de **500 ms** e transição entre formulários de **420 ms**.
5. O modal externo deixa de rolar. Cabeçalho e fechar ficam fixos; só `.dialogo-conteudo` rola. Borda e cantos continuam em **22 px**, padding externo **24 px** e recuo vertical mínimo de **16 px** entre os extremos do trilho e as bordas externas. Manter scrollbar de **7 px**, linha de destaque de **1 px** e indicador neutro.
6. `dialog` conserva `showModal()`, título acessível, foco preso, Esc e devolução de foco. Clique no backdrop fecha; clique no padding ou conteúdo interno não fecha.

## Fluidez e contratos preservados

- Entrada/compacta **400×700**, expandida **960×620**, call **1100×720**; mínimo expandida/call **720×520**, sempre limitado à área útil lógica do monitor.
- Compacta e entrada continuam sem resize manual; expandida e call permitem resize manual. “Fluido” inclui switch, maximização, navegação e arrasto manual das bordas onde permitido.
- A transição automática de tamanho passa a **280 ms**; movimento reduzido aplica diretamente o resultado final. A transição de formulário de 420 ms é independente.
- Scheduler por `requestAnimationFrame`, no máximo **1** operação nativa em voo e **1** amostra pendente substituível. Pedidos antigos nunca restauram tamanho, mínimo ou resizabilidade após o pedido mais recente.
- Windows: aplicar posição e tamanho em uma única chamada `SetWindowPos`, sem ativar a janela ou alterar sua ordem. Converter dimensões de cliente lógicas em limites externos físicos com DPI e insets atuais; não presumir que tamanho externo é igual ao cliente.
- Preservar a serialização de maximização e políticas existente em `janela.ts`. Navegador/PWA não chama IPC nem `window.resizeTo`.
- Durante resize automático ou manual, reutilizar o bitmap ASCII atual em vez de zerar o canvas a cada notificação. Consolidar a última medida após **120 ms** sem mudança; resize automático faz flush ao concluir. A cena, seed e atlas não reiniciam. Aceita-se escala temporária do bitmap; não se aceita canvas vazio, troca de cenário ou pausa permanente.
- Animação decorativa existente volta aos **125 ms** por quadro após o resize; com movimento reduzido, permanece estática.

## Aceitação de desempenho

Registrar baseline e resultado no mesmo executável/configuração/monitor, com e sem ASCII, sem build concorrente. Em dez alternâncias a 60 Hz: alvo de primeira atualização em até **50 ms**, p95 dos intervalos de apresentação até **33,4 ms** e conclusão em até **380 ms**, salvo trabalho do sistema medido e documentado. Não declarar esses alvos atingidos com apenas mocks de IPC.

Exercitar resize manual por 3 s, maximizar→compactar e dez alternâncias rápidas. Registrar latência IPC, quantidade máxima em voo, medidas finais e frames longos; investigar qualquer regressão antes da entrega. Medir apresentação nativa, não apenas callbacks de rAF.

## Limites e integração

Não alterar autenticação, protocolo de mídia, paleta, persistência de formato, dados da conta ou duração do fade de call. Esta especificação substitui somente os valores conflitantes da especificação de aparência anterior. O plano de verificação de e-mail é independente, mas deve usar o novo contêiner interno do `Dialog` quando ambos forem implementados.
