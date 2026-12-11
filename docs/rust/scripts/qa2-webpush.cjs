// QA2 homologation probe: REAL Web Push delivery end to end.
// Synthetic account -> in-browser login -> service worker -> pushManager
// subscription with the QA2 VAPID public key -> POST token -> authenticated
// test send -> client receipt. Output is sanitized JSON only: statuses,
// booleans and the push-service HOST. Never the email, password, cookie,
// subscription endpoint, subscription keys, VAPID key, or token/device id.
//
// Flow map (measured in rust-web @4c84363; QA2 snapshot 291c788):
//   TS reference UI:
//     app/(dashboard)/settings/notifications/page.tsx:87-105 enable()
//       -> lib/notifications/browser.ts:75-103 requestAndSavePushToken()
//     lib/notifications/browser.ts:84    NEXT_PUBLIC_WEB_PUSH_VAPID_PUBLIC_KEY
//     lib/notifications/browser.ts:42-49 registerSolaraServiceWorker()
//     lib/notifications/browser.ts:154-157 pushManager.subscribe(
//         { userVisibleOnly: true, applicationServerKey })
//     lib/notifications/browser.ts:165-176 POST /api/notifications/tokens
//         { subscription, context } -> { success, data: { id, ... } }
//     page.tsx:107-148 sendTest(): re-save (prompt:false), then
//         POST /api/notifications/test { deviceId: <id returned above> }
//   Rust QA2 reality (the gap this script works around IN THE PAGE):
//     rust/ui/src/lib.rs:176             every page loads /pwa-register.js
//     rust/server/src/shell_http.rs:750-754  that script ONLY registers the
//         service worker; there is no subscribe call and no permission UI
//     rust/ui/src/pages_social.rs:1287-1308  settings page is static copy
//         ("Push desativado") -- no button ever calls subscribe()
//     rust/server/src/shell_http.rs:194-249  embedded SW push handler:
//         postMessage {type:'solara-push', notificationId} to open clients,
//         then registration.showNotification(title, options)
//     rust/server/src/push_tokens_http.rs:51-62 routes
//     rust/server/src/push_tokens_http.rs:182-233 register_web -> 201/200
//         { success, data: { id, lastSeenAt } }   (id == deviceId for test)
//     rust/server/src/push_tokens_http.rs:374-533 test_send { deviceId },
//         rate limit 5/10min per system (:154-179), 409 no_active_subscriptions,
//         200 { success: sent>0, data: { tokens, sent, failed, devices[] } }
//         with devices[] = { endpointHost, platform, success, errorCode }.
//   Because the Rust UI never subscribes on its own, this script performs
//   the browser.ts steps (register SW, subscribe, POST token) via
//   page.evaluate -- same request shapes, proven against the real browser.
//
// The VAPID public key is NOT exposed by any Rust QA2 page/route, so the
// operator must supply the public half of the QA2 pair:
//   QA2_VAPID_PUBLIC_KEY=<NEXT_PUBLIC_WEB_PUSH_VAPID_PUBLIC_KEY value>
// (public key only; never paste the private key into this script or env.)
//
// Usage:
//   node docs/rust/scripts/qa2-webpush.cjs --dry-run
//   QA2_VAPID_PUBLIC_KEY=... node docs/rust/scripts/qa2-webpush.cjs
//   reuse an existing synthetic account (registers none):
//   QA2_EMAIL=... QA2_PASSWORD=... QA2_VAPID_PUBLIC_KEY=... \
//     node docs/rust/scripts/qa2-webpush.cjs
//   real desktop Chrome instead of bundled Chromium:
//   QA2_BROWSER_EXECUTABLE="C:\Program Files\Google\Chrome\Application\chrome.exe" \
//   QA2_WEBPUSH_HEADED=1 QA2_VAPID_PUBLIC_KEY=... \
//     node docs/rust/scripts/qa2-webpush.cjs
//   Android AVD Chrome over CDP (manual steps on the AVD owner side):
//     1. start the AVD, open Chrome in it, open the QA2 origin once;
//     2. adb forward tcp:9222 localabstract:chrome_devtools_remote
//        (exact socket name depends on the Chrome build; verify with
//         curl http://127.0.0.1:9222/json/version inside the forward);
//        if Chrome shows a notification prompt in the AVD, tap Allow --
//        a failed CDP permission grant must not block the manual grant;
//     3. QA2_CDP_ENDPOINT=http://127.0.0.1:9222 QA2_VAPID_PUBLIC_KEY=... \
//          node docs/rust/scripts/qa2-webpush.cjs
//
// Known limits (expected, reported as blocked -- never retried blindly):
//  - Playwright's bundled Chromium has no Google push sender; subscribe()
//    commonly rejects there (AbortError/NotAllowedError/...). Real Chrome
//    or the AVD's Chrome is the delivery-capable path.
//  - Headless contexts may accept the push at the provider but never
//    surface an OS banner. Receipt is therefore judged by ANY of: the
//    SW->page 'solara-push' message, registration.getNotifications(), or
//    a push event observed inside the service worker. Server-side
//    sent>=1 alone is NOT a pass.
//  - Registration quota is shared (5/hour/IP): at most one account per
//    run, and a 429 stops the run with no retry (exit 2).
// Exit codes: 0 pass | 1 fail | 2 blocked (missing key / quota / browser
// cannot subscribe). Disposable browser profile under os.tmpdir(), removed
// in finally; tokens are revoked (DELETE) and the subscription dropped.
const assert = require("node:assert/strict");
const { randomUUID } = require("node:crypto");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const QA2_ORIGIN = "https://solara-rust-db-qa2.vercel.app";
const LOCAL_ORIGIN = "http://127.0.0.1:39180";
const argv = process.argv.slice(2).filter((a) => !a.startsWith("--"));
const DRY_RUN = process.argv.includes("--dry-run");
const ORIGIN = (argv[0] || process.env.QA2_ORIGIN || QA2_ORIGIN).replace(/\/+$/, "");
assert.ok(
  [QA2_ORIGIN, LOCAL_ORIGIN].includes(ORIGIN),
  "refusing non-QA origin",
);

