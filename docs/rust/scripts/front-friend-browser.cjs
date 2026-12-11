const assert = require('node:assert/strict');
const { randomUUID } = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('../../../rust/target/browser-qa/node_modules/playwright');
const { Client } = require('../../../rust/target/browser-qa/node_modules/pg');

// Prioritized browser regressions for the Rust web parity (docs/rust/PARITY.md
// rows "Frente" and "Amizades e compartilhamento"):
//  - Frente em DUAS ABAS (same browser context, two pages): tab1 saves, tab2
//    submits its stale SSR form -> 409 DraftConflict with the draft preserved,
//    "Carregar frente atual" reloads the winner, resubmit succeeds; stale
//    end-front -> 409 EditConflict with the latest front reloaded.
//  - Amizade revogada: after a REAL SSR-form unfriend, the old friend-profile
//    URL (/{locale}/systems/{id}) must refuse (404 "Amizade não encontrada.")
//    in both directions, by fresh navigation AND by back-navigation, with no
//    shared member/front leaking; the sharing page and the JSON detail too.
// Disposable PostgreSQL only (see FRONT_FRIEND_DATABASE_URL), synthetic
// accounts only, screenshots outside the repo. Run against a solara-server
// built from this worktree, e.g.:
//   FRONT_FRIEND_ORIGIN=http://127.0.0.1:39182 node docs/rust/scripts/front-friend-browser.cjs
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
    results.push({ scenario, result: 'PASS', evidence: String(evidence).slice(0, 900) });
    console.log(`PASS ${scenario} — ${String(evidence).slice(0, 220)}`);
  } catch (error) {
    const evidence = String(error && error.message ? error.message : error).slice(0, 900);
    results.push({ scenario, result: 'FAIL', evidence });
    console.log(`FAIL ${scenario} — ${evidence.split('\n')[0]}`);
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

// Real browser form-button submit; captures POST status + Origin (same pattern
// as parity-browser.cjs: tuple Origin proves the same-origin referrer meta).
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

const editorHidden = (page, name) => page.locator(`form.editor input[name="${name}"]`).first().inputValue().catch(() => '');
const memberChecked = (page, id) => page.locator(`input[name="member_id"][value="${id}"]`).isChecked();
const frontViaApi = async (page) => (await api(page, 'GET', '/api/front')).json.data;

async function main() {
  let health = 0;
  for (let attempt = 0; attempt < 30 && health !== 200; attempt += 1) {
    health = await fetch(origin + '/health').then((r) => r.status).catch(() => 0);
    if (health !== 200) await new Promise((resolve) => setTimeout(resolve, 1000));
  }
  assert.equal(health, 200, `server health on ${origin} (got ${health})`);

  const accounts = {
    a: { name: 'Sistema QA Frente A', email: `ff-a-${randomUUID()}@example.test`, password: randomUUID() },
    b: { name: 'Sistema QA Frente B', email: `ff-b-${randomUUID()}@example.test`, password: randomUUID() },
  };
  const M1 = 'Alice Frente'; // sorts before M2: load_members ORDER BY name,id
  const M2 = 'Beto Frente';
  let ctxA;
  let tab1; // A, tab 1
  let tab2; // A, tab 2 (SAME context: a real second tab)
  let pageB;
  let aId;
  let bId;
  let m1;
  let m2;
  let baselineProfileCacheControl = '';

  const browser = await chromium.launch();
  try {
    ctxA = await browser.newContext({ viewport: { width: 390, height: 844 } });
    tab1 = await ctxA.newPage();
    tab1.setDefaultTimeout(15000);
    tab2 = await ctxA.newPage();
    tab2.setDefaultTimeout(15000);
    const ctxB = await browser.newContext({ viewport: { width: 390, height: 844 } });
    pageB = await ctxB.newPage();
    pageB.setDefaultTimeout(15000);

    await step('setup: register A+B (API), login A (SSR form) + B (SSR form), members A1/A2', async () => {
      await tab1.goto(origin + '/pt-BR/login');
      const regA = await api(tab1, 'POST', '/api/register', accounts.a);
      assert.equal(regA.status, 201, `register A ${regA.status}`);
      await pageB.goto(origin + '/pt-BR/login');
      const regB = await api(pageB, 'POST', '/api/register', accounts.b);
      assert.equal(regB.status, 201, `register B ${regB.status}`);

      const loginA = await probeBrowserForm(tab1, async () => {
        await tab1.getByLabel('E-mail').fill(accounts.a.email);
        await tab1.getByLabel('Senha').fill(accounts.a.password);
        await tab1.getByRole('button', { name: 'Entrar' }).click();
      });
      const evA = assertBrowserPost(loginA, 303, 'login A');
      const loginB = await probeBrowserForm(pageB, async () => {
        await pageB.getByLabel('E-mail').fill(accounts.b.email);
        await pageB.getByLabel('Senha').fill(accounts.b.password);
        await pageB.getByRole('button', { name: 'Entrar' }).click();
      });
      const evB = assertBrowserPost(loginB, 303, 'login B');

      for (const [name, store] of [[M1, 'm1'], [M2, 'm2']]) {
        const created = await api(tab1, 'POST', '/api/members', { name, tags: [] });
        assert.equal(created.status, 201, `create ${name} ${created.status}`);
        if (store === 'm1') m1 = created.json.data.id;
        else m2 = created.json.data.id;
      }
      aId = (await dbQuery('SELECT id FROM systems WHERE email=$1', [accounts.a.email]))[0].id;
      bId = (await dbQuery('SELECT id FROM systems WHERE email=$1', [accounts.b.email]))[0].id;
      assert.ok(aId && bId && m1 && m2, `ids a=${aId} b=${bId} m1=${m1} m2=${m2}`);
      return `${evA}; ${evB}; A=${aId} B=${bId} m1=${m1} m2=${m2}`;
    });

    // ---------------- Frente: duas abas ----------------
    await step('frente duas abas: tab1 e tab2 leem o mesmo estado inicial (sem frente)', async () => {
      for (const tab of [tab1, tab2]) {
        await tab.goto(origin + '/pt-BR/front');
        const body = await tab.locator('body').innerText();
        assert.ok(body.includes('Ninguém na frente agora'), `tab missing empty state: ${body.slice(0, 160)}`);
        assert.equal(await editorHidden(tab, 'expected_front_id'), '', 'expected_front_id should start empty');
      }
      return 'both tabs: "Ninguém na frente agora", hidden expected_front_id empty';
    });

    await step('frente duas abas: tab1 inicia a frente (click real) -> 303; API confirma', async () => {
      await tab1.goto(origin + '/pt-BR/front');
      const probe = await probeBrowserForm(tab1, async () => {
        await tab1.locator(`input[name="member_id"][value="${m1}"]`).check();
        await tab1.locator('select[name="member_tier"]').nth(0).selectOption('primary');
        await tab1.locator('textarea[name="note"]').fill('aba um inicia a frente');
        await tab1.getByRole('button', { name: 'Iniciar front' }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'tab1 start front');
      const front = await frontViaApi(tab1);
      assert.equal(front && front.note, 'aba um inicia a frente', JSON.stringify(front).slice(0, 250));
      assert.deepEqual([...front.memberIds].sort(), [m1].sort());
      return `${ev}; GET /api/front note="aba um inicia a frente" members=[m1] id=${front.id}`;
    });

    await step('frente duas abas: tab2 obsoleta salva -> 409 DraftConflict, rascunho preservado, servidor intacto', async () => {
      // tab2 still shows the pre-front page (loaded in step 1, never reloaded).
      assert.equal(await editorHidden(tab2, 'expected_front_id'), '', 'tab2 page should still carry the empty expectation');
      await tab2.locator(`input[name="member_id"][value="${m2}"]`).check();
      await tab2.locator('select[name="member_tier"]').nth(1).selectOption('cofront');
      await tab2.locator('textarea[name="note"]').fill('rascunho aba dois');
      const probe = await probeBrowserForm(tab2, async () => {
        await tab2.getByRole('button', { name: 'Iniciar front' }).click();
      });
      const ev = assertBrowserPost(probe, 409, 'tab2 stale save');
      const alertText = await tab2.getByRole('alert').innerText();
      assert.ok(alertText.includes('mudou em outro dispositivo'), `alert=${JSON.stringify(alertText)}`);
      assert.ok(alertText.includes('rascunho continua aqui'), `alert=${JSON.stringify(alertText)}`);
      assert.equal(await tab2.locator('textarea[name="note"]').inputValue(), 'rascunho aba dois', 'draft note lost');
      assert.equal(await memberChecked(tab2, m2), true, 'draft member m2 unchecked');
      assert.equal(await memberChecked(tab2, m1), false, 'draft unexpectedly includes m1');
      const file = await shot(tab2, 'front-tab2-draft-conflict');
      const front = await frontViaApi(tab1);
      assert.equal(front.note, 'aba um inicia a frente', 'stale tab2 write touched the server front');
      assert.deepEqual([...front.memberIds].sort(), [m1].sort());
      return `${ev}; alert="${alertText.trim()}"; draft note+m2 preserved; server unchanged; shot=${file}`;
    });

    await step('frente duas abas: tab2 clica "Carregar frente atual" -> rascunho = frente vencedora', async () => {
      await tab2.getByRole('link', { name: 'Carregar frente atual' }).click();
      await tab2.waitForURL('**/pt-BR/front');
      const front = await frontViaApi(tab2);
      assert.equal(await tab2.locator('textarea[name="note"]').inputValue(), 'aba um inicia a frente');
      assert.equal(await memberChecked(tab2, m1), true, 'loaded draft missing m1');
      assert.equal(await memberChecked(tab2, m2), false, 'loaded draft still has m2');
      assert.equal(await editorHidden(tab2, 'expected_front_id'), front.id, 'hidden expectation not refreshed');
      assert.equal(await tab2.getByRole('alert').count(), 0, 'alert still visible after load-latest');
      return `draft mirrors server front id=${front.id}; hidden expected_front_id refreshed; no alert`;
    });

    await step('frente duas abas: tab2 salva sobre a vencedora (m1+m2) -> 303; API confirma', async () => {
      await tab2.locator(`input[name="member_id"][value="${m2}"]`).check();
      await tab2.locator('textarea[name="note"]').fill('aba dois salva com todos');
      const probe = await probeBrowserForm(tab2, async () => {
        await tab2.getByRole('button', { name: 'Salvar alterações' }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'tab2 save after load-latest');
      const front = await frontViaApi(tab1);
      assert.equal(front.note, 'aba dois salva com todos', JSON.stringify(front).slice(0, 250));
      assert.deepEqual([...front.memberIds].sort(), [m1, m2].sort());
      return `${ev}; GET /api/front note="aba dois salva com todos" members=[m1,m2]`;
    });

    await step('frente duas abas: tab1 encerra com assinatura obsoleta -> 409 EditConflict; frente segue ativa', async () => {
      // tab1 still renders the front it saved in step 2 (stale signature in the end form).
      const probe = await probeBrowserForm(tab1, async () => {
        await tab1.getByRole('button', { name: 'Encerrar tudo' }).click();
      });
      const ev = assertBrowserPost(probe, 409, 'tab1 stale end-front');
      const alertText = await tab1.getByRole('alert').innerText();
      assert.ok(alertText.includes('mudou em outro dispositivo'), `alert=${JSON.stringify(alertText)}`);
      assert.ok(alertText.includes('versão mais recente foi carregada'), `alert=${JSON.stringify(alertText)}`);
      const front = await frontViaApi(tab1);
      assert.ok(front && front.note === 'aba dois salva com todos', `front changed by stale end: ${JSON.stringify(front).slice(0, 200)}`);
      const file = await shot(tab1, 'front-tab1-end-conflict');
      return `${ev}; alert="${alertText.trim()}"; server front untouched; shot=${file}`;
    });

    await step('frente duas abas: tab1 (re-renderizada) encerra a frente atual -> 303; API null', async () => {
      const probe = await probeBrowserForm(tab1, async () => {
        await tab1.getByRole('button', { name: 'Encerrar tudo' }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'tab1 fresh end-front');
      const front = await frontViaApi(tab1);
      assert.equal(front, null, `front not cleared: ${JSON.stringify(front)}`);
      return `${ev}; GET /api/front data=null`;
    });

    await step('frente: reinicia com m1 para a linha de base do perfil amigo', async () => {
      await tab1.goto(origin + '/pt-BR/front');
      const probe = await probeBrowserForm(tab1, async () => {
        await tab1.locator(`input[name="member_id"][value="${m1}"]`).check();
        await tab1.locator('select[name="member_tier"]').nth(0).selectOption('primary');
        await tab1.locator('textarea[name="note"]').fill('frente para perfil amigo');
        await tab1.getByRole('button', { name: 'Iniciar front' }).click();
      });
      const ev = assertBrowserPost(probe, 303, 'restart front m1');
      const front = await frontViaApi(tab1);
      assert.equal(front && front.note, 'frente para perfil amigo');
      return `${ev}; front id=${front.id} members=[m1]`;
    });

    // ---------------- Amizade: revogação / URL antiga ----------------
    await step('amizade: convite API + aceite API + compartilhamento profile de m1', async () => {
      const invite = await api(tab1, 'POST', '/api/friends', { email: accounts.b.email, message: 'convite qa frente-amizade' });
      assert.ok([200, 201].includes(invite.status), `invite ${invite.status} ${invite.text.slice(0, 200)}`);
      const requestId = invite.json.data.requestId;
      assert.ok(requestId, 'requestId missing');
      const accept = await api(pageB, 'POST', `/api/friends/requests/${requestId}`, { action: 'accept' });
      assert.equal(accept.status, 200, `accept ${accept.status} ${accept.text.slice(0, 200)}`);
      const put = await api(tab1, 'PUT', `/api/friends/sharing/${bId}`, { memberId: m1, visibility: 'profile' });
      assert.equal(put.status, 200, `PUT sharing ${put.status} ${put.text.slice(0, 200)}`);
      return `invite=${invite.status} accept=200 sharing(m1)=profile`;
    });

    await step('amizade URL antiga: BASELINE B abre /pt-BR/systems/{A} -> 200 com m1 compartilhado + front visível', async () => {
      const res = await pageB.goto(`${origin}/pt-BR/systems/${aId}`);
      assert.equal(res.status(), 200, `baseline status ${res.status()}`);
      baselineProfileCacheControl = (res.headers()['cache-control'] || '').slice(0, 120);
      const body = await pageB.locator('body').innerText();
      assert.ok(body.includes('Sistema QA Frente A'), 'baseline missing A system name');
      assert.ok(body.includes('Membros compartilhados'), 'baseline missing shared section');
      assert.ok(body.includes(M1), `baseline missing shared member ${M1}: ${body.slice(0, 300)}`);
      assert.ok(body.includes('No front agora'), 'baseline missing live front section');
      assert.ok(!body.includes(M2), 'baseline leaked unshared member m2');
      const detail = await api(pageB, 'GET', `/api/friends/${aId}`);
      assert.equal(detail.status, 200, `baseline API detail ${detail.status}`);
      const file = await shot(pageB, 'friend-profile-baseline-b');
      // Leave the profile in B history, then walk away (for the back-nav probe).
      await pageB.goto(origin + '/pt-BR/members');
      return `200; shared=${M1} front visible; m2 hidden; Cache-Control="${baselineProfileCacheControl}"; shot=${file}`;
    });

    await step('amizade: A revoga via form SSR real "Remover" -> 303; lista de amigos sem B', async () => {
      await tab1.goto(origin + '/pt-BR/friends');
      assert.ok((await tab1.getByText('Sistema QA Frente B', { exact: true }).count()) >= 1, 'B missing before revoke');
      const probe = await probeBrowserForm(tab1, async () => {
        await tab1.locator(`form[action$="/friends/${bId}/remove"] button`).click();
      });
      const ev = assertBrowserPost(probe, 303, 'SSR unfriend B');
      await tab1.goto(origin + '/pt-BR/friends');
      assert.equal(await tab1.getByText('Sistema QA Frente B', { exact: true }).count(), 0, 'B still listed after revoke');
      return `${ev}; A friends list no longer shows B`;
    });

    await step('amizade URL antiga: B volta (back) para o perfil revogado -> sem m1/front (refusal ou refetch 404)', async () => {
      await pageB.goBack();
      await pageB.waitForTimeout(800);
      const body = await pageB.locator('body').innerText().catch(() => '');
      assert.ok(!body.includes(M1), `back-nav resurrected shared member ${M1}: ${body.slice(0, 300)}`);
      assert.ok(!body.includes('No front agora'), 'back-nav resurrected live front section');
      return `after goBack url=${pageB.url()} body has no shared member/front (head=${JSON.stringify(body.slice(0, 120))})`;
    });

    await step('amizade URL antiga: B navegação nova para /pt-BR/systems/{A} -> 404 "Amizade não encontrada.", zero vazamento', async () => {
      const res = await pageB.goto(`${origin}/pt-BR/systems/${aId}`);
      assert.equal(res.status(), 404, `old URL status ${res.status()}`);
      const body = await pageB.locator('body').innerText();
      assert.ok(body.includes('Amizade não encontrada.'), `missing refusal copy: ${body.slice(0, 200)}`);
      assert.ok(!body.includes(M1), 'refusal leaked shared member');
      assert.ok(!body.includes(M2), 'refusal leaked member');
      assert.ok(!body.includes('No front agora'), 'refusal leaked front section');
      assert.ok(!body.includes('Sistema QA Frente A'), 'refusal leaked system name');
      const detail = await api(pageB, 'GET', `/api/friends/${aId}`);
      assert.equal(detail.status, 404, `API detail after revoke ${detail.status}`);
      const file = await shot(pageB, 'friend-profile-after-revoke-b');
      return `GET old URL -> 404 refusal, no member/front/name leak; API detail=404; shot=${file}`;
    });

    await step('amizade URL antiga: direção inversa + página de compartilhamento -> 404 nos dois lados', async () => {
      const resA = await tab1.goto(`${origin}/pt-BR/systems/${bId}`);
      assert.equal(resA.status(), 404, `A old URL for B ${resA.status()}`);
      assert.ok((await tab1.locator('body').innerText()).includes('Amizade não encontrada.'));
      const detailA = await api(tab1, 'GET', `/api/friends/${bId}`);
      assert.equal(detailA.status, 404, `A API detail ${detailA.status}`);
      const sharingB = await pageB.goto(`${origin}/pt-BR/friends/sharing/${aId}`);
      assert.equal(sharingB.status(), 404, `B sharing page ${sharingB.status()}`);
      const sharingA = await tab1.goto(`${origin}/pt-BR/friends/sharing/${bId}`);
      assert.equal(sharingA.status(), 404, `A sharing page ${sharingA.status()}`);
      await pageB.goto(origin + '/pt-BR/friends');
      assert.equal(await pageB.getByText('Sistema QA Frente A', { exact: true }).count(), 0, 'B friends list still shows A');
      return 'A systems/{B}=404 + API=404; sharing pages=404 both sides; B list clean';
    });

    await step('amizade revogada no banco: friendship e shares do par zerados; frente de A intacta', async () => {
      const pair = await dbQuery(
        'SELECT count(*)::int AS n FROM system_friendships WHERE (system_a_id=$1 AND system_b_id=$2) OR (system_a_id=$2 AND system_b_id=$1)',
        [aId, bId],
      );
      assert.equal(pair[0].n, 0, `friendship rows=${pair[0].n}`);
      const shares = await dbQuery(
        'SELECT count(*)::int AS n FROM system_friend_member_shares WHERE (owner_system_id=$1 AND friend_system_id=$2) OR (owner_system_id=$2 AND friend_system_id=$1)',
        [aId, bId],
      );
      assert.equal(shares[0].n, 0, `share rows=${shares[0].n}`);
      const front = await frontViaApi(tab1);
      assert.ok(front && front.note === 'frente para perfil amigo', `A front disturbed by revoke: ${JSON.stringify(front).slice(0, 200)}`);
      return 'friendships=0 shares=0 (both directions); A front still active';
    });
  } finally {
    await browser.close().catch(() => {});
  }
  console.log('\n=== FRONT/FRIEND BROWSER RESULTS ===');
  for (const r of results) console.log(`${r.result} ${r.scenario} — ${r.evidence.replace(/\n/g, ' ')}`);
  const pass = results.filter((r) => r.result === 'PASS').length;
  console.log(`TOTAL: ${pass}/${results.length} PASS; screenshots in ${shotsDir}`);
  if (results.some((r) => r.result !== 'PASS')) process.exitCode = 1;
}

main().catch((error) => {
  console.error('FATAL:', error);
  console.log('\n=== FRONT/FRIEND BROWSER RESULTS ===');
  for (const r of results) console.log(`${r.result} ${r.scenario} — ${r.evidence.replace(/\n/g, ' ')}`);
  process.exitCode = 1;
});
