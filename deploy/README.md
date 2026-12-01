# Servidor do Sheeshcord (casa ou Oracle Cloud)

## Alvo de produção (leia antes de implantar)

- **Produção atual: servidor doméstico x86_64 (Ubuntu), IP dinâmico, HTTPS na porta
  `8443`** (a Vivo bloqueia 80/443). É o alvo do `deploy.yml`, que publica só
  `linux/amd64` (como já era na `main`) e do app (`wss://live.microbates.com:8443`,
  `ui/src/lib/types.ts`). O `server` escuta em `127.0.0.1:7890` atrás do Caddy.
- Os passos das seções 1-4 (VM Oracle ARM64) são a alternativa de referência. Para usar
  Oracle, adicione `linux/arm64` em `platforms:` do `deploy.yml` e use `DOMAIN` sem porta (443).
- O `Caddyfile` e o `docker-compose.yml` de `/opt/sheeshcord` no servidor doméstico são
  mantidos à mão (Caddy com DNS-01 da Hostinger) e **não** são sobrescritos pelo deploy.
- **Confirmar antes do deploy (não verificado):** (1) que o Caddyfile do servidor usa o site
  `live.microbates.com:8443` com DNS-01 (TLS-ALPN/HTTP-01 não funcionam fora da 80/443);
  (2) `docker compose config` e `caddy validate` (nunca foram executados com estes arquivos);
  (3) a arquitetura do servidor (`uname -m` = `x86_64`).

## Cutover: contas e rodas (ordem obrigatória)

O `pwa.yml` publica a nova UI no GitHub Pages a cada push em `main` que mexa em `ui/`; a UI
nova só funciona contra o server novo (`/auth/*`). Por isso:

1. **Antes de mergear:** prepare o servidor (não depende do merge):
   - copie os `docker-compose.yml`/`Caddyfile` novos para `/opt/sheeshcord` (mesclando à mão
     no servidor doméstico: Postgres, volume `avatars` e as rotas `@server` do Caddy);
   - acrescente ao `.env`: `POSTGRES_PASSWORD`, `JWT_SECRET`, `APP_HMAC_KEY`,
     `APP_DATA_KEY_V1` (guarde as chaves em backup) e `DOMAIN` conforme acima;
   - rode `docker compose config` e `caddy validate`.
2. **Publique a imagem do server** (`deploy.yml`: Actions → *Run workflow* na branch, ou
   merge) e suba a stack: `docker compose pull && docker compose up -d`. As migrações do
   Postgres rodam ao iniciar o `server`. Confira
   `curl https://live.microbates.com:8443/health` e um cadastro/login de teste. Remova a
   imagem antiga: `docker rm -f sheeshcord-token-server-1; docker image prune -f`.
3. **Só então mergeie** (o `pwa.yml` publica o PWA). Se a UI sair antes, usuários do PWA
   veem erros até o server novo subir; reverter = re-executar o `pwa.yml` do commit anterior.
4. **Apps desktop antigos** perdem acesso: `/token` passa a exigir conta e responde 401
   "Entre com sua conta (atualize o app)". Publique a release (`release.yml`, tag `v*`)
   para o auto-update entregar a versão nova.

Stack: **LiveKit** (SFU de mídia) + **Postgres 16** (contas, rodas, mensagens) +
**server** (contas, rodas, convites, mensagens, presença e tokens do LiveKit) +
**Caddy** (HTTPS automático) em Docker Compose, numa VM ARM gratuita, acessível em
`https://live.microbates.com`.

```
App ──HTTPS/WSS :443──► Caddy ──/auth,/rodas,/token,…──► server 127.0.0.1:7890 ──► postgres 127.0.0.1:5432
                              └─resto (/rtc)───────────► livekit 127.0.0.1:7880
App ──UDP 50000–50200 / TCP 7881──────────────────────► livekit (mídia WebRTC)
```

| Arquivo              | Para quê                                                        |
| -------------------- | --------------------------------------------------------------- |
| `docker-compose.yml` | Os 4 serviços (rede `host`): `postgres`, `livekit`, `server`, `caddy` |
| `livekit.yaml`       | Config de produção do LiveKit (chaves vêm do `.env`)            |
| `Caddyfile`          | Roteamento e TLS                                                |
| `.env.example`       | Modelo das variáveis secretas (copie para `.env` na VM)         |
| `bootstrap.sh`       | Prepara a VM: Docker, firewall, `/opt/sheeshcord`               |
| `livekit.dev.yaml`   | Só para desenvolvimento local e teste de carga                  |

## 1. Conta Oracle Cloud

