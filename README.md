# μChat (microchat)

App desktop (Windows) de **voz + compartilhamento de tela + chat de texto** para pequenos
grupos de amigos ("rodas"), com contas (usuário/e-mail/senha) em vez de uma senha
compartilhada. O servidor (LiveKit + contas/rodas em Postgres) roda num **home lab
Ubuntu** (Docker Compose), exposto em `https://live.microbates.com:8443`.

## Visão geral

- Criar uma conta, confirmar o código de seis dígitos recebido por e-mail e entrar;
  criar uma **roda** (começa com um chat de texto e uma
  chamada de voz "Geral") ou entrar numa roda existente por convite (nome de usuário ou link).
- Uma roda pode ter várias chamadas de voz (independentes do chat de texto); a home mostra
  um card por roda, com **espiar** (ver quem está em cada chamada sem entrar) e **chat**
  (conversar sem entrar na chamada), além da chamada atual continuando em segundo plano.
- Ver quem está na chamada numa **roda de blobs** (cada pessoa é o blob gerado do avatar, ou
  a foto de perfil, se tiver uma), com efeito de brilho em quem está falando; mutar/ensurdecer.
- Ao assistir a uma tela, ela vira o palco e os blobs passam para uma fileira no topo (botão para voltar à roda; F = tela cheia).
- Escolher microfone/saída de áudio.
- Compartilhar um monitor ou janela (presets 1080p30, 1080p60, 720p30) e assistir à tela dos outros.
- O Windows pode pedir autorização para compartilhar sem a borda colorida de captura.
  Se o sistema não oferecer essa opção ou a autorização for negada, o compartilhamento
  usa a borda padrão do Windows.
- Compartilhar o áudio junto: janela = só o som do app; monitor = som do sistema, sempre sem o som do próprio microchat
  (captura por processo do WASAPI, exige Windows 10 2004+; em versões antigas a tela vai sem áudio).

## Arquitetura

```
┌──────────────── App (Tauri 2) ────────────────┐        ┌─ Home lab (live.microbates.com) ──┐
│ ui/  Svelte 5 + TS  (só renderiza estado)     │ HTTPS  │ Caddy :8443 (TLS automático)      │
│        ▲ eventos room://*      │ invoke(...)  │───────►│  /auth,/rodas,/token,… → server   │
│ src-tauri/  comandos/eventos ──┴──────────────┤  WSS   │  resto (/rtc)          → livekit   │
│ crates/core   máquina de estados da sala      │───────►│  server ──► postgres (contas,     │
│ crates/media  áudio (cpal/opus), tela (WGC),  │ WebRTC │            rodas, mensagens)       │
│               SDK Rust do LiveKit (libwebrtc) ├───────►│  UDP 50000–50200 · TCP 7881       │
└───────────────────────────────────────────────┘        └───────────────────────────────────┘
```

| Pasta                       | Conteúdo                                                                 |
| --------------------------- | ------------------------------------------------------------------------ |
| `ui/`                       | Interface Svelte 5 + Tailwind (conta, home de rodas, chamada, chat); `?mock=1` usa um backend falso (sem Tauri) |
| `docs/`                     | Planos e specs de design (ex.: tela da call em roda, codificação de tela na GPU) |
| `src-tauri/`                | Shell Tauri: comandos e eventos definidos em [`CONTRACT.md`](CONTRACT.md) |
| `crates/core`               | Estado da sala, reconexão, traits `Transport`/`AudioSource`/`ScreenSource` |
| `crates/media`              | Implementações reais (áudio, captura de tela, LiveKit) + fontes sintéticas |
| `crates/chat-store`         | Persistência/criptografia em Postgres: contas, sessões, rodas, mensagens  |
| `crates/server`             | Axum: contas, rodas, convites, mensagens, presença e `POST /token` (ver [`CONTRACT.md`](CONTRACT.md)) |
| `crates/integration-tests`  | Testes contra um `livekit-server` real                                    |
| `crates/load-test`          | Teste de carga/qualidade headless ([README](crates/load-test/README.md))   |
| `deploy/`                   | Docker Compose do servidor (LiveKit + Postgres + server + Caddy) ([README](deploy/README.md)) |
| `.github/workflows/`        | `ci.yml` (testes), `deploy.yml` (imagem do server no GHCR), `release.yml` (instalador) |

