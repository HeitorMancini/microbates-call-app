# chat-store

Schema Postgres e criptografia em nível de aplicação para o chat/contas do Sheeshcord
(μChat). Três camadas:

- `crypto`: AEAD puro (sem I/O) — seal/open com XChaCha20-Poly1305.
- `keyring`: carrega as chaves do ambiente (`APP_HMAC_KEY`, `APP_DATA_KEY_V<n>`).
- `repo`: consultas sqlx (`users`, `messages`) que chamam `crypto`/`keyring`.
- `rotate`: job de rotação de chaves em lotes, construído sobre `repo`.

O schema (`migrations/0001_init.sql`) é aplicado por `chat_store::MIGRATOR`
(`sqlx::migrate!`). Nenhuma chave de criptografia é gravada no banco.

## O que é criptografado e por quê

Em repouso, ficam **criptografados** (nunca em texto puro) na tabela `users`: o **e-mail**
e o **segredo de MFA**; e na tabela `messages`: o **conteúdo** e os **anexos**. Cada valor
tem seu próprio nonce; a tabela guarda `key_version` (uma coluna por linha, compartilhada
por todos os campos criptografados dessa linha).

Isso é criptografia **na aplicação do servidor**, não **de ponta a ponta**: quem tem as
chaves (`APP_HMAC_KEY`/`APP_DATA_KEY_V<n>`) consegue decifrar os dados. Veja
[`PRIVACY.md`](../../PRIVACY.md) para a explicação voltada ao usuário final.

### Algoritmo

- **XChaCha20-Poly1305** (nonce de 24 bytes, gerado por CSPRNG a cada `seal`; nunca
  reaproveitado).
- **AAD** (associated data, autenticada mas não criptografada) liga o texto cifrado ao seu
  contexto, para que mover ciphertext entre linhas/contextos falhe na decifragem:
  - e-mail: `user_id` (16 bytes brutos do UUID);
  - segredo de MFA: `user_id || "mfa"`;
  - conteúdo de mensagem: `channel_id || message_id` (16 bytes cada);
  - anexos: `channel_id || message_id || "attachments"`.
- O índice de busca por e-mail é um **índice cego**: `HMAC_SHA256(APP_HMAC_KEY,
  email.trim().to_lowercase())`, gravado ao lado do e-mail criptografado — permite buscar
  por e-mail (login, unicidade) sem guardá-lo em claro nem derivável sem a chave.

## Variáveis de ambiente

| Variável | Obrigatória | Descrição |
| --- | --- | --- |
| `APP_HMAC_KEY` | sim | 32 bytes, usados para o índice cego do e-mail (HMAC-SHA256). |
| `APP_DATA_KEY_V1` | sim | 32 bytes, a chave de dados versão 1 (XChaCha20-Poly1305). |
| `APP_DATA_KEY_V2`, `APP_DATA_KEY_V3`, ... | não | Chaves de versões seguintes, na rotação (veja abaixo). |

Cada chave é **32 bytes** em **Base64** ou **hex** (64 caracteres); `Keyring::from_env`
detecta o formato automaticamente. Gere uma chave nova com um CSPRNG, nunca à mão:

```sh
openssl rand -base64 32
```

Nunca coloque chaves reais em arquivos versionados (`.env.example` só tem placeholders).
As versões devem ser contíguas a partir de `APP_DATA_KEY_V1`: definir `APP_DATA_KEY_V3` sem
`APP_DATA_KEY_V2` é um erro de configuração (`Keyring::from_env` falha ao carregar).

### Testes

`cargo test -p chat-store` precisa de `TEST_DATABASE_URL` (uma Postgres 16 acessível; cada
teste cria e usa seu próprio schema dentro desse banco, então basta apontar para um banco
qualquer, ex. `postgres`):

```sh
$env:TEST_DATABASE_URL = "postgres://postgres@localhost:5432/postgres"
cargo test -p chat-store
```

Sem `TEST_DATABASE_URL`, os testes que precisam de banco são pulados (mensagem no stdout),
mas os testes puros de `crypto`/`keyring` sempre rodam.

## Rotação de chaves

`rotate::rotate_batch(pool, keyring, batch)` reencripta, em lotes pequenos e retomáveis, as
linhas de `users` e `messages` cujo `key_version` está atrás da versão atual do keyring
(`keyring.current_version()`, a maior `APP_DATA_KEY_V<n>` presente). Cada chamada processa
até `batch` linhas de cada tabela, numa transação por tabela, com
`SELECT ... FOR UPDATE SKIP LOCKED` (seguro para rodar durante tráfego normal: nunca disputa
lock com uma escrita em andamento na mesma linha, nem com outra rotação concorrente).

Procedimento para aposentar uma versão de chave antiga (ex. trocar `V1` por `V2`):

1. **Gere a nova chave:** `openssl rand -base64 32` → `APP_DATA_KEY_V2`.
2. **Implante com as duas chaves:** adicione `APP_DATA_KEY_V2` ao ambiente do servidor
   mantendo `APP_DATA_KEY_V1` (nunca remova `V1` ainda — linhas antigas só abrem com ela).
   Depois do deploy, `current_version()` passa a ser `2`; todo dado **novo** já é
   criptografado sob `V2`, e dado antigo sob `V1` continua legível normalmente.
3. **Rode a rotação em lotes**, repetidamente, até não sobrar nada para mover:

   ```rust
   let keyring = chat_store::keyring::Keyring::from_env()?;
   loop {
       let stats = chat_store::rotate::rotate_batch(&pool, &keyring, 500).await?;
       if stats.users == 0 && stats.messages == 0 {
           break; // nada mais em V1 (ou outra versão < current_version())
       }
   }
   ```

   Chame isso a partir de um job/binário do servidor com acesso ao pool e ao `Keyring`
   (ainda não existe um binário dedicado no workspace); rode em um loop como o acima até a
   chamada retornar `RotateStats { users: 0, messages: 0 }`.
4. **Só então remova `APP_DATA_KEY_V1`** do ambiente e implante de novo. Confirme antes que
   o passo 3 terminou (`{0, 0}`) — remover uma versão com linhas ainda presas nela quebra a
   decifragem dessas linhas.

Se uma linha falhar ao abrir durante a rotação (ciphertext corrompido, versão inesperada),
o lote inteiro daquela tabela é desfeito (rollback) e `rotate_batch` retorna erro; linhas já
commitadas por chamadas anteriores não são afetadas. Investigue antes de rodar de novo.
