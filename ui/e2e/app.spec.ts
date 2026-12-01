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

test('login e cadastro cabem na janela sem rolagem, inclusive com erros', async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 700 });
  await page.goto('/?mock=1');

  const conferir = async () => {
    const medidas = await page.locator('form.card').evaluate((form) => {
      const limite = form.getBoundingClientRect();
      const elementos = Array.from(form.querySelectorAll('input, button, .erro, .falha'));
      return {
        overflow: getComputedStyle(form).overflowY,
        cabe: form.scrollHeight <= form.clientHeight,
        controlesDentro: elementos.every((el) => {
          const r = el.getBoundingClientRect();
          return r.top >= limite.top && r.bottom <= limite.bottom && r.left >= limite.left && r.right <= limite.right;
        }),
      };
    });
    expect(medidas).toEqual({ overflow: 'hidden', cabe: true, controlesDentro: true });
  };

  await conferir();
  await page.getByRole('button', { name: 'Entrar', exact: true }).click();
  await conferir();
  await page.getByRole('button', { name: 'criar uma conta' }).click();
  await conferir();
  await page.getByRole('button', { name: 'Criar conta', exact: true }).click();
  await expect(page.getByLabel('Nome de usuário')).toHaveAttribute('aria-invalid', 'true');
  await conferir();
});

test('troca entre login e cadastro anima o logo e o campo de usuário nos dois sentidos', async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 700 });
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await page.goto('/?mock=1');
  await page.evaluate(() => document.fonts.ready);
  const logo = page.locator('#titulo-app canvas');
  const alturaLogo = () => logo.evaluate((el) => el.getBoundingClientRect().height);
  const inicial = await alturaLogo();
  await page.getByLabel('E-mail', { exact: true }).fill('amigo@exemplo.com');
  await page.getByLabel('Senha', { exact: true }).fill('minhasenha123');

  const meioDaAnimacao = (nome: string) =>
    page.getByRole('button', { name: nome, exact: true }).evaluate(async (botao) => {
      (botao as HTMLButtonElement).click();
      await new Promise(requestAnimationFrame);
      for (const animacao of botao.closest('form')!.getAnimations({ subtree: true })) {
        if (animacao.effect?.getComputedTiming().iterations === Infinity) continue;
        animacao.pause();
        animacao.currentTime = 180;
      }
    });
  const terminarAnimacoes = () => page.locator('form.card').evaluate((form) => {
    for (const animacao of form.getAnimations({ subtree: true })) {
      if (animacao.effect?.getComputedTiming().iterations !== Infinity) animacao.finish();
    }
  });

  await meioDaAnimacao('criar uma conta');
  expect(await alturaLogo()).toBeGreaterThan(inicial * 0.8 + 1);
  expect(await alturaLogo()).toBeLessThan(inicial - 1);
  const campo = page.getByLabel('Nome de usuário');
  const alturaIntermediaria = await campo.evaluate((el) => el.parentElement!.getBoundingClientRect().height);
  expect(alturaIntermediaria).toBeGreaterThan(0);
  expect(alturaIntermediaria).toBeLessThan(56);
  await terminarAnimacoes();
  await expect.poll(alturaLogo).toBeCloseTo(inicial * 0.8, 0);

  await campo.fill('amigo');
  await meioDaAnimacao('já tenho uma conta');
  expect(await alturaLogo()).toBeGreaterThan(inicial * 0.8 + 1);
  expect(await alturaLogo()).toBeLessThan(inicial - 1);
  await terminarAnimacoes();
  await expect(campo).toHaveCount(0);
  await expect.poll(alturaLogo).toBeCloseTo(inicial, 0);
  await expect(page.getByLabel('E-mail', { exact: true })).toHaveValue('amigo@exemplo.com');
  await expect(page.getByLabel('Senha', { exact: true })).toHaveValue('minhasenha123');
});

