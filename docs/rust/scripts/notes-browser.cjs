const assert = require('node:assert/strict');
const { randomUUID } = require('node:crypto');
const { chromium } = require('../../../rust/target/browser-qa/node_modules/playwright');

// This port and origin match the preview's loopback listener and form-origin check.
const origin = 'http://127.0.0.1:39180';
const listUrl = origin + '/pt-BR/notes';

async function newAccount(browser) {
  const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
  const email = randomUUID() + '@example.test';
  const password = randomUUID();
  const signup = await page.request.post(origin + '/api/register', {
    data: { name: 'Teste de notas SSR', email, password },
  });
  assert.equal(signup.status(), 201, 'registration on disposable PostgreSQL');
  await page.goto(listUrl);
  assert.equal(new URL(page.url()).pathname, '/pt-BR/login');
  await page.getByLabel('E-mail').fill(email);
  await page.getByLabel('Senha').fill(password);
  await page.getByRole('button', { name: 'Entrar' }).click();
  await page.waitForURL(listUrl);
  return page;
}

async function createPinnedNote(page, title, body) {
  await page.getByRole('link', { name: 'Nova nota' }).click();
  assert.equal(await page.locator('[name=private]').isChecked(), true);
  await page.getByLabel('Título').fill(title);
  await page.getByLabel('Conteúdo').fill(body);
  await page.getByLabel('Fixar no Início').check();
  await page.getByRole('button', { name: 'Salvar' }).click();
  await page.waitForURL(listUrl);
  assert.equal(await page.getByText(body, { exact: true }).count(), 0);
}

async function verify(browser) {
  const first = await newAccount(browser);
  const other = await newAccount(browser);
  await createPinnedNote(first, 'Júlia A', 'Primeiro conteúdo de teste');
  await first.getByText('Júlia A', { exact: true }).click();
  await first.getByRole('link', { name: 'Editar nota' }).click();
  const staleEditor = await first.context().newPage();
  await staleEditor.goto(first.url());
  await first.goto(listUrl);
  await createPinnedNote(first, 'Júlia B', 'Segundo conteúdo de teste');

  await staleEditor.getByLabel('Título').fill('Júlia A atualizada');
  await staleEditor.getByRole('button', { name: 'Salvar' }).click();
  await staleEditor.waitForURL(listUrl);
  const pin = await (await first.request.get(origin + '/api/notes/pinned')).json();
  assert.equal(pin.data.title, 'Júlia B');

  await first.goto(listUrl);
  await first.getByLabel('Buscar notas').fill('  julia  ');
  await first.getByRole('button', { name: 'Buscar notas' }).click();
  assert.equal(new URL(first.url()).search, '');
  await first.getByText('Júlia A atualizada', { exact: true }).click();
  await first.getByText('Primeiro conteúdo de teste', { exact: true }).waitFor();
  const detailUrl = first.url();
  assert.equal((await other.goto(detailUrl)).status(), 404);
  assert.equal((await other.goto(detailUrl + '/edit')).status(), 404);
  const foreignEdit = await other.request.post(detailUrl + '/edit', {
    headers: { Origin: origin }, form: { content: 'outro sistema' },
  });
  assert.equal(foreignEdit.status(), 404);
  await other.goto(listUrl);
  assert.equal(await other.getByText('Júlia A atualizada', { exact: true }).count(), 0);

  const invalid = await first.request.post(detailUrl + '/edit', {
    headers: { Origin: origin }, form: { content: ' ', title: 'Rascunho corrigível' },
  });
  assert.equal(invalid.status(), 422);
  assert.ok((await invalid.text()).includes('Rascunho corrigível'));
  const crossOrigin = await first.request.post(listUrl + '/new', {
    headers: { Origin: 'https://other.example' }, form: { content: 'ignorar' },
  });
  assert.equal(crossOrigin.status(), 403);
}

async function main() {
  const browser = await chromium.launch();
  try {
    await verify(browser);
    console.log('PASS: SSR login, note creation, search, pin replacement, stale editor, draft retention, account isolation and form origins');
  } finally {
    await browser.close();
  }
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
