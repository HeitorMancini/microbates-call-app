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

test('login com uma conta existente leva à home (provisória)', async ({ page }) => {
  await signIn(page);
  await expect(page.getByText('Roda Demo')).toBeVisible();
  await expectNoA11yViolations(page);
});

test('cadastro de uma conta nova também leva à home', async ({ page }) => {
  await page.goto('/?mock=1');
  await page.getByRole('button', { name: 'Criar uma conta' }).click();
  await page.getByLabel('Nome de usuário').fill(`ana${Date.now()}`);
  await page.getByLabel('E-mail', { exact: true }).fill(`ana${Date.now()}@exemplo.com`);
  await page.getByLabel('Senha', { exact: true }).fill('umasenhaboa');
  await page.getByRole('button', { name: 'Criar conta' }).click();
  await expect(page.getByText('A home de verdade está chegando.')).toBeVisible();
});

test('login com senha errada mostra o erro do servidor', async ({ page }) => {
  await signIn(page, DEMO_EMAIL, 'senha-errada');
  await expect(page.getByRole('alert')).toHaveText(/e-mail ou senha incorretos/i);
});

// As jornadas abaixo (entrar numa chamada, mutar, compartilhar tela, trocar de
// chamada, etc.) dependiam do antigo formulário de nome/senha da sala, que entrava
// direto numa call. Agora entrar numa call passa pela home (cartões de roda,
// seleção de chamada), que é construída na Tarefa 8A — fica para lá restaurar esses
// fluxos ponta a ponta contra a UI de verdade.
test.skip('fluxo completo: entrar, ver participantes, mutar, compartilhar e sair', async () => {});
test.skip('troca de sala mantém o mudo', async () => {});
test.skip('visualizador mostra a tela de outra pessoa e entra em tela cheia', async () => {});
test.skip('respeita prefers-reduced-motion', async () => {});
test.skip('clicar no avatar de quem compartilha no palco troca a tela assistida', async () => {});
test.skip('roda → Ampliar tela por teclado volta ao palco', async () => {});
test.skip('configurações: supressão de ruído, sensibilidade e medidor ao vivo', async () => {});
