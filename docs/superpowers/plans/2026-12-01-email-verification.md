# Verificação obrigatória de e-mail Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Exigir código enviado ao e-mail antes de criar a conta utilizável e abrir sessão, com popup simples de seis campos e envio Resend pelo servidor.

**Architecture:** Separar cadastro pendente de `users`; confirmar cria usuário, perfil e sessão atomicamente. Um adapter de e-mail injetável usa reqwest/Resend fora da transação. O `AuthStore` mantém desafio apenas em memória, e o modal consome o contrato novo sem abrir acesso antecipado à home.

**Tech Stack:** Rust, Axum, PostgreSQL 16, SQLx, Argon2id, HMAC-SHA256, XChaCha20-Poly1305, reqwest, Resend, Svelte 5, Vitest e Playwright.

**Spec:** `docs\superpowers\specs\2026-12-01-email-verification-design.md`

## Global Constraints

- Base inspecionada: `feat/auth-home-appearance` em `0f730af`; revisão e execução são etapas diferentes.
- **6 dígitos ASCII**, código **10 minutos**, reenvio **60 segundos**, **5 erros por cadastro pendente**, validade total **24 horas**.
- Limite persistente compartilhado de **5 tentativas de envio por e-mail normalizado por hora**; IP **10 envios/hora**, cadastro **5 tentativas/hora** existente, confirmação **30 pedidos/minuto por IP**.
- Token de desafio **32 bytes CSPRNG**, somente SHA-256 no banco; código somente HMAC com `APP_EMAIL_VERIFICATION_KEY` independente de **32 bytes**. Senha somente Argon2id existente.
- Remetente padrão **`Microbates <no-reply@microbates.com>`**; API **`POST https://api.resend.com/emails`**, timeout **8 segundos**, sem loop de retry automático.
- Domínio/região/DNS informados: **microbates.com**, **sa-east-1**, **Hostinger**. Não alterar DNS ou alegar entrega só porque a API aceitou.
- Novo cadastro não emite tokens antes da prova. Contas históricas ficam com `email_verification_required=false`, sem inventar `email_verified_at`.
- Popup opaco **#1c1c20**, título `Verifique seu e-mail`, botão **`OK`**, campos acessíveis e nenhuma confirmação automática.
- Nenhum token, senha, código ou chave em URL, storage de desafio, logs ou bundle. Sem bypass real para testes.
- Migração nova `0003_email_verification.sql`; body limit **16 KiB**; cleanup a cada **10 minutos**.
- Todos os commits incluem `Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>`.

## Review Focus

- Confirmação concorrente, resposta perdida ou `/me` indisponível: uma conta/sessão por confirmação; recuperação por login, sem tela presa — Tarefas 1, 3 e 4.
- Reenvio concorrente, código antigo e respostas fora de ordem: só geração atual vale, sem sobrescrever desafio novo — Tarefas 1, 3 e 4.
- Vários IDs/IPs e reinício do servidor: limite por e-mail permanece global no Postgres; token inválido não gasta tentativas da vítima — Tarefas 1 e 3.
- Banco já povoado e cliente antigo: ninguém é falsamente verificado, login legado continua, cadastro incompatível falha fechado — Tarefas 1 e 3.
- Zero inicial, colagem/autofill, teclado e viewport de 320 px: seis campos utilizáveis e `OK` somente com código completo — Tarefa 5.

---

## File Structure

| Arquivo | Responsabilidade |
|---|---|
| `crates\chat-store\migrations\0003_email_verification.sql` | Política histórica/nova, pendências e orçamento persistente |
| `crates\chat-store\src\email_verification.rs` | Chave OTP, prova, orçamento, persistência e promoção transacional |
| `crates\chat-store\src\repo\users.rs`, `crates\chat-store\src\sessions.rs`, `crates\chat-store\src\auth.rs` | Helpers transacionais e elegibilidade de conta |
| `crates\chat-store\src\crypto.rs`, `crates\chat-store\src\keyring.rs`, `crates\chat-store\src\lib.rs`, `crates\chat-store\src\rotate.rs` | AAD pendente, decoder de chave, export e rotação também da nova tabela |
| `crates\server\src\email.rs` | Trait de envio e adapter Resend |
| `crates\server\src\email_verification_routes.rs` | Início, reenvio, confirmação e mapeamento HTTP |
| `crates\server\src\config.rs`, `crates\server\src\lib.rs`, `crates\server\src\main.rs`, `crates\server\src\limiter.rs`, `crates\server\src\auth_routes.rs` | DI, configuração, rotas, limites, cleanup e integração com login |
| `ui\src\lib\email-verification.ts` | DTOs/constantes do contrato, sem segredos |
| `ui\src\lib\auth.svelte.ts`, `ui\src\lib\serverApi.ts`, `ui\src\lib\mock.ts` | Estado transitório, adoção de sessão, erros tipados e fake coerente |
| `ui\src\components\CodigoEmail.svelte`, `ui\src\components\VerificarEmail.svelte` | Campos OTP e popup, sem transporte duplicado |
| `ui\src\components\AuthScreen.svelte` | Abertura após validação e retorno seguro ao formulário/login |
| `deploy\.env.example`, `deploy\docker-compose.yml`, `deploy\README.md`, `README.md`, `CONTRACT.md` | Configuração protegida, contrato e operação |