const evidence = {
  origin: ORIGIN,
  mode: DRY_RUN ? "dry-run" : "live",
  browser: { kind: null, headed: null, profile: "disposable-tmp" },
  checks: {},
  subscription: {},
  testSend: {},
  receipt: { swPushEvent: false, pageMessage: false, shownNotification: false, withinMs: null },
  failures: [],
};
const check = (name, ok, detail) => {
  evidence.checks[name] = ok ? "pass" : "FAIL";
  if (!ok) evidence.failures.push(detail ? `${name}: ${detail}` : name);
};
const fail = (code) => {
  console.log(JSON.stringify(evidence, null, 2));
  process.exitCode = code;
};

function loadPlaywright() {
  const candidates = [
    "../../../rust/target/browser-qa/node_modules/playwright",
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

function vapidKeyProblem(publicKey) {
  if (!publicKey) return "missing QA2_VAPID_PUBLIC_KEY (public key of the QA2 pair)";
  const bytes = Buffer.from(publicKey.replace(/-/g, "+").replace(/_/g, "/"), "base64");
  if (bytes.length !== 65 || bytes[0] !== 0x04) {
    return "QA2_VAPID_PUBLIC_KEY is not a 65-byte uncompressed P-256 point";
  }
  return null;
}

// In-page subscribe flow, mirroring lib/notifications/browser.ts
// (register the SW, wait for active, subscribe, POST the token).
// Returns a whitelisted summary to Node; `deviceId`/`endpoint` ride back
// in memory ONLY so the authenticated test call and the DELETE cleanup can
// use them -- they are stripped before anything is printed.
const SUBSCRIBE_IN_PAGE = async (publicKey) => {
  const out = {
    ok: false,
    stage: null,
    support: {
      notification: "Notification" in window,
      serviceWorker: "serviceWorker" in navigator,
      pushManager: "PushManager" in window,
    },
    permission: typeof Notification !== "undefined" ? Notification.permission : "unsupported",
    errorName: null,
    endpointHost: null,
    keysPresent: false,
    tokenStatus: null,
    deviceIdPresent: false,
    deviceId: null,
    endpoint: null,
  };
  if (!out.support.notification || !out.support.serviceWorker || !out.support.pushManager) {
    out.stage = "unsupported";
    return out;
  }
  if (Notification.permission === "denied") {
    out.stage = "permission_denied_before_subscribe";
    return out;
  }
  const permission = await Notification.requestPermission().catch(() => "error");
  out.permission = permission;
  if (permission !== "granted") {
    out.stage = "permission_not_granted";
    return out;
  }
  const registration = await navigator.serviceWorker
    .register("/service-worker.js", { scope: "/" })
    .catch(() => null);
  if (!registration) {
    out.stage = "sw_register_failed";
    return out;
  }
  const active = registration.active
    ? registration
    : await Promise.race([
        navigator.serviceWorker.ready,
        new Promise((resolve) => setTimeout(() => resolve(null), 10000)),
      ]);
  if (!active) {
    out.stage = "sw_not_active";
    return out;
  }
  const toBytes = (value) => {
    const padding = "=".repeat((4 - (value.length % 4)) % 4);
    const raw = atob(value.replace(/-/g, "+").replace(/_/g, "/") + padding);
    const bytes = new Uint8Array(raw.length);
    for (let i = 0; i < raw.length; i += 1) bytes[i] = raw.charCodeAt(i);
    return bytes;
  };
  const expectedKey = toBytes(publicKey);
  let existing = await active.pushManager.getSubscription().catch(() => null);
  if (existing) {
    const existingKey = existing.options && existing.options.applicationServerKey;
    if (existingKey instanceof ArrayBuffer) {
      const mine = new Uint8Array(existingKey);
      const matches = mine.length === expectedKey.length
        && mine.every((byte, i) => byte === expectedKey[i]);
      if (!matches) {
        await existing.unsubscribe().catch(() => {});
        existing = null;
      }
    }
  }
  let subscription = existing;
  if (!subscription) {
    try {
      subscription = await active.pushManager.subscribe({
        userVisibleOnly: true,
        applicationServerKey: expectedKey,
      });
    } catch (error) {
      out.stage = "subscribe_failed";
      out.errorName = (error && error.name) || "Error";
      return out;
    }
  }
  const json = subscription.toJSON();
  out.endpointHost = (() => {
    try { return new URL(json.endpoint).host; } catch { return "unknown"; }
  })();
  out.keysPresent = Boolean(json.keys && json.keys.p256dh && json.keys.auth);
  const res = await fetch("/api/notifications/tokens", {
    method: "POST",
    credentials: "same-origin",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ subscription: json, context: "web" }),
  }).catch(() => null);
  if (!res) {
    out.stage = "token_post_failed";
    return out;
  }
  out.tokenStatus = res.status;
  const body = await res.json().catch(() => null);
  out.deviceIdPresent = Boolean(body && body.data && typeof body.data.id === "string");
  if (!res.ok || !out.deviceIdPresent) {
    out.stage = "token_post_rejected";
    return out;
  }
  out.ok = true;
  out.deviceId = body.data.id;
  out.endpoint = json.endpoint;
  return out;
};

