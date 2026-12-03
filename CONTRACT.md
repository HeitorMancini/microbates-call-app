# Contrato entre módulos (Sheeshcord)

App de voz + compartilhamento de tela + chat de texto para rodas de amigos, servidor
LiveKit em `https://live.microbates.com:8443` (servidor doméstico x86_64, ver `deploy/README.md`). Tauri 2 + Svelte 5 (UI) + núcleo
Rust; mídia nativa (SDK Rust do LiveKit). O servidor HTTP (`crates/server`) é um servidor
de contas: cadastro/login, rodas (grupos), convites, chamadas de voz, mensagens e
presença — não existe mais um servidor de senha única por sala.

## Servidor de contas (HTTP, Axum; escuta em `127.0.0.1:7890` por padrão, atrás do Caddy; ver `Config`)

Respostas de erro contêm `{"error": string}`; a verificação acrescenta `code` e,
quando indicado abaixo, metadados seguros. Rotas autenticadas (exceto `/health`,
`/auth/register`, `/auth/email-verification/resend`, `/auth/email-verification/verify`,
`/auth/login`, `/auth/refresh`) exigem
`Authorization: Bearer <access_token>`; um token ausente/inválido/expirado ou sessão
revogada responde `401 {"error":"não autorizado"}` (exceção: `/token`, ver abaixo).
`GET /invites/{code}` também exige um token válido, mas de **qualquer** usuário
autenticado (não precisa já ser membro da roda) — é só a prévia antes de entrar.

### `/auth/*`, `/me` — contas e sessão
- `POST /auth/register` body `{username, email, password, verificationFlow:"email-code-v1"}`
  -> `202 Challenge` (abaixo); **não cria usuário, perfil ou sessão**, não emite tokens
  de sessão e não reserva username. Sem o fluxo exato: `400 client_upgrade_required`,
  sem pendência nem envio.
- `POST /auth/email-verification/resend` body
  `{verificationId, verificationToken, generation}` -> `202 Challenge`, sem repetir
  `verificationToken`; gira geração/código antes do envio e invalida o anterior.
- `POST /auth/email-verification/verify` mesmo body mais `code` (string de seis dígitos
  ASCII, preserva zeros) -> `200 {accessToken, refreshToken,
  user:{id, username, displayName}}`. Promoção atômica cria usuário, perfil e **uma**
  sessão; a resposta usa essa sessão. Cliente valida `/me` antes de persistir tokens
  ou abrir home/WebSocket/LiveKit.
- `POST /auth/login` body `{email, password}` -> `200 {accessToken, refreshToken,
  user}`; `401 {"error":"credenciais inválidas"}` (não distingue e-mail
  desconhecido de senha errada).
- `POST /auth/refresh` body `{sessionId, refreshToken}` -> `200 {accessToken,
  refreshToken}` (rotaciona o refresh token da sessão).
- `POST /auth/logout` (autenticado) -> `204` (revoga a sessão do access token usado).
- `GET /me` (autenticado) -> `200 {id, username, displayName, accentColor, hasAvatar}`.
- `PATCH /me` body `{displayName?, accentColor?}` (`accentColor: null` reseta para
  automático; campo ausente = não altera) -> `200` mesmo shape de `GET /me`.
- `PUT /me/avatar` body = bytes da imagem (decodificados e revalidados pelo servidor,
  `Content-Type` do cliente nunca é confiável) -> `200` mesmo shape de `GET /me`;
  `413` arquivo muito grande, `415` tipo não suportado, `400` imagem inválida/corrompida.
- `DELETE /me/avatar` -> `200` mesmo shape de `GET /me`.
- `GET /users/{id}/avatar` -> bytes da imagem ou `404`.

`Challenge = {status:"verification_required", verificationId, verificationToken?,
generation, codeLength:6, expiresAt, resendAvailableAt, delivery:"sent"|"failed"|"unknown"}`.
Datas são RFC3339/UTC. O token aleatório só vem no cadastro inicial; cliente o mantém
apenas em memória. `sent` significa aceitação pelo provedor, não entrega à caixa.
Falha/timeout de envio não desfazem a pendência nem repõem limites.

Código válido por 10 minutos, reenvio após 60 segundos, cinco erros acumulados por
pendência (reenvio não zera tentativas), pendência de até 24 horas. Orçamento de
cinco envios/e-mail/hora persistido no Postgres entre IDs/processos/IPs; também
10 envios/IP/hora, cinco inícios de cadastro/IP/hora e 30 verificações/IP/minuto
(limites IP em memória por processo). As três rotas públicas têm corpo máximo 16 KiB
(`413`); não usam Bearer, refresh ou retry automático.