1. Crie a conta em <https://www.oracle.com/cloud/free/>. O cartão é só para verificação.
2. **Home region: Brazil East (São Paulo)**. Ela não pode ser trocada depois, e os recursos
   Always Free só existem na home region.
3. Opcional, mas recomendado: depois de criada, faça o upgrade para **Pay As You Go**.
   Continua grátis dentro dos limites Always Free, e a Oracle deixa de recuperar VMs
   "ociosas" (uso de CPU/rede abaixo de 20% por 7 dias). Crie um *budget alert* de
   R$ 1 para ser avisado se algo sair do gratuito.

## 2. Criar a VM

Menu ☰ → **Compute → Instances → Create instance**:

- **Image**: Canonical Ubuntu 24.04 (não a "Minimal").
- **Shape**: Ampere → `VM.Standard.A1.Flex`, **2 OCPU / 12 GB** (o Always Free permite até
  4 OCPU / 24 GB no total).
- **Networking**: crie uma VCN nova com sub-rede **pública** e marque "Assign a public IPv4 address".
- **SSH keys**: envie sua chave pública. Para criar uma no Windows:
  `ssh-keygen -t ed25519 -f $HOME\.ssh\oracle_sheeshcord`.
- **Boot volume**: o padrão (~47 GB) basta.

Se aparecer **"Out of capacity"**, tente outro *Availability/Fault domain* ou outro horário
(madrugada costuma funcionar). Com conta Pay As You Go a fila é bem menor.

### IP fixo

**Networking → Reserved public IPs → Reserve**. Depois, na VM: *Attached VNICs → IPv4 addresses*
→ edite o IP primário → *No public IP*, salve; edite de novo → *Reserved public IP* → escolha
o reservado. Assim o IP não muda se a VM for recriada.

### Liberar portas na VCN

**Networking → Virtual cloud networks → (sua VCN) → Security Lists → Default** → *Add Ingress Rules*,
origem `0.0.0.0/0`:

| Protocolo | Porta(s)      | Uso                                      |
| --------- | ------------- | ---------------------------------------- |
| TCP       | 80            | Let's Encrypt (emissão do certificado)   |
| TCP       | 443           | HTTPS/WSS (contas/rodas/token + sinalização) |
| UDP       | 443           | HTTP/3 (opcional)                        |
| TCP       | 7881          | WebRTC por TCP (redes que bloqueiam UDP) |
| UDP       | 50000-50200   | Mídia WebRTC (áudio e vídeo)             |

> A porta 5432 (Postgres) **não** entra nessa lista: o container só escuta em
> `127.0.0.1` e nunca precisa ser alcançado de fora da VM.

> A VM também tem firewall próprio (iptables com REJECT nas imagens da Oracle). O
> `bootstrap.sh` cuida dele. **Esquecer qualquer um dos dois = "Aguardando imagem"/sem áudio.**

## 3. DNS (Hostinger)

hPanel → **Domínios → microbates.com → DNS / Nameservers** → adicione:

| Tipo | Nome   | Aponta para          | TTL |
| ---- | ------ | -------------------- | --- |
| A    | `live` | `<IP reservado>`     | 300 |

Confira com `nslookup live.microbates.com` (pode levar alguns minutos).

## 4. Preparar a VM

```bash
ssh -i ~/.ssh/oracle_sheeshcord ubuntu@<IP>
curl -fsSL https://raw.githubusercontent.com/HeitorMancini/microbates-call-app/main/deploy/bootstrap.sh | bash
exit   # entre de novo para o grupo docker valer
```

Copie os arquivos (do seu PC, na raiz do repositório). O deploy automático também faz isso:

```powershell
scp -i $HOME\.ssh\oracle_sheeshcord deploy\docker-compose.yml deploy\Caddyfile deploy\livekit.yaml deploy\.env.example ubuntu@<IP>:/opt/sheeshcord/
```

Crie o `.env` na VM:

```bash
cd /opt/sheeshcord
cp .env.example .env
sed -i "s|^LIVEKIT_API_KEY=.*|LIVEKIT_API_KEY=API$(openssl rand -hex 8)|" .env
sed -i "s|^LIVEKIT_API_SECRET=.*|LIVEKIT_API_SECRET=$(openssl rand -hex 32)|" .env
sed -i "s|^POSTGRES_PASSWORD=.*|POSTGRES_PASSWORD=$(openssl rand -hex 32)|" .env
sed -i "s|^JWT_SECRET=.*|JWT_SECRET=$(openssl rand -base64 32)|" .env
sed -i "s|^APP_HMAC_KEY=.*|APP_HMAC_KEY=$(openssl rand -base64 32)|" .env
sed -i "s|^APP_DATA_KEY_V1=.*|APP_DATA_KEY_V1=$(openssl rand -base64 32)|" .env
chmod 600 .env
```

