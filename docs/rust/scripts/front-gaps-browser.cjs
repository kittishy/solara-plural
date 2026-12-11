const assert = require('node:assert/strict');
const { randomUUID } = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('../../../rust/target/browser-qa/node_modules/playwright');
const { Client } = require('../../../rust/target/browser-qa/node_modules/pg');

// Browser gaps from docs/rust/PARITY.md rows "Frente" and "Amizades e
// compartilhamento" left open by front-friend-browser.cjs:
//  - Frente: draft recovery after a network error (offline submit in the
//    same tab, back-navigation, retry without retyping).
//  - Frente historico: retroactive edit in a local timezone other than UTC
//    (America/Sao_Paulo UTC-3 and Asia/Tokyo UTC+9 contexts): the
//    datetime-local inputs are device-local wall time in TS, so the stored
//    UTC instant must shift by the zone offset; an unchanged edit keeps the
//    exact stored instant incl. seconds.
//  - Amizades: block cascade (403 refusal "Este perfil não está
//    disponível." both directions, friendship/shares/requests gone, invite
//    refused), SSR unblock form, then old URL -> 404 (friendship is NOT
//    restored) and invite works again.
//  - Amizades: singlet account (SSR register with the singlet radio):
//    account_type persisted, friend profile renders, singlet as viewer sees
//    a shared profile, settings shows "Singlet". TS singlet gates
//    (requireSystemAuth/requireSystemAccount) are defined but unused, so no
//    403 gate is expected anywhere (asserted, not assumed).
// Round 3 additions: en/es two-tab 409 conflicts in the browser; the
// front-page "since" label and history list labels formatted in local
// time (data-utc-instant); and a cross-account leak check for the
// sessionStorage draft — A types a draft and submits offline, logs out,
// B logs in in the SAME tab: B's editor and storage must never contain
// A's values, including after back-navigation (the draft key is bound
// to the account scope rendered by the server).
// Disposable PostgreSQL only (FRONT_FRIEND_DATABASE_URL), synthetic
// accounts only, screenshots outside the repo. Fresh DB per run (durable
// signup quota). Server from this worktree, e.g.:
//   FRONT_FRIEND_ORIGIN=http://127.0.0.1:39182 node docs/rust/scripts/front-gaps-browser.cjs
const origin = process.env.FRONT_FRIEND_ORIGIN || 'http://127.0.0.1:39182';
const shotsDir = path.join(process.env.TEMP || 'C:/Windows/Temp', 'solara-frontfriend-shots');
fs.mkdirSync(shotsDir, { recursive: true });
const DB_URL =
  process.env.FRONT_FRIEND_DATABASE_URL ||
  'postgres://postgres:qa-synthetic-only@127.0.0.1:55439/postgres';

const results = [];
async function step(scenario, fn) {
  try {
    const evidence = (await fn()) || 'ok';
    results.push({ scenario, result: 'PASS', evidence: String(evidence).slice(0, 1000) });
    console.log(`PASS ${scenario} — ${String(evidence).slice(0, 220)}`);
  } catch (error) {
    const evidence = String(error && error.message ? error.message : error).slice(0, 1000);
    results.push({ scenario, result: 'FAIL', evidence });
    console.log(`FAIL ${scenario} — ${evidence.split('\n')[0]}`);
  }
}

let shotSeq = 100;
async function shot(page, label) {
  shotSeq += 1;
  const file = path.join(shotsDir, `${String(shotSeq).padStart(3, '0')}-${label}.png`);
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
  assert.ok(expected.includes(postStatus), `${label}: expected POST ${expected.join('/')}, got ${postStatus}`);
  return `${label} real-click POST ${postStatus} Origin=${postOrigin}`;
}

const memberChecked = (page, id) => page.locator(`input[name="member_id"][value="${id}"]`).isChecked();
const frontViaApi = async (page) => (await api(page, 'GET', '/api/front')).json.data;
const historyViaApi = async (page) => {
  const res = await api(page, 'GET', '/api/front/history');
  const data = res.json.data;
  return Array.isArray(data) ? data : data.data;
};

async function fillDateTimeLocal(page, formLocator, name, value) {
  // Playwright fill supports datetime-local in Chromium; fall back to a
  // direct value set (still the real DOM input the form submits).
  try {
    await formLocator.locator(`input[name="${name}"]`).fill(value);
  } catch {
    await formLocator.evaluate((form, [n, v]) => {
      form.querySelector(`input[name="${n}"]`).value = v;
    }, [name, value]);
  }
}