async function registerSyntheticAccount(ORIGIN) {
  const credentials = {
    name: "Synthetic QA2 webpush probe",
    email: `${randomUUID()}@example.invalid`,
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

async function main() {
  if (DRY_RUN) {
    evidence.plan = [
      "validate QA2_VAPID_PUBLIC_KEY (65-byte P-256 point, public half only)",
      "register at most one synthetic account (reuse when QA2_EMAIL/QA2_PASSWORD set); 429 stops, no retry",
      "launch Chromium/Chrome with a disposable tmp profile (or attach over QA2_CDP_ENDPOINT), Android-emulated context, notifications permission granted",
      "in-page login POST /api/auth/login (expect 204)",
      "register /service-worker.js, pushManager.subscribe({userVisibleOnly:true, applicationServerKey})",
      "POST /api/notifications/tokens {subscription, context:'web'} -> deviceId (kept in memory only)",
      "install receipt listeners (page message + service-worker push event)",
      "POST /api/notifications/test {deviceId} (authenticated, in-page)",
      "await receipt: solara-push page message and/or getNotifications() and/or SW push event",
      "DELETE /api/notifications/tokens {endpoint}, unsubscribe, close, remove tmp profile",
    ];
    evidence.checks.dry_run = "pass";
    console.log(JSON.stringify(evidence, null, 2));
    return;
  }

  const publicKey = (process.env.QA2_VAPID_PUBLIC_KEY || "").trim();
  const keyProblem = vapidKeyProblem(publicKey);
  evidence.subscription.vapidPublicKeyPresent = Boolean(publicKey);
  evidence.subscription.vapidPublicKeyValid = !keyProblem;
  if (keyProblem) {
    evidence.blocked = keyProblem;
    check("vapid_public_key", false, "blocked: supply QA2_VAPID_PUBLIC_KEY");
    return fail(2);
  }

  const reuse = Boolean(process.env.QA2_EMAIL && process.env.QA2_PASSWORD);
  let email = process.env.QA2_EMAIL || "";
  let password = process.env.QA2_PASSWORD || "";
  if (!reuse) {
    const reg = await registerSyntheticAccount(ORIGIN);
    check("register_201", reg.status === 201, `status=${reg.status}`);
    if (reg.status === 429) {
      evidence.blocked = "registration quota (429) exhausted; not retried";
      return fail(2);
    }
    if (reg.status !== 201) {
      evidence.blocked = `registration refused with status=${reg.status}; not retried`;
      return fail(2);
    }
    email = reg.credentials.email;
    password = reg.credentials.password;
  } else {
    evidence.checks.register_reused_existing_account = "pass";
  }

  const playwright = loadPlaywright();
  if (!playwright) {
    evidence.blocked = "playwright not loadable (expected rust/target/browser-qa/node_modules/playwright)";
    return fail(2);
  }
  const { chromium } = playwright;

  const cdpEndpoint = process.env.QA2_CDP_ENDPOINT || "";
  const executablePath = process.env.QA2_BROWSER_EXECUTABLE || "";
  const headed = process.env.QA2_WEBPUSH_HEADED === "1" || Boolean(cdpEndpoint);
  let browser = null;
  let context = null;
  let page = null;
  let ownsBrowser = false;
  let ownsPage = false;
  let profileDir = null;
  let internal = null; // { deviceId, endpoint } -- memory only, never printed

  const cleanup = async () => {
    try {
      if (page && internal && internal.endpoint) {
        await page.evaluate(async (endpoint) => {
          await fetch("/api/notifications/tokens", {
            method: "DELETE",
            credentials: "same-origin",
            headers: { "content-type": "application/json" },
            body: JSON.stringify({ endpoint }),
          }).catch(() => {});
          const reg = await navigator.serviceWorker.getRegistration("/").catch(() => null);
          const sub = reg ? await reg.pushManager.getSubscription().catch(() => null) : null;
          if (sub) await sub.unsubscribe().catch(() => {});
        }, internal.endpoint).catch(() => {});
      }
    } catch { /* best effort */ }
    try {
      if (ownsPage && page) await page.close().catch(() => {});
    } catch { /* ignore */ }
    try {
      if (context && ownsBrowser) await context.close().catch(() => {});
    } catch { /* ignore */ }
    try {
      if (browser && ownsBrowser) await browser.close().catch(() => {});
      else if (browser) await browser.close().catch(() => {}); // CDP: disconnect only; AVD Chrome keeps running
    } catch { /* ignore */ }
    if (profileDir) {
      for (let attempt = 0; attempt < 5; attempt += 1) {
        try {
          fs.rmSync(profileDir, { recursive: true, force: true });
          break;
        } catch {
          await new Promise((resolve) => setTimeout(resolve, 300));
        }
      }
    }
  };

  try {
    if (cdpEndpoint) {
      evidence.browser.kind = "chrome-over-cdp (e.g. AVD Chrome)";
      browser = await chromium.connectOverCDP(cdpEndpoint).catch(() => null);
      if (!browser) {
        evidence.blocked = "could not attach over QA2_CDP_ENDPOINT";
        return fail(2);
      }
      context = browser.contexts()[0] || (await browser.newContext());
      page = context.pages()[0] || (await context.newPage());
      ownsPage = context.pages().length === 0;
      evidence.browser.headed = true;
    } else {
      evidence.browser.kind = executablePath ? "chrome-executable" : "playwright-chromium";
      evidence.browser.headed = headed;
      profileDir = fs.mkdtempSync(path.join(os.tmpdir(), "solara-qa2-webpush-"));
      context = await chromium.launchPersistentContext(profileDir, {
        ...(executablePath ? { executablePath } : {}),
        headless: !headed,
        viewport: { width: 390, height: 844 },
        isMobile: true,
        hasTouch: true,
        userAgent:
          "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 " +
          "(KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36",
        serviceWorkers: "allow",
      }).catch(() => null);
      if (!context) {
        evidence.blocked = "browser launch failed (disposable profile could not start)";
        return fail(2);
      }
      ownsBrowser = true;
      page = context.pages()[0] || (await context.newPage());
      ownsPage = true;
    }

    await context.grantPermissions(["notifications"], { origin: ORIGIN }).catch(() => {});
    evidence.checks.notifications_permission_granted = "pass";

    await page.goto(`${ORIGIN}/`, { waitUntil: "domcontentloaded", timeout: 60000 });
    const loginStatus = await page.evaluate(async ({ email: e, password: p }) => {
      const res = await fetch("/api/auth/login", {
        method: "POST",
        credentials: "same-origin",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ email: e, password: p }),
      }).catch(() => null);
      return res ? res.status : 0;
    }, { email, password });
    check("login_204", loginStatus === 204, `status=${loginStatus}`);
    if (loginStatus !== 204) {
      evidence.blocked = "in-page login failed; subscription would be anonymous";
      return fail(2);
    }

    await page.evaluate(() => {
      window.__qa2PushMessages = [];
      window.addEventListener("message", (event) => {
        try {
          if (event && event.data && event.data.type === "solara-push") {
            window.__qa2PushMessages.push({
              hasNotificationId: typeof event.data.notificationId === "string",
            });
          }
        } catch { /* ignore */ }
      });
    });

    const startedAt = Date.now();
    const sub = await page.evaluate(SUBSCRIBE_IN_PAGE, publicKey).catch(() => null);
    if (!sub) {
      evidence.blocked = "subscribe evaluation failed (page/target closed?)";
      return fail(2);
    }
    evidence.subscription = {
      ok: sub.ok,
      stage: sub.stage,
      support: sub.support,
      permission: sub.permission,
      errorName: sub.errorName,
      endpointHost: sub.endpointHost,
      keysPresent: sub.keysPresent,
      tokenStatus: sub.tokenStatus,
      deviceIdPresent: sub.deviceIdPresent,
    };
    internal = { deviceId: sub.deviceId, endpoint: sub.endpoint };
    check("push_subscription_created", sub.ok === true,
      `stage=${sub.stage || "ok"}${sub.errorName ? ` error=${sub.errorName}` : ""}`);
    if (!sub.ok) {
      evidence.blocked =
        "browser could not create a push subscription (see stage/errorName); " +
        "bundled Chromium headless commonly lacks a push sender -- use real Chrome or AVD Chrome";
      return fail(2);
    }
    check("token_registered_200_201", sub.tokenStatus === 200 || sub.tokenStatus === 201,
      `status=${sub.tokenStatus}`);

    // Hook the service worker's push event (the stock handler still runs).
    let swWorker = null;
    try {
      swWorker = page.workers().find((w) => w.url().includes("service-worker.js")) || null;
      if (swWorker) {
        await swWorker.evaluate(() => {
          globalThis.__qa2PushSeen = [];
          self.addEventListener("push", () => {
            globalThis.__qa2PushSeen.push(Date.now());
          });
        }).catch(() => {});
      }
    } catch { /* receipt via page/getNotifications still available */ }

    const testResult = await page.evaluate(async (deviceId) => {
      const res = await fetch("/api/notifications/test", {
        method: "POST",
        credentials: "same-origin",
        cache: "no-store",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ deviceId }),
      }).catch(() => null);
      if (!res) return { status: 0, body: null };
      const body = await res.json().catch(() => null);
      return { status: res.status, body };
    }, internal.deviceId);
    const devices = testResult.body && testResult.body.data && Array.isArray(testResult.body.data.devices)
      ? testResult.body.data.devices.map((d) => ({
          endpointHost: typeof d.endpointHost === "string" ? d.endpointHost : "unknown",
          platform: typeof d.platform === "string" ? d.platform : "unknown",
          success: d.success === true,
          errorCode: typeof d.errorCode === "string" ? d.errorCode : null,
        }))
      : [];
    evidence.testSend = {
      status: testResult.status,
      success: Boolean(testResult.body && testResult.body.success),
      error: testResult.body && typeof testResult.body.error === "string"
        ? testResult.body.error
        : null,
      tokens: testResult.body && testResult.body.data ? testResult.body.data.tokens ?? null : null,
      sent: testResult.body && testResult.body.data ? testResult.body.data.sent ?? null : null,
      failed: testResult.body && testResult.body.data ? testResult.body.data.failed ?? null : null,
      devices,
    };
    if (testResult.status === 429) {
      evidence.blocked = "test-send rate limit (429, 5/10min per system); not retried";
      return fail(2);
    }
    check("test_send_200", testResult.status === 200, `status=${testResult.status}`);
    check("provider_accepted", evidence.testSend.sent >= 1,
      `sent=${evidence.testSend.sent} failed=${evidence.testSend.failed}` +
      (devices[0] && devices[0].errorCode ? ` errorCode=${devices[0].errorCode}` : ""));
    if (evidence.testSend.sent < 1) return fail(1);

    // Client receipt: page message, shown notification, or SW push event.
    const timeoutMs = Number(process.env.QA2_WEBPUSH_RECEIPT_TIMEOUT_MS || 30000);
    const deadline = Date.now() + timeoutMs;
    let receiptWaitMs = null;
    while (Date.now() < deadline) {
      const probe = await page.evaluate(async () => {
        const messages = Array.isArray(window.__qa2PushMessages)
          ? window.__qa2PushMessages.length
          : 0;
        let shown = 0;
        try {
          const reg = await navigator.serviceWorker.getRegistration("/");
          if (reg) shown = (await reg.getNotifications()).length;
        } catch { /* ignore */ }
        return { messages, shown };
      }).catch(() => ({ messages: 0, shown: 0 }));
      let swSeen = 0;
      const worker = swWorker || page.workers().find((w) => w.url().includes("service-worker.js"));
      if (worker) {
        swSeen = await worker.evaluate(() => (globalThis.__qa2PushSeen || []).length).catch(() => 0);
      }
      if (probe.messages > 0 || probe.shown > 0 || swSeen > 0) {
        receiptWaitMs = Date.now() - startedAt;
        evidence.receipt = {
          swPushEvent: swSeen > 0,
          pageMessage: probe.messages > 0,
          shownNotification: probe.shown > 0,
          withinMs: receiptWaitMs,
        };
        break;
      }
      await page.waitForTimeout(500).catch(() => {});
    }
    if (receiptWaitMs === null) {
      check("client_receipt", false,
        `no solara-push message, shown notification, or SW push event within ${timeoutMs}ms`);
      return fail(1);
    }
    check("client_receipt", true, `withinMs=${receiptWaitMs}`);
    check("real_delivery_end_to_end", true,
      `provider sent=${evidence.testSend.sent} host=${devices[0] ? devices[0].endpointHost : "unknown"}`);
    return fail(0);
  } catch (error) {
    evidence.failures.push(`probe_error_stage: ${(error && error.name) || "Error"}`);
    return fail(1);
  } finally {
    await cleanup();
  }
}

main().catch(() => {
  evidence.failures.push("probe_error_stage: Error");
  console.log(JSON.stringify(evidence, null, 2));
  process.exitCode = 1;
});