> `POSTGRES_PASSWORD` usa `-hex`, não `-base64`: o compose interpola essa senha sem
> escapar dentro da `DATABASE_URL` (`postgres://sheeshcord:<senha>@...`), e `-base64` pode
> gerar `+`, `/` ou `=`, que quebram essa URL. As outras três usam `-base64` porque o
> `server`/`chat-store` aceitam Base64 ou hex de 32 bytes, e não entram em URL nenhuma.

> Depois de gerar `APP_HMAC_KEY`/`APP_DATA_KEY_V1`, **faça backup delas imediatamente**
> (ex.: num gerenciador de senhas) junto com o volume `postgres_data`. Perdê-las torna
> e-mails e mensagens já gravados irrecuperáveis; trocar `APP_HMAC_KEY` depois de contas
> já criadas quebra a busca de login por e-mail (veja os comentários em `.env.example`).

> `TRUST_FORWARDED_FOR=true` já vem fixado no `docker-compose.yml` (não precisa ir no
> `.env`): é seguro porque o Caddy desta stack é o único proxy na frente do `server`
> (mesma VM, rede `host`) e sempre repassa o IP real do cliente em `X-Forwarded-For`. Sem
> isso, todo mundo apareceria para o rate limiter como `127.0.0.1` (um único balde
> compartilhado por todos os usuários). **Nunca** habilite essa variável se o `server`
> puder ser alcançado por qualquer caminho que não seja o Caddy.

Suba tudo:

```bash
docker compose up -d
docker compose ps
docker compose logs -f caddy      # aguarde "certificate obtained successfully"
curl https://live.microbates.com/health   # {"status":"ok"}
```

> A imagem do server (`ghcr.io/heitormancini/sheeshcord-server`) é gerada pelo workflow
> **Publicar server**. Rode-o uma vez (Actions → *Run workflow*) antes do primeiro
> `docker compose up`, ou deixe o pacote público (GitHub → Packages → sheeshcord-server →
> *Package settings* → *Change visibility → Public*) para a VM baixar sem login.

## 5. Deploy automático (casa, IP dinâmico)

O servidor roda em casa (HTTPS na porta **8443**, a Vivo bloqueia 80/443), então o GitHub não
consegue acessá-lo. O fluxo é *pull*:

1. `.github/workflows/deploy.yml` roda a cada push em `main` que mexa no server (ou
   manualmente) e publica a imagem **x86_64** em `ghcr.io/heitormancini/sheeshcord-server`.
2. Na máquina do servidor, o timer `sheeshcord-update` baixa a imagem a cada 5 minutos e recria
   só o container do server se ela mudou.
3. O timer `sheeshcord-ddns` mantém os registros A (`live`, `paper`) na Hostinger apontando para
   o IP público atual (usa `HOSTINGER_API_TOKEN` do `.env`) e reinicia o LiveKit quando o IP
   muda: o `use_external_ip` só descobre o IP ao iniciar, e com IP velho quem está fora da
   rede não conecta (`wait_pc_connection timed out`).

> **Imagem antiga (depreciada por uma release):** até a versão anterior, o serviço se
> chamava `token-server` e a imagem era `ghcr.io/heitormancini/sheeshcord-token-server`.
> Essa imagem **não recebe mais atualizações**. Numa VM que já rodava a versão antiga, rode
> manualmente **uma vez**, depois de atualizar `docker-compose.yml`/`.env` com as novas
> variáveis (`POSTGRES_PASSWORD`, `JWT_SECRET`, `APP_HMAC_KEY`, `APP_DATA_KEY_V1`):
> ```bash
> cd /opt/sheeshcord
> docker compose pull && docker compose up -d
> docker rm -f sheeshcord-token-server-1 2>/dev/null; docker image prune -f
> ```
> O timer `sheeshcord-update` (instalado novamente, veja abaixo) cuida das atualizações
> seguintes sozinho.

Instalação (uma vez, como usuário com acesso ao Docker; precisa de `jq`):

```bash
install -m 755 deploy/sheeshcord-update.sh deploy/sheeshcord-ddns.sh ~/.local/bin/
mkdir -p ~/.config/systemd/user
cp deploy/sheeshcord-update.{service,timer} deploy/sheeshcord-ddns.{service,timer} ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now sheeshcord-update.timer sheeshcord-ddns.timer
loginctl enable-linger "$USER"   # roda no boot sem login
```

