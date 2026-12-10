const assert = require('node:assert/strict');
const { randomUUID } = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('../../../rust/target/browser-qa/node_modules/playwright');
const { Client } = require('../../../rust/target/browser-qa/node_modules/pg');

// Browser-level parity scenarios for the Rust server (docs/rust/PARITY.md).
// Extends the notes-browser.cjs pattern: disposable PostgreSQL only, loopback
// origin http://127.0.0.1:39180, synthetic accounts, screenshots outside the
// repo. Every scenario is recorded independently (PASS/FAIL + evidence).
//
// FIXED BLOCKERS (asserted as fixed behavior below, NOT as blockers):
// 1) SSR pages now carry <meta name="referrer" content="same-origin">
// (rust/ui/src/lib.rs:173), so Chromium sends the real tuple Origin on
// form-button POSTs and check_origin accepts them (previously Origin
// "null" -> 403 on every SSR form).
// 2) The front form parses repeated member_id/member_order/member_tier
// keys manually (rust/server/src/pages_front_http.rs parse_front_form),
// so a real front save no longer 422s in the Form extractor.
// Each former probe is now the REAL creation/action step itself (never
// replayed via fetch-form afterwards — that replay caused duplicate-email
// 409s and undefined ids): the probe asserts the fixed behavior (tuple
// Origin + expected POST status: 303 redirect on success, 401 with pt-BR
// copy on wrong credentials). Behaviors still exercised via in-page fetch
// (JSON API / form-encoded POSTs, labeled) are only the ones with no SSR
// button in this matrix (logout/re-login, pinned-note stale editor,
// friends/sharing, JSON front CAS, notifications).
const origin = 'http://127.0.0.1:39180';
const shotsDir = path.join(process.env.TEMP || 'C:/Windows/Temp', 'solara-parity-shots');
fs.mkdirSync(shotsDir, { recursive: true });
const DB_URL =
  process.env.PARITY_DATABASE_URL ||
  process.env.SOLARA_RUST_DATABASE_URL ||
  'postgres://postgres:qa-synthetic-only@127.0.0.1:55433/solara_parity_qa';

