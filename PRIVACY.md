# Política de Privacidade — μChat

*English version below.*

**Vigência:** 25 de novembro de 2026

O μChat é um aplicativo de chamadas de voz e compartilhamento de tela para pequenos grupos. Esta política explica quais dados o app usa e o que acontece com eles.

## Dados que você informa

- **Nome de exibição:** mostrado aos outros participantes da chamada e usado para gerar seu avatar.
- **Senha da sala:** usada apenas para autorizar sua entrada na chamada.

Não há cadastro, conta, e-mail ou telefone.

## Como os dados são usados

Ao entrar, o app envia o nome e a senha para o servidor do μChat, que confere a senha e devolve uma credencial temporária, válida por no máximo 6 horas. A senha e o nome não são gravados pelo servidor.

Durante a chamada, o seu **áudio** e, quando você escolhe compartilhar, a sua **tela** são transmitidos em tempo real pelo servidor do μChat apenas para os outros participantes da mesma sala. **Nada é gravado**: nem áudio, nem vídeo, nem tela.

O servidor guarda registros técnicos temporários, como endereço IP em tentativas de senha errada e identificadores de sessão, usados somente para segurança (por exemplo, bloquear tentativas repetidas de adivinhar a senha) e para diagnóstico de falhas.

## Dados guardados no seu dispositivo

O app salva localmente, no seu computador, o último nome e a última senha usados, para preencher a tela de entrada, e a última animação de fundo exibida. Esses dados não saem do seu dispositivo, a não ser no envio ao entrar na chamada. Você pode apagá-los desinstalando o app.

## O que não fazemos

- Não usamos analytics, rastreamento, publicidade nem relatórios de erro automáticos.
- Não vendemos nem compartilhamos dados com terceiros.
- O servidor é operado pelo próprio desenvolvedor; nenhum serviço externo recebe seus dados.

## Permissões

- **Microfone:** para transmitir sua voz na chamada.
- **Captura de tela:** somente quando você aciona o compartilhamento.
- **Internet:** para se conectar ao servidor da chamada.

## Contas e chat de texto (em desenvolvimento)

O μChat está ganhando contas (e-mail/usuário/senha) e um chat de texto por roda, ainda não
publicados. Quando essa parte entrar no ar:

- O **e-mail**, o **conteúdo das mensagens** e o **segredo de MFA** (segundo fator) ficam
  gravados **criptografados em repouso** no banco do servidor (XChaCha20-Poly1305), e não em
  texto puro.
- Isso é criptografia **na aplicação do servidor**, não **de ponta a ponta**: quem opera o
  servidor guarda as chaves de criptografia e, portanto, é tecnicamente capaz de decifrar
  esses dados (por exemplo, para suporte, investigar abuso ou cumprir uma ordem judicial).
  Participantes de uma conversa não têm uma forma adicional de verificar que só eles podem
  ler o conteúdo.
- As senhas de conta serão protegidas por hash (não criptografia reversível) e nunca podem
  ser recuperadas pelo operador, mesmo com acesso ao banco.
- O e-mail é buscável (por exemplo, para login ou convites) por um índice derivado dele por
  HMAC, sem guardar o e-mail em claro nem em outra tabela.

## Crianças

O μChat não é direcionado a menores de 13 anos e não coleta intencionalmente dados de crianças.

## Alterações

Mudanças nesta política serão publicadas nesta página, com a data de vigência atualizada.

## Contato

Dúvidas ou pedidos sobre seus dados: abra uma issue em https://github.com/HeitorMancini/microbates-call-app/issues

---

# Privacy Policy — μChat

**Effective date:** November 25, 2026

μChat is a voice call and screen-sharing app for small groups. This policy explains what data the app uses and what happens to it.

## Data you provide

- **Display name:** shown to other call participants and used to generate your avatar.
- **Room password:** used only to authorize you to join the call.

There is no sign-up, account, email or phone number.

## How data is used

When you join, the app sends your name and password to the μChat server, which checks the password and returns a temporary credential valid for at most 6 hours. The server does not store your password or name.

During a call, your **audio** and, when you choose to share it, your **screen** are relayed in real time through the μChat server only to the other participants in the same room. **Nothing is recorded**: no audio, video or screen content.

The server keeps temporary technical logs, such as the IP address of failed password attempts and session identifiers, used only for security (for example, blocking repeated password guessing) and for troubleshooting.

## Data stored on your device

The app stores locally, on your computer, the last name and password you used, to prefill the join screen, and the last background animation shown. This data does not leave your device except when it is sent to join a call. You can remove it by uninstalling the app.

## What we don't do

- No analytics, tracking, advertising or automatic crash reporting.
- We do not sell or share data with third parties.
- The server is run by the developer; no external service receives your data.

## Permissions

- **Microphone:** to transmit your voice in the call.
- **Screen capture:** only when you start screen sharing.
- **Internet:** to connect to the call server.

## Accounts and text chat (in development)

μChat is gaining accounts (email/username/password) and a per-roda text chat, not yet
released. Once that ships:

- Your **email**, **message content** and **MFA secret** (second factor) are stored
  **encrypted at rest** in the server's database (XChaCha20-Poly1305), not in plain text.
- This is **server-side application-layer encryption**, not **end-to-end encryption**:
  whoever operates the server holds the encryption keys and is therefore technically able
  to decrypt this data (for example, for support, abuse investigation, or to comply with a
  court order). Participants in a conversation have no additional way to verify that only
  they can read its content.
- Account passwords will be protected with a hash (not reversible encryption) and can never
  be recovered by the operator, even with database access.
- Email is searchable (e.g. for login or invites) via an HMAC-derived index, without
  storing the email in plain text in any additional table.

## Children

μChat is not directed at children under 13 and does not knowingly collect data from children.

## Changes

Changes to this policy will be posted on this page with an updated effective date.

## Contact

Questions or requests about your data: open an issue at https://github.com/HeitorMancini/microbates-call-app/issues