Nenhum SDK Resend novo é necessário: reqwest, async-trait e criptografia já são dependências. Testar HTTP do provedor com um servidor Axum local, sem serviço externo.

Todos os comandos partem da raiz da worktree de implementação. Neste checkout, entrar nela com `Set-Location .superpowers\worktrees\auth-home-appearance` antes de executar os comandos do plano.

### Task 1: Persistência segura e promoção atômica

**Files:**
- Create: `crates\chat-store\migrations\0003_email_verification.sql`
- Create: `crates\chat-store\src\email_verification.rs`, `crates\chat-store\tests\email_verification.rs`
- Modify: `crates\chat-store\src\lib.rs`, `crates\chat-store\src\crypto.rs`, `crates\chat-store\src\keyring.rs`, `crates\chat-store\src\repo\users.rs`, `crates\chat-store\src\sessions.rs`
- Modify/Test: `crates\chat-store\src\rotate.rs`, `crates\chat-store\tests\rotate.rs`
- Reuse: `crates\chat-store\tests\common\mod.rs`

**Interfaces:**
- Consumes: `Keyring`, `crypto::{seal,open,aad_email}`, `auth::hash_password`, `NewUser`, `PgPool`, `time::OffsetDateTime`.
- Produces in `email_verification`:
  - `VerificationKey::from_lookup(impl Fn(&str)->Option<String>) -> Result<VerificationKey, KeyringError>` e `from_env()`, lendo `APP_EMAIL_VERIFICATION_KEY`; bytes zeroizados, Debug redigido. Reutilizar `keyring::decode_key` com visibilidade `pub(crate)`.
  - `RegistrationInput<'a> {username:&'a str,email:&'a str,password_hash:&'a str}`.
  - `begin_registration(pool:&PgPool,keyring:&Keyring,key:&VerificationKey,input:RegistrationInput<'_>,now:OffsetDateTime) -> Result<PendingDelivery,VerificationError>` async.
  - `resend_registration(pool:&PgPool,keyring:&Keyring,key:&VerificationKey,id:Uuid,token:&str,generation:i32,now:OffsetDateTime) -> Result<PendingDelivery,VerificationError>` async.
  - `verify_registration(pool:&PgPool,keyring:&Keyring,key:&VerificationKey,id:Uuid,token:&str,generation:i32,code:&str,now:OffsetDateTime) -> Result<VerifiedRegistration,VerificationError>` async.
  - `cleanup_expired(pool:&PgPool,now:OffsetDateTime) -> Result<u64,RepoError>` async.
  - `ChallengeMeta {id:Uuid,generation:i32,expires_at:OffsetDateTime,resend_available_at:OffsetDateTime}`.
  - `PendingDelivery {meta:ChallengeMeta,verification_token:Option<String>,recipient:String,code:String}`; token `Some` somente no início. Debug redige destinatário/código/token.
  - `VerifiedRegistration {user:User,session:NewSession}`.
  - `VerificationError::{Invalid,Superseded(ChallengeMeta),Consumed,CodeExpired,RegistrationExpired,Locked,RateLimited{retry_after_seconds:u64},DuplicateEmail,DuplicateUsername,Repo(RepoError)}`; nenhuma variante leva código/senha.
- Produces: `crypto::aad_pending_registration_email(id:Uuid)->Vec<u8>`.
- Produces `pub(crate)` helpers async:
  - `users::create_user_in_tx(tx:&mut sqlx::Transaction<'_,sqlx::Postgres>,keyring:&Keyring,input:NewUser<'_>,verified_at:Option<OffsetDateTime>)->Result<User,RepoError>`.
  - `sessions::create_session_in_tx(tx:&mut sqlx::Transaction<'_,sqlx::Postgres>,user_id:Uuid,user_agent:Option<&str>,ip:Option<std::net::IpAddr>)->Result<NewSession,RepoError>`.
- `User`/`UserRow` passam a carregar `email_verified_at:Option<OffsetDateTime>` e `email_verification_required:bool`; os wrappers públicos atuais conservam suas assinaturas.
- `rotate::rotate_batch(pool,keyring,batch)` preserva assinatura e inclui `RotateStats.pending_registrations:u64`; zero dos três contadores indica lote vazio. Não alterar os nomes `users`/`messages`.

