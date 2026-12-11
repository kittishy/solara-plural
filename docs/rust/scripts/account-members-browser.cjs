const assert = require('node:assert/strict');
const { createHash, randomUUID } = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('../../../rust/target/browser-qa/node_modules/playwright');
const { Client } = require('../../../rust/target/browser-qa/node_modules/pg');

// Browser gaps from docs/rust/PARITY.md rows "Sessão e conta" and "Início e
// membros" left open by parity-browser.cjs (which covered register/login and
// a handful of members via fetch-form / direct goto):
//  - Sessão e conta: SSR signup (real click), browser logout (real click on
//    the settings button), account-type switch (API downgrade-without-ack
//    400, API+SSR downgrade/upgrade), account deletion scheduled/cancelled
//    (real SSR forms), password-reset link with expired token and with a
//    used token showing the correct pt-BR error.
//  - Início e membros: 500+ member list without error, accent-insensitive
//    search through the real search form, archived tab, and open-profile /
//    back preserving the filter (browser history AND the in-page back
//    link) and the scroll position.
// Disposable PostgreSQL only (fresh cluster per run; the durable signup
// quota rejects repeats on a reused DB), synthetic accounts only,
// screenshots outside the repo. Server from this worktree, e.g.:
//   SOLARA_RUST_DATABASE_URL=postgres://postgres:***@127.0.0.1:55441/postgres PORT=39183 solara-server
//   node docs/rust/scripts/account-members-browser.cjs
const origin = process.env.ACCOUNT_MEMBERS_ORIGIN || 'http://127.0.0.1:39183';
const shotsDir = path.join(process.env.TEMP || 'C:/Windows/Temp', 'solara-acctmembers-shots');
fs.mkdirSync(shotsDir, { recursive: true });
const DB_URL =
  process.env.ACCOUNT_MEMBERS_DATABASE_URL ||
  'postgres://postgres:qa-synthetic-only@127.0.0.1:55441/postgres';

const results = [];
async function step(flow, scenario, fn) {
  try {
    const evidence = (await fn()) || 'ok';
    results.push({ flow, scenario, result: 'PASS', evidence: String(evidence).slice(0, 900) });
    console.log(`PASS [${flow}] ${scenario} — ${String(evidence).slice(0, 200)}`);
  } catch (error) {
    const evidence = String(error && error.message ? error.message : error).slice(0, 900);
    results.push({ flow, scenario, result: 'FAIL', evidence });
    console.log(`FAIL [${flow}] ${scenario} — ${evidence.split('\n')[0]}`);
  }
}

let shotSeq = 0;
async function shot(page, label) {
  shotSeq += 1;
  const file = path.join(shotsDir, `${String(shotSeq).padStart(2, '0')}-${label}.png`);
  await page.screenshot({ path: file, fullPage: true }).catch(() => {});
  return file;
}

async function dbQuery(text, params) {
  const client = new Client({ connectionString: DB_URL });
  await client.connect();
  try {
    return (await client.query(text, params)).rows;
  } finally {
    await client.end();
  }
}

// JSON API call inside the page (browser cookie jar applies).
async function api(page, method, urlPath, body) {
  return page.evaluate(
    async ({ method: m, url: u, body: b }) => {
      const init = { method: m, headers: { 'content-type': 'application/json' }, cache: 'no-store' };
      if (b !== undefined) init.body = JSON.stringify(b);
      const res = await fetch(u, init);
      const text = await res.text();
      let json = null;
      try { json = JSON.parse(text); } catch { /* keep text */ }
      return { status: res.status, json, text };
    },
    { method, url: origin + urlPath, body },
  );
}

// Real browser form-button submit; captures POST status + Origin.
async function probeBrowserForm(page, act) {
  let postStatus = 0;
  let postOrigin = '';
  const onResponse = (r) => {
    if (r.request().method() === 'POST') postStatus = r.status();
  };
  const onRequest = (r) => {
    if (r.method() === 'POST') postOrigin = r.headers().origin || '';
  };
  page.on('response', onResponse);
  page.on('request', onRequest);
  try {
    await act();
    await page.waitForTimeout(1200);
  } finally {
    page.off('response', onResponse);
    page.off('request', onRequest);
  }
  return { postStatus, postOrigin };
}

