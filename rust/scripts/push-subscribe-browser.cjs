// Browser probe for the Rust UI Web Push opt-in (/push-subscribe.js).
// Disposable local stack only (pattern of docs/rust/scripts probes):
// synthetic account in a throwaway PostgreSQL, loopback Rust server, local
// Chromium. Output is sanitized JSON: statuses, booleans and UI texts from
// the public settings page — never the email, password, VAPID key, cookie
// or any device id. Real delivery is NOT asserted: headless Chromium has
// no push sender, so `pushManager.subscribe` is expected to reject with
// AbortError; the pass condition is that the page's Enable button ends in
// the graceful localized error state and the page stays responsive.
//
// Setup (disposable PG + this worktree's server, loopback only):
//   1) start an embedded/disposable PostgreSQL and apply the schema from
//      rust/scripts/test-schema.mjs (drizzle journal + 0003 hardening +
//      sessions/notification_sse_tokens/import_uploads SQL);
//   2) configured run — generate an ephemeral P-256 keypair and export
//      ONLY the public half:
//        NEXT_PUBLIC_WEB_PUSH_VAPID_PUBLIC_KEY=<base64url 65-byte point> \
//        SOLARA_RUST_DATABASE_URL=postgres://...@127.0.0.1:<pgport>/postgres \
//        PORT=39183 solara-server
//      unconfigured run — same server with that env var unset;
//   3) node rust/scripts/push-subscribe-browser.cjs
//      (PUSH_PROBE_ORIGIN overrides the default http://127.0.0.1:39183)
//
// Headless Chromium quirk (measured): Notification.permission reads
// "denied" even after a grant, while Notification.requestPermission()
// resolves "granted" — the same lying-permission case TS browser.ts
// documents for Samsung Internet. The SSR page therefore lands in the
// TS "blocked" state with Enable hidden, so the configured run
// dispatches the click in-page when the button is hidden (same handler
// code path; a visible button gets a real Playwright click), and the
// AbortError measurement follows the qa2-webpush.cjs pattern
// (requestPermission's resolved value gates the raw subscribe attempt).
//
// Exit codes: 0 pass | 1 fail | 2 blocked (server/account/browser setup).
const assert = require("node:assert/strict");
const { randomUUID } = require("node:crypto");

const ORIGIN = (process.env.PUSH_PROBE_ORIGIN || "http://127.0.0.1:39183").replace(/\/+$/, "");
const SETTINGS_PATH = "/pt-BR/settings/notifications";

const evidence = {
  origin: ORIGIN,
  mode: null,
  checks: {},
  subscribeErrorName: null,
  uiErrorText: null,
  pageErrors: 0,
  failures: [],
};
const check = (name, ok, detail) => {
  evidence.checks[name] = ok ? "pass" : "FAIL";
  if (!ok) evidence.failures.push(detail ? `${name}: ${detail}` : name);
};
const finish = (code) => {
  console.log(JSON.stringify(evidence, null, 2));
  process.exitCode = code;
};

function loadPlaywright() {
  const candidates = [
    "../target/browser-qa/node_modules/playwright",
    "playwright",
    "playwright-core",
  ];
  for (const specifier of candidates) {
    try {
      const mod = require(specifier);
      if (mod && mod.chromium) return mod;
    } catch { /* try next */ }
  }
  return null;
}

async function registerSyntheticAccount() {
  const credentials = {
    name: "Synthetic push probe",
    email: `${randomUUID()}@example.test`,
    password: randomUUID(),
    accountType: "system",
  };
  const res = await fetch(`${ORIGIN}/api/register`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(credentials),
    redirect: "manual",
  }).catch(() => null);
  return { status: res ? res.status : 0, credentials };
}

// Direct subscribe attempt measured in-page (key read from the page's own
// hidden input — it is public). Never registers a token server-side; a
// surprise success is unsubscribed immediately.
const MEASURE_SUBSCRIBE = async (publicKey) => {
  const toBytes = (value) => {
    const padding = "=".repeat((4 - (value.length % 4)) % 4);
    const raw = atob(value.replace(/-/g, "+").replace(/_/g, "/") + padding);
    const bytes = new Uint8Array(raw.length);
    for (let i = 0; i < raw.length; i += 1) bytes[i] = raw.charCodeAt(i);
    return bytes;
  };
  try {
    // Gate on requestPermission's RESOLVED value (qa2 pattern): headless
    // Chromium keeps Notification.permission === "denied" even after a
    // grant, so the property cannot be used here.
    const resolved = await Notification.requestPermission().catch(() => "error");
    if (resolved !== "granted") return `permission_${resolved}`;
    const registration = await navigator.serviceWorker.register("/service-worker.js", { scope: "/" });
    const active = registration.active
      ? registration
      : await Promise.race([
          navigator.serviceWorker.ready,
          new Promise((resolve) => setTimeout(() => resolve(null), 10000)),
        ]);
    if (!active) return "sw_not_active";
    if (active.pushManager.getSubscription) {
      const existing = await active.pushManager.getSubscription().catch(() => null);
      if (existing) await existing.unsubscribe().catch(() => {});
    }
    const subscription = await active.pushManager.subscribe({
      userVisibleOnly: true,
      applicationServerKey: toBytes(publicKey),
    });
    await subscription.unsubscribe().catch(() => {});
    return "subscribed";
  } catch (error) {
    return (error && error.name) || "Error";
  }
};