- [ ] **Step 1: Escrever testes de banco/criptografia antes do produto**

Em `email_verification.rs` de testes, usar Postgres real isolado e `now` injetado:

```rust
assert_eq!(counts_after_begin, (0, 0, 0)); // users, profiles, sessions
assert_eq!(counts_after_valid_code, (1, 1, 1));
assert!(verified_at.is_some());
assert!(email_verification_required);
assert!(matches!(replay, Err(VerificationError::Consumed)));
```

Casos nomeados: `token_invalido_nao_consume_tentativas`, `codigo_zero_inicial_e_hmac_escopado`, `reenviar_invalida_geracao_sem_zerar_erros`, `geracao_obsoleta_devolve_metadados_sem_novo_envio`, `quinta_falha_bloqueia_inclusive_codigo_correto`, `duas_confirmacoes_criam_uma_sessao`, `rollback_nao_deixa_usuario_parcial`, `cinco_envios_contam_novos_ids_e_reinicios`, `cooldown_e_expiracao_usam_agora_do_servidor`, `email_pendente_usa_aad_e_key_version_corretos`, `limpeza_nao_remove_usuarios`.

O teste de migração aplica 0001/0002, insere usuário legado com sessão, aplica 0003 e verifica flag false/data NULL; nova linha tem flag true. `reaplicar_migrator_preserva_flags_e_datas` executa novamente o migrator e confirma esses valores. Testar erro de uniqueness no commit sem trocar credenciais de uma conta real.

Em `tests\rotate.rs`, criar pendência com V1, rotacionar com V1+V2 e confirmar com sucesso após mudar para V2: nonce/ciphertext mudam, AAD abre corretamente, contador de pendências é 1 e depois 0. Recibo consumido com payload NULL não causa loop nem falha; corrupção faz rollback do lote de pendências.

- [ ] **Step 2: Observar RED com banco efetivamente disponível**

Precondition PowerShell: `if (-not $env:TEST_DATABASE_URL) { throw 'Postgres de teste obrigatorio; nao aceitar skip como aprovacao' }`
Run: `cargo test -p chat-store --test email_verification`
Expected: falhas por módulo/migração/regras ausentes, não aprovação por `TEST_DATABASE_URL` ausente.

- [ ] **Step 3: Implementar o núcleo de persistência**

Aplicar o esquema, AAD e interfaces acima. Gerar token/código no sistema operacional, calcular HMAC exatamente como a spec e validar em tempo constante. Reservar orçamento sob UPSERT/lock antes de persistir o envio; uma nova pendência não reinicia orçamento do e-mail. Reenvio valida token e geração sob lock, mantém erros cumulativos e limita expiração a 24 h.

Promoção usa uma transação e os dois helpers, recriptografa o e-mail para AAD do usuário, marca data real e consome/limpa payload da pendência. Tentativa incorreta válida incrementa o contador com commit antes de retornar erro; testar a persistência em chamadas/conexões distintas. Não abrir transação aninhada nem chamar Resend aqui. Preservar wrappers atuais e seu comportamento durante esta tarefa; os gates de autenticação são a Tarefa 3.

Estender `rotate_batch` com lote da nova tabela, mesmo padrão de locks/rollback/nonce novo; incluir todo payload ainda presente, mesmo vencido e ainda não limpo. Atualizar asserções literais de `RotateStats` nos testes existentes.

- [ ] **Step 4: Observar GREEN e regressão do chat-store**

Run: comando da etapa 2 e `cargo test -p chat-store`.
Expected: testes de banco realmente executados, inclusive concorrência e migração; nenhuma dependência de rede/mail.

- [ ] **Step 5: Commit**

Adicionar apenas migração, módulo, helpers e testes desta tarefa.
`git commit -m "feat(auth): persiste cadastro pendente e prova de email" -m "Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>"`

### Task 2: Adapter Resend e configuração sem vazamento

**Files:**
- Create: `crates\server\src\email.rs`
- Modify: `crates\server\src\config.rs`, `crates\server\src\lib.rs`, `crates\server\src\main.rs`
- Modify: `crates\server\tests\common\mod.rs`
- Modify/Test constructors: `crates\server\tests\auth_http.rs`, `crates\server\tests\messages_http.rs`, `crates\server\tests\presence_http.rs`, `crates\server\tests\profile_http.rs`, `crates\server\tests\rodas_http.rs`, `crates\server\tests\token_http.rs`, `crates\server\tests\ws.rs`