Para a máquina baixar a imagem sem login, deixe o pacote público (GitHub → Packages →
sheeshcord-server → *Package settings* → *Change visibility → Public*); se preferir
privado, rode `docker login ghcr.io` com um PAT com `read:packages`.

O `.env` com os segredos **nunca** sai da máquina. O Caddyfile e o compose de `/opt/sheeshcord`
são mantidos à mão (Caddy com DNS-01 da Hostinger), por isso não são sobrescritos.

## 6. Usar no app

Servidor `https://live.microbates.com` (padrão do app a partir da 0.3.0). Não há mais senha
de grupo: cada pessoa cria uma conta (usuário/e-mail/senha) e é convidada para rodas por nome
de usuário ou por link de convite.

## Operação

```bash
cd /opt/sheeshcord
docker compose ps                    # status
docker compose logs -f livekit       # logs (também: postgres, server, caddy)
docker compose pull && docker compose up -d   # atualizar manualmente
docker compose restart livekit
```

### Backup

Dois volumes nomeados guardam dados que não existem em nenhum outro lugar:

- `postgres_data`: contas, rodas, convites e mensagens (criptografadas em repouso com
  `APP_DATA_KEY_V1`/`APP_HMAC_KEY` — sem essas chaves, um backup do banco é inútil).
- `avatars`: fotos de perfil enviadas pelos usuários (`AVATAR_DIR`, não criptografadas em
  disco — veja `PRIVACY.md`).

```bash
docker compose exec postgres pg_dump -U sheeshcord sheeshcord | gzip > sheeshcord-$(date +%F).sql.gz
docker run --rm -v sheeshcord_avatars:/data -v "$PWD":/backup alpine \
  tar czf /backup/avatars-$(date +%F).tar.gz -C /data .
```

Guarde esses arquivos **junto com** `APP_HMAC_KEY`/`APP_DATA_KEY_V1` do `.env` (sem as
chaves, o dump do Postgres não pode ser decifrado).

> A imagem do `server` já cria `/data/avatars` com o dono correto (uid/gid `65532`,
> o usuário `nonroot` da imagem distroless), então um volume `avatars` **novo** nasce
> com a permissão certa. Se você já tinha um volume `avatars` de antes dessa imagem
> (dono `root`), rode uma vez: `docker run --rm -v sheeshcord_avatars:/data alpine
> chown -R 65532:65532 /data` antes de subir o `server` — senão `PUT /me/avatar` falha
> com `EACCES`.

## Problemas comuns

| Sintoma                                     | Verifique                                                                 |
| ------------------------------------------- | ------------------------------------------------------------------------- |
| Caddy não emite o certificado               | DNS aponta para o IP certo? TCP 80/443 abertas na Security List e no iptables? |
| `500`/erro ao cadastrar ou logar             | `docker compose logs server`; confira `POSTGRES_PASSWORD`, `JWT_SECRET` (≥32 bytes), `APP_HMAC_KEY`/`APP_DATA_KEY_V1` no `.env` |
| "muitas tentativas…" ao cadastrar/logar      | 10 falhas em 15 min (login) ou 5 cadastros/hora pelo mesmo IP; aguarde ou `docker compose restart server` |
| Todo mundo é bloqueado junto, mesmo em IPs diferentes | `TRUST_FORWARDED_FOR` não está `true` no `server` (confira `docker compose logs server` / variável no compose): sem isso, todo cliente aparece como `127.0.0.1` atrás do Caddy e compartilha um único balde do rate limiter |
| `PUT /me/avatar` falha (`500`/`EACCES` no log) | Volume `avatars` criado antes desta imagem (dono `root`); rode o `chown` da seção Backup acima |
| Entra na sala mas sem áudio/"Aguardando imagem" | UDP 50000-50200 (Security List **e** `sudo iptables -L INPUT -n`); TCP 7881 como fallback |
| `wait_pc_connection timed out` só para quem está fora da rede de casa | O LiveKit anuncia um IP público velho (o IP mudou depois que ele subiu): `docker compose restart livekit`. Confira também o redirecionamento de UDP 50000-50200 e TCP 7881 no roteador |
| `/health` recusado de fora                  | Use a porta 8443 (`https://live.microbates.com:8443/health`); a Vivo bloqueia a 443 |
| Funciona em casa, não no trabalho/faculdade | Rede bloqueando UDP: depende do TCP 7881 (sem TURN nesta configuração)    |
| VM sumiu/parou                              | Recuperação de VM ociosa: converta para Pay As You Go                     |

Para ver o IP que o LiveKit anuncia: `docker compose logs livekit | grep -i "nodeIP"`. Ele deve ser
o IP público (descoberto via STUN por `use_external_ip: true`).
