# Cadastro com verificação obrigatória de e-mail

Status: proposta para revisão; não implementado nem autorizado para publicação.
Base: `feat/auth-home-appearance`, commit `0f730af`.

## 1. Intenção e descoberta

Depois de validar e selecionar `Criar conta`, abrir um popup simples, cinza sólido, com um campo por dígito e botão `OK`. Só criar a conta utilizável e liberar a home depois da confirmação no servidor.

Hoje `POST /auth/register` chama `auth::register` e imediatamente emite access/refresh tokens. `users.email_verified_at` existe, mas não é usado pelo cadastro nem é carregado pelo repositório. Login, refresh e verificação de sessão também não exigem esse campo. Portanto, um popup isolado seria contornável.

## 2. Abordagens e decisão proposta

- Criar usuário não verificado e reservar seu nome/e-mail: usa menos estrutura nova, mas deixa contas incompletas e exige recuperação/limpeza de reservas.
- **Cadastro pendente separado, promovido atomicamente após o código:** opção proposta. Não reserva usernames indefinidamente, não cria sessão antes da prova e permite abandonar o popup sem deixar usuário real.
- Apenas frontend: descartado, pois chamadas diretas à API o contornariam.

Esta escolha e os números abaixo são decisões propostas de implementação, não preferências já aprovadas.

## 3. UX

```text
┌──────────────────────────────────────┐
│ Verifique seu e-mail              ×  │
│ Digite o código enviado por e-mail.  │
│    [0] [0] [1] [2] [3] [4]           │
│               [ OK ]                │
│ Reenviar código · disponível em 60 s │
└──────────────────────────────────────┘
```