test('troca de formulário respeita movimento reduzido e alternâncias rápidas', async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 700 });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/?mock=1');
  await page.evaluate(() => document.fonts.ready);
  const alturaLogo = () => page.locator('#titulo-app canvas').evaluate((el) => el.getBoundingClientRect().height);
  const inicial = await alturaLogo();
  for (let i = 0; i < 3; i++) {
    await page.getByRole('button', { name: 'criar uma conta' }).click();
    await expect.poll(alturaLogo).toBeCloseTo(inicial * 0.8, 0);
    await expect(page.getByLabel('Nome de usuário')).toBeVisible();
    await page.getByRole('button', { name: 'já tenho uma conta' }).click();
    await expect(page.getByLabel('Nome de usuário')).toHaveCount(0);
    await expect.poll(alturaLogo).toBeCloseTo(inicial, 0);
  }
});

test('cadastro troca as boas-vindas pelo pontilhado e gera o avatar pelo nome', async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 700 });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/?mock=1');
  await expect(page.locator('.boas-vindas')).toBeVisible();
  await expect(page.locator('.roda .membro')).toHaveCount(5);

  await page.getByRole('button', { name: 'criar uma conta' }).click();
  await expect(page.locator('.boas-vindas')).toHaveCount(0);
  await expect(page.locator('.roda')).toHaveCount(0);
  await expect(page.locator('.previa-perfil .vazio')).toBeVisible();

  await page.getByLabel('Nome de usuário').fill('amigo');
  await expect(page.locator('.blob-entrada')).toBeVisible();
  await expect(page.locator('.previa-perfil .vazio')).toHaveCount(0);
  await page.getByLabel('Nome de usuário').clear();
  await expect(page.locator('.previa-perfil .vazio')).toBeVisible();
  await expect(page.locator('.blob-entrada')).toHaveCount(0);

  await page.getByRole('button', { name: 'já tenho uma conta' }).click();
  await expect(page.locator('.boas-vindas')).toBeVisible();
  await expect(page.locator('.roda .membro')).toHaveCount(5);
  await expect(page.locator('.previa-perfil')).toHaveCount(0);
});

test('entrar usa destaque branco e o mesmo hover pixelado do cadastro', async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 700 });
  await page.goto('/?mock=1');
  const entrar = page.getByRole('button', { name: 'Entrar', exact: true });
  await expect(entrar.locator('.fundo')).toHaveCSS('background-color', 'rgb(255, 255, 255)');
  await expect(entrar.locator('.rotulo')).toHaveCSS('color', 'rgb(11, 11, 12)');
  await entrar.hover();
  await expect(entrar).toHaveClass(/hover/);
  await expect(entrar.locator('.fundo')).toHaveCSS('background-color', 'rgb(17, 17, 20)');
  await expect(entrar.locator('.rotulo')).toHaveCSS('color', 'rgb(255, 255, 255)');
  await expect(entrar.locator('canvas[data-voice-beam-surface]')).toBeVisible();

  await page.getByRole('button', { name: 'criar uma conta' }).click();
  await page.getByLabel('Nome de usuário').fill('amigo');
  const criar = page.getByRole('button', { name: 'Criar conta', exact: true });
  await expect(criar).toHaveClass(/ativo/);
  await expect(criar.locator('.fundo')).not.toHaveCSS('background-color', 'rgb(255, 255, 255)');
  await page.getByRole('button', { name: 'já tenho uma conta' }).click();
  await expect(entrar.locator('.fundo')).toHaveCSS('background-color', 'rgb(255, 255, 255)');
});

test('prévia alterna os blobs sem desfazer a fileira', async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 540 });
  await page.addInitScript(() => { Math.random = () => 0.99; });
  await page.clock.install();
  await page.clock.pauseAt(new Date(Date.now() + 60_000));
  await page.goto('/?mock=1');
  await page.evaluate(() => document.fonts.ready);
  await page.clock.runFor(32);
  await page.locator('#titulo-app').evaluate((titulo) => {
    titulo.getAnimations({ subtree: true }).forEach((animacao) => animacao.finish());
  });

  const blobs = page.locator('.roda .membro');
  const posicoes = () =>
    blobs.evaluateAll((elementos) =>
      elementos.map((el) => {
        const { x, y } = el.getBoundingClientRect();
        return { x, y };
      }),
    );

  await expect(blobs).toHaveCount(5);
  const inicial = await posicoes();
  expect(new Set(inicial.map(({ y }) => y)).size).toBe(1);
  expect(inicial[4].x).toBeGreaterThan(inicial[0].x);

  await blobs.locator('.roda-blob').evaluateAll((elementos) =>
    elementos.forEach((el, i) => el.setAttribute('data-inicial', String(i))),
  );
  await page.clock.runFor(4000);
  await expect(blobs.locator('[data-inicial]')).toHaveCount(5);
  await page.clock.runFor(500);
  await expect(blobs).toHaveCount(5);
  await expect(blobs.locator('[data-inicial="4"]')).toHaveCount(0);
  await expect(blobs.locator('[data-inicial="0"]')).toHaveCount(1);
  expect(await posicoes()).toEqual(inicial);

  await page.evaluate(() => { Math.random = () => 0; });
  await page.clock.runFor(4300);
  await expect(blobs.locator('[data-inicial="0"]')).toHaveCount(0);
  await expect(blobs.locator('[data-inicial="1"]')).toHaveCount(1);
  await page.clock.runFor(800);
  await expect(blobs.locator('[data-inicial="1"]')).toHaveCount(0);
  expect(await posicoes()).toEqual(inicial);
});

