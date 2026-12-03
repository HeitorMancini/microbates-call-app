# Política de Privacidade — μChat

[Read in English](#privacy-policy--μchat)

**Última atualização:** 3 de dezembro de 2026

Esta política se aplica ao μChat no Windows e à versão web instalável em
[chat.microbates.com](https://chat.microbates.com). O μChat oferece chat de texto e
chamadas em grupos chamados **rodas**.

## Conta, perfil e verificação de e-mail

- Usamos seu **nome de usuário**, **e-mail** e **senha** para criar e proteger sua conta
  e permitir o login. Outros usuários podem usar seu nome de usuário para convidar você
  para uma roda. Seu e-mail não aparece para outros membros.
- Seu perfil inclui um nome de exibição e, se você escolher, uma foto e uma cor de
  destaque. Membros de rodas que você integra podem ver seu perfil nessas rodas.
- Para criar uma conta nova, você precisa confirmar seu e-mail com um código de seis
  dígitos válido por 10 minutos. O **Resend**, nosso provedor de e-mail transacional,
  recebe seu endereço de e-mail e o conteúdo da mensagem com o código para entregá-la.
  O μChat não envia sua senha nem suas mensagens de chat ao Resend para esse fim.
  Cadastros pendentes expiram após 24 horas e são removidos por uma rotina periódica.

## Rodas, mensagens e chamadas

- O servidor guarda nomes de rodas e chamadas, vínculos de membros, convites e seus
  estados, mensagens com autor e datas, e a posição de leitura de cada usuário para
  calcular mensagens não lidas.
- Membros de uma roda podem ver a lista de integrantes, o histórico de chat e quem
  está em cada chamada da roda, mesmo sem entrar nela. Quem tem conta e um link ou
  código de convite válido pode ver o nome da roda e o número de membros antes de entrar.
- Quando você usa o microfone, liga a câmera ou compartilha uma tela, janela ou o áudio
  associado, o servidor LiveKit operado pelo μChat transmite essa mídia em tempo real aos
  outros participantes da chamada. Na versão web, você pode usar o microfone e assistir
  às transmissões; ligar a câmera e iniciar compartilhamento de tela são recursos do
  app para Windows. O μChat não grava as chamadas. Outros participantes podem fazer
  cópias por conta própria, inclusive gravar a mídia ou copiar mensagens.

## Segurança, armazenamento e retenção

- O serviço oficial usa conexões criptografadas em trânsito. O e-mail e o conteúdo das
  mensagens são criptografados no banco de dados pela aplicação do servidor. O operador
  mantém as chaves e pode decifrar esses dados. As mensagens e chamadas não têm
  criptografia de ponta a ponta.
- Senhas são armazenadas como hashes Argon2id. O servidor armazena um hash do token de
  renovação de sessão. Fotos de perfil ficam no disco do servidor sem criptografia
  pela aplicação; para obtê-las pelo serviço, é preciso estar autenticado e ser dono
  da foto ou compartilhar uma roda com essa pessoa.
- Usamos o endereço IP para limitar tentativas de cadastro, login e verificação.
  Componentes do servidor podem gerar registros técnicos de conexão e de erros para
  operar o serviço e investigar falhas.
- O token de acesso vale por 15 minutos e pode ser renovado enquanto a sessão estiver
  válida. A sessão tem validade de 30 dias a partir da criação; a expiração ou
  revogação não apaga automaticamente seu registro. Contas, histórico e outros dados
  da roda não têm prazo de exclusão automática definido. A exclusão de uma mensagem
  a remove do histórico visível, mas seu registro permanece no banco. Dados também
  podem permanecer em cópias de segurança.

## Dados no dispositivo e serviços externos

- O app guarda o identificador da sessão e o token de renovação no armazenamento local
  (`localStorage`) do navegador ou do app Windows, sem criptografia adicional. A senha
  não é salva pelo μChat. Preferências como modo de interface, fundo e, no Windows,
  ajustes de áudio e câmera selecionada também podem ser salvas localmente.
- A versão web é hospedada no **GitHub Pages** e usa um *service worker* para guardar
  arquivos do app em cache. O instalador do Windows distribuído pelo GitHub usa o
  **GitHub Releases** para atualizações; a edição MSIX é atualizada pela Microsoft Store.
  O GitHub pode receber dados técnicos dessas conexões, como seu endereço IP. As
  solicitações ao GitHub não incluem sua senha ou mensagens de chat.
- O μChat não vende dados pessoais e não integra publicidade, rastreadores de uso,
  ferramentas de análise de uso ou envio automático de relatórios de falhas.

## Suas opções e contato

Você pode editar seu perfil, remover a foto, controlar as permissões de mídia no
navegador ou no sistema e sair da conta para remover a sessão do armazenamento local.
Limpar os dados locais do app ou do site remove preferências e arquivos em cache,
quando aplicável, sem apagar sua conta ou seu histórico no servidor. O app não oferece
exclusão de conta por autoatendimento.

Para tirar dúvidas ou solicitar acesso, correção ou exclusão de dados, abra uma
[issue no GitHub](https://github.com/HeitorMancini/microbates-call-app/issues) pedindo
um canal privado. A issue é pública: não inclua dados pessoais nem credenciais.

O μChat não é direcionado a menores de 13 anos e não coleta intencionalmente dados
de crianças. Alterações nesta política serão publicadas nesta página.

---

# Privacy Policy — μChat

[Leia em português](#política-de-privacidade--μchat)

**Last updated:** December 3, 2026

This policy applies to μChat for Windows and the installable web app at
[chat.microbates.com](https://chat.microbates.com). μChat provides text chat and
calls in groups called **rodas**.

## Account, profile, and email verification

- We use your **username**, **email address**, and **password** to create and secure
  your account and let you sign in. Other users can use your username to invite you to
  a roda. Your email address is not shown to other members.
- Your profile includes a display name and, if you choose, a photo and an accent
  color. Members of your rodas can see your profile within those rodas.
- To create a new account, you must verify your email address with a six-digit code
  that is valid for 10 minutes. **Resend**, our transactional email provider, receives
  your email address and the email containing the code so it can deliver it. μChat
  does not send your password or chat messages to Resend for this purpose. Pending
  registrations expire after 24 hours and are removed by a periodic cleanup process.

## Rodas, messages, and calls

- The server stores roda and call names, memberships, invitations and their statuses,
  messages with sender information and timestamps, and each user's reading position
  to calculate unread messages.
- Roda members can see the member list, chat history, and who's in each call without
  joining the call. Signed-in users with a valid invite link or code can see the roda's
  name and member count before joining.
- When you use your microphone, turn on your camera, or share a screen, window, or
  associated audio, the LiveKit server operated by μChat relays that media in real time
  to other participants in the call. In the web app, you can use your microphone and
  watch streams; turning on your camera and starting a screen share are Windows app
  features. μChat does not record calls. Other participants can make their own copies,
  including by recording media or copying messages.

## Security, storage, and retention

- The official service encrypts connections in transit. Email addresses and message
  contents are encrypted in the database by the server application. The server operator
  holds the keys and can decrypt this data. Messages and calls are not end-to-end
  encrypted.
- Passwords are stored as Argon2id hashes. The server stores a hash of the session
  refresh token. Profile photos are stored on the server's disk without application-level
  encryption. To retrieve a photo through the service, you must be signed in and either
  own the photo or share a roda with its owner.
- We use IP addresses to rate-limit registration, sign-in, and verification attempts.
  Server components may generate technical connection and error logs to operate the
  service and troubleshoot problems.
- Access tokens are valid for 15 minutes and can be renewed while the session remains
  valid. Sessions expire 30 days after creation; expiry or revocation does not
  automatically delete the session record. Accounts, chat history, and other roda data
  have no defined automatic deletion period. Deleting a message removes it from the
  visible history, but its record remains in the database. Data may also remain in
  backups.

## On-device data and external services

- The app stores the session ID and refresh token in the browser's or Windows app's
  local storage (`localStorage`) without additional encryption. μChat does not save
  your password on your device. Preferences such as interface mode and background,
  and on Windows, audio settings and selected camera, may also be stored locally.
- **GitHub Pages** hosts the web app, which uses a service worker to cache app files.
  The Windows app distributed through GitHub uses **GitHub Releases** for updates;
  the MSIX edition is updated through the Microsoft Store. GitHub may receive
  technical connection data such as your IP address. Requests to GitHub do not
  include your password or chat messages.
- μChat does not sell personal data or use built-in ads, usage trackers, usage analytics,
  or automatic crash reporting.

## Your choices and contact

You can edit your profile, remove your profile photo, control media permissions in your
browser or operating system, and sign out to remove the session from local storage.
Clearing local app or site data removes preferences and cached files where applicable,
without deleting your account or server-side history. The app does not offer self-service
account deletion.

To ask a question or request access to, correction of, or deletion of your data, open a
[GitHub issue](https://github.com/HeitorMancini/microbates-call-app/issues) asking for
a private channel. Issues are public: do not include personal data or credentials.

μChat is not directed at children under 13 and does not knowingly collect personal data
from children. Changes to this policy will be published on this page.