**Interfaces:**
- Consumes: `PendingDelivery`/`VerificationKey` da Tarefa 1.
- Produces `email::VerificationEmail {verification_id:Uuid,generation:i32,to:String,code:String}` com Debug redigido.
- Produces trait `VerificationEmailSender: Send + Sync`, método async `send(&self,email:&VerificationEmail)->Result<(),EmailSendError>` via `async_trait`.
- Produces `ResendEmailSender::new(client:reqwest::Client,api_key:String,from:String)->Self` e `EmailSendError::{Rejected,Unknown}` sem corpo bruto. `Rejected` é resposta negativa conhecida; `Unknown` cobre timeout/falha ambígua.
- `Config` ganha `resend_api_key:String`, `resend_from:String`; Debug nunca mostra a chave. Validar ausência/vazio e remetente sem CR/LF; padrão da spec.
- `AppState` ganha `verification_key:VerificationKey` e `email_sender:Arc<dyn VerificationEmailSender>`.
- `tests::common` produz `RecordingEmailSender`, `test_verification_key()` e configuração falsa de envio; nada é exposto em rotas de produção.

- [ ] **Step 1: Testar envio HTTP e configuração**

Testes no módulo `email`: stub Axum em listener loopback dinâmico captura POST e afirma Bearer, JSON `from/to/text/html/subject`, código `000123`, chave `email-verification/<id>/1` e nenhuma senha. Respostas 2xx com ID são aceitas; 401/422/429/5xx são `Rejected`; timeout é `Unknown`. Assertar uma tentativa HTTP por `send`.

Testes `Config`: chave ausente/vazia falha; remetente default correto; `format!("{config:?}")`/erros do adapter não contêm chave, destinatário, código ou resposta do provedor.

- [ ] **Step 2: Observar RED**

Run: `cargo test -p server --lib email`
Expected: testes novos falham por adapter/config ausentes.

- [ ] **Step 3: Implementar adapter e DI**

Usar reqwest já instalado, endpoint fixo de produção, timeout de 8 s, corpo mínimo text+HTML estático e escaping de qualquer interpolação que não seja dígito validado. Resend só é chamado pelo serviço real; construtores de teste injetam recorder.

Atualizar os sete construtores de `AppState` e suas fontes de `Config` na mesma tarefa para o crate inteiro continuar compilando. Criar a chave OTP em `main` como já se faz com Keyring. Não colocar o segredo OTP como String duplicada em `Config`. Falha de configuração real impede startup; nunca cai para mailer falso.

Para o stub, manter construtor interno de teste com base URL loopback; a URL do provider não vira parâmetro HTTP controlado por cliente.

- [ ] **Step 4: Observar GREEN**

Run: comando da etapa 2 e `cargo test -p server --no-run`.
Expected: adapter/config passam, todos os targets compilam; nenhum envio externo.

- [ ] **Step 5: Commit**

Adicionar adapter, DI, configuração e construtores de teste alterados.
`git commit -m "feat(auth): integra envio de codigo via resend no servidor" -m "Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>"`

### Task 3: Contrato HTTP e gates obrigatórios de autenticação

**Files:**
- Create: `crates\server\src\email_verification_routes.rs`, `crates\server\tests\email_verification_http.rs`
- Modify: `crates\server\src\auth_routes.rs`, `crates\server\src\limiter.rs`, `crates\server\src\lib.rs`, `crates\server\src\main.rs`
- Modify: `crates\chat-store\src\auth.rs`, `crates\chat-store\src\sessions.rs`
- Modify/Test: `crates\chat-store\tests\auth.rs`, `crates\chat-store\tests\sessions.rs`
- Modify/Test: `crates\server\tests\common\mod.rs` e os sete arquivos HTTP/WS da Tarefa 2

**Interfaces:**
- Consumes: Tarefas 1/2; `crate::jwt::issue`, `auth_routes::client_key`.
- Produces: `email_verification_routes::router()->Router<Arc<AppState>>` para `/auth/register`, `/auth/email-verification/resend` e `/auth/email-verification/verify`. Tirar apenas register do router antigo; não duplicar a rota.
- Produces DTOs Rust com serde camelCase exatamente iguais à seção 6 da spec. Erro preserva `{error:string}` e adiciona `code:string`/`retryAfterSeconds?:u64`; superseded autenticado inclui `challenge` atual sem token, com delivery unknown.
- Produces `auth::validate_registration(username:&str,email:&str,password:&str)->Result<(),AuthError>`, extraindo as validações já existentes e reutilizando-as tanto no register de baixo nível quanto na rota nova.
- Produces `pub(crate)` `auth_routes::AuthResponse` serializável e `response_for_session(state:&AppState,user:&chat_store::repo::users::User,session:chat_store::sessions::NewSession)->Result<AuthResponse,Box<axum::response::Response>>`. Helper síncrono apenas assina JWT/monta o DTO; login reutiliza, confirmação não cria segunda sessão.
- `auth::login`, `sessions::{create_session,create_session_in_tx,rotate_session,session_is_active}` preservam assinaturas e aplicam elegibilidade da spec.
- Negação de elegibilidade retorna `AuthError::InvalidCredentials` no login, `RepoError::Forbidden` na criação de sessão, `AuthError::Expired` na rotação e `false` na checagem. `issue_tokens` mapeia Forbidden para 401 genérico, não erro interno.
- Produces `Rule::{EmailVerificationSend,EmailVerificationAttempt}` com limites 10/h e 30/min por IP. Orçamento de e-mail continua exclusivamente no Postgres.
- `tests::common::register_verified(app:&Router,mailer:&RecordingEmailSender,username:&str,email:&str,password:&str)->serde_json::Value` async devolve AuthResponse após duas chamadas reais e leitura do recorder.