Erros tipados: `400 verification_invalid`/`registration_invalid`;
`409 verification_superseded` (só com prova de token válida, traz `challenge` atual,
sem token, `delivery:"unknown"`), `verification_consumed`, `email_in_use` ou
`username_in_use`; `410 verification_expired` (pode reenviar), `registration_expired`
ou `verification_locked` (reiniciar cadastro); `429 verification_rate_limited`
com `retryAfterSeconds` e header `Retry-After`. Falhas internas: `500 internal_error`.
JSON malformado recebe mensagem fixa, sem ecoar corpo/token/código.

Sucesso perdido após confirmar não reedita sessão: `verification_consumed` pede
login normal. Fechar/reiniciar o app descarta a prova em memória. Contas antigas
mantêm `email_verification_required=false`, inclusive `email_verified_at=NULL`:
continuam entrando sem campanha retroativa. Contas novas requerem confirmação;
login, refresh, sessões ativas, rotas protegidas, `/ws` e `/token` recusam contas
obrigadas mas não verificadas, inativas ou excluídas.

### `/rodas*`, `/calls/{id}`, `/invites*`, `/invitations*` — rodas, chamadas e convites
`RodaDto = {id, name, ownerId, channelId, memberCount, role, calls: CallDto[], unread}`;
`CallDto = {id, rodaId, name, position}`; `MemberDto = {userId, username, displayName,
role, avatarKey}`. Toda rota com `{roda_id}` responde `403 {"error":"proibido"}` se o
chamador não for membro e `404 {"error":"não encontrado"}` se a roda não existir/foi
excluída.
- `POST /rodas` body `{name}` -> `201 RodaDto` (chamador vira dono/membro).
- `GET /rodas` (autenticado) -> `200 RodaDto[]` das rodas do chamador.
- `POST /rodas/{roda_id}/calls` body `{name}` -> `201 CallDto`; publica
  `Event::CallAdded` para os membros.
- `DELETE /calls/{call_id}` -> `204`; publica `Event::CallRemoved`.
- `GET /rodas/{roda_id}/members` -> `200 MemberDto[]`.
- `DELETE /rodas/{roda_id}` -> `204` (só o dono); publica `Event::RodaDeleted`.
- `POST /rodas/{roda_id}/leave` -> `204`; publica `Event::MemberLeft` (inclusive para o
  próprio chamador, para fechar a tela da roda em outras sessões dele).
- `POST /rodas/{roda_id}/invites` -> `201 {code, link, expiresAt}` (link de convite por
  código, reutilizável até expirar/revogar).
- `GET /invites/{code}` (qualquer usuário autenticado) -> `200 {rodaName,
  memberCount}` (preview antes de entrar); `410` convite expirado/revogado/esgotado ou
  roda excluída.
- `DELETE /invites/{code}` -> `204` (revoga; só quem criou).
- `POST /invites/{code}/redeem` -> `200 RodaDto`; publica `Event::MemberJoined`.
- `POST /rodas/{roda_id}/invitations` body `{username}` -> `201 InvitationDto`
  (convite direto, não por link); publica `Event::InvitationReceived` ao convidado;
  limitado por `Rule::UsernameLookup`; `409` já convidado/tentando convidar a si mesmo.
  `InvitationDto = {id, rodaId, rodaName, inviteeId, invitedBy, invitedByName, status}`.
- `GET /invitations` (autenticado) -> `200 InvitationDto[]` (convites recebidos pelo
  chamador).
- `POST /invitations/{id}/accept` / `POST /invitations/{id}/decline` -> `200`/`204`.

### `/rodas/{roda_id}/messages`, `/messages/{id}`, `/rodas/{roda_id}/read` — chat
`MessageDto = {id, rodaId, senderId, senderName, content, createdAt, editedAt}`
(`senderId`/`senderName`/`content` são `null` numa mensagem apagada). Conteúdo: não pode
ficar vazio/só espaço, máx. 4000 caracteres.
- `GET /rodas/{roda_id}/messages?before=<uuid>&limit=<1..100, padrão 50>` -> `200
  MessageDto[]` (paginação por cursor, mais recentes primeiro).