- O popup abre assim que a validação local passa, inicialmente com `Enviando código…` e campos desabilitados. A área do popup usa `--color-placa` (**#1c1c20**), opaca e sem ASCII interno. Usar `Dialog`, não uma segunda implementação de overlay.
- **6 dígitos ASCII**, preservando zeros iniciais; botão exatamente **`OK`**, habilitado apenas com seis dígitos e sem operação em andamento. Não confirmar automaticamente.
- Colagem/autofill de seis dígitos, avanço de foco, Backspace e setas; nomes acessíveis `Dígito 1 de 6` etc.; feedback anunciado sem ler o código em voz alta.
- Código vale **10 minutos**. Reenvio após **60 segundos**, com relógio do servidor prevalecendo sobre countdown local. Cumulativo de **5 erros por cadastro pendente**, sem zerar ao reenviar.
- Máximo persistente de **5 tentativas de envio por e-mail normalizado por hora**, compartilhado entre iniciar cadastro e reenviar, mesmo com novos IDs/IPs/processos. Limite adicional por IP: **10 envios/hora**, além das **5 tentativas de cadastro/hora** existentes; confirmação: **30 pedidos/minuto por IP**.
- Reenvio troca geração/código e invalida o anterior **antes** da tentativa de envio. Falha de envio não restaura o código antigo nem zera os limites; comunicar falha/estado incerto e permitir novo envio após o prazo.
- Cadastro pendente expira definitivamente em **24 horas**. Depois é preciso iniciar novamente. Código expirado dentro desse período pode ser reenviado.
- Fechar/Esc/voltar abandona apenas o fluxo local; mantém username/e-mail no formulário e apaga senha, código e token de desafio da memória da UI. A pendência no servidor expira, sem reservar usuário. Não persistir desafio em localStorage/sessionStorage/URL.
- Fechar durante uma operação não autentica depois: respostas atrasadas são ignoradas. Se o servidor já confirmou, a conta existe e o caminho de recuperação é entrar com a senha.
- Verificação 200 seguida de falha ao carregar `/me`, resposta perdida ou segunda confirmação consumida: não ficar preso no popup. Mostrar `Conta confirmada. Entre com sua senha.` e voltar ao login quando a confirmação é conhecida; em timeout ambíguo, oferecer tentar novamente/voltar para entrar.
- Sem home, rodas, WebSocket de conta ou token LiveKit antes de `auth.status === 'signedIn'`.

## 4. Resend e configuração

Informações recebidas do usuário: domínio **microbates.com**, status **verified**, região **sa-east-1**, DNS **Hostinger**. O usuário informou DKIM/SPF/recebimento verificados e DMARC `v=DMARC1; p=none` como `not_started`. Isso não foi consultado no painel nesta etapa.

- Remetente proposto: **`Microbates <no-reply@microbates.com>`**.
- Backend chama **`POST https://api.resend.com/emails`**, Bearer `RESEND_API_KEY`, JSON com `from`, `to`, `subject`, `text` e `html`.
- Assunto: `Seu código de verificação do μChat`; corpo informa código, validade de 10 minutos e orientação para ignorar se não solicitou. Não incluir senha, links de login ou conteúdo fornecido como HTML pelo usuário.
- Chave de idempotência: `email-verification/<verificationId>/<generation>`. Resend retém essas chaves por **24 horas**; não reutilizar uma chave com conteúdo diferente.
- Timeout de envio **8 segundos**, sem loop de retry automático. Aceitação pela API significa `sent`, não entrega garantida na caixa de entrada. Reenvio é explícito e limitado.
- Configuração: `RESEND_API_KEY` obrigatória no servidor real; `RESEND_FROM` com o remetente acima por padrão; `APP_EMAIL_VERIFICATION_KEY` nova, independente, **32 bytes**, hex ou Base64, somente backend e redigida em Debug.
- Nenhum segredo `VITE_*`, no bundle Tauri/PWA, Git, screenshots, trace ou logs. Testes injetam remetente falso; não há bypass de código em produção ou “mailer console” que libere contas.
- A região pertence à configuração do domínio/provedor; não inventar um endpoint regional. Não alterar DKIM, SPF, MX ou DMARC automaticamente. Não usar os registros de recebimento para confirmar contas: a confirmação é o código digitado.
- DMARC pendente merece revisão de entregabilidade no rollout, mas não substitui nem bloqueia tecnicamente o mecanismo OTP. Não substituir registros existentes por valores deduzidos desta tabela.

Fontes consultadas em 2026-12-01:
- https://resend.com/docs/api-reference/emails/send-email
- https://resend.com/docs/knowledge-base/what-if-my-domain-is-not-verifying

## 5. Persistência, prova e atomicidade

Migração nova **`0003_email_verification.sql`**, sem reescrever migrações aplicadas:

1. `users.email_verification_required boolean NOT NULL`: adicionar com default **false** para o histórico, depois alterar default para **true**, na mesma migração. Não preencher `email_verified_at` das contas antigas com uma data inventada.
2. `pending_registrations`: `id uuid PK` UUIDv7; `username varchar(32)`; e-mail normalizado cifrado com nonce e `key_version`; `email_hmac bytea`; `password_hash text`; `verification_token_hash bytea`; `code_hmac bytea`; `generation integer`; `failed_attempts smallint`; `created_at`, `expires_at` do código, `registration_expires_at`, `consumed_at` timestamptz. Colunas de conteúdo/hash de código podem virar NULL somente após consumo; preservar token hash até limpeza para responder a replays autenticados.
3. `email_verification_budgets`: `email_hmac bytea PK`, `window_started_at timestamptz`, `send_count integer`, `next_send_at timestamptz`; limites validados sob lock de linha/UPSERT transacional. Janela fixa de 1 hora a partir da primeira reserva; não depende do relógio do cliente.

O hash Argon2id é calculado fora da transação, após validação e limite por IP. O orçamento é reservado ao efetivar a pendência e antes do envio; uma tentativa aceita na reserva consome limite mesmo se o provedor falhar. Criar/atualizar pendência e reservar orçamento na mesma transação; falha antes do commit não envia. A chamada Resend ocorre **fora** da transação. Não manter conexão/lock aguardando hash ou rede.

- Token de desafio: **32 bytes CSPRNG**, Base64url sem padding; armazenar somente SHA-256. `verificationId` não é credencial.
- Código: CSPRNG uniforme entre 000000 e 999999; armazenar somente `HMAC-SHA256(APP_EMAIL_VERIFICATION_KEY, "email-verification:v1" || id[16] || generation_i32_be[4] || code_ascii[6])`, comparação constante. Sem SHA simples de código curto e sem código em claro no banco.
- AAD do e-mail pendente: bytes `pending-registration-email:v1` seguidos do UUID. Usar XChaCha20-Poly1305/nonce novo/key_version do Keyring existente. Na promoção, recriptografar com `aad_email(new_user_id)`; não copiar ciphertext com AAD incompatível.
- A rotação existente também recriptografa o e-mail das pendências em lotes com `FOR UPDATE SKIP LOCKED`; recibos sem payload são ignorados. Não declarar rotação concluída olhando somente usuários/mensagens e esquecendo a nova tabela.
- Não armazenar senha em claro. `password_hash` mantém os parâmetros Argon2id existentes.
- IDs pendentes não reservam username; duplicidade de conta real continua retornando 409. As constraints únicas atuais decidem a corrida de duas confirmações. Não alterar senha de conta existente nem transformar confirmação em login de terceiro.
- Confirmação trava a pendência, valida token/geração/expiração/tentativas, cria usuário e perfil com `email_verified_at` real, cria **uma** sessão e consome a pendência na **mesma transação**. Rollback não deixa conta/perfil/sessão parcial.
- Código incorreto com token válido incrementa `failed_attempts` e **commita antes de devolver o erro**; retornar `Err` não pode desfazer o contador. A quinta falha bloqueia inclusive o código correto. Token inválido nunca incrementa o contador da pendência.
- Ao consumir, remover e-mail cifrado/nonce, password hash e HMAC do código da pendência; manter apenas o recibo mínimo até expirar.
- Job no processo do servidor a cada **10 minutos** remove pendências vencidas/recibos e budgets inativos há **24 horas**; cancelável no shutdown. Nunca apagar usuários verificados ou contas antigas.
- Rotacionar `APP_EMAIL_VERIFICATION_KEY` invalida pendências não confirmadas; limpar/reiniciar essas pendências de forma coordenada. Não rotacionar `APP_HMAC_KEY` para essa finalidade.

## 6. API e sessão

`POST /auth/register` recebe os campos existentes mais `verificationFlow:"email-code-v1"`. Clientes antigos sem esse campo recebem **400**, `code:"client_upgrade_required"`, mensagem `Atualize o aplicativo para criar uma conta.`, sem criar cadastro ou enviar e-mail.

Resposta de início **202**, sem access/refresh tokens:

```json
{
  "status": "verification_required",
  "verificationId": "<uuid>",
  "verificationToken": "<opaque>",
  "generation": 1,
  "codeLength": 6,
  "expiresAt": "<RFC3339>",
  "resendAvailableAt": "<RFC3339>",
  "delivery": "sent"
}
```

`delivery` pode ser `sent`, `failed` ou `unknown`; o 202 confirma apenas a pendência. Se o provedor falhar, retornar a pendência válida com delivery correspondente; a UI mostra mensagem segura fixa, sem afirmar “e-mail enviado”. Timeout/crash pode ter enviado mesmo sem a resposta chegar; código jamais aparece no JSON.

`POST /auth/email-verification/resend` recebe `{verificationId, verificationToken, generation}` e retorna **202** com a mesma forma, sem repetir `verificationToken`. Reserva orçamento e incrementa geração sob lock; requisição de geração antiga retorna 409 sem novo envio.

`POST /auth/email-verification/verify` recebe `{verificationId, verificationToken, generation, code}`; sucesso **200** com a forma `AuthResponse` atual. Erros de token/ID/código usam mensagem genérica; apenas token válido permite informar expiração/limite/consumo:

- **400** `verification_invalid`: token/ID/código inválido; código incorreto de seis dígitos consome uma tentativa somente após validar o token.
- **409** `verification_superseded` / `verification_consumed`, ou duplicidade real de username/e-mail. Com token válido, `verification_superseded` inclui `challenge` com os metadados atuais da resposta 202, mas **sem verificationToken** e com `delivery:"unknown"`. Assim, perder a resposta de reenvio não prende o cliente numa geração antiga: atualizar os metadados, limpar os dígitos e solicitar o código mais recente. Metadados nunca incluem o código.
- **410** `verification_expired` / `registration_expired` / `verification_locked`; só o primeiro permite reenviar dentro das 24 h. Os outros limpam o desafio local e retornam ao cadastro com orientação de reinício.
- **429** `verification_rate_limited`, com `Retry-After` e `retryAfterSeconds` inteiros. Limites do banco prevalecem sobre o botão da UI.

Manter body limit de **16 KiB**, sem Bearer nas três rotas públicas e sem retry de refresh nesses pedidos.

Elegibilidade de conta para login/sessão/refresh/WS/LiveKit:

`status == active && deleted_at IS NULL && (!email_verification_required || email_verified_at IS NOT NULL)`.

Aplicar no backend, inclusive para linhas novas não verificadas inseridas por caminhos internos, não só na UI. Contas históricas continuam com login, refresh e sessões, mas não são apresentadas como verificadas. Exigir prova retroativa delas é outro projeto.

## 7. Rollout e exclusões

Preparar segredos no ambiente protegido, backup/migração e teste de envio autorizado para uma caixa controlada; depois disponibilizar API e cliente compatíveis. O cadastro de cliente antigo falha fechado com mensagem de atualização; login antigo de conta existente continua funcionando.

Não implementar nesta entrega OAuth, recuperação de senha, mudança de e-mail, campanha retroativa de verificação, inbound mail, webhooks de entrega, CAPTCHA ou um framework geral de filas. Não enviar e-mail real nem mexer em DNS durante planejamento ou CI.