const results = [];
async function step(flow, scenario, fn) {
  try {
    const evidence = (await fn()) || 'ok';
    results.push({ flow, scenario, result: 'PASS', evidence: String(evidence).slice(0, 700) });
    console.log(`PASS [${flow}] ${scenario} — ${String(evidence).slice(0, 180)}`);
  } catch (error) {
    const evidence = String(error && error.message ? error.message : error).slice(0, 700);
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

// JSON API call inside the page (browser cookie jar applies). The page must
// already be navigated to this origin (fetch from about:blank is blocked).
async function api(page, method, urlPath, body) {
  return page.evaluate(
    async ({ method: m, url: u, body: b }) => {
      const init = { method: m, headers: { 'content-type': 'application/json' }, cache: 'no-store' };
      if (b !== undefined) init.body = JSON.stringify(b);
      const res = await fetch(u, init);
      const text = await res.text();
      let json = null;
      try { json = JSON.parse(text); } catch { /* keep text */ }
      return { status: res.status, url: res.url, json, text };
    },
    { method, url: origin + urlPath, body },
  );
}

// SSR form endpoint via in-page fetch (form-encoded). `pairs` is [key, value][].
async function formPost(page, urlPath, pairs) {
  return page.evaluate(
    async ({ url, pairs: p }) => {
      const body = new URLSearchParams();
      for (const [k, v] of p) body.append(k, v);
      const res = await fetch(url, { method: 'POST', body, redirect: 'follow' });
      const text = await res.text();
      return { status: res.status, url: res.url, text };
    },
    { url: origin + urlPath, pairs },
  );
}

// Real browser form-button submit; captures POST status + Origin + body head.
async function probeBrowserForm(page, act) {
  let postStatus = 0;
  let postOrigin = '';
  let postBody = '';
  const onResponse = (r) => {
    if (r.request().method() === 'POST') {
      postStatus = r.status();
      r.text().then((t) => { postBody = t.slice(0, 200); }).catch(() => {});
    }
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
  return { postStatus, postOrigin, postBody };
}

function assertBrowserPost({ postStatus, postOrigin, postBody }, expectedStatus, label) {
  // Fixed behavior: tuple Origin (same-origin referrer meta) and the
  // handler's real status (303 redirect on success, 401 on wrong creds).
  // 403 (Origin "null") or 422 (extractor) here is a genuine FAIL.
  const expected = Array.isArray(expectedStatus) ? expectedStatus : [expectedStatus];
  assert.equal(
    postOrigin,
    origin,
    `${label}: expected tuple Origin ${origin} (fixed same-origin meta), got Origin=${JSON.stringify(postOrigin)}, POST ${postStatus}, body=${JSON.stringify(postBody)}`,
  );
  assert.ok(
    expected.includes(postStatus),
    `${label}: expected POST ${expected.join('/')}, got POST ${postStatus}, Origin=${JSON.stringify(postOrigin)}, body=${JSON.stringify(postBody)}`,
  );
  return `${label}: real form POST -> ${postStatus}, Origin=${postOrigin} (tuple; fixed same-origin meta rust/ui/src/lib.rs:173)`;
}

async function hiddenValue(page, name) {
  return page
    .locator(`input[name="${name}"]`)
    .first()
    .inputValue()
    .catch(() => '');
}

async function main() {
  let health = 0;
  for (let attempt = 0; attempt < 30 && health !== 200; attempt += 1) {
    health = await fetch(origin + '/health').then((r) => r.status).catch(() => 0);
    if (health !== 200) await new Promise((resolve) => setTimeout(resolve, 1000));
  }
  if (health !== 200) {
    results.push({
      flow: 'setup',
      scenario: 'server health',
      result: 'BLOCKED',
      evidence: `GET /health -> ${health || 'connection refused'} (server not up on 39180)`,
    });
    printTable();
    process.exitCode = 1;
    return;
  }

  const browser = await chromium.launch();
  const accounts = {
    a: { name: 'Sistema Paridade A', email: `${randomUUID()}@example.test`, password: randomUUID() },
    b: { name: 'Sistema Paridade B', email: `${randomUUID()}@example.test`, password: randomUUID() },
  };
  let pageA;
  let pageB;
  let pageA2;
  let ctxA;
  let aId;
  let bId;
  let joseId;
  let segundaId;
  let note1Id;
  let note2Id;
  let note2Url;
  let friendRequestId;
  let firstNotificationId;

  try {
    ctxA = await browser.newContext({ viewport: { width: 390, height: 844 } });
    pageA = await ctxA.newPage();
    pageA.setDefaultTimeout(15000);
    const ctxB = await browser.newContext({ viewport: { width: 390, height: 844 } });
    pageB = await ctxB.newPage();
    pageB.setDefaultTimeout(15000);

    // ---------- Real browser forms (unmodified pages, real clicks) ----------
    // These probes ARE the actions (fixed behavior): asserting the old
    // blocker here previously left the account uncreated-by-design and the
    // following fetch-form replay then collided with the now-real submit.
    await step('setup', 'browser login-form wrong credentials (real click) -> 401 + pt-BR copy', async () => {
      await pageA.goto(origin + '/pt-BR/login');
      const probe = await probeBrowserForm(pageA, async () => {
        await pageA.getByLabel('E-mail').fill(accounts.a.email);
        await pageA.getByLabel('Senha').fill('wrong-password-probe');
        await pageA.getByRole('button', { name: 'Entrar' }).click();
      });
      const ev = assertBrowserPost(probe, 401, 'login wrong-creds');
      const body = await pageA.locator('body').innerText().catch(() => '');
      assert.ok(
        body.includes('Esse e-mail ou senha não conferem'),
        `401 page missing credentials copy; body head=${JSON.stringify(body.slice(0, 200))}`,
      );
      assert.ok(!probe.postOrigin.includes('null'), `Origin still "null": ${probe.postOrigin}`);
      return `${ev}; 401 page shows credentials copy (PASS = fixed behavior, was 403 Origin "null")`;
    });

    await step('Sessão e conta', 'register A via SSR browser form (real click) -> 303, authenticated', async () => {
      await pageA.goto(origin + '/pt-BR/register');
      const probe = await probeBrowserForm(pageA, async () => {
        await pageA.getByLabel('Nome do sistema').fill(accounts.a.name);
        await pageA.getByLabel('E-mail').fill(accounts.a.email);
        await pageA.getByLabel('Senha').fill(accounts.a.password);
        await pageA.getByRole('button', { name: 'Criar conta' }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'register A');
      await pageA.goto(origin + '/pt-BR/members');
      assert.ok(pageA.url().includes('/pt-BR/members'), `not authenticated after register: ${pageA.url()}`);
      const rows = await dbQuery('SELECT id FROM systems WHERE email=$1', [accounts.a.email]);
      assert.equal(rows.length, 1, `A row count ${rows.length} (expected exactly 1; replay would 409)`);
      aId = rows[0].id;
      const file = await shot(pageA, 'session-after-register-a');
      return `${ev}; landed authenticated on members; A persisted (${accounts.a.email}); shot=${file}`;
    });

    await step('Sessão e conta', 'register B via API + login B via SSR browser form (real click) -> 303', async () => {
      await pageB.goto(origin + '/pt-BR/login');
      const reg = await api(pageB, 'POST', '/api/register', accounts.b);
      assert.equal(reg.status, 201, `B register status ${reg.status}`);
      const probe = await probeBrowserForm(pageB, async () => {
        await pageB.getByLabel('E-mail').fill(accounts.b.email);
        await pageB.getByLabel('Senha').fill(accounts.b.password);
        await pageB.getByRole('button', { name: 'Entrar' }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'login B');
      await pageB.goto(origin + '/pt-BR/members');
      assert.ok(pageB.url().includes('/pt-BR/members'), `B not authenticated: ${pageB.url()}`);
      bId = (await dbQuery('SELECT id FROM systems WHERE email=$1', [accounts.b.email]))[0].id;
      assert.ok(bId, 'B id missing in DB');
      return `B API-register 201 + real-click login (${ev}); authenticated`;
    });

    await step('Sessão e conta', 'wrong password (fetch-form -> 401 + pt-BR copy)', async () => {
      const ctx = await browser.newContext();
      const page = await ctx.newPage();
      page.setDefaultTimeout(15000);
      await page.goto(origin + '/pt-BR/login');
      const res = await formPost(page, '/pt-BR/login', [
        ['email', accounts.a.email], ['password', 'senha-errada-' + randomUUID()],
      ]);
      const file = await shot(page, 'session-login-page');
      await ctx.close();
      assert.equal(res.status, 401, `status ${res.status} url=${res.url}`);
      assert.ok(res.text.includes('Esse e-mail ou senha não conferem'), 'missing credentials copy in 401 body');
      return `401 with credentials copy; shot=${file}`;
    });

    await step('Sessão e conta', 'logout (fetch-form) -> SSR redirect; re-login fetch-form', async () => {
      const out = await formPost(pageA, '/pt-BR/logout', []);
      assert.equal(out.status, 200, `logout final status ${out.status} url=${out.url}`);
      await pageA.goto(origin + '/pt-BR/members');
      assert.ok(pageA.url().includes('/pt-BR/login'), `expected login redirect after logout: ${pageA.url()}`);
      await pageA.goto(origin + '/pt-BR/login');
      const login = await formPost(pageA, '/pt-BR/login', [
        ['email', accounts.a.email], ['password', accounts.a.password],
      ]);
      assert.equal(login.status, 200, `re-login status ${login.status}`);
      await pageA.goto(origin + '/pt-BR/members');
      assert.ok(pageA.url().includes('/pt-BR/members'), `re-login failed: ${pageA.url()}`);
      return 'logout -> protected SSR redirects to login; re-login restores access';
    });

    await step('Sessão e conta', 'expired session rejected (DB-expired rows)', async () => {
      await dbQuery("UPDATE rust_sessions SET expires_at = now() - interval '1 minute' WHERE system_id = $1", [aId]);
      const apiStatus = (await api(pageA, 'GET', '/api/members')).status;
      await pageA.goto(origin + '/pt-BR/members');
      await pageA.waitForTimeout(500);
      assert.equal(apiStatus, 401, `expected fetch 401 after expiry, got ${apiStatus}`);
      assert.ok(pageA.url().includes('/pt-BR/login'), `expected login redirect: ${pageA.url()}`);
      await pageA.goto(origin + '/pt-BR/login');
      const login = await formPost(pageA, '/pt-BR/login', [
        ['email', accounts.a.email], ['password', accounts.a.password],
      ]);
      assert.equal(login.status, 200, `re-login status ${login.status}`);
      await pageA.goto(origin + '/pt-BR/members');
      assert.ok(pageA.url().includes('/pt-BR/members'), `re-login failed: ${pageA.url()}`);
      return `fetch=${apiStatus}; SSR -> login; re-login restores (members 200)`;
    });

    // Second A context from the CURRENT session (post logout/expiry cycles).
    {
      const state = await ctxA.storageState();
      const ctxA2 = await browser.newContext({ storageState: state });
      pageA2 = await ctxA2.newPage();
      pageA2.setDefaultTimeout(15000);
    }

    // ---------- Members ----------
    await step('Início e membros', 'create José via SSR browser form (real click) + Segunda (API); accent search', async () => {
      await pageA.goto(origin + '/pt-BR/members/new');
      const probe = await probeBrowserForm(pageA, async () => {
        await pageA.locator('input[name="name"]').fill('José Ávila');
        await pageA.locator('input[name="pronouns"]').fill('ela/dela');
        await pageA.locator('input[name="role"]').fill('Protetora');
        await pageA.locator('input[name="tags"]').fill('acolhimento, paridade');
        await pageA.locator('input[name="color"]').fill('#8B5CF6');
        await pageA.getByRole('button', { name: 'Criar membro' }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'member create José');
      const seg = await api(pageA, 'POST', '/api/members', { name: 'Segunda Pessoa', tags: [] });
      assert.equal(seg.status, 201, `Segunda status ${seg.status}`);
      const joseRows = await dbQuery("SELECT id FROM members WHERE system_id=$1 AND name='José Ávila'", [aId]);
      assert.equal(joseRows.length, 1, `José rows ${joseRows.length} (real-click create must be the only one)`);
      joseId = joseRows[0].id;
      segundaId = (await dbQuery("SELECT id FROM members WHERE system_id=$1 AND name='Segunda Pessoa'", [aId]))[0].id;
      assert.ok(joseId && segundaId, `ids missing jose=${joseId} segunda=${segundaId}`);
      await pageA.goto(origin + '/pt-BR/members?q=jose');
      const found = (await pageA.getByText('José Ávila', { exact: true }).count()) >= 1;
      const file = await shot(pageA, 'members-search-jose');
      assert.ok(found, 'José not visible for q=jose (accent-insensitive search)');
      return `${ev}; Segunda via API 201; q=jose (no accent) found José; shot=${file}`;
    });

    await step('Início e membros', 'archive via SSR browser button (real click) + tabs', async () => {
      await pageA.goto(`${origin}/pt-BR/members/${joseId}`);
      const probe = await probeBrowserForm(pageA, async () => {
        await pageA.getByRole('button', { name: 'Arquivar membro' }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'member archive');
      await pageA.goto(origin + '/pt-BR/members');
      const inActive = await pageA.getByText('José Ávila', { exact: true }).count();
      await pageA.goto(origin + '/pt-BR/members?archived=1');
      const inArchived = await pageA.getByText('José Ávila', { exact: true }).count();
      assert.equal(inActive, 0, `archived still active (${inActive})`);
      assert.ok(inArchived >= 1, `archivedTab=${inArchived}`);
      return `${ev}; active=${inActive}, archivedTab=${inArchived}`;
    });

    await step('Início e membros', 'restore (real click) + edit role (real SSR form) + delete throwaway (real click)', async () => {
      await pageA.goto(`${origin}/pt-BR/members/${joseId}`);
      const un = await probeBrowserForm(pageA, async () => {
        await pageA.getByRole('button', { name: 'Restaurar membro' }).click();
      });
      const evUn = assertBrowserPost(un, 303, 'member restore');
      await pageA.goto(origin + '/pt-BR/members');
      const back = await pageA.getByText('José Ávila', { exact: true }).count();
      assert.ok(back >= 1, `restored=${back}`);
      // Edit role through the real SSR editor form (input[name=role]).
      await pageA.goto(`${origin}/pt-BR/members/${joseId}/edit`);
      const ed = await probeBrowserForm(pageA, async () => {
        await pageA.locator('input[name="role"]').fill('Protetora-chefe');
        await pageA.getByRole('button', { name: 'Salvar alterações' }).click();
      });
      const evEd = assertBrowserPost(ed, 303, 'member edit role');
      await pageA.goto(`${origin}/pt-BR/members/${joseId}`);
      assert.ok((await pageA.getByText('Protetora-chefe', { exact: true }).count()) >= 1, 'role missing on detail after SSR edit');
      // Delete a throwaway through the real delete button on its edit page.
      const tmp = await api(pageA, 'POST', '/api/members', { name: 'Descartável Paridade', tags: [] });
      assert.equal(tmp.status, 201, `throwaway create ${tmp.status}`);
      const tmpId = tmp.json.data.id;
      await pageA.goto(`${origin}/pt-BR/members/${tmpId}/edit`);
      const del = await probeBrowserForm(pageA, async () => {
        await pageA.getByRole('button', { name: 'Excluir membro' }).click();
      });
      const evDel = assertBrowserPost(del, 303, 'member delete');
      const rows = await dbQuery('SELECT id FROM members WHERE id=$1', [tmpId]);
      assert.equal(rows.length, 0, 'throwaway still in DB after delete');
      return `${evUn}; restored=${back}; ${evEd}; role=Protetora-chefe on detail; ${evDel}; throwaway deleted`;
    });

    // ---------- Notes ----------
    await step('Notas', 'create note via SSR browser form (real click) -> 303 detail', async () => {
      await pageA.goto(origin + '/pt-BR/notes/new');
      const probe = await probeBrowserForm(pageA, async () => {
        await pageA.getByLabel('Título').fill('Nota Form Probe');
        await pageA.getByLabel('Conteúdo').fill('conteúdo form probe');
        await pageA.getByRole('button', { name: 'Salvar' }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'note create');
      const rows = await dbQuery("SELECT id FROM system_notes WHERE system_id=$1 AND title='Nota Form Probe'", [aId]);
      assert.equal(rows.length, 1, `probe note rows ${rows.length}`);
      return `${ev}; note persisted (id=${rows[0].id}); landed url=${pageA.url()}`;
    });

    await step('Notas', 'pinned replace across two contexts (fetch-form, stale editor)', async () => {
      const createPinned = async (page, title, body) => {
        await page.goto(origin + '/pt-BR/notes/new');
        const res = await formPost(page, '/pt-BR/notes/new', [
          ['title', title], ['content', body], ['category', ''], ['private', 'true'], ['pinned', 'true'],
        ]);
        assert.equal(res.status, 200, `create "${title}" final ${res.status} url=${res.url}`);
      };
      await createPinned(pageA, 'Nota Um Paridade', 'conteúdo um paridade');
      note1Id = (await dbQuery("SELECT id FROM system_notes WHERE system_id=$1 AND title='Nota Um Paridade'", [aId]))[0].id;
      await pageA2.goto(`${origin}/pt-BR/notes/${note1Id}/edit`);
      assert.equal(await pageA2.getByLabel('Título').inputValue(), 'Nota Um Paridade', 'stale editor did not load note1');
      await createPinned(pageA, 'Nota Dois Paridade', 'conteúdo dois paridade');
      note2Id = (await dbQuery("SELECT id FROM system_notes WHERE system_id=$1 AND title='Nota Dois Paridade'", [aId]))[0].id;
      note2Url = `${origin}/pt-BR/notes/${note2Id}`;
      const stale = await formPost(pageA2, `/pt-BR/notes/${note1Id}/edit`, [
        ['title', 'Nota Um Paridade editada'], ['content', 'conteúdo um paridade'],
        ['category', ''], ['private', 'true'], ['pinned', 'true'], ['was_pinned', 'true'],
      ]);
      assert.equal(stale.status, 200, `stale submit final ${stale.status}`);
      const pin = await api(pageA, 'GET', '/api/notes/pinned');
      assert.equal(pin.json.data && pin.json.data.title, 'Nota Dois Paridade', `pinned=${JSON.stringify(pin.json.data)}`);
      await pageA.goto(origin + '/pt-BR/notes');
      const file = await shot(pageA, 'notes-pinned-list');
      return `stale unpin ignored; pinned="Nota Dois Paridade"; shot=${file}`;
    });

    await step('Notas', 'edit note2 + delete note1 (fetch-form); B isolation', async () => {
      const edit = await formPost(pageA, `/pt-BR/notes/${note2Id}/edit`, [
        ['title', 'Nota Dois Paridade v2'], ['content', 'conteúdo dois paridade'], ['category', ''], ['private', 'true'],
      ]);
      assert.equal(edit.status, 200, `edit final ${edit.status}`);
      const del = await formPost(pageA, `/pt-BR/notes/${note1Id}/delete`, []);
      assert.equal(del.status, 200, `delete final ${del.status}`);
      await pageA.goto(note2Url);
      assert.ok((await pageA.getByText('Nota Dois Paridade v2', { exact: true }).count()) >= 1, 'edited title missing');
      assert.equal((await dbQuery('SELECT id FROM system_notes WHERE id=$1', [note1Id])).length, 0, 'note1 still in DB');
      const dStatus = (await pageB.goto(note2Url)).status();
      const eStatus = (await pageB.goto(note2Url + '/edit')).status();
      await pageB.goto(origin + '/pt-BR/notes');
      const leaked = await pageB.getByText('Nota Dois Paridade v2', { exact: true }).count();
      assert.equal(dStatus, 404, `B detail=${dStatus}`);
      assert.equal(eStatus, 404, `B edit=${eStatus}`);
      assert.equal(leaked, 0, 'B list leaked A note');
      return `note2 v2 visible to owner; note1 deleted; B detail=${dStatus} edit=${eStatus} leak=${leaked}`;
    });

    // ---------- Friends + sharing ----------
    await step('Amizades e compartilhamento', 'invite/accept + sharing profile->full (in-page fetch)', async () => {
      await pageA.goto(origin + '/pt-BR/friends');
      await pageB.goto(origin + '/pt-BR/friends');
      const invite = await api(pageA, 'POST', '/api/friends', { email: accounts.b.email, message: 'convite paridade' });
      assert.ok([200, 201].includes(invite.status), `invite status ${invite.status}`);
      friendRequestId = invite.json.data.requestId;
      const accept = await api(pageB, 'POST', `/api/friends/requests/${friendRequestId}`, { action: 'accept' });
      assert.equal(accept.status, 200, `accept status ${accept.status}`);
      const put = await api(pageA, 'PUT', `/api/friends/sharing/${bId}`, { memberId: joseId, visibility: 'profile' });
      assert.equal(put.status, 200, `PUT sharing ${put.status}`);
      const patch = await api(pageA, 'PATCH', `/api/friends/sharing/${bId}`, { visibility: 'full' });
      assert.equal(patch.status, 200, `PATCH sharing ${patch.status}`);
      const view = await api(pageA, 'GET', `/api/friends/sharing/${bId}`);
      const viewText = JSON.stringify(view.json);
      assert.ok(viewText.includes(joseId) && viewText.includes('full'), `sharing view: ${viewText.slice(0, 250)}`);
      const detail = await api(pageB, 'GET', `/api/friends/${aId}`);
      assert.equal(detail.status, 200, `B friend detail ${detail.status}`);
      await pageB.goto(origin + '/pt-BR/friends');
      const ssr = await pageB.locator('body').innerText();
      const file = await shot(pageB, 'friends-list-b');
      assert.ok(ssr.includes('Sistema Paridade A'), 'B SSR friends missing A name');
      return `request accepted; sharing profile->full (José); B detail=200; SSR lists A; shot=${file}`;
    });

    // ---------- Front ----------
    // start via the REAL SSR editor form: check José's member_id checkbox
    // (repeated keys parsed manually server-side now), fill the note,
    // click "Iniciar front". This replaces the old probe+API-start pair:
    // replaying the start over JSON after a real SSR save would CAS-collide.
    await step('Frente', 'start front via SSR browser form (real click, José + note) -> 303', async () => {
      await pageA.goto(origin + '/pt-BR/front');
      const probe = await probeBrowserForm(pageA, async () => {
        await pageA.locator(`input[name="member_id"][value="${joseId}"]`).check();
        await pageA.locator('textarea[name="note"]').fill('nota inicial paridade');
        await pageA.getByRole('button', { name: 'Iniciar front' }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'front SSR save/start');
      const front = (await api(pageA, 'GET', '/api/front')).json.data;
      assert.equal(front && front.note, 'nota inicial paridade', JSON.stringify(front).slice(0, 250));
      assert.ok(JSON.stringify(front.memberIds).includes(joseId), `memberIds=${JSON.stringify(front.memberIds)}`);
      return `${ev}; GET /api/front note="nota inicial paridade", José fronting (front id=${front.id})`;
    });

    await step('Frente', 'update front (JSON API CAS expectedFrontId)', async () => {
      let front = (await api(pageA, 'GET', '/api/front')).json.data;
      assert.ok(front && front.id, `no current front before update: ${JSON.stringify(front)}`);
      const upd = await api(pageA, 'POST', '/api/front', {
        memberIds: [joseId], note: 'nota atualizada paridade', expectedFrontId: front.id,
      });
      assert.equal(upd.status, 200, `update status ${upd.status} (expectedFrontId CAS)`);
      front = (await api(pageA, 'GET', '/api/front')).json.data;
      assert.equal(front.note, 'nota atualizada paridade');
      assert.ok(JSON.stringify(front.memberIds).includes(joseId));
      return 'JSON CAS update -> 200; GET /api/front note changed, José fronting';
    });

    await step('Frente', 'two-context conflict: stale CAS -> 409, server state untouched', async () => {
      const base = (await api(pageA, 'GET', '/api/front')).json.data;
      const adv = await api(pageA, 'POST', '/api/front', {
        memberIds: [joseId], note: 'nota ctxA vence', expectedFrontId: base.id,
      });
      assert.equal(adv.status, 200, `advance status ${adv.status}`);
      const stale = await api(pageA2, 'POST', '/api/front', {
        memberIds: [joseId], note: 'rascunho ctxA2 preservado',
        expectedFrontId: base.id, expectedFrontSignature: 'stale-signature',
      });
      assert.equal(stale.status, 409, `stale POST status ${stale.status} body=${stale.text.slice(0, 200)}`);
      const current = (await api(pageA, 'GET', '/api/front')).json.data;
      assert.equal(current.note, 'nota ctxA vence', 'stale write changed server state');
      const file = await shot(pageA, 'front-after-conflict');
      return `A2 stale CAS POST -> 409; server note remains "nota ctxA vence" (SSR save/start + JSON CAS both asserted above); shot=${file}`;
    });

    // ---------- Notifications ----------
    await step('Notificações', 'friend_front_changed reflects LIVE front after change', async () => {
      const shareSeg = await api(pageA, 'PUT', `/api/friends/sharing/${bId}`, { memberId: segundaId, visibility: 'full' });
      assert.equal(shareSeg.status, 200, `share Segunda status ${shareSeg.status}`);
      const postFront = async (memberIds, note) => {
        const res = await api(pageA, 'POST', '/api/front', { memberIds, note });
        assert.ok([200, 201].includes(res.status), `front POST ${note} -> ${res.status}`);
        const now = (await api(pageA, 'GET', '/api/front')).json.data;
        assert.deepEqual([...now.memberIds].sort(), [...memberIds].sort(), `front did not switch to ${note}`);
      };
      await postFront([joseId], 'frente notificação um');
      await pageA.waitForTimeout(600);
      let list = await api(pageB, 'GET', '/api/notifications');
      let items = (list.json.data && list.json.data.notifications) || [];
      let hit = items.find((n) => n.type === 'friend_front_changed');
      assert.ok(hit, `no friend_front_changed; types=${items.map((n) => n.type).join(',')}`);
      firstNotificationId = hit.id;
      const before = hit;
      await postFront([joseId, segundaId], 'frente notificação dois');
      await pageA.waitForTimeout(600);
      list = await api(pageB, 'GET', '/api/notifications');
      items = (list.json.data && list.json.data.notifications) || [];
      hit = items.find((n) => n.id === firstNotificationId);
      assert.ok(hit, 'the original notification must still be present after the front changes');
      const after = hit;
      await pageB.goto(origin + '/pt-BR/notifications');
      const ssr = await pageB.locator('body').innerText();
      const file = await shot(pageB, 'notifications-b');
      assert.ok(ssr.includes('Notificações'), 'SSR notifications missing title');
      const beforeText = JSON.stringify(before);
      const afterText = JSON.stringify(after);
      assert.ok(afterText.includes('Segunda Pessoa'), `live list does not reflect new front member; after=${afterText.slice(0, 600)}`);
      assert.equal(after.data && after.data.visibleFrontCount, 2, `visibleFrontCount not recalculated to 2; data=${JSON.stringify(after.data)}`);
      return `same id=${firstNotificationId}; before title=${JSON.stringify(before.title)} body=${JSON.stringify(String(before.body || '').slice(0, 80))}; after title=${JSON.stringify(after.title)} (contains Segunda Pessoa=${afterText.includes('Segunda Pessoa')}, hadJoséBefore=${beforeText.includes('José Ávila')}); unread=${list.json.data.unreadCount}; shot=${file}`;
    });

    await step('Notificações', 'mark one notification read (PATCH)', async () => {
      const res = await api(pageB, 'PATCH', `/api/notifications/${firstNotificationId}`, { read: true });
      assert.equal(res.status, 200, `PATCH status ${res.status}`);
      const list = await api(pageB, 'GET', '/api/notifications');
      const hit = ((list.json.data && list.json.data.notifications) || []).find((n) => n.id === firstNotificationId);
      assert.ok(hit && (hit.readAt || hit.read || hit.isRead), `not read: ${JSON.stringify(hit).slice(0, 250)}`);
      return `PATCH 200; readAt/read=${hit.readAt || hit.read || hit.isRead}; unread=${list.json.data.unreadCount}`;
    });

    // ---------- Cleanup ----------
    await step('Frente', 'end front via SSR browser button "Encerrar tudo" (real click) -> 303', async () => {
      await pageA.goto(origin + '/pt-BR/front');
      const probe = await probeBrowserForm(pageA, async () => {
        await pageA.getByRole('button', { name: 'Encerrar tudo' }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'front end');
      const front = (await api(pageA, 'GET', '/api/front')).json;
      assert.ok(front.data === null, `front not cleared: ${JSON.stringify(front).slice(0, 250)}`);
      return `${ev}; GET /api/front data=null`;
    });

    await step('Amizades e compartilhamento', 'revoke friendship cuts old-URL access', async () => {
      const del = await api(pageA, 'DELETE', `/api/friends/${bId}`);
      assert.equal(del.status, 200, `DELETE friendship ${del.status}`);
      const detail = await api(pageB, 'GET', `/api/friends/${aId}`);
      assert.equal(detail.status, 404, `B old URL after revoke = ${detail.status}`);
      return `DELETE=200; B GET old friend detail -> ${detail.status}`;
    });
  } finally {
    await browser.close().catch(() => {});
  }
  printTable();
  if (results.some((r) => r.result !== 'PASS')) process.exitCode = 1;
}

function printTable() {
  console.log('\n=== PARITY BROWSER RESULTS ===');
  console.log('flow | scenario | result | evidence');
  for (const r of results) {
    console.log(`${r.flow} | ${r.scenario} | ${r.result} | ${r.evidence.replace(/\n/g, ' ').slice(0, 500)}`);
  }
  const pass = results.filter((r) => r.result === 'PASS').length;
  console.log(`TOTAL: ${pass}/${results.length} PASS; screenshots in ${shotsDir}`);
}

main().catch((error) => {
  console.error('FATAL:', error);
  printTable();
  process.exitCode = 1;
});