async function main() {
  const playwright = loadPlaywright();
  if (!playwright) {
    evidence.blocked = "playwright not loadable (expected rust/target/browser-qa/node_modules/playwright)";
    return finish(2);
  }
  const { chromium } = playwright;

  const reg = await registerSyntheticAccount();
  check("register_201", reg.status === 201, `status=${reg.status}`);
  if (reg.status === 429) {
    evidence.blocked = "registration quota (429) on the disposable DB; use a fresh database";
    return finish(2);
  }
  if (reg.status !== 201) {
    evidence.blocked = `registration refused with status=${reg.status}; is the probe server up?`;
    return finish(2);
  }

  let browser = null;
  try {
    browser = await chromium.launch();
    const context = await browser.newContext({
      viewport: { width: 390, height: 844 },
      serviceWorkers: "allow",
    });
    await context.grantPermissions(["notifications"], { origin: ORIGIN }).catch(() => {});
    const page = await context.newPage();
    page.on("pageerror", () => { evidence.pageErrors += 1; });

    // In-page API login (same pattern as docs/rust/scripts/qa2-webpush.cjs).
    await page.goto(`${ORIGIN}/`, { waitUntil: "domcontentloaded", timeout: 60000 });
    const loginStatus = await page.evaluate(async ({ email, password }) => {
      const res = await fetch("/api/auth/login", {
        method: "POST",
        credentials: "same-origin",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ email, password }),
      }).catch(() => null);
      return res ? res.status : 0;
    }, { email: reg.credentials.email, password: reg.credentials.password });
    check("login_204", loginStatus === 204, `status=${loginStatus}`);
    if (loginStatus !== 204) {
      evidence.blocked = "in-page login failed; settings page would be anonymous";
      return finish(2);
    }

    const scriptResp = await page.request.get(`${ORIGIN}/push-subscribe.js`);
    const scriptBody = await scriptResp.text().catch(() => "");
    check("push_subscribe_js_served", scriptResp.status() === 200 && scriptBody.includes("pushManager.subscribe"));

    const settingsResp = await page.goto(`${ORIGIN}${SETTINGS_PATH}`, {
      waitUntil: "domcontentloaded",
      timeout: 60000,
    });
    check("settings_page_200", settingsResp !== null && settingsResp.status() === 200);
    await page.locator("#push-enable").waitFor({ state: "attached", timeout: 15000 });

    const pageState = await page.evaluate(() => ({
      keyPresent: (document.getElementById("push-vapid-key")?.value || "").length > 0,
      statusTitle: document.getElementById("push-status-title")?.textContent || "",
      enableDisabled: document.getElementById("push-enable")?.disabled ?? null,
      testHidden: document.getElementById("push-test")?.hidden ?? null,
    }));
    evidence.mode = pageState.keyPresent ? "configured" : "not-configured";
    check("script_tag_present", (await page.locator('script[src="/push-subscribe.js"]').count()) === 1);

    if (!pageState.keyPresent) {
      check("status_not_configured", pageState.statusTitle === "Push não configurado", pageState.statusTitle);
      check("enable_disabled_without_key", pageState.enableDisabled === true);
      check("test_hidden_without_key", pageState.testHidden === true);
      check("no_page_errors", evidence.pageErrors === 0, `count=${evidence.pageErrors}`);
      return finish(evidence.failures.length === 0 ? 0 : 1);
    }

    check("enable_present_with_key", pageState.enableDisabled === false);
    evidence.initialStatusTitle = pageState.statusTitle;
    evidence.permissionProp = await page
      .evaluate(() => (typeof Notification !== "undefined" ? Notification.permission : "unsupported"))
      .catch(() => "evaluate_failed");

    // Enable action: real click when the button is actionable; in the
    // headless "denied" quirk state TS parity hides it, so dispatch the
    // click in-page (identical handler) and record which path ran.
    const enableVisible = await page.locator("#push-enable").isVisible().catch(() => false);
    evidence.enableVia = enableVisible ? "playwright-click" : "in-page-click-hidden-denied-state";
    if (enableVisible) {
      await page.locator("#push-enable").click();
    } else {
      await page.evaluate(() => document.getElementById("push-enable")?.click());
    }
    await page.waitForFunction(
      () => (document.getElementById("push-error")?.textContent || "").length > 0,
      null,
      { timeout: 30000 },
    ).catch(() => {});
    const after = await page.evaluate(() => ({
      errorText: document.getElementById("push-error")?.textContent || "",
      enableDisabled: document.getElementById("push-enable")?.disabled ?? null,
      title: document.title,
      pathname: location.pathname,
    }));
    evidence.uiErrorText = after.errorText;
    check(
      "graceful_error_after_enable",
      after.errorText === "Permissão negada — ative nas configurações do navegador",
      after.errorText || "(empty)",
    );
    check("page_responsive_after_error", after.pathname === SETTINGS_PATH && after.enableDisabled === false);
    check("no_page_errors", evidence.pageErrors === 0, `count=${evidence.pageErrors}`);

    // Measure the underlying browser rejection directly (AbortError in
    // headless Chromium without a push sender — never a delivery claim).
    const publicKey = await page.evaluate(() => document.getElementById("push-vapid-key")?.value || "");
    evidence.subscribeErrorName = await page.evaluate(MEASURE_SUBSCRIBE, publicKey).catch(() => "evaluate_failed");
    check("subscribe_abort_error_measured", evidence.subscribeErrorName === "AbortError", String(evidence.subscribeErrorName));

    return finish(evidence.failures.length === 0 ? 0 : 1);
  } catch (error) {
    evidence.failures.push(`probe_error: ${(error && error.name) || "Error"}`);
    return finish(1);
  } finally {
    if (browser) await browser.close().catch(() => {});
  }
}

main().catch(() => {
  evidence.failures.push("probe_error: Error");
  finish(1);
});