- `POST /rodas/{roda_id}/messages` body `{content}` -> `201 MessageDto`; publica
  `Event::Message`; limitado por `Rule::SendMessage`.
- `PATCH /messages/{message_id}` body `{content}` -> `200 MessageDto`; publica
  `Event::Edited`; só o autor, que também precisa continuar membro da roda — qualquer
  outro caso (mensagem alheia/inexistente, não é mais membro) responde o mesmo
  `403 {"error":"proibido"}`, para nunca revelar se a mensagem existe.
- `DELETE /messages/{message_id}` -> `204`; publica `Event::Deleted` (apaga o conteúdo,
  mantém a linha); mesma regra de autorização do `PATCH`.
- `POST /rodas/{roda_id}/read` body `{...}` -> marca o ponteiro de leitura do chamador
  nessa roda (zera `RodaDto.unread` nas próximas consultas).

### `/rodas/{roda_id}/presence`, `/presence` — quem está em chamada
`ParticipantDto = {userId, displayName, avatarKey}`; `CallPresenceDto = {callId,
participants: ParticipantDto[]}`. A lista vem do estado real do LiveKit (participantes
conectados), mapeado de identity (`<user_id>` ou `viewer~<user_id>`) para membro;
identidades que não resolvem a um membro da roda são descartadas e participantes
`viewer~` nunca aparecem (são o viewer de vídeo só-assinatura da WebView, não uma pessoa
a mais). Com cache + TTL para não bater no LiveKit a cada poll da UI.
- `GET /rodas/{roda_id}/presence` -> `200 CallPresenceDto[]` (chamadas da roda com
  alguém conectado).
- `GET /presence` (autenticado) -> `200 CallPresenceDto[]` agregando todas as rodas do
  chamador.

### `GET /ws?token=<access_token>` — eventos em tempo real
Upgrade para WebSocket; o token é validado **antes** do upgrade (token
ausente/inválido/expirado/sessão revogada -> `401` simples, sem upgrade). A querystring
nunca é logada (o `TraceLayer` grava só o path). Depois de conectado o socket fecha com
código `4001`/`"token_expired"` quando o access token expira, ou `4002`/`"session_revoked"`
na próxima verificação periódica (padrão a cada 30 s) se a sessão foi revogada
(logout/refresh/etc). O servidor nunca espera nada do cliente além de ping/close
(tratados pelo axum/tungstenite antes da aplicação); não existe protocolo
cliente->servidor por esse socket. Eventos (`{"type": ..., ...}`, a tag da variante
serializada em `camelCase` via `#[serde(rename_all = "camelCase")]` — no fio é
`"message"`, `"edited"`, `"deleted"`, `"invitationReceived"`, `"memberJoined"`,
`"memberLeft"`, `"rodaDeleted"`, `"callAdded"`, `"callRemoved"`, `"resync"`, nunca o
PascalCase das variantes Rust abaixo):
`Message`, `Edited`, `Deleted`, `InvitationReceived`, `MemberJoined`, `MemberLeft`,
`RodaDeleted`, `CallAdded{call: CallEventPayload}`, `CallRemoved`, e `Resync` (o canal do
cliente encheu e um evento foi descartado; a UI deve recarregar rodas/mensagens pela
REST API em vez de assumir que viu tudo).

### `POST /token` — entrar numa chamada de voz (LiveKit)
Único endpoint com uma mensagem de erro própria para "sem conta": requisições sem
`Authorization: Bearer <access_token>` válido (incluindo o corpo antigo
`{room,name,password}` de clientes pré-contas) recebem
`401 {"error":"Entre com sua conta (atualize o app)."}` em vez do `401` genérico de
`/me`/`/rodas`. Body `{room: <uuid da call>, viewer?: bool}` -> `200 {token, url}`
(JWT LiveKit HS256 + URL do servidor LiveKit). `room` é `call.id` (não um nome livre);
a sala LiveKit real é `call-{call.id}`. `403 {"error":"Você não faz parte desta roda."}` se o chamador
tem conta válida mas não é membro da roda dona da chamada; `404` chamada/roda
inexistente ou excluída. O `name` claim do JWT vem do `display_name` da conta (não é
escolhido pelo cliente); a identity é `<user_id>` para join normal ou
`viewer~<user_id>` quando `viewer: true` (usado só pelo viewer de vídeo
só-assinatura da WebView — ver `is_viewer` em `crates/media`, que continua
filtrando esses participantes da lista/roster).