test('login com uma conta existente leva à home de rodas', async ({ page }) => {
  await signIn(page);
  await expect(page.getByRole('heading', { name: 'Suas rodas' })).toBeVisible();
  await expect(page.getByRole('button', { name: /^Roda Demo/ })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Editar perfil' })).toBeVisible();
  await expectNoA11yViolations(page);
});

test('cadastro, criar roda, espiar vazia e editar perfil sem mover avatar', async ({ page }) => {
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
  const cartao = page.getByRole('button', { name: /^Nova Roda/ });
  await expect(cartao).toBeVisible();

  await page.getByRole('button', { name: 'Espiar roda Nova Roda' }).click();
  await expect(page.getByText(/sem áudio/i)).toBeVisible();
  await page.keyboard.press('Escape');

  const avatar = page.getByTestId('perfil-avatar');
  await cartao.hover();
  await expect(avatar).toHaveCSS('transform', 'none');

  await page.getByRole('button', { name: 'Editar perfil' }).click();
  await page.getByLabel('Nome de exibição').fill('Ana Nova');
  await page.keyboard.press('Enter');
  await expect(page.getByText('Ana Nova', { exact: true }).first()).toBeVisible();
  await page.getByRole('button', { name: 'Azul' }).click();
  await expect(page.getByRole('button', { name: 'Azul' })).toHaveAttribute('aria-pressed', 'true');
  await expectNoA11yViolations(page);
});

test('login com senha errada mostra o erro do servidor', async ({ page }) => {
  await signIn(page, DEMO_EMAIL, 'senha-errada');
  await expect(page.getByRole('alert')).toHaveText(/e-mail ou senha incorretos/i);
});

test('chat da roda na home: abre, envia e volta sem entrar em call', async ({ page }) => {
  await signIn(page);
  await page.getByRole('button', { name: 'Abrir chat da roda Roda Demo' }).click();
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
  await page.getByRole('button', { name: /^Roda Demo/ }).click();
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

test.describe('home redesenhada:', () => {
  test('compacta inicial usa card e organização vertical dentro de navegador largo', async ({ page }, info) => {
    await page.addInitScript(() => localStorage.setItem('sheeshcord:interface', 'compacta'));
    await signIn(page);
    await expect(page.getByRole('heading', { name: 'Suas rodas' })).toBeVisible();
    await expect(page.locator('.janela-home')).toHaveCSS('border-radius', '22px');
    const medidas = await page.locator('.janela-home').evaluate((el) => {
      const r = el.getBoundingClientRect();
      const perfil = el.querySelector('[aria-label="Seu perfil"]')!.getBoundingClientRect();
      const lista = el.querySelector('[aria-label="Rodas"]')!.getBoundingClientRect();
      return { width: r.width, height: r.height, vertical: perfil.bottom <= lista.top, semOverflow: el.scrollWidth <= el.clientWidth };
    });
    expect(medidas.width).toBeLessThanOrEqual(400);
    expect(medidas.height).toBeLessThanOrEqual(700);
    expect(medidas.vertical).toBe(true);
    expect(medidas.semOverflow).toBe(true);
    await expectNoA11yViolations(page);
    await page.screenshot({ path: info.outputPath('home-compacta.png') });
  });

  test('expandida mantém espiar e chat independentes da voz', async ({ page }, info) => {
    await page.setViewportSize({ width: 960, height: 620 });
    await signIn(page);
    await page.getByRole('button', { name: 'Espiar roda Roda Demo' }).click();
    await expect(page.getByText(/sem áudio/i)).toBeVisible();
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: 'Abrir chat da roda Roda Demo' }).click();
    await expect(page.getByRole('region', { name: 'Chat da roda Roda Demo' })).toBeVisible();
    await expect(page.getByRole('region', { name: 'Em call' })).toHaveCount(0);
    await page.keyboard.press('Escape');
    await expectNoA11yViolations(page);
    await page.screenshot({ path: info.outputPath('home-expandida.png') });
    await page.getByRole('button', { name: /^Roda Demo/ }).click();
    await expect(page.getByRole('heading', { name: 'Geral', level: 1 })).toBeVisible();
  });

  test('menu do último card longo fica na viewport e aceita teclado', async ({ page }) => {
    await page.setViewportSize({ width: 760, height: 620 });
    await signIn(page);
    for (let i = 1; i <= 6; i++) {
      await page.getByRole('button', { name: 'Criar roda' }).click();
      await page.getByLabel('Nome da roda').fill(`Lista ${i}`);
      await page.getByRole('button', { name: 'Criar', exact: true }).click();
      await expect(page.getByRole('dialog', { name: 'Criar roda' })).not.toBeVisible();
    }
    const ultimo = page.getByRole('button', { name: /^Lista 6/ });
    await ultimo.click();
    await page.getByRole('button', { name: 'Geral', exact: true }).click();
    await page.getByRole('menuitem', { name: /Adicionar call/ }).click();
    await page.getByLabel('Nome da nova call').fill('Extra');
    await page.getByRole('button', { name: 'Adicionar', exact: true }).click();
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: 'Ver rodas (a call continua)' }).click();
    await ultimo.click();
    const menu = page.getByRole('menu', { name: 'Chamadas da roda' });
    await expect(menu).toBeVisible();
    expect(await menu.evaluate((el) => el.matches(':popover-open'))).toBe(true);
    const r = (await menu.boundingBox())!;
    expect(r.x).toBeGreaterThanOrEqual(0);
    expect(r.y).toBeGreaterThanOrEqual(0);
    expect(r.x + r.width).toBeLessThanOrEqual(760);
    expect(r.y + r.height).toBeLessThanOrEqual(620);
    await page.keyboard.press('Escape');
    await expect(ultimo).toBeFocused();
    await ultimo.click();
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('Enter');
    await expect(page.getByRole('heading', { name: 'Extra', level: 1 })).toBeVisible();
  });

  for (const width of [320, 390]) {
    test(`perfil longo e editor alcançáveis em ${width}px`, async ({ page }) => {
      await page.setViewportSize({ width, height: width === 320 ? 760 : 844 });
      await signIn(page);
      await page.getByRole('button', { name: 'Editar perfil' }).click();
      const nome = 'Um nome de exibição bem longo e ainda editável';
      await page.getByLabel('Nome de exibição').fill(nome);
      await page.getByLabel('Nome de exibição').press('Enter');
      await expect(page.getByLabel('Nome de exibição')).toHaveValue(nome);
      await expect(page.getByRole('dialog', { name: 'Editar perfil' })).toBeVisible();
      await expect(page.getByLabel('Cor personalizada')).toBeInViewport();
      await expectNoA11yViolations(page);
      await page.keyboard.press('Escape');
      await expect(page.getByRole('button', { name: 'Editar perfil' })).toBeFocused();
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    });
  }

  test('convite inválido mantém valor e Esc devolve foco ao acionador', async ({ page }) => {
    await signIn(page);
    await page.getByRole('button', { name: 'Usar convite' }).click();
    await page.getByLabel('Link ou código de convite').fill('invalido');
    await page.getByRole('button', { name: 'Entrar com convite' }).click();
    await expect(page.getByRole('dialog').getByRole('alert')).toBeVisible();
    await expect(page.getByLabel('Link ou código de convite')).toHaveValue('invalido');
    await expectNoA11yViolations(page);
    await page.keyboard.press('Escape');
    await expect(page.getByRole('button', { name: 'Usar convite' })).toBeFocused();
  });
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
