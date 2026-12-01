import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';

async function expectNoA11yViolations(page: Page) {
  const results = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa']).analyze();
  expect(results.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(' ')).join(', ')}`)).toEqual([]);
}

/** Conta semeada por `createMockServerApi` (ver `lib/mock.ts`), já dona da "Roda Demo". */
const DEMO_EMAIL = 'demo@sheeshcord.app';
const DEMO_PASSWORD = 'sheeshcord123';

async function signIn(page: Page, email = DEMO_EMAIL, password = DEMO_PASSWORD) {
  await page.goto('/?mock=1');
  await page.getByLabel('E-mail', { exact: true }).fill(email);
  await page.getByLabel('Senha', { exact: true }).fill(password);
  await page.getByRole('button', { name: 'Entrar' }).click();
}

test('tela de entrada por conta é acessível e valida o formulário', async ({ page }) => {
  await page.goto('/?mock=1');
  await expect(page.getByRole('heading', { name: 'μChat' })).toBeVisible();
  await expect(page.getByLabel(/senha da sala|servidor/i)).toHaveCount(0);
  await expectNoA11yViolations(page);

  // Cadastro mostra o campo de usuário; login não.
  await expect(page.getByLabel('Nome de usuário')).toHaveCount(0);
  await page.getByRole('button', { name: 'Criar uma conta' }).click();
  await expect(page.getByLabel('Nome de usuário')).toBeVisible();
  await expectNoA11yViolations(page);

  await page.getByRole('button', { name: 'Criar conta' }).click();
  const usuario = page.getByLabel('Nome de usuário');
  await expect(usuario).toHaveAttribute('aria-invalid', 'true');
  await expect(usuario).toBeFocused();
  await expectNoA11yViolations(page);
});

test('login com uma conta existente leva à home dividida', async ({ page }) => {
  await signIn(page);
  await expect(page.getByRole('heading', { name: 'Suas rodas' })).toBeVisible();
  await expect(page.getByRole('button', { name: /Roda Demo/ })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Editar perfil' })).toBeVisible();
  await expectNoA11yViolations(page);
});

test('cadastro, criar roda, espiar vazia, hover do avatar e editar perfil', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByRole('button', { name: 'Criar uma conta' }).click();
  await page.getByLabel('Nome de usuário').fill(`ana${Date.now()}`);
  await page.getByLabel('E-mail', { exact: true }).fill(`ana${Date.now()}@exemplo.com`);
  await page.getByLabel('Senha', { exact: true }).fill('umasenhaboa');
  await page.getByRole('button', { name: 'Criar conta' }).click();
  await expect(page.getByText('Você ainda não está em nenhuma roda.')).toBeVisible();

  await page.getByRole('button', { name: /Criar roda/ }).click();
  await page.getByLabel('Nome da roda').fill('Nova Roda');
  await page.getByRole('button', { name: 'Criar', exact: true }).click();
  const cartao = page.getByRole('button', { name: /Nova Roda/ });
  await expect(cartao).toBeVisible();

  await page.getByRole('button', { name: 'Espiar roda' }).click();
  await expect(page.getByText(/sem áudio/i)).toBeVisible();
  await page.keyboard.press('Escape');

  const avatar = page.getByTestId('perfil-avatar');
  await cartao.hover();
  await expect(avatar.locator('xpath=..')).toHaveCSS('transform', /matrix/);

  await page.getByRole('button', { name: 'Editar perfil' }).click();
  await page.getByLabel('Nome de exibição').fill('Ana Nova');
  await page.keyboard.press('Enter');
  await expect(page.getByText('Ana Nova', { exact: true }).first()).toBeVisible();
  await page.getByRole('radio', { name: 'Azul' }).click();
  await expect(page.getByRole('radio', { name: 'Azul' })).toHaveAttribute('aria-checked', 'true');
  await expectNoA11yViolations(page);
});

test('login com senha errada mostra o erro do servidor', async ({ page }) => {
  await signIn(page, DEMO_EMAIL, 'senha-errada');
  await expect(page.getByRole('alert')).toHaveText(/e-mail ou senha incorretos/i);
});

test('chat da roda na home: abre, envia e volta sem entrar em call', async ({ page }) => {
  await signIn(page);
  await page.getByRole('button', { name: 'Abrir chat da roda' }).click();
  await expect(page.getByRole('region', { name: 'Chat da roda Roda Demo' })).toBeVisible();
  await page.getByLabel('Mensagem', { exact: true }).fill('<b>olá</b> pela home');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('log').getByText('<b>olá</b> pela home')).toBeVisible();
  await expectNoA11yViolations(page);

  await page.keyboard.press('Escape');
  await expect(page.getByRole('heading', { name: 'Suas rodas' })).toBeVisible();
  await expect(page.getByRole('region', { name: 'Em call' })).toHaveCount(0);
});

test('na call: chat por atalho e convite por link (o mock é por aba, sem segunda conta)', async ({ page }) => {
  await signIn(page);
  await page.getByRole('button', { name: /Roda Demo/ }).click();
  await expect(page.getByRole('heading', { level: 1, name: 'Geral' })).toBeVisible();

  await page.keyboard.press('Control+Shift+C');
  await expect(page.getByRole('region', { name: 'Chat de texto' })).toBeVisible();
  await page.getByLabel('Mensagem', { exact: true }).fill('oi na call');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('log').getByText('oi na call')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('button', { name: 'Abrir chat de texto' })).toBeFocused();

  await page.getByRole('button', { name: 'Configurações' }).click();
  await page.getByRole('button', { name: 'Convidar', exact: true }).click();
  await page.getByRole('button', { name: 'Gerar link' }).click();
  const codigo = await page.getByLabel('Link de convite').inputValue();
  expect(codigo).toContain('/#/convite/');
  await expectNoA11yViolations(page);
});

// As jornadas abaixo (entrar numa chamada, mutar, compartilhar tela, trocar de
// chamada, etc.) dependiam do antigo formulário de nome/senha da sala, que entrava
// direto numa call. Agora entrar numa call passa pela home (cartões de roda,
// seleção de chamada). Continuam pulados: o mock de presença não povoa calls, então
// restaurá-los ponta a ponta fica para uma tarefa própria com um mock de presença.
test.skip('fluxo completo: entrar, ver participantes, mutar, compartilhar e sair', async () => {});
test.skip('troca de sala mantém o mudo', async () => {});
test.skip('visualizador mostra a tela de outra pessoa e entra em tela cheia', async () => {});
test.skip('respeita prefers-reduced-motion', async () => {});
test.skip('clicar no avatar de quem compartilha no palco troca a tela assistida', async () => {});
test.skip('roda → Ampliar tela por teclado volta ao palco', async () => {});
test.skip('configurações: supressão de ruído, sensibilidade e medidor ao vivo', async () => {});