function assertBrowserPost({ postStatus, postOrigin }, expectedStatus, label) {
  const expected = Array.isArray(expectedStatus) ? expectedStatus : [expectedStatus];
  assert.equal(postOrigin, origin, `${label}: expected tuple Origin ${origin}, got ${JSON.stringify(postOrigin)} POST ${postStatus}`);
  assert.ok(expected.includes(postStatus), `${label}: expected POST ${expected.join('/')}, got POST ${postStatus} Origin=${JSON.stringify(postOrigin)}`);
  return `${label} real-click POST ${postStatus} Origin=${postOrigin}`;
}

const sha256hex = (value) => createHash('sha256').update(value).digest('hex');

async function main() {
  let health = 0;
  for (let attempt = 0; attempt < 30 && health !== 200; attempt += 1) {
    health = await fetch(origin + '/health').then((r) => r.status).catch(() => 0);
    if (health !== 200) await new Promise((resolve) => setTimeout(resolve, 1000));
  }
  if (health !== 200) {
    results.push({ flow: 'setup', scenario: 'server health', result: 'BLOCKED', evidence: `GET /health -> ${health || 'connection refused'} (server not up on ${origin})` });
    printTable();
    process.exitCode = 1;
    return;
  }

  const browser = await chromium.launch();
  const accounts = {
    a: { name: 'Sistema Conta Membros A', email: `${randomUUID()}@example.test`, password: `pw-${randomUUID()}` },
    c: { name: 'Sistema Reset C', email: `${randomUUID()}@example.test`, password: `pw-${randomUUID()}` },
  };
  let pageA;
  let aId;
  let joseId;

  try {
    const ctxA = await browser.newContext({ viewport: { width: 390, height: 844 } });
    pageA = await ctxA.newPage();
    pageA.setDefaultTimeout(20000);

    // ---------- (a) Sessão e conta ----------
    await step('Sessão e conta', 'cadastro SSR via formulário real (click) -> 303 autenticado, tipo system', async () => {
      await pageA.goto(origin + '/pt-BR/register');
      const probe = await probeBrowserForm(pageA, async () => {
        await pageA.getByLabel('Nome do sistema').fill(accounts.a.name);
        await pageA.getByLabel('E-mail').fill(accounts.a.email);
        await pageA.getByLabel('Senha').fill(accounts.a.password);
        await pageA.getByRole('button', { name: 'Criar conta' }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'register A SSR');
      await pageA.goto(origin + '/pt-BR/members');
      assert.ok(pageA.url().includes('/pt-BR/members'), `not authenticated after register: ${pageA.url()}`);
      const rows = await dbQuery('SELECT id, account_type FROM systems WHERE email=$1', [accounts.a.email]);
      assert.equal(rows.length, 1, `A rows ${rows.length}`);
      assert.equal(rows[0].account_type, 'system', `account_type=${rows[0].account_type}`);
      aId = rows[0].id;
      const file = await shot(pageA, 'a-after-register');
      return `${ev}; DB id=${aId} account_type=system; shot=${file}`;
    });

    await step('Início e membros', 'cria José Ávila via form SSR real (click) -> 303', async () => {
      await pageA.goto(origin + '/pt-BR/members/new');
      const probe = await probeBrowserForm(pageA, async () => {
        await pageA.locator('input[name="name"]').fill('José Ávila');
        await pageA.locator('input[name="pronouns"]').fill('ela/dela');
        await pageA.locator('input[name="role"]').fill('Protetora');
        await pageA.locator('input[name="tags"]').fill('acolhimento, paridade');
        await pageA.getByRole('button', { name: 'Criar membro' }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'member create José');
      const rows = await dbQuery("SELECT id FROM members WHERE system_id=$1 AND name='José Ávila'", [aId]);
      assert.equal(rows.length, 1, `José rows ${rows.length}`);
      joseId = rows[0].id;
      return `${ev}; José id=${joseId}`;
    });

    await step('Início e membros', 'seed sintético em massa: 504 ativos + 2 arquivados (SQL)', async () => {
      await dbQuery(
        `INSERT INTO members (id, system_id, name, is_archived)
         SELECT 'am-bulk-' || lpad(g::text, 4, '0'), $1, 'Membro Bulk ' || lpad(g::text, 3, '0'), 0
         FROM generate_series(1, 504) AS g`,
        [aId],
      );
      await dbQuery(
        `INSERT INTO members (id, system_id, name, is_archived) VALUES
           ('am-arch-1', $1, 'Arquivado Alfa', 1),
           ('am-arch-2', $1, 'Arquivado Beta', 1)`,
        [aId],
      );
      const rows = await dbQuery(
        "SELECT count(*)::int AS total, count(*) FILTER (WHERE is_archived=0)::int AS active FROM members WHERE system_id=$1",
        [aId],
      );
      assert.equal(rows[0].active, 505, `active=${rows[0].active} (José + 504 bulk)`);
      assert.equal(rows[0].total, 507, `total=${rows[0].total}`);
      return `DB active=${rows[0].active} total=${rows[0].total} (501+ exigidos)`;
    });

    await step('Início e membros', 'lista 500+ membros sem erro (200, links de perfil >= 500)', async () => {
      const res = await pageA.goto(origin + '/pt-BR/members');
      assert.equal(res.status(), 200, `members status ${res.status()}`);
      const count = await pageA.evaluate(() => {
        const hrefs = [...document.querySelectorAll('a[href]')].map((a) => a.getAttribute('href'));
        return hrefs.filter((h) => /^\/pt-BR\/members\/[^/]+$/.test(h)).length;
      });
      assert.ok(count >= 500, `profile links rendered=${count} (expected >=500)`);
      assert.ok((await pageA.getByText('Membro Bulk 001', { exact: true }).count()) >= 1, 'Bulk 001 missing');
      assert.ok((await pageA.getByText('José Ávila', { exact: true }).count()) >= 1, 'José missing');
      const file = await shot(pageA, 'members-500');
      return `GET /pt-BR/members -> 200; profile links=${count}; shot=${file}`;
    });

    await step('Início e membros', 'voltar (history) preserva posição de scroll na lista 500+', async () => {
      await pageA.goto(origin + '/pt-BR/members');
      const target = pageA.getByText('Membro Bulk 250', { exact: true }).first();
      await target.scrollIntoViewIfNeeded();
      await pageA.waitForTimeout(400);
      const before = await pageA.evaluate(() => window.scrollY);
      await target.click();
      await pageA.waitForTimeout(800);
      assert.ok(new URL(pageA.url()).pathname.includes('/pt-BR/members/'), `did not open profile: ${pageA.url()}`);
      const detailUrl = pageA.url();
      await pageA.goBack();
      await pageA.waitForTimeout(1200);
      const after = await pageA.evaluate(() => window.scrollY);
      const url = pageA.url();
      assert.ok(url.includes('/pt-BR/members'), `back did not land on list: ${url} (detail was ${detailUrl})`);
      assert.ok(Math.abs(after - before) < 160, `scrollY before=${before} after=${after} (diff=${Math.abs(after - before)}px)`);
      return `scrollY before=${before} after goBack=${after} diff=${Math.abs(after - before)}px; url=${url}`;
    });

    await step('Início e membros', 'busca sem acento pelo form real (q=jose acha José, filtra bulk)', async () => {
      await pageA.goto(origin + '/pt-BR/members');
      await pageA.locator('#member-search').fill('jose');
      await pageA.getByRole('button', { name: 'Buscar' }).click();
      await pageA.waitForURL(/q=jose/);
      assert.equal(await pageA.locator('#member-search').inputValue(), 'jose');
      assert.ok((await pageA.getByText('José Ávila', { exact: true }).count()) >= 1, 'José not found for q=jose');
      assert.equal(await pageA.getByText('Membro Bulk 001', { exact: true }).count(), 0, 'unfiltered bulk leaked into search');
      const file = await shot(pageA, 'members-search-jose');
      return `form submit -> ${pageA.url()}; José visible, bulk filtered out; shot=${file}`;
    });

    await step('Início e membros', 'voltar (history) preserva filtro q=jose', async () => {
      await pageA.goto(origin + '/pt-BR/members?q=jose');
      await pageA.getByText('José Ávila', { exact: true }).first().click();
      await pageA.waitForTimeout(800);
      assert.ok(pageA.url().includes(`/members/${joseId}`), `not on detail: ${pageA.url()}`);
      await pageA.goBack();
      await pageA.waitForTimeout(1000);
      assert.ok(pageA.url().includes('q=jose'), `goBack url lost filter: ${pageA.url()}`);
      assert.equal(await pageA.locator('#member-search').inputValue(), 'jose', 'search input lost after goBack');
      assert.ok((await pageA.getByText('José Ávila', { exact: true }).count()) >= 1, 'José missing after goBack');
      return `goBack -> ${pageA.url()}; input=jose; José visible`;
    });

    await step('Início e membros', 'link "Voltar para membros" do perfil preserva filtro q=jose', async () => {
      await pageA.goto(origin + '/pt-BR/members?q=jose');
      await pageA.getByText('José Ávila', { exact: true }).first().click();
      await pageA.waitForTimeout(800);
      await pageA.getByRole('link', { name: 'Voltar para membros' }).click();
      await pageA.waitForTimeout(1000);
      const url = pageA.url();
      assert.ok(url.includes('q=jose'), `back LINK lost filter: ${url} (expected q=jose preserved like TS BackLink/history)`);
      assert.equal(await pageA.locator('#member-search').inputValue(), 'jose', 'search input lost after back link');
      return `back link -> ${url}; input=jose`;
    });

    await step('Início e membros', 'aba de arquivados (arquivar José via botão real; abas; restaurar)', async () => {
      await pageA.goto(`${origin}/pt-BR/members/${joseId}`);
      const probe = await probeBrowserForm(pageA, async () => {
        await pageA.getByRole('button', { name: 'Arquivar membro' }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'member archive');
      await pageA.goto(origin + '/pt-BR/members');
      // 505 ativos -> 504; José fora da lista ativa.
      assert.equal(await pageA.getByText('José Ávila', { exact: true }).count(), 0, 'José still in active list');
      await pageA.getByRole('link', { name: 'Arquivados' }).click();
      await pageA.waitForURL(/archived=1/);
      assert.ok((await pageA.getByText('José Ávila', { exact: true }).count()) >= 1, 'José missing in archived tab');
      assert.ok((await pageA.getByText('Arquivado Alfa', { exact: true }).count()) >= 1, 'Arquivado Alfa missing');
      assert.ok((await pageA.getByText('Arquivado Beta', { exact: true }).count()) >= 1, 'Arquivado Beta missing');
      const file = await shot(pageA, 'members-archived');
      // Restaurar pelo perfil (volta à lista ativa).
      await pageA.getByText('José Ávila', { exact: true }).first().click();
      await pageA.waitForTimeout(800);
      await pageA.getByRole('button', { name: 'Restaurar membro' }).click();
      await pageA.waitForTimeout(1000);
      await pageA.goto(origin + '/pt-BR/members?q=jose');
      assert.ok((await pageA.getByText('José Ávila', { exact: true }).count()) >= 1, 'José missing after restore');
      return `${ev}; archived tab via link real -> ${origin}/pt-BR/members?archived=1 (José+Alfa+Beta); restored; shot=${file}`;
    });

    await step('Sessão e conta', 'troca de tipo via API: downgrade sem ack -> 400; com ack -> singlet; upgrade -> system', async () => {
      await pageA.goto(origin + '/pt-BR/settings');
      const noAck = await api(pageA, 'PUT', '/api/account/type', { accountType: 'singlet' });
      assert.equal(noAck.status, 400, `no-ack downgrade status ${noAck.status} body=${noAck.text.slice(0, 200)}`);
      assert.ok(String(noAck.json.error || '').includes('acknowledg'), `no-ack error=${JSON.stringify(noAck.json)}`);
      let rows = await dbQuery('SELECT account_type FROM systems WHERE id=$1', [aId]);
      assert.equal(rows[0].account_type, 'system', 'type changed without ack');
      const ack = await api(pageA, 'PUT', '/api/account/type', { accountType: 'singlet', acknowledgeDataRisk: true });
      assert.equal(ack.status, 200, `ack downgrade status ${ack.status} body=${ack.text.slice(0, 200)}`);
      assert.equal(ack.json.data.accountType, 'singlet', `data=${JSON.stringify(ack.json.data)}`);
      const up = await api(pageA, 'PUT', '/api/account/type', { accountType: 'system' });
      assert.equal(up.status, 200, `upgrade status ${up.status}`);
      rows = await dbQuery('SELECT account_type FROM systems WHERE id=$1', [aId]);
      assert.equal(rows[0].account_type, 'system', `final type=${rows[0].account_type}`);
      return `PUT singlet sem ack=400 (${noAck.json.error}); com ack=200 singlet; PUT system sem ack=200; DB=system`;
    });

    await step('Sessão e conta', 'troca de tipo via SSR real: downgrade Confirmar -> Singlet; de volta -> Sistema', async () => {
      await pageA.goto(origin + '/pt-BR/settings');
      let body = await pageA.locator('body').innerText();
      assert.ok(body.includes('Sistema'), 'settings does not show Sistema before switch');
      const form = pageA.locator('form[action$="/settings/account-type"]');
      const probe = await probeBrowserForm(pageA, async () => {
        await form.locator('button[type="submit"]').click();
      });
      const ev = assertBrowserPost(probe, 303, 'account-type SSR downgrade');
      let rows = await dbQuery('SELECT account_type FROM systems WHERE id=$1', [aId]);
      assert.equal(rows[0].account_type, 'singlet', `after SSR downgrade type=${rows[0].account_type}`);
      await pageA.goto(origin + '/pt-BR/settings');
      body = await pageA.locator('body').innerText();
      assert.ok(body.includes('Singlet'), 'settings does not show Singlet after downgrade');
      const probe2 = await probeBrowserForm(pageA, async () => {
        await pageA.locator('form[action$="/settings/account-type"] button[type="submit"]').click();
      });
      const ev2 = assertBrowserPost(probe2, 303, 'account-type SSR upgrade');
      rows = await dbQuery('SELECT account_type FROM systems WHERE id=$1', [aId]);
      assert.equal(rows[0].account_type, 'system', `after SSR upgrade type=${rows[0].account_type}`);
      return `${ev}; DB=singlet + settings Singlet; ${ev2}; DB=system`;
    });

    await step('Sessão e conta', 'exclusão: palavra errada -> erro localizado pt-BR (400)', async () => {
      await pageA.goto(origin + '/pt-BR/settings/delete-account');
      await pageA.locator('#confirm-email').fill(accounts.a.email);
      await pageA.locator('#confirmation').fill('ERRADO');
      await pageA.locator('input[name="acknowledge"]').check();
      const probe = await probeBrowserForm(pageA, async () => {
        await pageA.getByRole('button', { name: /Agendar/ }).click();
      });
      assert.equal(probe.postStatus, 400, `wrong-word POST status ${probe.postStatus}`);
      const alert = (await pageA.locator('[role="alert"]').innerText().catch(() => '')).trim();
      assert.ok(alert.includes('Digite a palavra'), `alert not localized pt-BR: ${JSON.stringify(alert)}`);
      assert.ok(!alert.includes('Type the'), `alert still English on pt-BR page: ${JSON.stringify(alert)}`);
      const rows = await dbQuery('SELECT deletion_scheduled_for FROM systems WHERE id=$1', [aId]);
      assert.equal(rows[0].deletion_scheduled_for, null, 'deletion scheduled despite wrong word');
      return `POST=${probe.postStatus}; alert=${JSON.stringify(alert)}; DB deletion_scheduled_for=null`;
    });

    await step('Sessão e conta', 'exclusão agendada via SSR real (EXCLUIR+e-mail+ack) -> 303, janela 72h no DB', async () => {
      await pageA.goto(origin + '/pt-BR/settings/delete-account');
      await pageA.locator('#confirm-email').fill(accounts.a.email);
      await pageA.locator('#confirmation').fill('EXCLUIR');
      await pageA.locator('input[name="acknowledge"]').check();
      const probe = await probeBrowserForm(pageA, async () => {
        await pageA.getByRole('button', { name: /Agendar/ }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'schedule deletion SSR');
      const body = await pageA.locator('body').innerText();
      assert.ok(/agendada/i.test(body), `scheduled confirmation missing; head=${JSON.stringify(body.slice(0, 300))}`);
      const rows = await dbQuery(
        "SELECT deletion_requested_at IS NOT NULL AS req, EXTRACT(EPOCH FROM (deletion_scheduled_for - deletion_requested_at))/3600 AS hours FROM systems WHERE id=$1",
        [aId],
      );
      assert.ok(rows[0].req, 'deletion_requested_at null');
      assert.ok(rows[0].hours > 71 && rows[0].hours < 73, `window hours=${rows[0].hours}`);
      const file = await shot(pageA, 'delete-scheduled');
      return `${ev}; página confirma agendamento; DB janela=${Number(rows[0].hours).toFixed(2)}h; shot=${file}`;
    });

    await step('Sessão e conta', 'exclusão cancelada via SSR real (Cancelar) -> 303, DB limpo, form volta', async () => {
      const probe = await probeBrowserForm(pageA, async () => {
        await pageA.getByRole('button', { name: /Cancelar exclus/ }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'cancel deletion SSR');
      const rows = await dbQuery('SELECT deletion_requested_at, deletion_scheduled_for FROM systems WHERE id=$1', [aId]);
      assert.equal(rows[0].deletion_requested_at, null, 'deletion_requested_at not cleared');
      assert.equal(rows[0].deletion_scheduled_for, null, 'deletion_scheduled_for not cleared');
      assert.ok(await pageA.locator('#confirm-email').isVisible(), 'schedule form not shown after cancel');
      return `${ev}; DB null/null; form de agendamento visível de novo`;
    });

    await step('Sessão e conta', 'logout via botão SSR real (Sair da conta) -> 303 login, sessão revogada no DB', async () => {
      await pageA.goto(origin + '/pt-BR/settings');
      const probe = await probeBrowserForm(pageA, async () => {
        await pageA.locator('form[action$="/logout"] button[type="submit"]').click();
      });
      const ev = assertBrowserPost(probe, 303, 'logout SSR');
      await pageA.waitForTimeout(600);
      assert.ok(pageA.url().includes('/pt-BR/login'), `logout did not land on login: ${pageA.url()}`);
      const res = await pageA.goto(origin + '/pt-BR/members');
      await pageA.waitForTimeout(600);
      assert.ok(pageA.url().includes('/pt-BR/login'), `protected page after logout: ${pageA.url()}`);
      const rows = await dbQuery('SELECT count(*)::int AS n FROM rust_sessions WHERE system_id=$1', [aId]);
      assert.equal(rows[0].n, 0, `rust_sessions after logout=${rows[0].n}`);
      const file = await shot(pageA, 'after-logout');
      return `${ev}; URL=${pageA.url()}; rust_sessions(A)=0; shot=${file}`;
    });

    await step('Sessão e conta', 're-login SSR real (click) restaura acesso', async () => {
      await pageA.goto(origin + '/pt-BR/login');
      const probe = await probeBrowserForm(pageA, async () => {
        await pageA.getByLabel('E-mail').fill(accounts.a.email);
        await pageA.getByLabel('Senha').fill(accounts.a.password);
        await pageA.getByRole('button', { name: 'Entrar' }).click();
      });
      const ev = assertBrowserPost(probe, 303, 're-login SSR');
      await pageA.goto(origin + '/pt-BR/members');
      assert.ok(pageA.url().includes('/pt-BR/members'), `re-login failed: ${pageA.url()}`);
      const rows = await dbQuery('SELECT count(*)::int AS n FROM rust_sessions WHERE system_id=$1', [aId]);
      assert.ok(rows[0].n >= 1, `rust_sessions after re-login=${rows[0].n}`);
      return `${ev}; members 200 autenticado; rust_sessions(A)=${rows[0].n}`;
    });

    // ---------- (a) Reset de senha: conta C isolada ----------
    const ctxC = await browser.newContext({ viewport: { width: 390, height: 844 } });
    const pageC = await ctxC.newPage();
    pageC.setDefaultTimeout(20000);
    let cId;
    await step('Sessão e conta', 'setup conta C (API register + login SSR real)', async () => {
      await pageC.goto(origin + '/pt-BR/login');
      const reg = await pageC.request.post(origin + '/api/register', { data: accounts.c });
      assert.equal(reg.status(), 201, `C register status ${reg.status()}`);
      const probe = await probeBrowserForm(pageC, async () => {
        await pageC.getByLabel('E-mail').fill(accounts.c.email);
        await pageC.getByLabel('Senha').fill(accounts.c.password);
        await pageC.getByRole('button', { name: 'Entrar' }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'login C SSR');
      cId = (await dbQuery('SELECT id FROM systems WHERE email=$1', [accounts.c.email]))[0].id;
      assert.ok(cId, 'C id missing');
      return `${ev}; C id=${cId}`;
    });

    const expiredToken = 'expired-am-token-' + 'x'.repeat(30);
    await step('Sessão e conta', 'link de recuperação token expirado -> erro pt-BR correto (400), senha intacta', async () => {
      // expires_at is a naive timestamp: seed it with the same UTC-wall
      // convention the Rust request handler writes (its pool session is UTC),
      // not this pg client's local timezone.
      await dbQuery(
        "INSERT INTO password_reset_tokens (id, system_id, token_hash, expires_at, created_at) VALUES ('am-reset-exp', $1, $2, (now() AT TIME ZONE 'UTC') - interval '1 hour', (now() AT TIME ZONE 'UTC') - interval '2 hours')",
        [cId, sha256hex(expiredToken)],
      );
      const ctx = await browser.newContext();
      const page = await ctx.newPage();
      page.setDefaultTimeout(20000);
      await page.goto(`${origin}/pt-BR/reset-password?token=${expiredToken}`);
      await page.locator('#password').fill('nova-senha-reset-1');
      await page.locator('#confirm').fill('nova-senha-reset-1');
      const probe = await probeBrowserForm(page, async () => {
        await page.locator('form[action$="/reset-password"] button[type="submit"]').click();
      });
      assert.equal(probe.postStatus, 400, `expired token POST status ${probe.postStatus}`);
      const body = await page.locator('body').innerText();
      assert.ok(body.includes('inválido ou expirou'), `missing invalid-link copy; head=${JSON.stringify(body.slice(0, 300))}`);
      await ctx.close();
      // Senha antiga continua válida (reset falho não altera credencial).
      const ctx2 = await browser.newContext();
      const page2 = await ctx2.newPage();
      page2.setDefaultTimeout(20000);
      await page2.goto(origin + '/pt-BR/login');
      await page2.getByLabel('E-mail').fill(accounts.c.email);
      await page2.getByLabel('Senha').fill(accounts.c.password);
      await page2.getByRole('button', { name: 'Entrar' }).click();
      await page2.waitForTimeout(1200);
      assert.ok(!page2.url().includes('/login') || page2.url().includes('/pt-BR/members') || page2.url().endsWith('/pt-BR'), `old password rejected after expired-token attempt: ${page2.url()}`);
      await page2.goto(origin + '/pt-BR/members');
      assert.ok(page2.url().includes('/members') && !page2.url().includes('/login'), `not authenticated with old password: ${page2.url()}`);
      await ctx2.close();
      return `POST=400; copy "inválido ou expirou"; login com senha antiga OK`;
    });

    const validToken = 'valid-am-token-' + 'y'.repeat(32);
    const newPasswordC = `nova-${randomUUID()}`;
    await step('Sessão e conta', 'token válido redefine senha; reuso do mesmo token -> erro correto; sessões C revogadas', async () => {
      await dbQuery(
        "INSERT INTO password_reset_tokens (id, system_id, token_hash, expires_at, created_at) VALUES ('am-reset-ok', $1, $2, (now() AT TIME ZONE 'UTC') + interval '30 minutes', (now() AT TIME ZONE 'UTC'))",
        [cId, sha256hex(validToken)],
      );
      const ctx = await browser.newContext();
      const page = await ctx.newPage();
      page.setDefaultTimeout(20000);
      await page.goto(`${origin}/pt-BR/reset-password?token=${validToken}`);
      await page.locator('#password').fill(newPasswordC);
      await page.locator('#confirm').fill(newPasswordC);
      const probe = await probeBrowserForm(page, async () => {
        await page.locator('form[action$="/reset-password"] button[type="submit"]').click();
      });
      assert.equal(probe.postStatus, 200, `valid token POST status ${probe.postStatus}`);
      let body = await page.locator('body').innerText();
      assert.ok(body.includes('Senha atualizada'), `success copy missing; head=${JSON.stringify(body.slice(0, 300))}`);
      const file = await shot(page, 'reset-success');
      // Sessão prévia de C (pageC) foi revogada pelo confirm (MJ-1).
      await pageC.goto(origin + '/pt-BR/members');
      await pageC.waitForTimeout(800);
      assert.ok(pageC.url().includes('/pt-BR/login'), `C old session survived reset: ${pageC.url()}`);
      // Reuso do mesmo link: erro correto.
      await page.goto(`${origin}/pt-BR/reset-password?token=${validToken}`);
      await page.locator('#password').fill('outra-senha-reset-2');
      await page.locator('#confirm').fill('outra-senha-reset-2');
      const probe2 = await probeBrowserForm(page, async () => {
        await page.locator('form[action$="/reset-password"] button[type="submit"]').click();
      });
      assert.equal(probe2.postStatus, 400, `reused token POST status ${probe2.postStatus}`);
      body = await page.locator('body').innerText();
      assert.ok(body.includes('inválido ou expirou'), `reuse copy missing; head=${JSON.stringify(body.slice(0, 300))}`);
      // Login: senha antiga 401, nova 303.
      await ctx.close();
      const ctxOld = await browser.newContext();
      const pageOld = await ctxOld.newPage();
      pageOld.setDefaultTimeout(20000);
      await pageOld.goto(origin + '/pt-BR/login');
      const probeOld = await probeBrowserForm(pageOld, async () => {
        await pageOld.getByLabel('E-mail').fill(accounts.c.email);
        await pageOld.getByLabel('Senha').fill(accounts.c.password);
        await pageOld.getByRole('button', { name: 'Entrar' }).click();
      });
      assert.equal(probeOld.postStatus, 401, `old password POST status ${probeOld.postStatus}`);
      await ctxOld.close();
      const ctxNew = await browser.newContext();
      const pageNew = await ctxNew.newPage();
      pageNew.setDefaultTimeout(20000);
      await pageNew.goto(origin + '/pt-BR/login');
      const probeNew = await probeBrowserForm(pageNew, async () => {
        await pageNew.getByLabel('E-mail').fill(accounts.c.email);
        await pageNew.getByLabel('Senha').fill(newPasswordC);
        await pageNew.getByRole('button', { name: 'Entrar' }).click();
      });
      assertBrowserPost(probeNew, 303, 'login C new password');
      await ctxNew.close();
      return `valid POST=200 "Senha atualizada" (shot=${file}); sessão C revogada; reuso POST=400 "inválido ou expirou"; login antiga=401 nova=303`;
    });

    await step('Sessão e conta', 'reset sem token na URL -> mensagem "Nenhum token encontrado"', async () => {
      const ctx = await browser.newContext();
      const page = await ctx.newPage();
      await page.goto(origin + '/pt-BR/reset-password');
      const body = await page.locator('body').innerText();
      assert.ok(body.includes('Nenhum token encontrado'), `missing no-token copy; head=${JSON.stringify(body.slice(0, 300))}`);
      await ctx.close();
      return 'GET /pt-BR/reset-password sem token mostra "Nenhum token encontrado. Solicite um novo link de recuperação." (sem travessão: texto exato da página)';
    });
  } finally {
    await browser.close().catch(() => {});
  }
  printTable();
  if (results.some((r) => r.result !== 'PASS')) process.exitCode = 1;
}

function printTable() {
  console.log('\n=== ACCOUNT/MEMBERS BROWSER RESULTS ===');
  console.log('flow | scenario | result | evidence');
  for (const r of results) {
    console.log(`${r.flow} | ${r.scenario} | ${r.result} | ${r.evidence.replace(/\n/g, ' ').slice(0, 600)}`);
  }
  const pass = results.filter((r) => r.result === 'PASS').length;
  console.log(`TOTAL: ${pass}/${results.length} PASS; screenshots in ${shotsDir}`);
}

main().catch((error) => {
  console.error('FATAL:', error);
  printTable();
  process.exitCode = 1;
});