O desktop pede `viewer: true, camera: "watch"` para obter uma identidade auxiliar
única por visualizador, somente de assinatura, usada para tela e webcam. Em
servidores anteriores, o token `viewer~<user_id>` também serve para visualizar
as duas faixas. `camera: "publish"` mantém compatibilidade com a captura antiga
via WebView; a captura nativa usa a conexão normal do participante.

## Comandos Tauri (frontend -> Rust) — `invoke`
- `join_room({ serverUrl: string, room: string, accessToken: string })` -> `void`.
  `room` é o UUID da chamada (`call.id`); `accessToken` é o access token da conta
  logada (nunca mais nome/senha — ver `crates/core::JoinParams`, cujo `Debug` redige
  `access_token` como `"<redacted>"`).
- `update_access_token({ accessToken: string })` -> `void`: a UI reenvia o access token renovado (a cada 30 s confere/renova) enquanto há call; reconexões e `viewer_credentials` usam sempre o mais recente (o token da conta expira em 15 min). Sem call ativa, é ignorado.
- `leave_room()` -> `void`
- Webcam no Windows: `list_cameras()` -> `Device[]`, `start_camera({ callId, deviceId })`
  e `stop_camera()` -> `void`. `deviceId: null` usa a primeira câmera enumerada
  pelo Windows. Uma falha durante a captura emite `room://camera-error` (mensagem)
  e encerra a faixa de câmera.
- `set_muted({ muted: boolean })`, `set_deafened({ deafened: boolean })`
- `list_audio_devices()` -> `{ inputs: Device[], outputs: Device[] }` (`Device = { id: string, name: string }`)
- `select_audio_device({ kind: "input" | "output", id: string })`
- `set_mic_volume({ percent: number })` (0–200, 100 = sem alteração)
- `set_noise_suppression({ enabled: boolean })` (RNNoise; ligada por padrão)
- `set_mic_sensitivity({ percent: number })` (0–100; 100 = sem corte, padrão; menor corta mais ruído de fundo)
- `mic_level()` -> `number` (nível do microfone em dBFS antes do corte, `-100` sem sinal; a UI consulta ~15×/s com as configurações abertas)
- `list_screen_sources()` -> `ScreenSource[]` (`{ id: string, name: string, kind: "monitor" | "window" }`)
- `start_screen_share({ sourceId: string, preset: "1080p30" | "1080p60" | "720p30" })`, `stop_screen_share()`

## Eventos (Rust -> frontend) — `listen`
- `room://state` -> `{ status: "disconnected" | "connecting" | "connected" | "reconnecting" | "error", error?: string }`
- `room://participants` -> `Participant[]` com `{ id, name, muted, speaking, sharingScreen, isLocal }` — `name` é sempre o `name` claim do token LiveKit (o `display_name` da conta), nunca algo digitado pelo cliente, tanto para o participante local quanto para remotos.
- Vídeo: comando `viewer_credentials` -> `{ url, token }` (token `viewer~`, só assina); a UI conecta com `livekit-client` e exibe num `<video>`. Não há evento de frames.

## Núcleo Rust
- `crates/core`: máquina de estados da sala, **independente de UI e de LiveKit**, com traits `Transport`, `AudioSource`, `ScreenSource` mockáveis (`async_trait`). Sem dependências de Tauri. `JoinParams { server_url, room, access_token }`; `Session.local_name` carrega o `name` claim do token recebido, usado para o `Participant` local.
- `crates/media`: implementações reais (cpal, opus, windows-capture, livekit) das traits do `core` + fakes (tom senoidal, padrão de teste de vídeo) para testes/CI. `HttpTokenProvider` chama `POST {server_url}/token` com `Authorization: Bearer <access_token>` e corpo `{room, viewer}` (nunca senha/nome); mapeia `401` -> `TokenError::SignInRequired`, `403` -> `TokenError::NotMember`, com a mensagem do servidor quando presente.
- `src-tauri`: finaliza o mapeamento comandos/eventos acima chamando `core`.
- `crates/load-test`: por padrão minta JWTs do LiveKit localmente (`--api-key`/`--api-secret`), sem passar pelo servidor de contas. Aceita `--access-token`/`LOADTEST_ACCESS_TOKEN` (lista separada por vírgula, um token por cliente simulado, ciclando se houver menos tokens que participantes) para em vez disso trocar cada token por credenciais via `POST {--token-server-url}/token`, exercitando o caminho real — ver `crates/load-test/README.md` para como gerar contas descartáveis.