async function main() {
  let health = 0;
  for (let attempt = 0; attempt < 30 && health !== 200; attempt += 1) {
    health = await fetch(origin + '/health').then((r) => r.status).catch(() => 0);
    if (health !== 200) await new Promise((resolve) => setTimeout(resolve, 1000));
  }
  assert.equal(health, 200, `server health on ${origin} (got ${health})`);

  const accounts = {
    a: { name: 'Sistema Gaps A', email: `fg-a-${randomUUID()}@example.test`, password: randomUUID() },
    b: { name: 'Sistema Gaps B', email: `fg-b-${randomUUID()}@example.test`, password: randomUUID() },
    c: { name: 'Singlet Gaps C', email: `fg-c-${randomUUID()}@example.test`, password: randomUUID() },
  };
  const M1 = 'Alice Gaps';
  const M2 = 'Beto Gaps';
  let ctxA;
  let tab;
  let pageB;
  let pageC;
  let aId;
  let bId;
  let cId;
  let m1;
  let m2;
  let bMemberId;
  let seededEntryId;
  const LEAK_MARKER = 'VAZAMENTO-A-31337 nota privada';

  const browser = await chromium.launch();
  try {
    ctxA = await browser.newContext({ viewport: { width: 390, height: 844 } });
    tab = await ctxA.newPage();
    tab.setDefaultTimeout(15000);
    const ctxB = await browser.newContext({ viewport: { width: 390, height: 844 } });
    pageB = await ctxB.newPage();
    pageB.setDefaultTimeout(15000);

    await step('setup: register A+B (API), login A+B (SSR), membros A1/A2', async () => {
      await tab.goto(origin + '/pt-BR/login');
      assert.equal((await api(tab, 'POST', '/api/register', accounts.a)).status, 201, 'register A');
      await pageB.goto(origin + '/pt-BR/login');
      assert.equal((await api(pageB, 'POST', '/api/register', accounts.b)).status, 201, 'register B');
      const loginA = await probeBrowserForm(tab, async () => {
        await tab.getByLabel('E-mail').fill(accounts.a.email);
        await tab.getByLabel('Senha').fill(accounts.a.password);
        await tab.getByRole('button', { name: 'Entrar' }).click();
      });
      const evA = assertBrowserPost(loginA, 303, 'login A');
      const loginB = await probeBrowserForm(pageB, async () => {
        await pageB.getByLabel('E-mail').fill(accounts.b.email);
        await pageB.getByLabel('Senha').fill(accounts.b.password);
        await pageB.getByRole('button', { name: 'Entrar' }).click();
      });
      const evB = assertBrowserPost(loginB, 303, 'login B');
      m1 = (await api(tab, 'POST', '/api/members', { name: M1, tags: [] })).json.data.id;
      m2 = (await api(tab, 'POST', '/api/members', { name: M2, tags: [] })).json.data.id;
      aId = (await dbQuery('SELECT id FROM systems WHERE email=$1', [accounts.a.email]))[0].id;
      bId = (await dbQuery('SELECT id FROM systems WHERE email=$1', [accounts.b.email]))[0].id;
      assert.ok(aId && bId && m1 && m2, `ids a=${aId} b=${bId} m1=${m1} m2=${m2}`);
      return `${evA}; ${evB}; A=${aId} B=${bId} m1=${m1} m2=${m2}`;
    });

    // ---------------- Rede: recuperação do rascunho ----------------
    await step('rede: rascunho digitado (sem salvar) na frente', async () => {
      await tab.goto(origin + '/pt-BR/front');
      await tab.locator(`input[name="member_id"][value="${m1}"]`).check();
      await tab.locator('select[name="member_tier"]').nth(0).selectOption('primary');
      await tab.locator('textarea[name="note"]').fill('rascunho erro de rede');
      assert.equal(await tab.locator('textarea[name="note"]').inputValue(), 'rascunho erro de rede');
      return 'draft typed: m1 checked, tier primary, note="rascunho erro de rede", not submitted';
    });

    await step('rede: submit offline -> navegação falha (nenhum POST chega ao servidor)', async () => {
      await ctxA.setOffline(true);
      let outcome = 'no-error';
      try {
        await tab.getByRole('button', { name: 'Iniciar front' }).click({ timeout: 5000 });
        await tab.waitForTimeout(1500);
        outcome = `url=${tab.url()}`;
      } catch (error) {
        outcome = `click/nav error: ${String(error.message).split('\n')[0].slice(0, 160)}`;
      } finally {
        await ctxA.setOffline(false);
      }
      // `tab` sits on the browser error page (evaluate/fetch there fails);
      // check the server state from a sibling page in the same context.
      const probePage = await ctxA.newPage();
      await probePage.goto(origin + '/pt-BR/members');
      const front = await frontViaApi(probePage);
      await probePage.close();
      assert.equal(front, null, `offline submit must not create a front: ${JSON.stringify(front)}`);
      const file = await shot(tab, 'front-offline-submit');
      return `${outcome}; server front still null; shot=${file}`;
    });

    await step('rede: reentrar na frente online -> rascunho restaurado (sessionStorage), sem redigitar', async () => {
      // Measured pre-fix: goBack from the error page lands on /pt-BR (the
      // failed POST never committed a history entry) and the draft is gone.
      // front-draft.js persists the draft on submit and restores it here.
      await tab.goto(origin + '/pt-BR/front');
      await tab.waitForTimeout(500);
      const note = await tab.locator('textarea[name="note"]').inputValue().catch(() => '(no form)');
      const checked = await memberChecked(tab, m1).catch(() => false);
      const tier = await tab.locator('select[name="member_tier"]').nth(0).inputValue().catch(() => '');
      const file = await shot(tab, 'front-draft-recovered');
      assert.equal(note, 'rascunho erro de rede', `draft note after re-entry = ${JSON.stringify(note)} url=${tab.url()}`);
      assert.equal(checked, true, 'draft member m1 not restored after re-entry');
      assert.equal(tier, 'primary', `draft tier after re-entry = ${JSON.stringify(tier)}`);
      return `re-entry -> note+m1+tier restored from sessionStorage draft; shot=${file}`;
    });

    await step('rede: retry do mesmo rascunho online -> 303 e frente criada', async () => {
      const probe = await probeBrowserForm(tab, async () => {
        await tab.getByRole('button', { name: 'Iniciar front' }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'retry save after network error');
      const front = await frontViaApi(tab);
      assert.equal(front && front.note, 'rascunho erro de rede', JSON.stringify(front).slice(0, 200));
      assert.deepEqual([...front.memberIds].sort(), [m1].sort());
      return `${ev}; GET /api/front note="rascunho erro de rede" members=[m1]`;
    });

    // ---------------- Fuso: edição retroativa ----------------
    const tzContext = async (timezoneId) => {
      const ctx = await browser.newContext({
        timezoneId,
        storageState: await ctxA.storageState(),
        viewport: { width: 390, height: 844 },
      });
      const page = await ctx.newPage();
      page.setDefaultTimeout(15000);
      return { ctx, page };
    };

    await step('fuso SP (UTC-3): criar retroativo 09:30 local -> guardado 12:30Z', async () => {
      const { ctx, page } = await tzContext('America/Sao_Paulo');
      try {
        await page.goto(origin + '/pt-BR/front/history');
        const form = page.locator('form[action="/pt-BR/front/history"]');
        await form.locator(`input[name="member_id"][value="${m1}"]`).check();
        await fillDateTimeLocal(page, form, 'started_at', '2026-01-02T09:30');
        await fillDateTimeLocal(page, form, 'ended_at', '2026-01-02T10:30');
        await form.locator('input[name="note"]').fill('retroativo fuso SP');
        const probe = await probeBrowserForm(page, async () => {
          await form.getByRole('button', { name: 'Adicionar entrada' }).click();
        });
        const ev = assertBrowserPost(probe, 303, 'retroactive create SP');
        const entries = await historyViaApi(page);
        const entry = entries.find((e) => e.note === 'retroativo fuso SP');
        assert.ok(entry, `created entry missing: ${JSON.stringify(entries).slice(0, 300)}`);
        assert.ok(entry.startedAt.startsWith('2026-01-02T12:30'), `startedAt=${entry.startedAt} (expected 12:30Z for 09:30 America/Sao_Paulo)`);
        assert.ok(entry.endedAt.startsWith('2026-01-02T13:30'), `endedAt=${entry.endedAt} (expected 13:30Z)`);
        return `${ev}; stored startedAt=${entry.startedAt} endedAt=${entry.endedAt} (09:30/10:30 local SP)`;
      } finally {
        await ctx.close();
      }
    });

    await step('fuso SP: edição sem mudar o horário preserva o instante exato (segundos)', async () => {
      const seeded = await api(tab, 'POST', '/api/front/history', {
        memberIds: [m1],
        memberTiers: { [m1]: 'primary' },
        startedAt: '2026-01-02T12:30:45.000Z',
        endedAt: '2026-01-02T13:30:45.000Z',
        note: 'semeado segundos',
      });
      assert.equal(seeded.status, 201, `seed history ${seeded.status} ${seeded.text.slice(0, 200)}`);
      seededEntryId = seeded.json.data.id || seeded.json.data.data?.id;
      assert.ok(seededEntryId, `seeded id missing: ${seeded.text.slice(0, 200)}`);
      const { ctx, page } = await tzContext('America/Sao_Paulo');
      try {
        await page.goto(origin + '/pt-BR/front/history');
        const form = page.locator(`form[action="/pt-BR/front/history/${seededEntryId}"]`);
        const shown = await form.locator('input[name="started_at"]').inputValue();
        assert.equal(shown, '2026-01-02T09:30', `edit input should show local wall 09:30, showed ${shown}`);
        // The edit form lives in a closed <details>; open it like a user.
        const details = page.locator('details').filter({ has: form });
        await details.locator('summary').click();
        await form.locator('input[name="note"]').fill('semeado segundos editado');
        const probe = await probeBrowserForm(page, async () => {
          await form.getByRole('button', { name: 'Salvar' }).click();
        });
        const ev = assertBrowserPost(probe, 303, 'retroactive edit unchanged time SP');
        const entries = await historyViaApi(page);
        const entry = entries.find((e) => e.id === seededEntryId);
        assert.ok(entry, 'seeded entry missing after edit');
        assert.ok(entry.startedAt.startsWith('2026-01-02T12:30:45'), `startedAt=${entry.startedAt} (exact instant incl. seconds must survive)`);
        assert.equal(entry.note, 'semeado segundos editado');
        return `${ev}; input showed 09:30 local; stored startedAt=${entry.startedAt} preserved`;
      } finally {
        await ctx.close();
      }
    });

    await step('fuso Tokyo (UTC+9): criar retroativo 00:30 local -> guardado 15:30Z do dia anterior', async () => {
      const { ctx, page } = await tzContext('Asia/Tokyo');
      try {
        await page.goto(origin + '/pt-BR/front/history');
        const form = page.locator('form[action="/pt-BR/front/history"]');
        await form.locator(`input[name="member_id"][value="${m1}"]`).check();
        await fillDateTimeLocal(page, form, 'started_at', '2026-01-03T00:30');
        await fillDateTimeLocal(page, form, 'ended_at', '2026-01-03T01:30');
        await form.locator('input[name="note"]').fill('retroativo fuso Tokyo');
        const probe = await probeBrowserForm(page, async () => {
          await form.getByRole('button', { name: 'Adicionar entrada' }).click();
        });
        const ev = assertBrowserPost(probe, 303, 'retroactive create Tokyo');
        const entries = await historyViaApi(page);
        const entry = entries.find((e) => e.note === 'retroativo fuso Tokyo');
        assert.ok(entry, 'Tokyo entry missing');
        assert.ok(entry.startedAt.startsWith('2026-01-02T15:30'), `startedAt=${entry.startedAt} (expected 2026-01-02T15:30Z)`);
        assert.ok(entry.endedAt.startsWith('2026-01-02T16:30'), `endedAt=${entry.endedAt} (expected 2026-01-02T16:30Z)`);
        return `${ev}; stored startedAt=${entry.startedAt} endedAt=${entry.endedAt} (00:30/01:30 local Tokyo)`;
      } finally {
        await ctx.close();
      }
    });

    // ---------------- Bloqueio ----------------
    await step('bloqueio setup: amizade A-B + share profile m1 + frente m1 ativa', async () => {
      const invite = await api(tab, 'POST', '/api/friends', { email: accounts.b.email, message: 'convite gaps bloqueio' });
      assert.ok([200, 201].includes(invite.status), `invite ${invite.status}`);
      const requestId = invite.json.data.requestId;
      assert.equal((await api(pageB, 'POST', `/api/friends/requests/${requestId}`, { action: 'accept' })).status, 200, 'accept');
      assert.equal((await api(tab, 'PUT', `/api/friends/sharing/${bId}`, { memberId: m1, visibility: 'profile' })).status, 200, 'share m1');
      let front = await frontViaApi(tab);
      if (!front || front.note !== 'rascunho erro de rede') {
        const started = await api(tab, 'POST', '/api/front', { memberIds: [m1], note: 'frente bloqueio baseline' });
        assert.ok([200, 201].includes(started.status), `ensure front ${started.status}`);
        front = await frontViaApi(tab);
      }
      const baseline = await pageB.goto(`${origin}/pt-BR/systems/${aId}`);
      assert.equal(baseline.status(), 200, `baseline profile ${baseline.status()}`);
      assert.ok((await pageB.locator('body').innerText()).includes(M1), 'baseline missing shared m1');
      return `friendship accepted, m1 shared profile, front="${front.note}", baseline profile 200`;
    });

    await step('bloqueio: A bloqueia B via API (in-page) -> 201; friendship/shares somem no banco', async () => {
      const block = await api(tab, 'POST', '/api/friends/blocks', { blockedSystemId: bId });
      assert.equal(block.status, 201, `block ${block.status} ${block.text.slice(0, 200)}`);
      assert.equal(block.json.data.blocked, true);
      assert.equal(block.json.data.created, undefined, 'shape check (created not exposed?)');
      const pair = await dbQuery('SELECT count(*)::int AS n FROM system_friendships WHERE (system_a_id=$1 AND system_b_id=$2) OR (system_a_id=$2 AND system_b_id=$1)', [aId, bId]);
      assert.equal(pair[0].n, 0, `friendships=${pair[0].n}`);
      const shares = await dbQuery('SELECT count(*)::int AS n FROM system_friend_member_shares WHERE (owner_system_id=$1 AND friend_system_id=$2) OR (owner_system_id=$2 AND friend_system_id=$1)', [aId, bId]);
      assert.equal(shares[0].n, 0, `shares=${shares[0].n}`);
      const blocks = await dbQuery('SELECT count(*)::int AS n FROM system_blocks WHERE blocker_system_id=$1 AND blocked_system_id=$2', [aId, bId]);
      assert.equal(blocks[0].n, 1, `block rows=${blocks[0].n}`);
      return `POST /api/friends/blocks -> 201 blocked=true; DB friendships=0 shares=0 blocks=1`;
    });

    await step('bloqueio: URL antiga de perfil -> 403 "Este perfil não está disponível." nos dois sentidos, sem vazamento', async () => {
      const asB = await pageB.goto(`${origin}/pt-BR/systems/${aId}`);
      assert.equal(asB.status(), 403, `B old URL ${asB.status()}`);
      const bodyB = await pageB.locator('body').innerText();
      assert.ok(bodyB.includes('Este perfil não está disponível.'), `B refusal copy: ${bodyB.slice(0, 160)}`);
      assert.ok(!bodyB.includes(M1) && !bodyB.includes('No front agora') && !bodyB.includes('Sistema Gaps A'), 'B refusal leaked data');
      const asA = await tab.goto(`${origin}/pt-BR/systems/${bId}`);
      assert.equal(asA.status(), 403, `A old URL ${asA.status()}`);
      assert.ok((await tab.locator('body').innerText()).includes('Este perfil não está disponível.'));
      assert.equal((await api(pageB, 'GET', `/api/friends/${aId}`)).status, 403, 'B API detail');
      assert.equal((await api(tab, 'GET', `/api/friends/${bId}`)).status, 403, 'A API detail');
      const invite = await api(pageB, 'POST', '/api/friends', { email: accounts.a.email, message: 'sou bloqueado' });
      assert.equal(invite.status, 403, `blocked invite ${invite.status} ${invite.text.slice(0, 160)}`);
      const file = await shot(pageB, 'friend-blocked-refusal');
      return `both directions SSR+API=403 blocked copy, no leak; invite while blocked=403; shot=${file}`;
    });

    await step('bloqueio: lista SSR de A mostra B em bloqueados (não em amigos)', async () => {
      await tab.goto(origin + '/pt-BR/friends');
      const body = await tab.locator('body').innerText();
      assert.ok(body.includes('Bloqueados'), `blocked section missing: ${body.slice(0, 300)}`);
      assert.ok(body.includes('Sistema Gaps B'), 'blocked list missing B name');
      return 'SSR friends page lists B under blocked';
    });

    await step('bloqueio: A desbloqueia pelo form SSR real -> 303; lista limpa', async () => {
      await tab.goto(origin + '/pt-BR/friends');
      const probe = await probeBrowserForm(tab, async () => {
        await tab.locator(`form[action$="/friends/blocks/${bId}/unblock"] button`).click();
      });
      const ev = assertBrowserPost(probe, 303, 'SSR unblock B');
      await tab.goto(origin + '/pt-BR/friends');
      const body = await tab.locator('body').innerText();
      assert.ok(!body.includes('Sistema Gaps B'), 'B still listed after unblock');
      return `${ev}; B gone from blocked list`;
    });

    await step('bloqueio: após desbloquear, URL antiga -> 404 (amizade NÃO restaura) e novo convite funciona', async () => {
      const res = await pageB.goto(`${origin}/pt-BR/systems/${aId}`);
      assert.equal(res.status(), 404, `old URL after unblock ${res.status()}`);
      assert.ok((await pageB.locator('body').innerText()).includes('Amizade não encontrada.'));
      assert.equal((await api(pageB, 'GET', `/api/friends/${aId}`)).status, 404, 'API detail after unblock');
      const blocks = await dbQuery('SELECT count(*)::int AS n FROM system_blocks WHERE blocker_system_id=$1 AND blocked_system_id=$2', [aId, bId]);
      assert.equal(blocks[0].n, 0, `block rows after unblock=${blocks[0].n}`);
      const invite = await api(tab, 'POST', '/api/friends', { email: accounts.b.email, message: 'reconvite apos desbloqueio' });
      assert.ok([200, 201].includes(invite.status), `re-invite ${invite.status} ${invite.text.slice(0, 160)}`);
      return `old URL=404 FriendshipNotFound (not restored); blocks=0; re-invite=${invite.status}`;
    });

    // ---------------- Singlet ----------------
    await step('singlet: registro via form SSR (radio singlet) -> 303; account_type=singlet no banco', async () => {
      const ctxC = await browser.newContext({ viewport: { width: 390, height: 844 } });
      pageC = await ctxC.newPage();
      pageC.setDefaultTimeout(15000);
      await pageC.goto(origin + '/pt-BR/register');
      const probe = await probeBrowserForm(pageC, async () => {
        await pageC.getByLabel('Nome do sistema').fill(accounts.c.name);
        await pageC.getByLabel('E-mail').fill(accounts.c.email);
        await pageC.getByLabel('Senha').fill(accounts.c.password);
        await pageC.locator('input[name="accountType"][value="singlet"]').check();
        await pageC.getByRole('button', { name: 'Criar conta' }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'register singlet C');
      const rows = await dbQuery('SELECT id, account_type FROM systems WHERE email=$1', [accounts.c.email]);
      assert.equal(rows.length, 1);
      assert.equal(rows[0].account_type, 'singlet', `account_type=${rows[0].account_type}`);
      cId = rows[0].id;
      return `${ev}; C=${cId} account_type=singlet`;
    });

    await step('singlet: amizade A-C; perfil do singlet renderiza vazio; singlet como viewer vê share de A', async () => {
      const invite = await api(pageC, 'POST', '/api/friends', { email: accounts.a.email, message: 'singlet quer amizade' });
      assert.ok([200, 201].includes(invite.status), `C invite A ${invite.status} ${invite.text.slice(0, 160)}`);
      const requestId = invite.json.data.requestId;
      assert.equal((await api(tab, 'POST', `/api/friends/requests/${requestId}`, { action: 'accept' })).status, 200, 'A accept C');
      assert.equal((await api(tab, 'PUT', `/api/friends/sharing/${cId}`, { memberId: m1, visibility: 'profile' })).status, 200, 'share m1 to C');
      const asA = await tab.goto(`${origin}/pt-BR/systems/${cId}`);
      assert.equal(asA.status(), 200, `A views singlet ${asA.status()}`);
      const bodyA = await tab.locator('body').innerText();
      assert.ok(bodyA.includes('Singlet Gaps C'), 'singlet profile missing system name');
      assert.ok(!bodyA.includes('Membros compartilhados'), 'singlet profile should have no shared-members section');
      assert.ok(!bodyA.includes(M1), 'singlet profile leaked A member');
      const detail = await api(tab, 'GET', `/api/friends/${cId}`);
      assert.equal(detail.status, 200, `API detail C ${detail.status}`);
      assert.deepEqual(detail.json.data.sharedMembers, [], 'singlet sharedMembers should be []');
      const asC = await pageC.goto(`${origin}/pt-BR/systems/${aId}`);
      assert.equal(asC.status(), 200, `C views A ${asC.status()}`);
      assert.ok((await pageC.locator('body').innerText()).includes(M1), 'singlet viewer missing shared m1');
      const file = await shot(tab, 'singlet-profile');
      return `A->singlet profile 200 (name only, sharedMembers=[]); singlet->A profile 200 with ${M1}; shot=${file}`;
    });

    await step('singlet: sem gates (TS define mas não usa) — criar membro 201; settings mostra Singlet', async () => {
      const created = await api(pageC, 'POST', '/api/members', { name: 'Membro Do Singlet', tags: [] });
      assert.equal(created.status, 201, `singlet create member ${created.status} ${created.text.slice(0, 160)}`);
      await pageC.goto(origin + '/pt-BR/settings');
      const body = await pageC.locator('body').innerText();
      assert.ok(body.includes('Singlet'), `settings missing Singlet label: ${body.slice(0, 300)}`);
      return `POST /api/members as singlet=201 (no TS gate in force); settings shows Singlet (member id=${created.json.data.id})`;
    });

    // ---------------- en/es conflict in browser ----------------
    await step('en: duas abas — save obsoleto -> 409 DraftConflict em inglês, rascunho preservado', async () => {
      const tabStale = await ctxA.newPage();
      tabStale.setDefaultTimeout(15000);
      try {
        await tab.goto(origin + '/en/front');
        await tabStale.goto(origin + '/en/front');
        await tab.locator('textarea[name="note"]').fill('en winner note');
        const win = await probeBrowserForm(tab, async () => {
          await tab.getByRole('button', { name: 'Save changes' }).click();
        });
        const evWin = assertBrowserPost(win, 303, 'en winner save');
        await tabStale.locator('textarea[name="note"]').fill('en stale draft');
        const stale = await probeBrowserForm(tabStale, async () => {
          await tabStale.getByRole('button', { name: 'Save changes' }).click();
        });
        const evStale = assertBrowserPost(stale, 409, 'en stale save');
        const alertText = await tabStale.getByRole('alert').innerText();
        assert.ok(alertText.includes('Your draft is still here'), `en alert=${JSON.stringify(alertText)}`);
        assert.equal(await tabStale.locator('textarea[name="note"]').inputValue(), 'en stale draft');
        const front = await frontViaApi(tab);
        assert.equal(front.note, 'en winner note', 'en stale write touched server');
        const file = await shot(tabStale, 'front-conflict-en');
        return `${evWin}; ${evStale}; alert="${alertText.trim()}"; server note=en winner; shot=${file}`;
      } finally {
        await tabStale.close();
      }
    });

    await step('es: duas abas — save obsoleto -> 409 DraftConflict em espanhol, rascunho preservado', async () => {
      const tabStale = await ctxA.newPage();
      tabStale.setDefaultTimeout(15000);
      try {
        await tab.goto(origin + '/es/front');
        await tabStale.goto(origin + '/es/front');
        await tab.locator('textarea[name="note"]').fill('es winner note');
        const win = await probeBrowserForm(tab, async () => {
          await tab.getByRole('button', { name: 'Guardar cambios' }).click();
        });
        const evWin = assertBrowserPost(win, 303, 'es winner save');
        await tabStale.locator('textarea[name="note"]').fill('es rascunho obsoleto');
        const stale = await probeBrowserForm(tabStale, async () => {
          await tabStale.getByRole('button', { name: 'Guardar cambios' }).click();
        });
        const evStale = assertBrowserPost(stale, 409, 'es stale save');
        const alertText = await tabStale.getByRole('alert').innerText();
        assert.ok(alertText.includes('Tu borrador sigue aquí'), `es alert=${JSON.stringify(alertText)}`);
        assert.equal(await tabStale.locator('textarea[name="note"]').inputValue(), 'es rascunho obsoleto');
        const front = await frontViaApi(tab);
        assert.equal(front.note, 'es winner note', 'es stale write touched server');
        const file = await shot(tabStale, 'front-conflict-es');
        return `${evWin}; ${evStale}; alert="${alertText.trim()}"; server note=es winner; shot=${file}`;
      } finally {
        await tabStale.close();
      }
    });

    // ---------------- "desde" label in local time ----------------
    await step('desde: página de frente em fuso SP mostra o horário local do início', async () => {
      const { ctx, page } = await tzContext('America/Sao_Paulo');
      try {
        const front = await frontViaApi(page).catch(async () => {
          await page.goto(origin + '/pt-BR/front');
          return frontViaApi(page);
        });
        await page.goto(origin + '/pt-BR/front');
        const frontNow = await frontViaApi(page);
        assert.ok(frontNow && frontNow.startedAt, `no current front: ${JSON.stringify(frontNow)}`);
        const span = page.locator('[data-utc-instant]').first();
        assert.equal(await span.count(), 1, 'since span without data-utc-instant');
        assert.equal(await span.getAttribute('data-utc-instant'), frontNow.startedAt);
        const expectedLocal = await page.evaluate(
          (iso) => new Intl.DateTimeFormat('pt-BR', { hour: '2-digit', minute: '2-digit', hour12: false }).format(new Date(iso)),
          frontNow.startedAt,
        );
        const text = await span.innerText();
        assert.ok(text.includes(expectedLocal), `since label ${JSON.stringify(text)} missing local ${expectedLocal} (startedAt=${frontNow.startedAt})`);
        return `since label ${JSON.stringify(text)} shows local ${expectedLocal} for ${frontNow.startedAt}`;
      } finally {
        await ctx.close();
      }
    });

    await step('desde: lista do histórico em fuso SP formata os instantes em hora local', async () => {
      const { ctx, page } = await tzContext('America/Sao_Paulo');
      try {
        await page.goto(origin + '/pt-BR/front/history');
        const body = await page.locator('body').innerText();
        assert.ok(body.includes('09:30'), `history list missing local 09:30 for 12:30Z entry: ${body.slice(0, 400)}`);
        const file = await shot(page, 'history-local-labels-sp');
        return `history list shows local times (09:30 for the 12:30Z seeded entry); shot=${file}`;
      } finally {
        await ctx.close();
      }
    });

    // ---------------- sessionStorage draft: cross-account leak ----------------
    await step('vazamento setup: B tem membro próprio; A digita rascunho e salva offline na aba', async () => {
      const created = await api(pageB, 'POST', '/api/members', { name: 'Beto B', tags: [] });
      assert.equal(created.status, 201, `B member ${created.status}`);
      bMemberId = created.json.data.id;
      await tab.goto(origin + '/pt-BR/front');
      await tab.locator(`input[name="member_id"][value="${m1}"]`).check();
      await tab.locator('textarea[name="note"]').fill(LEAK_MARKER);
      await ctxA.setOffline(true);
      try {
        await tab.locator('form.editor button[type="submit"]').click({ timeout: 5000 });
        await tab.waitForTimeout(1200);
      } catch { /* offline navigation failure is the point */ } finally {
        await ctxA.setOffline(false);
      }
      await tab.goto(origin + '/pt-BR/front');
      await tab.waitForTimeout(500);
      assert.equal(await tab.locator('textarea[name="note"]').inputValue(), LEAK_MARKER, 'setup: draft not restored for A');
      const stored = await tab.evaluate(() => JSON.stringify(Object.entries(sessionStorage)));
      assert.ok(stored.includes(LEAK_MARKER), `setup: sessionStorage missing marker: ${stored.slice(0, 200)}`);
      return `B member=${bMemberId}; A draft restored after re-entry; sessionStorage holds marker (setup ok)`;
    });

    await step('vazamento: logout A -> login B na MESMA aba -> frente de B sem nenhum valor de A', async () => {
      await tab.evaluate(async () => {
        await fetch('/pt-BR/logout', { method: 'POST', body: new URLSearchParams(), redirect: 'follow' });
      });
      await tab.goto(origin + '/pt-BR/login');
      const login = await probeBrowserForm(tab, async () => {
        await tab.getByLabel('E-mail').fill(accounts.b.email);
        await tab.getByLabel('Senha').fill(accounts.b.password);
        await tab.getByRole('button', { name: 'Entrar' }).click();
      });
      const ev = assertBrowserPost(login, 303, 'login B same tab');
      await tab.goto(origin + '/pt-BR/front');
      await tab.waitForTimeout(500);
      const note = await tab.locator('textarea[name="note"]').inputValue().catch(() => '(no form)');
      const body = await tab.locator('body').innerText();
      const stored = await tab.evaluate(() => JSON.stringify(Object.entries(sessionStorage)));
      const file = await shot(tab, 'front-b-after-a-logout');
      assert.notEqual(note, LEAK_MARKER, `LEAK: B editor restored A note: ${JSON.stringify(note)}`);
      assert.ok(!body.includes(LEAK_MARKER), 'LEAK: marker in B front page body');
      assert.ok(!body.includes(M1), `LEAK: A member ${M1} in B editor`);
      assert.ok(body.includes('Beto B'), 'B editor missing own member');
      assert.ok(!stored.includes(LEAK_MARKER), `LEAK: sessionStorage still holds A draft: ${stored.slice(0, 300)}`);
      assert.ok(!stored.includes(aId), `LEAK: sessionStorage holds A scope/id: ${stored.slice(0, 300)}`);
      return `${ev}; B front clean (note=${JSON.stringify(note)}, own member present); sessionStorage free of A; shot=${file}`;
    });

    await step('vazamento: back-navigation após troca de conta não ressuscita o rascunho de A', async () => {
      for (let i = 0; i < 2; i++) {
        await tab.goBack().catch(() => {});
        await tab.waitForTimeout(700);
        const noteCount = await tab.locator('textarea[name="note"]').count();
        if (noteCount) {
          const note = await tab.locator('textarea[name="note"]').inputValue();
          assert.notEqual(note, LEAK_MARKER, `LEAK on back #${i + 1}: note=${JSON.stringify(note)} url=${tab.url()}`);
        }
        const stored = await tab.evaluate(() => JSON.stringify(Object.entries(sessionStorage))).catch(() => '');
        assert.ok(!stored.includes(LEAK_MARKER), `LEAK on back #${i + 1}: storage=${stored.slice(0, 200)}`);
      }
      return `2x goBack (final url=${tab.url()}): no A draft in form or sessionStorage`;
    });
  } finally {
    await browser.close().catch(() => {});
  }
  console.log('\n=== FRONT/FRIEND GAPS BROWSER RESULTS ===');
  for (const r of results) console.log(`${r.result} ${r.scenario} — ${r.evidence.replace(/\n/g, ' ')}`);
  const pass = results.filter((r) => r.result === 'PASS').length;
  console.log(`TOTAL: ${pass}/${results.length} PASS; screenshots in ${shotsDir}`);
  if (results.some((r) => r.result !== 'PASS')) process.exitCode = 1;
}

main().catch((error) => {
  console.error('FATAL:', error);
  console.log('\n=== FRONT/FRIEND GAPS BROWSER RESULTS ===');
  for (const r of results) console.log(`${r.result} ${r.scenario} — ${r.evidence.replace(/\n/g, ' ')}`);
  process.exitCode = 1;
});
