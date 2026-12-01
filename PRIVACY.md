# Política de Privacidade — μChat

*English version below.*

**Vigência:** 1 de dezembro de 2026

O μChat é um aplicativo de contas, rodas (grupos), chamadas de voz, compartilhamento de
tela e chat de texto para pequenos grupos. Esta política explica quais dados o app usa e
o que acontece com eles.

## Dados que você informa

- **Conta:** nome de usuário, e-mail e senha, usados para criar a conta e fazer login.
  O nome de usuário é o que outras pessoas usam para te convidar para uma roda.
- **Perfil:** nome de exibição e, opcionalmente, uma foto de perfil e uma cor de destaque.
- **Rodas:** o nome das rodas que você cria ou das quais participa, e as mensagens de
  texto que você envia nelas.

## Como os dados são usados

Ao entrar, o app troca seu e-mail/senha (ou uma sessão salva) por uma credencial
temporária (token de acesso, válido por 15 minutos, renovado automaticamente enquanto a
sessão continuar válida) usada nas chamadas ao servidor.

Durante uma chamada de voz, o seu **áudio** e, quando você escolhe compartilhar, a sua
**tela** são transmitidos em tempo real pelo servidor do μChat apenas para os outros
participantes da mesma chamada. **Nada é gravado**: nem áudio, nem vídeo, nem tela.

O servidor guarda registros técnicos temporários, como endereço IP em tentativas de login
malsucedidas e identificadores de sessão, usados somente para segurança (por exemplo,
bloquear tentativas repetidas de adivinhar uma senha) e para diagnóstico de falhas.

## Contas, rodas e chat de texto

- **E-mail**, **conteúdo das mensagens** e **segredo de MFA** (segundo fator, quando
  usado) ficam gravados **criptografados em repouso** no banco do servidor
  (XChaCha20-Poly1305), e não em texto puro.
- Isso é criptografia **na aplicação do servidor**, não **de ponta a ponta**: quem opera
  o servidor guarda as chaves de criptografia e, portanto, é tecnicamente capaz de
  decifrar esses dados (por exemplo, para suporte, investigar abuso ou cumprir uma ordem
  judicial). Não há criptografia de ponta a ponta nas mensagens; participantes de uma
  conversa não têm uma forma adicional de verificar que só eles podem ler o conteúdo.
- Sua senha de conta é protegida por hash (Argon2id, não criptografia reversível) e nunca
  pode ser recuperada pelo operador, mesmo com acesso ao banco.
- O e-mail é buscável (por exemplo, para login) por um índice derivado dele por HMAC, sem
  guardar o e-mail em claro em nenhuma tabela além da sua própria conta (já
  criptografada).
- **Rodas são visíveis aos seus membros:** o nome da roda, quem é membro, quem está numa
  chamada de voz da roda (presença/"espiar") e as mensagens do chat são visíveis para
  qualquer pessoa que seja membro da mesma roda — não só para quem está na chamada.
  Quem cria um link ou convite por nome de usuário decide quem entra, mas uma vez
  membro, essa pessoa vê o que os outros membros veem.
- **Fotos de perfil são guardadas sem criptografia** no disco do servidor e são visíveis
  a qualquer pessoa que compartilhe uma roda com você (nos cards da roda, na lista de
  membros, ao espiar e na chamada) — não apenas durante uma chamada.

## Dados guardados no seu dispositivo

O app salva localmente, no seu computador, sua sessão (um token de renovação, não a sua
senha) para manter você conectado, e a última animação de fundo exibida. Esses dados não
saem do seu dispositivo, a não ser no uso normal da sessão para falar com o servidor.
Você pode encerrá-los saindo da conta ("Sair") ou desinstalando o app.

## O que não fazemos

- Não usamos analytics, rastreamento, publicidade nem relatórios de erro automáticos.
- Não vendemos nem compartilhamos dados com terceiros.
- O servidor é operado pelo próprio desenvolvedor; nenhum serviço externo recebe seus dados.

## Permissões

- **Microfone:** para transmitir sua voz na chamada.
- **Captura de tela:** somente quando você aciona o compartilhamento.
- **Internet:** para se conectar ao servidor.

## Crianças

O μChat não é direcionado a menores de 13 anos e não coleta intencionalmente dados de crianças.

## Alterações

Mudanças nesta política serão publicadas nesta página, com a data de vigência atualizada.

## Contato

Dúvidas ou pedidos sobre seus dados: abra uma issue em https://github.com/HeitorMancini/microbates-call-app/issues

---

# Privacy Policy — μChat

**Effective date:** December 1, 2026

μChat is an app for accounts, rodas (groups), voice calls, screen-sharing and text chat
for small groups. This policy explains what data the app uses and what happens to it.

## Data you provide

- **Account:** username, email and password, used to create your account and sign in.
  Your username is what other people use to invite you to a roda.
- **Profile:** display name and, optionally, a profile photo and an accent color.
- **Rodas:** the name of the rodas you create or join, and the text messages you send
  in them.

## How data is used

When you sign in, the app exchanges your email/password (or a saved session) for a
temporary credential (an access token, valid for 15 minutes, refreshed automatically
while the session stays valid) used for calls to the server.

During a voice call, your **audio** and, when you choose to share it, your **screen** are
relayed in real time through the μChat server only to the other participants in the same
call. **Nothing is recorded**: no audio, video or screen content.

The server keeps temporary technical logs, such as the IP address of failed login
attempts and session identifiers, used only for security (for example, blocking repeated
password guessing) and for troubleshooting.

## Accounts, rodas and text chat

- Your **email**, **message content** and **MFA secret** (second factor, when used) are
  stored **encrypted at rest** in the server's database (XChaCha20-Poly1305), not in
  plain text.
- This is **server-side application-layer encryption**, not **end-to-end encryption**:
  whoever operates the server holds the encryption keys and is therefore technically able
  to decrypt this data (for example, for support, abuse investigation, or to comply with a
  court order). There is no end-to-end encryption on messages; participants in a
  conversation have no additional way to verify that only they can read its content.
- Your account password is protected with a hash (Argon2id, not reversible encryption)
  and can never be recovered by the operator, even with database access.
- Email is searchable (e.g. for login) via an HMAC-derived index, without storing the
  email in plain text in any table other than your own account (already encrypted).
- **Rodas are visible to their members:** the roda's name, who its members are, who is in
  one of its voice calls (presence/"peek"), and its chat messages are visible to anyone
  who is a member of the same roda — not just to people currently in the call. Whoever
  creates a link or username invite decides who joins, but once someone is a member, they
  see what other members see.
- **Profile photos are stored unencrypted** on the server's disk and are visible to
  anyone who shares a roda with you (on roda cards, the member list, while peeking, and
  in calls) — not only during a call.

## Data stored on your device

The app stores locally, on your computer, your session (a refresh token, not your
password) to keep you signed in, and the last background animation shown. This data does
not leave your device except for normal session use when talking to the server. You can
clear it by signing out or uninstalling the app.

## What we don't do

- No analytics, tracking, advertising or automatic crash reporting.
- We do not sell or share data with third parties.
- The server is run by the developer; no external service receives your data.

## Permissions

- **Microphone:** to transmit your voice in the call.
- **Screen capture:** only when you start screen sharing.
- **Internet:** to connect to the server.

## Children

μChat is not directed at children under 13 and does not knowingly collect data from children.

## Changes

Changes to this policy will be posted on this page with an updated effective date.

## Contact

Questions or requests about your data: open an issue at https://github.com/HeitorMancini/microbates-call-app/issues