- [ ] **Step 1: Escrever jornada e casos de bypass**

Em `email_verification_http`: `register_202_sem_tokens_nem_conta`, `codigo_correto_cria_e_autentica`, `codigo_errado_expirado_reenviado_repetido`, `provider_indisponivel_nao_autentica`, `cliente_antigo_recebe_upgrade_sem_envio`, `ip_falso_nao_fura_limite`, `orcamento_persiste_entre_apps`, `confirmacao_concorrente_e_resposta_perdida`, `reenvio_com_resposta_perdida_recupera_geracao_sem_token_nem_novo_envio`.

```rust
assert_eq!(register_status, StatusCode::ACCEPTED);
assert!(body.get("accessToken").is_none());
assert!(body.get("refreshToken").is_none());
assert!(body.get("code").is_none());
assert_eq!(login_before_verify, StatusCode::UNAUTHORIZED);
assert_eq!(verify_status, StatusCode::OK);
assert_eq!(get_me_with_verified_token, StatusCode::OK);
```

Inserir também usuário novo `required=true, verified_at=NULL` via banco e sessão de fixture para provar bloqueio no login, refresh, extractor, WS e LiveKit. Inserir usuário legado `required=false, verified_at=NULL` e provar login/refresh válidos sem mudar sua data. Em teste de refresh, manter a rotação/reuse detection existente.

Recuperação: perder a primeira resposta de confirmação, repetir e obter consumo conhecido, depois login normal; contar um único usuário/perfil e uma sessão daquele commit. Verificar que repetir o desafio não inicia sessão de conta já existente.

- [ ] **Step 2: Observar RED**

Run com `TEST_DATABASE_URL` obrigatório: `cargo test -p server --test email_verification_http`
Run: `cargo test -p chat-store --test auth --test sessions`
Expected: rotas/contrato novos e gates ausentes; não skips.

- [ ] **Step 3: Implementar rotas, gates e manutenção**

Início valida versão/entrada, aplica limites, extrai validação/hash Argon2id via `spawn_blocking`, chama núcleo e depois o sender. Os três handlers respeitam 16 KiB e nunca devolvem código. Para falha/timeout Resend, devolver 202 com desafio e `delivery=failed/unknown`, sem mentir sobre envio nem desfazer uma pendência possivelmente enviada.

Verificação gera JWT para `VerifiedRegistration.session` já criada; **não** chamar `issue_tokens` outra vez e duplicar sessão. Reenvio valida token/geração/limites antes do provider. Mapear erros e Retry-After como na spec, sem refresh retry nas rotas públicas.

Aplicar gates no repositório/autenticação e checagem de sessão compartilhada pelo WS/extractor. Não fazer grandfather por data calculada no cliente. Adaptar fixtures de auth/sessions para prova explícita; fixtures HTTP/WS passam por `register_verified`, não por bypass de produção.

Acoplar cleanup a cada 10 min ao lifecycle de `main`, com cancelamento e sem locks durante espera. A função de limpeza só conhece tabelas efêmeras.

- [ ] **Step 4: Observar GREEN e regressão dos contratos**

Run: comandos da etapa 2 e `cargo test -p server`.
Expected: todas as jornadas HTTP/WS/LiveKit de teste continuam válidas com fixture verificada e nenhum mail real. Inspecionar logs para ausência de segredo/código/endereço.

- [ ] **Step 5: Commit**

Adicionar rotas, gates, limites, cleanup e fixtures desta tarefa.
`git commit -m "feat(auth): exige prova de email antes de emitir sessao" -m "Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>"`

### Task 4: Estado transitório do cliente e mock compatível

**Files:**
- Create: `ui\src\lib\email-verification.ts`
- Modify/Test: `ui\src\lib\auth.svelte.ts`, `ui\src\lib\auth.svelte.test.ts`, `ui\src\lib\serverApi.ts`, `ui\src\lib\mock.ts`
- Create: `ui\src\lib\serverApi.test.ts`
- Create: `ui\src\lib\email-verification.test.ts` (contrato do fake, não teste de constantes)

