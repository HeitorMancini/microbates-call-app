import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';

test.use({ launchOptions: { ignoreDefaultArgs: ['--hide-scrollbars'] } });

async function settleFiniteAnimations(page: Page) {
  await page.evaluate(async () => {
    await Promise.all(document.getAnimations()
      .filter((animation) => animation.effect?.getComputedTiming().iterations !== Infinity)
      .map((animation) => animation.finished.catch(() => {})));
  });
}

async function expectNoA11yViolations(page: Page) {
  await settleFiniteAnimations(page);
  const results = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa']).analyze();
  expect(results.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(' ')).join(', ')}`)).toEqual([]);
}

/** Conta semeada por `createMockServerApi` (ver `lib/mock.ts`), já dona da "Roda Demo". */
const DEMO_EMAIL = 'demo@sheeshcord.app';
const DEMO_PASSWORD = 'sheeshcord123';

async function beginSignup(page: Page) {
  await page.goto('/?mock=1');
  await page.getByRole('button',{name:'criar uma conta',exact:true}).click();
  await page.getByLabel('Nome de usuário',{exact:true}).fill('amigo');
  await page.getByLabel('E-mail',{exact:true}).fill('amigo@example.test');
  await page.getByLabel('Senha',{exact:true}).fill('goodpass1');
  await page.getByRole('button',{name:'Criar conta',exact:true}).click();
}

for (const viewport of [{width:400,height:700},{width:320,height:760}]) {
  test(`email obrigatório: código e teclado em ${viewport.width}`,async({page},info)=>{
    await page.setViewportSize(viewport);
    await page.emulateMedia({reducedMotion:'reduce'});
    await beginSignup(page);
    const dialog = page.getByRole('dialog',{name:'Verifique seu e-mail'});
    await expect(dialog).toBeVisible();
    await expect(dialog).toHaveCSS('background-color','rgb(28, 28, 32)');
    await expect(page.getByRole('heading',{name:'Suas rodas'})).toHaveCount(0);
    expect(await page.evaluate(()=>localStorage.getItem('sheeshcord:conta'))).toBeNull();
    await expect(dialog.getByRole('button',{name:'OK',exact:true})).toBeDisabled();
    await dialog.getByLabel('Dígito 1 de 6').fill('111111');
    await dialog.getByRole('button',{name:'OK',exact:true}).click();
    await expect(dialog.getByRole('alert')).toBeVisible();
    await expect(dialog).toBeVisible();
    await dialog.getByLabel('Dígito 1 de 6').evaluate((input)=>{
      const event = new ClipboardEvent('paste',{clipboardData:new DataTransfer(),bubbles:true,cancelable:true});
      event.clipboardData!.setData('text/plain','000-123');
      input.dispatchEvent(event);
    });
    await expect(dialog.getByRole('button',{name:'OK',exact:true})).toBeEnabled();
    await expect(page.getByRole('heading',{name:'Suas rodas'})).toHaveCount(0);
    await expectNoA11yViolations(page);
    const ok = dialog.getByRole('button',{name:'OK',exact:true});
    for(let i=0;i<12 && !await ok.evaluate((el)=>el===document.activeElement);i++) await page.keyboard.press('Tab');
    await expect(ok).toBeFocused();
    await expect(ok).toBeInViewport();
    await page.screenshot({path:info.outputPath('verificacao-email.png')});
    await page.keyboard.press('Enter');
    await expect(page.getByRole('heading',{name:'Suas rodas'})).toBeVisible();
  });

  test(`email obrigatório: reenvio invalida código em ${viewport.width}`,async({page})=>{
    await page.setViewportSize(viewport);
    await page.clock.install();
    await beginSignup(page);
    const dialog = page.getByRole('dialog');
    await expect(dialog).toBeVisible();
    const resend = dialog.getByRole('button',{name:'Reenviar código',exact:true});
    await expect(resend).toBeDisabled();
    await page.clock.fastForward(61_000);
    await expect(resend).toBeEnabled();
    await resend.click();
    await expect(resend).toBeDisabled();
    await dialog.getByLabel('Dígito 1 de 6').fill('000123');
    await dialog.getByRole('button',{name:'OK',exact:true}).click();
    await expect(dialog.getByRole('alert')).toBeVisible();
    await dialog.getByLabel('Dígito 1 de 6').fill('000124');
    await dialog.getByRole('button',{name:'OK',exact:true}).click();
    await expect(page.getByRole('heading',{name:'Suas rodas'})).toBeVisible();
  });
}

test('email obrigatório: cancelar uma resposta lenta não entra depois',async({page})=>{
  await page.addInitScript(()=>{
    const original = Response.prototype.text;
    Response.prototype.text = async function() {
      const text = await original.call(this);
      if(text.includes('"verification_required"') && text.includes('"verificationToken"')) {
        await new Promise<void>((resolve)=>{
          (window as unknown as {releaseEmail:()=>void}).releaseEmail=resolve;
        });
      }
      return text;
    };
  });
  await beginSignup(page);
  await expect(page.getByRole('dialog')).toBeVisible();
  await page.waitForFunction(()=>typeof(window as unknown as {releaseEmail?:unknown}).releaseEmail==='function');
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).not.toBeVisible();
  await expect(page.getByLabel('Senha',{exact:true})).toHaveValue('');
  await page.evaluate(()=>(window as unknown as {releaseEmail:()=>void}).releaseEmail());
  await expect(page.getByRole('heading',{name:'Suas rodas'})).toHaveCount(0);
  expect(await page.evaluate(()=>localStorage.getItem('sheeshcord:conta'))).toBeNull();
  await expect(page.getByRole('button',{name:'Criar conta',exact:true})).toBeEnabled();
});

for (const delivery of ['failed','unknown']) {
  test(`email obrigatório: provedor ${delivery} não anuncia envio`,async({page})=>{
    await page.addInitScript((delivery)=>{
      const NativeResponse = Response;
      window.Response = class extends NativeResponse {
        constructor(body?:BodyInit|null,init?:ResponseInit) {
          if (typeof body==='string' && body.includes('"verification_required"')) {
            const value = JSON.parse(body);
            value.delivery = delivery;
            body = JSON.stringify(value);
          }
          super(body,init);
        }
      };
    },delivery);
    await beginSignup(page);
    const dialog = page.getByRole('dialog');
    await expect(dialog.getByRole('status')).toContainText(
      delivery==='failed'?'O envio não foi aceito.':'Não foi possível confirmar o envio.');
    await expect(dialog.getByRole('status')).not.toContainText('Envio aceito.');
    await dialog.getByRole('button',{name:'Fechar',exact:true}).click();
    await expect(dialog).not.toBeVisible();
    await expect(page.getByLabel('Senha',{exact:true})).toHaveValue('');
    expect(await page.evaluate(()=>localStorage.getItem('sheeshcord:conta'))).toBeNull();
  });
}

test('email obrigatório: expiração permite reenvio e cinco erros reiniciam cadastro',async({page})=>{
  await page.clock.install();
  await beginSignup(page);
  const dialog = page.getByRole('dialog');
  await expect(dialog).toBeVisible();
  await expect(dialog.getByLabel('Dígito 1 de 6')).toBeEnabled();
  await page.clock.fastForward(601_000);
  await expect(dialog.getByText('Código expirado. Reenvie para continuar.',{exact:true})).toBeVisible();
  await dialog.getByRole('button',{name:'Reenviar código',exact:true}).click();
  await expect(dialog.getByText('Código expirado. Reenvie para continuar.',{exact:true})).toHaveCount(0);
  await dialog.getByLabel('Dígito 1 de 6').fill('111111');
  for(let i=0;i<5;i++) {
    await dialog.getByRole('button',{name:'OK',exact:true}).click();
    if(i<4) await expect(dialog.getByRole('alert')).toBeVisible();
  }
  await expect(dialog).not.toBeVisible();
  await expect(page.getByRole('button',{name:'Criar conta',exact:true})).toBeVisible();
  await expect(page.getByLabel('Senha',{exact:true})).toHaveValue('');
  expect(await page.evaluate(()=>localStorage.getItem('sheeshcord:conta'))).toBeNull();
});

test('email obrigatório: confirmação perdida retorna ao login sem sessão parcial',async({page})=>{
  await page.addInitScript(()=>{
    const original = Response.prototype.text;
    let lost = false;
    Response.prototype.text = async function() {
      const text = await original.call(this);
      if(!lost && text.includes('"accessToken"')) {
        lost = true;
        throw new TypeError('Network error');
      }
      return text;
    };
  });
  await beginSignup(page);
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Dígito 1 de 6').fill('000123');
  await dialog.getByRole('button',{name:'OK',exact:true}).click();
  await expect(dialog.getByRole('alert')).toBeVisible();
  expect(await page.evaluate(()=>localStorage.getItem('sheeshcord:conta'))).toBeNull();
  await dialog.getByRole('button',{name:'OK',exact:true}).click();
  await expect(dialog).not.toBeVisible();
  await expect(page.getByRole('alert')).toHaveText('Conta confirmada. Entre com sua senha.');
  await expect(page.getByLabel('E-mail',{exact:true})).toHaveValue('amigo@example.test');
  await expect(page.getByLabel('Senha',{exact:true})).toHaveValue('');
  await page.getByLabel('Senha',{exact:true}).fill('goodpass1');
  await page.getByRole('button',{name:'Entrar',exact:true}).click();
  await expect(page.getByRole('heading',{name:'Suas rodas'})).toBeVisible();
});

async function signIn(page: Page, email = DEMO_EMAIL, password = DEMO_PASSWORD, buscar = '?mock=1') {
  await page.goto(`/${buscar}`);
  await page.getByLabel('E-mail', { exact: true }).fill(email);
  await page.getByLabel('Senha', { exact: true }).fill(password);
  await page.getByRole('button', { name: 'Entrar' }).click();
}

test('assinatura: login e cadastro preservam campos e aumentam respiro', async ({ page }, info) => {
  await page.setViewportSize({ width: 400, height: 700 });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/?mock=1');
  for (const modo of ['login', 'register']) {
    if (modo === 'register') await page.getByRole('button', { name: 'criar uma conta' }).click();
    for (const invalido of [false, true]) {
      if (invalido) await page.getByRole('button', { name: modo === 'login' ? 'Entrar' : 'Criar conta', exact: true }).click();
      const medidas = await page.locator('form.card').evaluate((form) => {
        const principal = form.querySelector('.acao')!.getBoundingClientRect();
        const alternar = form.querySelector('.alternar button')!.getBoundingClientRect();
        const credito = form.parentElement!.querySelector('.credito-microbates')!.getBoundingClientRect();
        return {
          gap: alternar.top - principal.bottom, alvo: alternar.height,
          cabe: form.scrollHeight <= form.clientHeight,
          livre: credito.top >= alternar.bottom,
        };
      });
      expect(medidas.gap).toBeCloseTo(24, 0);
      expect(medidas.alvo).toBeGreaterThanOrEqual(44);
      expect(medidas.cabe).toBe(true);
      expect(medidas.livre).toBe(true);
      await expect(page.getByText('desenvolvido por Microbates "Company"', { exact: true })).toHaveCount(1);
    }
    await page.screenshot({ path: info.outputPath(`assinatura-${modo}.png`) });
  }
});

test('assinatura: não aparece na home compacta nem na chamada', async ({ page }) => {
  await page.setViewportSize({ width: 1100, height: 760 });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.addInitScript(() => localStorage.setItem('sheeshcord:interface', 'compacta'));
  await signIn(page);
  await expect(page.getByRole('heading', { name: 'Suas rodas' })).toBeVisible();
  await expect(page.locator('.credito-microbates')).toHaveCount(0);
  await page.getByRole('button', { name: /^Roda Demo/ }).click();
  await expect(page.getByRole('heading', { level: 1, name: 'Geral' })).toBeVisible();
  await expect(page.locator('.credito-microbates')).toHaveCount(0);
});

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

for (const viewport of [{ width: 320, height: 520 }, { width: 400, height: 700 }]) {
  test(`modal interno: cabeçalho e trilho respeitam os cantos em ${viewport.width}`, async ({ page }, info) => {
    await page.setViewportSize(viewport);
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await signIn(page);
    const abrir = page.getByRole('button', { name: 'Configurações', exact: true });
    await abrir.click();
    const dialog = page.getByRole('dialog');
    const conteudo = dialog.locator('.dialogo-conteudo');
    await expect(conteudo).toBeVisible();
    for (const name of ['Aparência', 'Áudio', 'Sobre e atualizações']) {
      await expect(dialog.getByRole('heading', { name, exact: true })).toBeVisible();
    }
    await dialog.evaluate(async (element) => {
      await Promise.all(element.getAnimations().map((animation) => animation.finished));
    });
    const topoAntes = await dialog.locator('.topo').boundingBox();
    await conteudo.evaluate((el) => { el.scrollTop = el.scrollHeight; });
    expect(await conteudo.evaluate((el) => el.scrollTop)).toBeGreaterThan(0);
    expect(await dialog.evaluate((el) => el.scrollTop)).toBe(0);
    const topoDepois = await dialog.locator('.topo').boundingBox();
    expect(topoDepois!.y).toBeCloseTo(topoAntes!.y, 0);
    const modal = (await dialog.boundingBox())!;
    const scrollport = (await conteudo.boundingBox())!;
    expect(scrollport.y - modal.y).toBeGreaterThanOrEqual(16);
    expect(modal.y + modal.height - scrollport.y - scrollport.height).toBeGreaterThanOrEqual(16);
    const bordaDireita = scrollport.x + scrollport.width;
    const microfone = dialog.getByRole('combobox', { name: 'Microfone' });
    const campo = (await microfone.boundingBox())!;
    expect(modal.x + modal.width - bordaDireita).toBeCloseTo(9, 0);
    expect(bordaDireita - campo.x - campo.width).toBeGreaterThanOrEqual(16);
    await page.mouse.click(modal.x + 8, modal.y + 8);
    await expect(dialog).toBeVisible();
    const pronto = dialog.getByRole('button', { name: 'Pronto', exact: true });
    for (let i = 0; i < 80 && !await pronto.evaluate((el) => el === document.activeElement); i++) {
      await page.keyboard.press('Tab');
      if (await microfone.evaluate((el) => el === document.activeElement)) {
        await expect(microfone).toHaveCSS('outline-width', '1px');
        await expect(microfone).toHaveCSS('outline-offset', '-2px');
      }
    }
    await expect(pronto).toBeFocused();
    await expect(pronto).toBeInViewport();
    await page.screenshot({ path: info.outputPath('modal-interno.png') });
    await page.keyboard.press('Escape');
    await expect(dialog).not.toBeVisible();
    await expect(abrir).toBeFocused();
    await abrir.click();
    await page.mouse.click(1, 1);
    await expect(dialog).not.toBeVisible();
  });
}

test('login e cadastro cabem na janela sem rolagem, inclusive com erros', async ({ page }, info) => {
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
  await page.screenshot({ path: info.outputPath('login-400x700.png') });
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
  await page.getByLabel('Dígito 1 de 6').fill('000123');
  await page.getByRole('button', { name: 'OK', exact: true }).click();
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
  await expect(page.getByRole('heading', { name: 'Suas rodas' })).toBeVisible();
  await settleFiniteAnimations(page);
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
  await page.getByRole('dialog', { name: 'Configurações' }).getByRole('button', { name: 'Convidar', exact: true }).click();
  await page.getByRole('button', { name: 'Gerar link' }).click();
  const codigo = await page.getByLabel('Link de convite').inputValue();
  expect(codigo).toContain('/#/convite/');
  await expectNoA11yViolations(page);
});

test.describe('home redesenhada:', () => {
  test('compacta inicial usa card e organização vertical dentro de navegador largo', async ({ page }, info) => {
    await page.setViewportSize({ width: 1100, height: 760 });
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
    await page.mouse.move(8, 8);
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
    await page.getByRole('button', { name: 'Voltar à home' }).click();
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
    test(`perfil longo e editor alcançáveis em ${width}px`, async ({ page }, info) => {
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
      await page.screenshot({ path: info.outputPath('perfil-dialogo.png') });
      await page.keyboard.press('Escape');
      await expect(page.getByRole('button', { name: 'Editar perfil' })).toBeFocused();
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
      await page.screenshot({ path: info.outputPath('home-estreita.png') });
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

test.describe('aparência:', () => {
  async function personalizada(page: Page, hex: string) {
    const input = page.getByLabel('Cor personalizada');
    await input.evaluate((elemento, valor) => {
      const campo = elemento as HTMLInputElement;
      campo.value = valor;
      campo.dispatchEvent(new Event('input', { bubbles: true }));
      campo.dispatchEvent(new Event('change', { bubbles: true }));
    }, hex);
    await expect(input).toBeEnabled();
    await expect(input).toHaveValue(hex);
  }

  async function contraste(page: Page, seletor: string, propriedade: string) {
    return page.locator(seletor).first().evaluate((el, prop) => {
      const canvas = document.createElement('canvas');
      canvas.width = canvas.height = 1;
      const ctx = canvas.getContext('2d')!;
      function pixel(cor: string) {
        ctx.clearRect(0, 0, 1, 1);
        ctx.fillStyle = cor;
        ctx.fillRect(0, 0, 1, 1);
        return ctx.getImageData(0, 0, 1, 1).data;
      }
      function lum(rgb: ArrayLike<number>) {
        const [r, g, b] = [rgb[0], rgb[1], rgb[2]].map((v) => {
          const n = v / 255;
          return n <= 0.04045 ? n / 12.92 : ((n + 0.055) / 1.055) ** 2.4;
        });
        return 0.2126 * r + 0.7152 * g + 0.0722 * b;
      }
      const frente = lum(pixel(getComputedStyle(el).getPropertyValue(prop)));
      let atual: Element | null = prop === 'background-color' ? el.parentElement : el;
      let fundo = lum([11, 11, 13]);
      while (atual) {
        const rgba = pixel(getComputedStyle(atual).backgroundColor);
        if (rgba[3] === 255) { fundo = lum(rgba); break; }
        atual = atual.parentElement;
      }
      return (Math.max(frente, fundo) + 0.05) / (Math.min(frente, fundo) + 0.05);
    }, propriedade);
  }

  test('troca formato com interpolação e restaura preferência após reload', async ({ page }) => {
    await signIn(page);
    await page.evaluate(() => document.fonts.ready);
    await page.getByRole('button', { name: 'Configurações', exact: true }).click();
    const intermediaria = await page.evaluate(async () => {
      const janela = document.querySelector('.janela-home')!;
      const conteudo = janela.querySelector('.conteudo-home')!;
      const dialogo = document.querySelector('dialog[open]')!;
      const inicial = janela.getBoundingClientRect().width;
      (document.querySelector('input[value="compacta"]') as HTMLInputElement).click();
      const inicio = performance.now();
      return new Promise<{ conteudo: string; dialogo: string } | null>((resolve) => {
        function medir() {
          const width = janela.getBoundingClientRect().width;
          if (width > 401 && width < inicial - 1) resolve({
            conteudo: getComputedStyle(conteudo).opacity,
            dialogo: getComputedStyle(dialogo).opacity,
          });
          else if (performance.now() - inicio > 4000) resolve(null);
          else requestAnimationFrame(medir);
        }
        requestAnimationFrame(medir);
      });
    });
    expect(intermediaria).toEqual({ conteudo: '0', dialogo: '0' });
    await expect.poll(() => page.locator('.janela-home').evaluate((el) => el.getBoundingClientRect().width)).toBeLessThanOrEqual(400);
    await page.getByRole('button', { name: 'Pronto' }).click();
    await page.reload();
    await signIn(page);
    await expect(page.locator('.janela-home')).toHaveClass(/compacta/);
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await page.getByRole('button', { name: 'Configurações', exact: true }).click();
    await page.getByRole('radio', { name: /^Expandida/ }).check();
    await expect.poll(() => page.locator('.janela-home').evaluate((el) => el.getBoundingClientRect().width)).toBeGreaterThan(700);
    expect(await page.locator('.janela-home').evaluate((el) => getComputedStyle(el).transitionDuration.split(',').every((n) => parseFloat(n) < 0.001))).toBe(true);
    expect(await page.evaluate(() => localStorage.getItem('sheeshcord:interface'))).toBe('expandida');
  });

  test('aparência na call não desconecta e formato vale ao voltar', async ({ page }) => {
    await signIn(page);
    await page.getByRole('button', { name: /^Roda Demo/ }).click();
    await expect(page.getByRole('heading', { name: 'Geral', level: 1 })).toBeVisible();
    await page.getByRole('button', { name: 'Configurações', exact: true }).click();
    await page.getByRole('radio', { name: /^Compacta/ }).check();
    await page.getByRole('button', { name: 'Azul', exact: true }).click();
    await expect(page.getByRole('button', { name: 'Azul', exact: true })).toHaveAttribute('aria-pressed', 'true');
    await page.getByRole('button', { name: 'Pronto' }).click();
    await expect(page.getByRole('button', { name: 'Sair da call' })).toBeVisible();
    await expect(page.getByRole('heading', { name: 'Geral', level: 1 })).toBeVisible();
    await page.getByRole('button', { name: 'Voltar à home' }).click();
    await expect(page.locator('.janela-home')).toHaveClass(/compacta/);
    await expect(page.getByRole('region', { name: 'Em call' })).toBeVisible();
    await expect(page.locator('.criar')).toHaveCSS('background-color', 'rgb(111, 168, 255)');
    await page.getByRole('button', { name: 'Voltar', exact: true }).click();
    await expect(page.getByRole('heading', { name: 'Geral', level: 1 })).toBeVisible();
  });

  test('cores exatas, texto, foco e controles permanecem legíveis e resetam ao blob', async ({ page }) => {
    await signIn(page);
    await page.getByRole('button', { name: 'Configurações', exact: true }).click();
    await page.getByRole('button', { name: 'Cor do blob' }).click();
    await expect(page.getByLabel('Cor personalizada')).toBeEnabled();
    const automatica = await page.getByLabel('Cor personalizada').inputValue();
    await page.getByRole('button', { name: 'Azul', exact: true }).click();
    await expect(page.getByRole('button', { name: 'Azul', exact: true })).toHaveAttribute('aria-pressed', 'true');
    for (const [hex, rgb] of [
      ['#6fa8ff', 'rgb(111, 168, 255)'], ['#000000', 'rgb(0, 0, 0)'],
      ['#ffffff', 'rgb(255, 255, 255)'], ['#777777', 'rgb(119, 119, 119)'], ['#808080', 'rgb(128, 128, 128)'],
    ]) {
      await personalizada(page, hex);
      await expect(page.locator('.criar')).toHaveCSS('background-color', rgb);
      expect(await contraste(page, '.criar', 'color')).toBeGreaterThanOrEqual(4.5);
      await page.getByLabel('Cor personalizada').focus();
      expect(await contraste(page, 'input[type="color"]', 'outline-color')).toBeGreaterThanOrEqual(3);
    }
    await page.getByRole('slider', { name: /Sensibilidade do microfone/ }).evaluate((el) => {
      (el as HTMLInputElement).value = '0';
      el.dispatchEvent(new Event('input', { bubbles: true }));
    });
    await expect(page.locator('.medidor .barra.cortado')).toBeVisible();
    expect(await contraste(page, '.medidor .barra.cortado', 'background-color')).toBeGreaterThanOrEqual(3);
    expect(await contraste(page, '.slider .tr[data-traco="false"]', 'background-color')).toBeGreaterThanOrEqual(3);
    await page.getByRole('button', { name: 'Pronto' }).click();
    await page.getByRole('button', { name: /^Roda Demo/ }).click();
    await page.getByRole('button', { name: 'Compartilhar tela', exact: true }).click();
    await expect(page.locator('.opcao:has(input:checked)').first()).toBeVisible();
    expect(await contraste(page, '.opcao:has(input:checked)', 'border-top-color')).toBeGreaterThanOrEqual(3);
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: 'Voltar à home' }).click();
    await expect(page.locator('.criar')).toHaveCSS('background-color', 'rgb(128, 128, 128)');
    await page.getByRole('button', { name: 'Configurações', exact: true }).click();
    await page.getByRole('button', { name: 'Cor do blob' }).click();
    await expect(page.getByLabel('Cor personalizada')).toHaveValue(automatica);
    await expectNoA11yViolations(page);
  });

  test('fundo sutil é único, usa mesma preferência e preserva cena na call', async ({ page }) => {
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await signIn(page);
    await expect(page.locator('.camada-fundo')).toHaveCSS('opacity', '0.42');
    await expect(page.locator('.fundo-ascii')).toHaveCount(1);
    await page.getByRole('button', { name: 'Configurações', exact: true }).click();
    const antes = await page.evaluate(() => localStorage.getItem('sheeshcord:ultima-cena'));
    await page.getByRole('dialog').getByRole('button', { name: 'Trocar fundo', exact: true }).click();
    const cena = await page.evaluate(() => localStorage.getItem('sheeshcord:ultima-cena'));
    expect(cena).not.toBe(antes);
    await page.getByRole('checkbox', { name: 'Mostrar fundo ASCII' }).uncheck();
    await expect(page.locator('.fundo-ascii canvas')).toHaveCount(0);
    expect(await page.evaluate(() => localStorage.getItem('sheeshcord:fundo-ascii'))).toBe('off');
    await expect(page.getByRole('dialog').getByRole('button', { name: 'Trocar fundo' })).toBeDisabled();
    await page.getByRole('checkbox', { name: 'Mostrar fundo ASCII' }).check();
    await page.getByRole('button', { name: 'Pronto' }).click();
    await page.getByRole('button', { name: 'Abrir chat da roda Roda Demo' }).click();
    await expect(page.locator('.camada-fundo')).toHaveCSS('opacity', '0.42');
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: /^Roda Demo/ }).click();
    await expect(page.getByRole('heading', { name: 'Geral', level: 1 })).toBeVisible();
    await expect(page.locator('.camada-fundo')).toHaveCSS('opacity', '0.42');
    const viewport = page.viewportSize()!;
    const fundo = page.locator('.fundo-ascii canvas');
    const larguraFundo = await fundo.getAttribute('width');
    const alturaFundo = await fundo.getAttribute('height');
    await page.setViewportSize({ width: viewport.width - 80, height: viewport.height - 40 });
    await expect(fundo).toHaveAttribute('width', larguraFundo!);
    await expect(fundo).toHaveAttribute('height', alturaFundo!);
    await page.setViewportSize(viewport);
    await page.getByRole('button', { name: 'Voltar à home' }).click();
    await expect(page.getByRole('heading', { name: 'Suas rodas' })).toBeVisible();
    expect(await page.evaluate(() => localStorage.getItem('sheeshcord:ultima-cena'))).toBe(cena);
    await expect(page.locator('.fundo-ascii canvas')).toHaveCount(1);
  });

  for (const [width, height] of [[320, 760], [390, 844], [720, 520], [960, 620]]) {
    test(`ajustes cabem por teclado em ${width}×${height}`, async ({ page }, info) => {
      await page.setViewportSize({ width, height });
      await signIn(page);
      await page.getByRole('button', { name: 'Configurações', exact: true }).click();
      await expect(page.getByRole('radio', { name: /^Compacta/ })).toBeVisible();
      await expectNoA11yViolations(page);
      await page.screenshot({ path: info.outputPath('aparencia-topo.png') });
      let pronto = false;
      for (let i = 0; i < 40; i++) {
        await page.keyboard.press('Tab');
        const foco = page.locator(':focus');
        const r = await foco.boundingBox();
        if (r) { expect(r.y).toBeGreaterThanOrEqual(0); expect(r.y + r.height).toBeLessThanOrEqual(height); }
        if (await page.getByRole('button', { name: 'Pronto' }).evaluate((el) => el === document.activeElement)) {
          pronto = true;
          break;
        }
      }
      expect(pronto).toBe(true);
      await page.screenshot({ path: info.outputPath('ajustes.png') });
      await page.keyboard.press('Enter');
      await expect(page.getByRole('dialog', { name: 'Configurações' })).not.toBeVisible();
      await expect(page.getByRole('button', { name: 'Configurações', exact: true })).toBeFocused();
      await page.screenshot({ path: info.outputPath('home.png') });
    });
  }
});

test.describe('refinos:', () => {
  test('modo compacto e expandido continuam acessíveis pelos ajustes', async ({ page }) => {
    test.setTimeout(60_000);
    await signIn(page);
    await expect(page.getByRole('switch', { name: 'Interface expandida' })).toHaveCount(0);
    await page.getByRole('button', { name: 'Configurações', exact: true }).click();
    await expect(page.getByRole('radio', { name: /^Expandida/ })).toBeChecked();
    await page.getByRole('radio', { name: /^Compacta/ }).check();
    await page.getByRole('button', { name: 'Pronto', exact: true }).click();
    await expect(page.locator('.janela-home')).toHaveClass(/compacta/);
    expect(await page.evaluate(() => localStorage.getItem('sheeshcord:interface'))).toBe('compacta');
    await page.setViewportSize({ width: 320, height: 760 });
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await expectNoA11yViolations(page);
    await page.getByRole('button', { name: 'Configurações', exact: true }).click();
    await page.getByRole('radio', { name: /^Expandida/ }).check();
    await page.getByRole('button', { name: 'Pronto', exact: true }).click();
    await expect(page.locator('.janela-home')).not.toHaveClass(/compacta/);
    expect(await page.evaluate(() => localStorage.getItem('sheeshcord:interface'))).toBe('expandida');
  });

  test('login e cadastro mantêm os grupos próximos e todos os controles dentro do card', async ({ page }, info) => {
    await page.setViewportSize({ width: 400, height: 700 });
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await page.goto('/?mock=1');
    await expect(page.locator('.roda .membro')).toHaveCount(5);
    const distancia = async (anterior: string, proximo: string) => {
      const a = await page.locator(anterior).boundingBox();
      const b = await page.locator(proximo).boundingBox();
      return b!.y - a!.y - a!.height;
    };
    expect(await distancia('.roda', '#campo-email')).toBeLessThanOrEqual(40);
    await page.screenshot({ path: info.outputPath('login-ajustado.png') });
    await page.getByRole('button', { name: 'criar uma conta' }).click();
    expect(await distancia('.vazio', '#campo-username')).toBeLessThanOrEqual(40);
    await page.screenshot({ path: info.outputPath('cadastro-ajustado.png') });
    await page.getByRole('button', { name: 'Criar conta', exact: true }).click();
    expect(await page.locator('form.card').evaluate((form) => {
      const r = form.getBoundingClientRect();
      return form.scrollHeight <= form.clientHeight && [...form.querySelectorAll('input, button, .erro')].every((el) => {
        const box = el.getBoundingClientRect();
        return box.top >= r.top && box.bottom <= r.bottom;
      });
    })).toBe(true);
  });

  test('blob do perfil é transparente, animado e estável ao mudar nome de exibição', async ({ page }) => {
    await page.emulateMedia({ reducedMotion: 'no-preference' });
    await signIn(page);
    const avatar = page.getByTestId('perfil-avatar').locator('.avatar');
    const lateral = (await page.getByRole('region', { name: 'Seu perfil' }).boundingBox())!;
    const caixa = (await avatar.boundingBox())!;
    expect(caixa.width).toBeGreaterThan(140);
    expect(caixa.height).toBeCloseTo(caixa.width, 0);
    expect(caixa.y - lateral.y).toBeCloseTo(28, 0);
    expect(caixa.x - lateral.x).toBeCloseTo(28, 0);
    expect(lateral.x + lateral.width - caixa.x - caixa.width).toBeCloseTo(29, 0); // Inclui a borda da sidebar.
    await expect(avatar).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
    const corpo = avatar.locator('svg path').first();
    await expect(corpo).toBeVisible();
    const forma = await corpo.getAttribute('d');
    const animacoes = await avatar.evaluate((el) => el.getAnimations({ subtree: true }).filter((animation) =>
      animation.effect?.getComputedTiming().iterations === Infinity).length);
    expect(animacoes).toBeGreaterThan(0);
    await page.getByRole('button', { name: 'Editar perfil' }).click();
    await page.getByLabel('Nome de exibição').fill('Novo apelido');
    await page.getByLabel('Nome de exibição').press('Enter');
    await page.getByRole('dialog').getByRole('button', { name: 'Fechar' }).click();
    await expect(page.locator('.perfil .nome')).toHaveText('Novo apelido');
    await expect(corpo).toHaveAttribute('d', forma!);
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await expect(avatar.locator('svg')).toHaveCount(0);
    await expect(avatar.locator('img')).toBeVisible();
  });

  test('scrollbars de conteúdo e modal usam trilho fino de destaque e indicador neutro', async ({ page }, info) => {
    await page.setViewportSize({ width: 400, height: 700 });
    await signIn(page);
    await page.getByRole('button', { name: 'Configurações', exact: true }).click();
    await page.getByRole('button', { name: 'Azul', exact: true }).click();
    await expect(page.getByRole('button', { name: 'Azul', exact: true })).toHaveAttribute('aria-pressed', 'true');
    for (const selector of ['.principal', 'dialog[open] .dialogo-conteudo']) {
      const estilos = await page.locator(selector).evaluate((el) => ({
        largura: getComputedStyle(el, '::-webkit-scrollbar').width,
        trilho: getComputedStyle(el, '::-webkit-scrollbar-track').backgroundImage,
        indicador: getComputedStyle(el, '::-webkit-scrollbar-thumb').backgroundColor,
        padrao: getComputedStyle(el).scrollbarWidth,
      }));
      expect(estilos.largura).toBe('7px');
      expect(estilos.trilho).toContain('rgb(111, 168, 255)');
      expect(estilos.indicador).toBe('rgb(236, 236, 240)');
      expect(estilos.padrao).toBe('auto');
    }
    const scroll = await page.locator('dialog[open] .dialogo-conteudo').evaluate((el) => {
      el.scrollTop = el.scrollHeight;
      return el.scrollTop;
    });
    expect(scroll).toBeGreaterThan(0);
    await page.screenshot({ path: info.outputPath('scrollbar-modal.png') });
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
test('a transmissão abre no centro da roda e só amplia por ação explícita', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await signIn(page, DEMO_EMAIL, DEMO_PASSWORD, '?mock=1&remoteShare=1');
  await page.getByRole('button', { name: /^Roda Demo/ }).click();
  const roda = page.getByRole('region', { name: 'Roda de conversa' });
  const tela = roda.getByTestId('palco-tela');
  await expect(tela).toHaveClass(/pequena/);
  await tela.getByTestId('screen-video').click({ button: 'right' });
  const volume = tela.getByRole('group', { name: 'Volume da transmissão' });
  await expect(volume.getByRole('slider')).toBeVisible();
  await expect(tela).toHaveClass(/pequena/);
  await page.keyboard.press('Escape');
  await expect(volume).toHaveCount(0);
  await expect(roda.getByRole('list', { name: /^Pessoas na sala/ })).toBeVisible();
  const ampliar = tela.getByRole('button', { name: 'Ampliar tela' });
  await ampliar.focus();
  await page.keyboard.press('Enter');
  await expect(tela).not.toHaveClass(/pequena/);
  const dados = tela.getByText(/\d+×\d+ · .*fps.*Mbps/);
  await expect(dados).toBeVisible();
  // A troca de modo ainda pode recalcular o layout entre dois comandos do Playwright.
  await expect.poll(() => tela.evaluate((palco) => {
    const video = palco.querySelector('[data-testid="screen-video"]')?.getBoundingClientRect();
    const legenda = palco.querySelector('.resolucao')?.getBoundingClientRect();
    return video && legenda && {
      abaixo: legenda.top >= video.bottom - 1,
      alinhada: Math.abs(legenda.left - video.left) < 0.5,
    };
  })).toEqual({ abaixo: true, alinhada: true });
  await tela.getByRole('button', { name: 'Voltar à roda', exact: true }).click();
  await expect(tela).toHaveClass(/pequena/);
  await roda.getByRole('button', { name: 'Voltar à home' }).click();
  await page.getByRole('button', { name: 'Voltar', exact: true }).click();
  await expect(tela).toHaveClass(/pequena/);
  await tela.getByRole('button', { name: 'Parar de assistir' }).click();
  await expect(tela).toHaveCount(0);
  await roda.getByRole('button', { name: 'Voltar à home' }).click();
  await page.getByRole('button', { name: 'Voltar', exact: true }).click();
  await expect(roda).toBeVisible();
  await expect(tela).toHaveCount(0);
  await roda.getByRole('button', { name: /AO VIVO — assistir a tela de/ }).click();
  await expect(tela).toHaveClass(/pequena/);
});

test('ilha de controle tem convite no topo, pode ser movida e deixa o chat acessível', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await signIn(page, DEMO_EMAIL, DEMO_PASSWORD, '?mock=1&remoteShare=1');
  await page.getByRole('button', { name: /^Roda Demo/ }).click();
  const card = page.getByRole('group', { name: 'Controles da chamada' });
  const cabecalho = card.getByRole('group', { name: 'Chamada', exact: true });
  const audio = card.getByRole('group', { name: 'Áudio', exact: true });
  await expect(cabecalho.getByRole('button', { name: /^Trocar chamada: Geral/ })).toHaveText('Geral');
  await expect(cabecalho.getByText('Roda Demo', { exact: true })).toBeVisible();
  await cabecalho.getByRole('button', { name: 'Convidar', exact: true }).click();
  await expect(page.getByRole('dialog', { name: /^Convidar para/ })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(card.getByRole('button', { name: 'Ampliar tela' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Voltar à home' })).toBeVisible();
  await expect(card.getByRole('button', { name: 'Voltar à home' })).toHaveCount(0);
  await expect(card.getByRole('button', { name: /^Trocar chamada: Geral/ })).toBeVisible();
  await card.getByRole('button', { name: /^Trocar chamada: Geral/ }).click();
  await expect(card.getByRole('menu', { name: 'Calls da roda' })).toBeInViewport();
  await page.keyboard.press('Escape');
  await expect(audio.getByRole('button', { name: 'Mudo' })).toBeVisible();
  const compartilhar = card.getByRole('button', { name: 'Compartilhar tela' });
  await expect(compartilhar).toHaveText('Compartilhar tela');
  const som = (await audio.getByRole('button', { name: 'Ensurdecer' }).boundingBox())!;
  const compartilhamento = (await compartilhar.boundingBox())!;
  expect(compartilhamento.x).toBeGreaterThan(som.x);
  expect(compartilhamento.y + compartilhamento.height / 2).toBeCloseTo(som.y + som.height / 2, 0);
  await expect(card.getByRole('button', { name: 'Configurações' })).toBeVisible();
  const chat = page.getByRole('button', { name: /^Abrir chat de texto/ });
  await expect(chat).toBeVisible();
  await expect(card.getByRole('button', { name: /^Abrir chat de texto/ })).toHaveCount(0);
  const alca = card.getByRole('button', { name: 'Mover controles da chamada' });
  const roda = (await page.getByRole('region', { name: 'Roda de conversa' }).boundingBox())!;
  const ilha = (await card.boundingBox())!;
  expect(ilha.x - roda.x).toBeCloseTo(12, 0);
  expect(roda.y + roda.height - ilha.y - ilha.height).toBeCloseTo(12, 0);
  const inicio = (await alca.boundingBox())!;
  await alca.focus();
  await page.keyboard.press('ArrowRight');
  await expect.poll(async () => (await alca.boundingBox())!.x).toBeGreaterThan(inicio.x);
  const ponto = (await alca.boundingBox())!;
  const chatBox = (await chat.boundingBox())!;
  expect(chatBox.y + chatBox.height / 2).toBeCloseTo(roda.y + roda.height / 2, 0);
  await page.mouse.move(ponto.x + ponto.width / 2, ponto.y + ponto.height / 2);
  await page.mouse.down();
  await page.mouse.move(chatBox.x + chatBox.width / 2, chatBox.y + chatBox.height / 2, { steps: 8 });
  await page.mouse.up();
  await chat.click();
  await expect(page.getByRole('button', { name: 'Fechar chat de texto' })).toBeVisible();
});

test('Voltar revela a call só com fade, sem redimensionar a home', async ({ page }) => {
  await signIn(page);
  await page.getByRole('button', { name: /^Roda Demo/ }).click();
  await page.getByRole('button', { name: 'Voltar à home' }).click();
  await expect(page.locator('.call-integrada')).toHaveCount(0);
  const medidas = await page.getByRole('button', { name: 'Voltar', exact: true }).evaluate(async (botao) => {
    const moldura = document.querySelector('.janela-home')!;
    const tamanho = [moldura.clientWidth, moldura.clientHeight];
    (botao as HTMLButtonElement).click();
    let painel: HTMLElement | null = null;
    let movimento: Animation | undefined;
    for (let i = 0; i < 20 && !movimento; i++) {
      await new Promise(requestAnimationFrame);
      painel = document.querySelector<HTMLElement>('.call-integrada');
      movimento = painel?.getAnimations()[0];
    }
    if (!painel || !movimento) return null;
    const duracao = Number(movimento.effect!.getComputedTiming().duration);
    movimento.pause();
    const amostra = (progresso: number) => {
      movimento.currentTime = duracao * progresso;
      return {
        recorte: getComputedStyle(painel).clipPath,
        opacidade: Number(getComputedStyle(painel).opacity),
      };
    };
    const inicio = amostra(0.25);
    const fim = amostra(0.75);
    movimento.play();
    return { inicio, fim, tamanho, depois: [moldura.clientWidth, moldura.clientHeight] };
  });
  expect(medidas?.inicio.recorte).toBe('none');
  expect(medidas?.fim.recorte).toBe('none');
  expect(medidas?.inicio.opacidade).toBeGreaterThan(0);
  expect(medidas?.fim.opacidade).toBeGreaterThan(medidas!.inicio.opacidade);
  expect(medidas?.depois).toEqual(medidas?.tamanho);
});
test.skip('configurações: supressão de ruído, sensibilidade e medidor ao vivo', async () => {});