Fluxo: UI → login/cadastro no `server` → lista de rodas → `join_room` → core pede um
token LiveKit ao `server` (exige ser membro da roda) → conecta no LiveKit → eventos
(`room://state`, `room://participants`) voltam para a UI. O vídeo da tela é recebido
direto no WebView por `livekit-client` (`viewer_credentials` → token `viewer~`), num `<video>`.

## Requisitos (desenvolvimento)

- Windows 10/11 x64
- [Rust](https://rustup.rs) estável (toolchain MSVC) + **Visual Studio Build Tools**
  com a carga "Desenvolvimento para desktop com C++" (MSVC + Windows SDK)
- [Node.js](https://nodejs.org) 22+ e [pnpm](https://pnpm.io) (`npm i -g pnpm`)
- WebView2 (já vem no Windows 11)
- [`livekit-server`](https://github.com/livekit/livekit/releases) v1.13+ (`livekit_<versão>_windows_amd64.zip`)
  em `%USERPROFILE%\.local\bin` ou no `PATH` — necessário só para os testes de integração/carga
  e para um servidor local de desenvolvimento.

Depois de instalar o Rust, se o `cargo` não estiver no PATH da sessão:

```powershell
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
```

## Como rodar

### 1. Servidor

Produção: servidor Ubuntu em casa (porta 8443) com Docker Compose; o guia em
[`deploy/README.md`](deploy/README.md) cobre também a opção VM Oracle Cloud (firewall, DNS, `.env`, deploy automático).

Local (desenvolvimento), em dois terminais:

```powershell
livekit-server --config deploy\livekit.dev.yaml --node-ip 127.0.0.1
$env:LIVEKIT_API_KEY = "devkey"; $env:LIVEKIT_API_SECRET = "devsecretdevsecretdevsecretdevsecret"
$env:LIVEKIT_URL = "ws://127.0.0.1:7880"
$env:DATABASE_URL = "postgres://postgres@localhost:5432/postgres"
$env:JWT_SECRET = "dev-jwt-secret-com-pelo-menos-32-bytes"
# Exemplos de DEV (64 hex chars = 32 bytes) só para rodar local; gere os seus com
# `openssl rand -hex 32` e NUNCA reuse estes em produção — veja crates/chat-store/README.md
$env:APP_HMAC_KEY = "7c784e0d5425e73cf4469d373f0e956b62244bf0027bb00a3adf2b2f92289a96"
$env:APP_DATA_KEY_V1 = "8bbf1730235ff25aacd6ae7a27f36512125b3634b8974730db18c879b15a65bb"
# Antes do cargo run: carregue APP_EMAIL_VERIFICATION_KEY (32 bytes independentes),
# RESEND_API_KEY e RESEND_FROM do seu armazenamento protegido. Não cole segredos
# no repositório, logs ou histórico de terminal. O server real não inicia sem as
# chaves obrigatórias; chamadas de cadastro enviam e-mail real pelo Resend.
# Para testar apenas a interface, use ?mock=1 (instruções abaixo), sem mailer.
cargo run -p server   # http://127.0.0.1:7890
```

`server` exige um Postgres com as migrações do `chat-store` (`cargo run -p server` roda as
migrações sozinho na subida). Veja a lista completa de variáveis de ambiente, como gerá-las
e o que elas protegem em [`deploy/.env.example`](deploy/.env.example) e
[`deploy/README.md`](deploy/README.md).

### 2. App

```powershell
pnpm install
pnpm tauri dev                 # app completo (Vite + Tauri)
pnpm dev                       # só a UI no navegador; abra http://localhost:5173/?mock=1
```

Instalador (NSIS, instalação por usuário, sem admin):

```powershell
$env:CARGO_TARGET_DIR = "C:\t"   # caminho curto (veja a nota abaixo)
pnpm tauri build --bundles nsis
# → C:\t\release\bundle\nsis\microchat_<versão>_x64-setup.exe
```

> O build release do libwebrtc falha com `C1083 ... constexpr_parser.h` se o diretório
> de build ficar longo demais (limite `MAX_PATH` de 260 caracteres no `cl.exe`). Use um
> `CARGO_TARGET_DIR` curto, como `C:\t`. Ao criar uma tag `v*`, o workflow `release.yml`
> gera o instalador e o anexa ao GitHub Release.

### Pacote MSIX para a Microsoft Store

Com o Windows SDK instalado, gere o executável x64 sem o updater standalone e o
pacote com os valores exatos de **Gerenciamento do produto → Identidade do produto**
no Partner Center:

```powershell
.\scripts\package-msix.ps1 -Build -PackageName '<Identity/Name>' -Publisher '<Identity/Publisher>' `
  -PublisherDisplayName '<Properties/PublisherDisplayName>' -DisplayName '<nome reservado>'
```

`-Build` usa `C:\t` quando `CARGO_TARGET_DIR` não está definido, evitando o limite
`MAX_PATH`, e executa o equivalente aceito pelo Tauri CLI atual:

```powershell
pnpm tauri build --no-bundle --features msstore -- -- --no-default-features
```

O separador duplo é necessário nessa invocação via PowerShell/pnpm para o Tauri
encaminhar `--no-default-features` ao Cargo. Para diagnosticar apenas a compilação
Rust, sem o build da UI e a preparação do Tauri, o comando Cargo equivalente é:

```powershell
cargo build --manifest-path src-tauri/Cargo.toml --release --bins `
  --no-default-features --features 'msstore,tauri/custom-protocol'
```

O grafo `msstore` não inclui `tauri-plugin-updater`; tentar combinar `msstore` com
o recurso padrão `standalone-updater` falha na compilação. Para empacotar um
executável já compilado, omita `-Build` e mantenha o comportamento anterior,
usando `-Executable` se ele não estiver em `C:\t\release\sheeshcord-app.exe`.

O `.msix` sai em `dist/msix/`. A versão padrão vem de `tauri.conf.json`, com `.0`
no fim; para definir outra, use `-PackageVersion`. A Microsoft Store assina o pacote
na publicação e gerencia as atualizações binárias dessa instalação. O pacote
utiliza o WebView2 Runtime do Windows.

### Atualizações da UI e do binário

Há duas trilhas independentes:

- **UI OTA:** troca somente os arquivos web servidos pelo shell nativo. Não altera
  Rust, IPC, permissões nem comportamento nativo.
- **Binário:** o updater Tauri abaixo atende instalações standalone/NSIS. Em uma
  instalação MSIX, a atualização do binário é gerenciada pela Microsoft Store e
  o plugin updater não faz parte do executável.

Para publicar uma UI OTA, aumente `version` em `ui/package.json` e gere os dois
artefatos:

```powershell
.\scripts\package-ui-ota.ps1 -BaseUrl 'https://chat.microbates.com'
```

O script compila a UI e cria `dist/ui-ota/ui-<versão>.zip` (com `index.html` na
raiz) e `dist/ui-ota/ui-manifest.json`. Ele não faz upload. Para publicar no
GitHub Pages, copie o ZIP e o manifest gerados para `pages/ui-ota/` e inclua
**os dois arquivos no mesmo commit** enviado à `main`. Não substitua nem remova
os ZIPs de versões anteriores. O workflow `pwa.yml` valida o manifest e inclui os
ZIPs retidos em todo deploy, inclusive quando só a PWA muda. As URLs públicas
são `https://chat.microbates.com/ui-<versão>.zip` e
`https://chat.microbates.com/ui-manifest.json`.

Uma versão de UI é imutável: repetir o mesmo conteúdo reutiliza o ZIP existente,
mas bytes diferentes com a mesma versão falham. Para publicar uma nova versão,
aumente a versão semântica em `ui/package.json`; mudar só os metadados depois
de `+` não aciona a atualização. No desktop, a origem local continua sendo
`http://tauri.localhost` no Windows, preservando sessões e preferências. Se o
cache estiver inválido no início, o app usa todo o bundle dessa instalação.
`pnpm tauri dev` usa apenas o Vite e não ativa atualizações OTA.

Uma UI nova deve ocultar recursos que o shell instalado ainda não suporta ou
mostrar uma instrução amigável para atualizar pela Store:

```ts
import { isNativeFeatureSupported } from './lib/native-capabilities';

if (!(await isNativeFeatureSupported('0.7.0'))) {
  showMessage('Atualize o μChat pela Microsoft Store para usar este recurso.');
}
```

Alterar IPC Rust, permissões/capabilities ou qualquer comportamento nativo ainda
exige um novo MSIX e uma nova publicação na Microsoft Store.

#### Updater do binário standalone

O app verifica `releases/latest/download/latest.json` ao abrir e a cada 30 min, baixa a
versão nova em segundo plano e mostra ao lado de "μChat" o botão "Reiniciar para
atualizar" (o clique pede confirmação, pois encerra a call). Os pacotes são assinados:

- Chave pública: `plugins.updater.pubkey` em `src-tauri/tauri.conf.json`.
- Chave privada: cadastre nos secrets do repositório `TAURI_SIGNING_PRIVATE_KEY`
  (conteúdo do arquivo). A chave gerada não tem senha; se gerar uma com senha, adicione
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` ao `env` do passo "tauri build" no `release.yml`.
  Nunca a versione. Para gerar outro par: `pnpm tauri signer generate -w <arquivo>`.
- `pnpm tauri build` local também exige `TAURI_SIGNING_PRIVATE_KEY` (por causa de
  `createUpdaterArtifacts`). Para um build sem assinatura, passe
  `--config '{"bundle":{"createUpdaterArtifacts":false}}'`.
- Ao publicar, aumente `version` em `tauri.conf.json` (e no workspace) e crie a tag `vX.Y.Z`
  com o mesmo número. Versões anteriores à 0.6.0 não têm o updater e precisam ser reinstaladas uma vez.

### Versão web / PWA (celular)

`https://chat.microbates.com` serve o mesmo app no navegador, instalável pelo celular
("Adicionar à tela inicial"). Entra nas calls de voz e assiste transmissões; não compartilha
tela nem tem supressão de ruído/sensibilidade. No iOS o áudio pausa com a tela bloqueada.
O service worker se atualiza sozinho (sem OTA).

- Build: `cd ui; pnpm build:web` (saída em `ui/dist-web`). Deploy: workflow `pwa.yml`
  a cada push na `main` que mude `ui/` ou os artefatos em `pages/ui-ota/`, entre
  outros gatilhos do workflow.
- Configuração única: Settings → Pages → Source **GitHub Actions**, domínio
  `chat.microbates.com` e **Enforce HTTPS**; DNS: `CNAME chat → heitormancini.github.io`.

## Usando

1. Instale o μChat pelo instalador da [última release](https://github.com/HeitorMancini/microbates-call-app/releases)
   (reinstalar uma versão nova atualiza a existente; quem tinha o antigo "Sheeshcord" pode
   desinstalá-lo depois).
2. Crie uma conta (usuário/e-mail/senha), confirme o código do e-mail no popup e
   clique em OK, ou entre com uma conta existente. O servidor
   (`wss://live.microbates.com:8443`) é fixo. Crie uma roda ou entre numa pelo link/código
   de convite ou aceitando um convite por nome de usuário; dentro de uma roda, troque entre
   as chamadas de voz pelo seletor no topo.
3. Sem áudio/vídeo? Veja se `https://live.microbates.com:8443/health` responde `{"status":"ok"}`
   e a seção de problemas em [`deploy/README.md`](deploy/README.md).

A qualidade da tela depende do **upload de quem compartilha** (uma cópia para o servidor) e
da banda de saída do servidor (o upload da internet de casa).

## Testes

| Nível        | Comando                                                         | Observações |
| ------------ | --------------------------------------------------------------- | ----------- |
| Lint/format  | `cargo fmt --all -- --check` · `cargo clippy --workspace --all-targets -- -D warnings` · `pnpm lint` | |
| Unit Rust    | `cargo test --workspace`                                         | core, server, chat-store, load-test… (testes de Postgres pulam sem `TEST_DATABASE_URL`) |
| Integração   | `cargo test -p integration-tests`                                | sobe um `livekit-server` local; **pula** com `SKIPPED` se ausente |
| Unit UI      | `pnpm test`                                                      | Vitest + Testing Library |
| E2E UI       | `pnpm --filter @sheeshcord/ui exec playwright install chromium` e `pnpm test:e2e` | Playwright contra o Vite em `?mock=1` |
| Carga        | `cargo test -p load-test` (fumaça, 3 clientes) · `cargo run -p load-test --release -- -n 7 --output load-report.json` | ver [crates/load-test](crates/load-test/README.md) |

O teste de carga simula 7 participantes (1 tela sintética 1080p30 + 6 espectadores),
mede bitrate, FPS, perda, jitter e tempo de conexão, e falha (código ≠ 0) se algum
limite configurado não for atingido. Perda/latência podem ser simuladas com
`clumsy` (Windows) ou `tc netem` (Linux) via `--impair-cmd/--restore-cmd`.

No `?mock=1`, o primeiro código é `000123`, o próximo após reenvio é `000124`.
Isso é exclusivo do fake: testes de backend usam recorder/stub local, não uma caixa
de entrada real. Cadastro real exige configuração protegida e aceitação de
entregabilidade conforme o [runbook de verificação](deploy/README.md#verificacao-obrigatoria-de-email).

### CI (GitHub Actions, `windows-latest`)

- **rust**: fmt, clippy `-D warnings`, `cargo test --workspace` com `livekit-server` v1.13.11
  e um Postgres local (`TEST_DATABASE_URL`) para os testes de `chat-store`/`server`;
- **frontend**: `pnpm install`, lint, Vitest, build;
- **e2e**: Playwright (Chromium) contra o Vite `?mock=1`; relatório HTML como artefato `playwright-report`;
- **tauri-build**: gera o instalador NSIS (artefato `sheeshcord-windows-installer`);
- **load**: só em `workflow_dispatch` ou semanalmente (segunda 06:00 UTC); artefato `load-report`.

Outros workflows: **deploy.yml** (push em `main` mexendo no server/chat-store: imagem
x86_64 no GHCR; o servidor baixa sozinho, veja `deploy/README.md`) e **release.yml** (tag `v*` → instalador no Release).

## Limitações conhecidas

- Somente Windows (captura via Windows Graphics Capture; instalador NSIS).
- Sem TURN: quem estiver numa rede que bloqueia UDP usa ICE/TCP (porta 7881), com latência maior.
- A sessão (refresh token) fica salva em texto puro no `localStorage` do app
  (`sheeshcord:conta`); a senha da conta em si nunca é persistida no cliente.
- O SDK Rust do LiveKit tem menos recursos que o JS (simulcast depende da versão do
  libwebrtc embutido; a tela codificada na GPU é publicada sem simulcast).
- A tela é codificada na GPU via Media Foundation (NVIDIA NVENC, AMD AMF, Intel QSV), na
  ordem AV1 na GPU → H.264 na GPU → software (libwebrtc: AV1/libaom → H.264/OpenH264 → VP8).
  Se o encoder da GPU falhar no meio do compartilhamento, a tela é republicada em software.
  `SHEESHCORD_HW_ENCODER=0` força software. Suporte esperado:

  | GPU | Codec na GPU | 1080p60 medido |
  |---|---|---|
  | AMD RX 7000+ (testado: RX 9060 XT) | AV1 (`AMDav1Encoder`) | 60 fps |
  | AMD RX 5000/6000 | H.264 | não medido |
  | NVIDIA RTX 40+ | AV1 | não medido |
  | NVIDIA GTX 600+ / RTX 20/30 | H.264 | não medido |
  | Intel Arc / Meteor Lake+ | AV1 | não medido |
  | sem encoder na GPU | software | load-test 1080p30: AV1 ~23 fps, VP8 ~11, H.264 ~6 (Ryzen 7 5700X) |

  A tela é decodificada pelo WebView (AV1 em software via dav1d se a GPU do espectador não
  decodificar AV1). Para conferir o encoder usado, rode com `RUST_LOG=media=info` e procure
  `screen encoding on the GPU`.
- Com muitos espectadores, o upload da internet do servidor caseiro limita a qualidade.
- Captura real de áudio/tela não roda no CI; lá são usadas fontes sintéticas e a UI em modo mock.
- O teste de carga roda todos os clientes numa só máquina (mede o SFU/link local, não o upload real do host).