**Interfaces:**
- Consumes: DTOs HTTP da Tarefa 3 e `request<T>` existente.
- Produces `VerificationChallenge {status:'verification_required';verificationId:string;verificationToken:string;generation:number;codeLength:6;expiresAt:string;resendAvailableAt:string;delivery:'sent'|'failed'|'unknown'}`.
- Produces `PendingRegistration = Omit<VerificationChallenge,'verificationToken'>`.
- Produces `parsePendingRegistration(value:unknown):PendingRegistration|null`, validando campos, geração positiva, codeLength 6 e datas RFC3339 antes de consumir metadados de erro.
- Produces `VerifyEmailOutcome = 'signedIn'|'retry'|'loginRequired'|'restartRequired'` e `ResendVerificationOutcome = 'ready'|'retry'|'restartRequired'`.
- `AuthStore` produz `pendingRegistration:PendingRegistration|null`, `registrationStep:'idle'|'requesting'|'code'|'verifying'|'resending'` e `registrationError:string|null`; token fica em campo privado.
- `AuthStore.signUp(username:string,email:string,password:string):Promise<boolean>` agora significa “pendência criada”, **não** “autenticado”. `signIn` mantém assinatura/comportamento para contas elegíveis.
- Produces `verifyEmail(code:string):Promise<VerifyEmailOutcome>`, `resendVerification():Promise<ResendVerificationOutcome>`, `cancelRegistration():void`.
- Produces privado `#acceptSession(res:AuthResponse,version:number):Promise<boolean>`, compartilhado pelo login e confirmação, adotando conta/token somente após `/me` e checagem de versão.
- `ApiError(status:number,message:string,details?:{code?:string;retryAfterSeconds?:number;challenge?:unknown})` conserva os dois argumentos antigos. Não mudar retry autenticado de outras rotas.

- [ ] **Step 1: Testar estado antes da home e respostas atrasadas**

Adicionar testes nomeados `signup_202_nao_grava_sessao`, `verify_200_carrega_me_e_adota_sessao`, `cancelar_ignora_resposta_antiga`, `reenviar_nao_regrede_geracao`, `me_falhou_apos_prova_retorna_login`, `confirmacao_consumida_permite_login`, `timeout_mantem_recuperacao_sem_autenticar`.

```ts
expect(auth.status).toBe('signedOut');
expect(auth.pendingRegistration?.generation).toBe(1);
expect(localStorage.getItem('sheeshcord:conta')).toBeNull();
expect(JSON.stringify(auth.pendingRegistration)).not.toContain(verificationToken);
```

Após cancelar e resolver uma Promise de confirmação antiga, continuar signedOut, sem `/me` adotado e sem storage. Se já há outro pedido, o finally antigo também não pode limpar busy/erro do novo. Após prova bem-sucedida e `/me`, esperar signedIn e somente a sessão normal persistida. Testar metadados opcionais em ApiError sem quebrar erros de convites/401 antigos. Perder resposta de reenvio, receber superseded com challenge válido, atualizar geração e confirmar com o novo código deve funcionar sem novo envio; metadados malformados são recusados.

- [ ] **Step 2: Observar RED**

Run: `pnpm -C ui exec vitest run src\lib\auth.svelte.test.ts src\lib\serverApi.test.ts src\lib\email-verification.test.ts`
Expected: signup ainda tenta ler token de um 202; estado e métodos ausentes.

- [ ] **Step 3: Implementar estado com epoch e fake coerente**

Enviar `verificationFlow:"email-code-v1"`. Usar `#sessionVersion` para invalidar respostas de início/reenvio/confirmação após cancelar/sair/trocar de fluxo, inclusive finally/erros/busy; não gravar credenciais antes de `/me` confirmar e a versão continuar atual. Guardar o token de desafio apenas em campo privado, limpar ao sair/cancelar/confirmar e bloquear duplo envio. Reenvio usa `request<PendingRegistration>`, não espera token novo. Superseded autenticado atualiza somente metadados válidos do mesmo ID/epoch e geração não inferior; limpar código para permitir recuperação após resposta perdida. O parser reconstrói uma whitelist de campos, não devolve um cast do objeto bruto.

Uma resposta 200 conhecida seguida de erro em `/me`, ou `verification_consumed`, limpa pendência, mostra `Conta confirmada. Entre com sua senha.` e retorna loginRequired sem adotar tokens parciais. `registration_expired`/`verification_locked` limpam pendência e retornam restartRequired; `verification_expired` conserva-a e retorna retry para permitir reenvio. Timeout conserva a possibilidade de repetir/voltar; não assume sucesso.

O fake `createMockServerApi` reproduz os três endpoints, expiração/geração/erros/ausência de sessão prévia. **Somente o fake** usa códigos determinísticos: `000123` na geração 1 e `000124` na geração 2, incrementados por geração e formatados em seis dígitos. O teste do fake rejeita `000123` após reenvio e aceita `000124`; não manter um código fixo que torne esse teste impossível. A conta demo existente continua elegível. Não adicionar campo `code` à resposta de produção nem bypass por env no servidor.

- [ ] **Step 4: Observar GREEN**

Repetir etapa 2; esperar todos os casos passarem. O teste do fake confirma criação, prova e login, e falha se ele ainda autenticar diretamente no cadastro.

- [ ] **Step 5: Commit**

Adicionar contrato, store, metadados de erro, mock e testes desta tarefa.
`git commit -m "feat(ui): modela cadastro pendente sem sessao antecipada" -m "Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>"`

### Task 5: Popup cinza, seis campos e recuperação acessível

**Files:**
- Create: `ui\src\components\CodigoEmail.svelte`, `ui\src\components\CodigoEmail.test.ts`
- Create: `ui\src\components\VerificarEmail.svelte`, `ui\src\components\VerificarEmail.test.ts`
- Modify/Test: `ui\src\components\AuthScreen.svelte`, `ui\src\components\AuthScreen.test.ts`, `ui\e2e\app.spec.ts`

**Interfaces:**
- Consumes: estado/métodos da Tarefa 4, `Dialog({open,title,id,children})`.
- Produces `CodigoEmail({value:string,disabled?:boolean,error?:string|null,onchange:(code:string)=>void})`; seis inputs controlados, não chama API.
- Produces `VerificarEmail({auth:AuthStore,onvoltar:(destino:'login'|'register')=>void})`; visibilidade segue `registrationStep`, localiza contador, chama `verifyEmail`/`resendVerification`, sem cópia do token. loginRequired retorna ao login; restartRequired/fechar retornam ao cadastro.
- Se o plano de interface já foi aplicado, usar `.dialogo-conteudo`. Se não, usar `Dialog` atual sem duplicar sua moldura/scroll; os dois planos não exigem ordem de execução.

- [ ] **Step 1: Escrever testes de interação e jornada**

Unitários: `preserva_zero_inicial_e_distribui_colagem`, `autofill_primeiro_campo_distribui_seis`, `backspace_setas_e_foco`, `ok_so_com_seis_sem_autosubmit`, `reenviar_aguarda_servidor`, `fechar_limpa_codigo_senha_e_token`.

```ts
expect(inputs.map(input => input.value).join('')).toBe('000123');
expect(screen.getByRole('button', {name:'OK', exact:true})).toBeEnabled();
expect(verifySpy).not.toHaveBeenCalled(); // completar não envia
```

E2E `email obrigatório:` em 400×700 e 320×760: Criar conta abre popup cinza; sem código não há home nem conta persistida; erro mantém modal; colar `000123` e clicar OK abre home; reenvio invalida código anterior. Mock de rede lento prova cancelamento e ausência de login atrasado. Testar delivery failed/unknown, expiração, tentativas bloqueadas, Esc/fechar e recuperação de confirmação consumida.

Atualizar a jornada de cadastro existente para confirmar o código antes de criar roda/editar perfil. Rodar axe no popup com seis labels; teclado alcança todos os campos, OK e reenvio sem cortes ou disputa com arrasto de janela.

- [ ] **Step 2: Observar RED**

Run: `pnpm -C ui exec vitest run src\components\CodigoEmail.test.ts src\components\VerificarEmail.test.ts src\components\AuthScreen.test.ts`
Run: `$env:CI='1'; pnpm -C ui exec playwright test --grep 'email obrigatório:' --workers=2`
Expected: popup/inputs ainda ausentes e jornada sem prova.

- [ ] **Step 3: Implementar componentes e integrar submit**

Inputs são `type=text`, `inputmode=numeric`, labels `Dígito N de 6`; suportar zeros, colagem e autofill no primeiro campo sem `type=number`. Aceitar somente seis dígitos ASCII após remover separadores de espaço/hífen; colagem com outros caracteres falha com feedback. Não submeter ao preencher o último dígito; Enter/OK só com valor completo.

Depois da validação local, abrir o modal na fase requesting. Limpar senha do componente ao finalizar o início ou cancelar. Countdown vem de datas do servidor e não reinicia por render. Não apresentar sucesso de envio quando `delivery` não for sent; `sent` informa aceitação, não garantia de entrega. Erros usam `role=alert`/descrição dos campos; não remover valor por erro transitório de rede.

Fechar/Esc usa `cancelRegistration()` e limpa estado local, sem permitir resposta tardia adotar sessão. O contêiner não visual do popup recebe `data-sem-arrasto`, impedindo que o `use:arrastavel` da autenticação capture cliques no padding do modal. Quando a prova é conhecida mas sessão falha, retornar ao login preservando apenas e-mail/username e a mensagem de recuperação. Preservar pontilhado/blob, destaque branco de login e destaque do cadastro.

- [ ] **Step 4: Observar GREEN e regressão de interface**

Run: comandos da etapa 2, `pnpm -C ui lint`, `pnpm -C ui test`, `pnpm -C ui build`.
Run: `$env:CI='1'; pnpm -C ui exec playwright test --workers=2 --retries=0`
Expected: suíte habilitada completa passa; skips antigos são identificados, não contados como jornadas de verificação.

- [ ] **Step 5: Commit**

Adicionar somente componentes, integração AuthScreen e testes desta tarefa.
`git commit -m "feat(ui): exige codigo de email em popup de cadastro" -m "Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>"`

### Task 6: Operação, compatibilidade e aceitação integrada

**Files:**
- Modify: `deploy\.env.example`, `deploy\docker-compose.yml`, `deploy\README.md`, `README.md`, `CONTRACT.md`
- Test: testes existentes/criados nas Tarefas 1–5; sem suite paralela de produção

**Interfaces:**
- Consumes: fluxo completo das Tarefas 1–5.
- Produces: documentação de `RESEND_API_KEY`, `RESEND_FROM`, `APP_EMAIL_VERIFICATION_KEY`, migração/rollback e contrato `email-code-v1`, sem nenhum valor real de segredo.
- Nenhuma API ou dependência nova.

- [ ] **Step 1: Fixar os checks operacionais que precisam falhar antes do rollout**

Conferir os testes já definidos nas Tarefas 1–3: startup sem chave falha; Debug não vaza; API nova rejeita cadastro de cliente antigo mas aceita login de conta legada; `reaplicar_migrator_preserva_flags_e_datas` não muda datas/flags históricas. Não duplicar esses casos nesta tarefa de operação.

- [ ] **Step 2: Verificar os checks de rollout**

Run: `cargo test -p server --lib config`
Run com Postgres: `cargo test -p server --test email_verification_http` e `cargo test -p chat-store --test email_verification`
Expected: ausência de configuração é erro conhecido e compatibilidade/migração passam. Esta etapa é integração: não fabricar RED em documentação sem mudança de comportamento.

- [ ] **Step 3: Documentar e conectar configuração ao deploy**

Compose injeta os três valores no serviço server usando variáveis protegidas; `.env.example` contém apenas placeholders inválidos e instruções de geração/armazenamento. Atualizar o comando de desenvolvimento para não sugerir que o servidor real inicia sem mailer configurado. Atualizar `CONTRACT.md` com requests/respostas/status/limites; ele não deve continuar prometendo tokens no cadastro.

Runbook: backup do banco, conferir domínio/remetente no painel Resend, preservar DNS informado, configurar segredos fora do Git, aplicar migração, disponibilizar cliente compatível e só então aceitar cadastros reais. Login legado não exige campanha de e-mail. Rollback de emergência não pode restaurar um binário que volte a cadastrar sem prova; desabilitar cadastro no proxy/manter API de verificação até correção. Não publicar ou configurar ambientes sem solicitação explícita.

- [ ] **Step 4: Aceitação final sem confundir fake com envio real**

Run com Postgres obrigatório: `cargo fmt --all -- --check`, `cargo clippy -p chat-store -p server --all-targets --locked -- -D warnings`, `cargo test -p chat-store -p server`.
Run: `pnpm -C ui lint`, `pnpm -C ui test`, `pnpm -C ui build` e Playwright completo como na Tarefa 5.

Compilar cliente Windows em target curto próprio, serial, e testar o popup em perfil separado. Os testes automatizados usam recorder/fake, nunca Resend real. Somente com configuração protegida e autorização de envio, fazer smoke test em uma caixa controlada: receber código, rejeitar errado, confirmar certo, conferir `email_verified_at`, entrar/sair e fazer refresh. Sem isso, declarar “integração automatizada validada; entregabilidade real pendente”, não conclusão de entrega de e-mail.

- [ ] **Step 5: Commit**

`git add deploy\.env.example deploy\docker-compose.yml deploy\README.md README.md CONTRACT.md`

`git commit -m "docs(auth): documenta verificacao de email e operacao resend" -m "Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>"`

## Ordem e handoff

Dependências: **1 → 2 → 3 → 4 → 5 → 6**. Tarefas não autorizam publicar commits intermediários. O plano de interface é independente; ao combiná-los, executar seus ajustes de modal antes da aceitação visual final deste plano.

Revisar as decisões propostas antes da execução, especialmente código de seis dígitos, limites, contas antigas preservadas e cadastro pendente sem reserva de username. Recomenda-se **Native**: os seis passos compartilham contrato e lifecycle de autenticação; execução contínua reduz divergência entre banco/API/UI, com revisão independente do conjunto ao terminar.
