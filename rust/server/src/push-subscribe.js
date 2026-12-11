"use strict";

// Web Push opt-in for the SSR notification settings page, mirroring the TS
// flow (`lib/notifications/browser.ts` + the settings page):
//   - support checks (Notification / serviceWorker / PushManager);
//   - a missing/blank VAPID public key fails with web_push_not_configured
//     before any subscribe attempt;
//   - permission "denied" fails with permission_not_granted; a fresh
//     subscribe() rejection (the user dismissing the prompt, or a headless
//     browser without a push sender aborting) maps to the same reason,
//     exactly like TS `saveSubscription`;
//   - an existing subscription created with a different applicationServerKey
//     is dropped and re-subscribed; when the browser does not expose the
//     key (Samsung Internet returns null) the existing subscription is
//     kept and reused without a new prompt;
//   - the subscription is saved with POST /api/notifications/tokens
//     { subscription, context } (`detectRuntimeContext` replicated below),
//     and the returned device id is kept for the test button, which
//     re-saves with prompt:false and then POSTs /api/notifications/test
//     { deviceId } — the same shapes as the TS page.
// Localized copy never lives in this file: every user-visible string is
// read from the data-* attributes the SSR page renders on #push-settings
// (the import-upload.js pattern). The pure helpers take an explicit env
// so node --test can drive them with Notification/PushManager/fetch mocks.

function urlBase64ToUint8Array(value) {
  const padding = "=".repeat((4 - (value.length % 4)) % 4);
  const base64 = (value + padding).replace(/-/g, "+").replace(/_/g, "/");
  const rawData = atob(base64);
  const outputArray = new Uint8Array(rawData.length);
  for (let i = 0; i < rawData.length; i += 1) {
    outputArray[i] = rawData.charCodeAt(i);
  }
  return outputArray;
}

function defaultEnv() {
  const g = typeof globalThis !== "undefined" ? globalThis : {};
  return {
    window: g.window,
    navigator: g.navigator,
    document: g.document,
    fetch: g.fetch,
    Notification: g.Notification,
    setTimeout: g.setTimeout,
    clearTimeout: g.clearTimeout,
  };
}

function notificationCtor(env) {
  return env.Notification || (env.window && env.window.Notification) || null;
}

function detectRuntimeContext(env) {
  const win = env && env.window;
  if (!win) return "web";
  try {
    const doc = env.document;
    if (doc && typeof doc.referrer === "string" && doc.referrer.startsWith("android-app://")) {
      return "twa";
    }
    const mql = (q) => typeof win.matchMedia === "function" && win.matchMedia(q).matches;
    const nav = env.navigator || win.navigator;
    if (
      mql("(display-mode: standalone)") ||
      mql("(display-mode: fullscreen)") ||
      mql("(display-mode: minimal-ui)") ||
      (nav && nav.standalone === true)
    ) {
      return "standalone";
    }
  } catch {
    /* ignore — TS returns 'web' on any detection failure */
  }
  return "web";
}

async function registerServiceWorker(env) {
  const nav = env.navigator;
  if (!nav || !("serviceWorker" in nav)) return null;
  try {
    return await nav.serviceWorker.register("/service-worker.js", { scope: "/" });
  } catch {
    return null;
  }
}

async function waitForActiveWorker(env, registration) {
  if (registration && registration.active) return registration;
  const setT = env.setTimeout || setTimeout;
  const clearT = env.clearTimeout || clearTimeout;
  let timeout;
  try {
    return await Promise.race([
      env.navigator.serviceWorker.ready,
      new Promise((resolve) => { timeout = setT(() => resolve(null), 10_000); }),
    ]);
  } finally {
    clearT(timeout);
  }
}

async function getPushEnabledState(env) {
  env = env || defaultEnv();
  if (!env.window) return "default";
  if (!("Notification" in env.window)) return "unsupported";
  const nav = env.navigator;
  if (!nav || !("serviceWorker" in nav) || !("PushManager" in env.window)) return "unsupported";

  const Ctor = notificationCtor(env);
  try {
    if (Ctor && Ctor.permission === "denied") return "denied";
    const registration = await nav.serviceWorker.getRegistration("/");
    if (registration && registration.active && (await registration.pushManager.getSubscription())) {
      return "enabled";
    }
  } catch {
    /* fall through to the permission-based answer, like TS */
  }

  const perm = Ctor ? Ctor.permission : "default";
  if (perm === "granted") return "granted-no-sub";
  if (perm === "denied") return "denied";
  return "default";
}

async function saveSubscription(env, registration, publicKey, prompt) {
  const expectedKey = urlBase64ToUint8Array(publicKey);

  let existing = await registration.pushManager.getSubscription();

  // Only treat an exposed applicationServerKey as a mismatch: browsers
  // that hide it (Samsung Internet) keep their working subscription.
  if (existing) {
    const existingKey = existing.options && existing.options.applicationServerKey;
    if (existingKey instanceof ArrayBuffer) {
      const bytes = new Uint8Array(existingKey);
      const matches =
        bytes.byteLength === expectedKey.byteLength &&
        bytes.every((byte, i) => byte === expectedKey[i]);
      if (!matches) {
        try { await existing.unsubscribe(); } catch { /* ignore */ }
        existing = null;
      }
    }
  }

  let subscription = existing;
  if (!subscription) {
    const Ctor = notificationCtor(env);
    if (!prompt && (!Ctor || Ctor.permission !== "granted")) {
      return { success: false, reason: "permission_not_granted" };
    }
    try {
      subscription = await registration.pushManager.subscribe({
        userVisibleOnly: true,
        applicationServerKey: expectedKey,
      });
    } catch {
      return { success: false, reason: "permission_not_granted" };
    }
  }

  const res = await env.fetch("/api/notifications/tokens", {
    method: "POST",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ subscription: subscription.toJSON(), context: detectRuntimeContext(env) }),
  });

  const result = await res.json().catch(() => null);
  if (!res.ok || !result || !result.data || typeof result.data.id !== "string") {
    return { success: false, reason: "subscription_save_failed" };
  }
  return { success: true, id: result.data.id };
}

async function requestAndSavePushToken(env, publicKey, { prompt = true } = {}) {
  env = env || defaultEnv();
  if (!env.window) return { success: false, reason: "not_in_browser" };
  if (!("Notification" in env.window)) return { success: false, reason: "notifications_unsupported" };
  const nav = env.navigator;
  if (!nav || !("serviceWorker" in nav) || !("PushManager" in env.window)) {
    return { success: false, reason: "push_unsupported" };
  }

  const key = typeof publicKey === "string" ? publicKey.trim() : "";
  if (!key) return { success: false, reason: "web_push_not_configured" };

  const Ctor = notificationCtor(env);
  if (Ctor && Ctor.permission === "denied") {
    return { success: false, reason: "permission_not_granted" };
  }

  try {
    const registration = await registerServiceWorker(env);
    if (!registration) return { success: false, reason: "subscription_save_failed" };
    const active = await waitForActiveWorker(env, registration);
    if (!active) return { success: false, reason: "subscription_save_failed" };
    return await saveSubscription(env, active, key, prompt);
  } catch {
    return { success: false, reason: "subscription_save_failed" };
  }
}

async function sendTestNotification(env, publicKey) {
  env = env || defaultEnv();
  try {
    const device = await requestAndSavePushToken(env, publicKey, { prompt: false });
    if (!device.success) return { ok: false, kind: "failed", reason: device.reason };

    const res = await env.fetch("/api/notifications/test", {
      method: "POST",
      credentials: "same-origin",
      cache: "no-store",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ deviceId: device.id }),
    });
    const json = await res.json().catch(() => null);
    if (res.ok && json && json.success) return { ok: true, kind: "sent", id: device.id };
    if (json && json.error === "no_active_subscriptions") {
      return { ok: false, kind: "no_active_subscriptions", id: device.id };
    }
    if (res.status === 429) return { ok: false, kind: "rate_limited", id: device.id };
    return { ok: false, kind: "failed", id: device.id };
  } catch {
    return { ok: false, kind: "failed" };
  }
}

// TS settings page `errorKeyMap` over the SSR data-* copy.
function messageForReason(reason, texts) {
  switch (reason) {
    case "notifications_unsupported":
      return texts.errorUnsupported;
    case "push_unsupported":
      return texts.errorPushUnsupported;
    case "permission_not_granted":
    case "permission_denied":
      return texts.errorDenied;
    case "web_push_not_configured":
      return texts.errorNotConfigured;
    case "subscription_save_failed":
    case "token_save_failed":
      return texts.errorSaveFailed;
    default:
      return texts.errorUnknown;
  }
}

if (typeof module !== "undefined") {
  module.exports = {
    urlBase64ToUint8Array,
    detectRuntimeContext,
    registerServiceWorker,
    waitForActiveWorker,
    getPushEnabledState,
    saveSubscription,
    requestAndSavePushToken,
    sendTestNotification,
    messageForReason,
  };
}

if (typeof document !== "undefined") {
  const root = document.getElementById("push-settings");
  const keyInput = document.getElementById("push-vapid-key");
  const deviceIdInput = document.getElementById("push-device-id");
  const titleEl = document.getElementById("push-status-title");
  const descEl = document.getElementById("push-status-desc");
  const enableBtn = document.getElementById("push-enable");
  const testBtn = document.getElementById("push-test");
  const errorEl = document.getElementById("push-error");
  const testStatusEl = document.getElementById("push-test-status");
  const deniedHintEl = document.getElementById("push-denied-hint");

  if (root && keyInput && titleEl && descEl && enableBtn && testBtn && errorEl && testStatusEl) {
    // Status copy rides on #push-settings and the error/test copy on the
    // hidden #push-messages span (the SSR element attribute budget splits
    // the two groups); merge both datasets into one message table.
    const messagesEl = document.getElementById("push-messages");
    const d = Object.assign({}, root.dataset, messagesEl ? messagesEl.dataset : {});
    const msg = {
      enabled: d.enabled, enabledDesc: d.enabledDesc,
      blocked: d.blocked, blockedDesc: d.blockedDesc,
      needsSync: d.needsSync, needsSyncDesc: d.needsSyncDesc,
      unsupported: d.unsupported, unsupportedDesc: d.unsupportedDesc,
      disabled: d.disabled, disabledDesc: d.disabledDesc,
      notConfigured: d.notConfigured, notConfiguredDesc: d.notConfiguredDesc,
      errorUnsupported: d.errorUnsupported, errorPushUnsupported: d.errorPushUnsupported,
      errorDenied: d.errorDenied, errorNotConfigured: d.errorNotConfigured,
      errorSaveFailed: d.errorSaveFailed, errorUnknown: d.errorUnknown,
      testSent: d.testSent, testFailed: d.testFailed,
      testRateLimited: d.testRateLimited, testNoSubs: d.testNoSubs,
      enabling: d.enabling, sendingTest: d.sendingTest,
      enablePush: d.enablePush, resync: d.resync,
      // The test button's own SSR label is the localized "send test" copy.
      sendTest: testBtn.textContent,
    };
    const env = defaultEnv();
    const publicKey = () => (keyInput.value || "").trim();
    const configured = () => publicKey().length > 0;

    // TS keeps the returned device id for the test flow (sendTest re-saves
    // with prompt:false, then posts the test with that id); here the id is
    // kept in the hidden #push-device-id input and only ever reaches this
    // page's own /api/notifications/test call.
    const storeDeviceId = (id) => {
      if (deviceIdInput) deviceIdInput.value = id;
    };

    function applyState(state) {
      if (!configured()) {
        titleEl.textContent = msg.notConfigured;
        descEl.textContent = msg.notConfiguredDesc;
        enableBtn.hidden = false;
        enableBtn.disabled = true;
        enableBtn.textContent = msg.enablePush;
        testBtn.hidden = true;
        if (deniedHintEl) deniedHintEl.hidden = true;
        return;
      }
      enableBtn.disabled = false;
      if (deniedHintEl) deniedHintEl.hidden = true;
      if (state === "enabled") {
        titleEl.textContent = msg.enabled;
        descEl.textContent = msg.enabledDesc;
        enableBtn.hidden = false;
        enableBtn.textContent = msg.resync;
        testBtn.hidden = false;
      } else if (state === "denied") {
        titleEl.textContent = msg.blocked;
        descEl.textContent = msg.blockedDesc;
        enableBtn.hidden = true;
        testBtn.hidden = true;
        if (deniedHintEl) deniedHintEl.hidden = false;
      } else if (state === "granted-no-sub") {
        titleEl.textContent = msg.needsSync;
        descEl.textContent = msg.needsSyncDesc;
        enableBtn.hidden = false;
        enableBtn.textContent = msg.resync;
        testBtn.hidden = true;
      } else if (state === "unsupported") {
        titleEl.textContent = msg.unsupported;
        descEl.textContent = msg.unsupportedDesc;
        enableBtn.hidden = true;
        testBtn.hidden = true;
      } else {
        titleEl.textContent = msg.disabled;
        descEl.textContent = msg.disabledDesc;
        enableBtn.hidden = false;
        enableBtn.textContent = msg.enablePush;
        testBtn.hidden = true;
      }
    }

    async function refresh() {
      const state = await getPushEnabledState(env);
      applyState(state);
      return state;
    }

    enableBtn.addEventListener("click", async () => {
      if (enableBtn.disabled || testBtn.disabled) return;
      enableBtn.disabled = true;
      testBtn.disabled = true;
      enableBtn.textContent = msg.enabling;
      errorEl.textContent = "";
      try {
        const result = await requestAndSavePushToken(env, publicKey(), { prompt: true });
        if (!result.success) {
          errorEl.textContent = messageForReason(result.reason, msg);
        } else {
          storeDeviceId(result.id);
          testStatusEl.textContent = "";
        }
      } catch {
        errorEl.textContent = msg.errorUnknown;
      } finally {
        enableBtn.disabled = !configured();
        testBtn.disabled = false;
        await refresh();
      }
    });

    testBtn.addEventListener("click", async () => {
      if (testBtn.disabled || enableBtn.disabled) return;
      testBtn.disabled = true;
      enableBtn.disabled = true;
      testBtn.textContent = msg.sendingTest;
      testStatusEl.textContent = "";
      try {
        const result = await sendTestNotification(env, publicKey());
        if (result.id) storeDeviceId(result.id);
        if (result.ok) {
          testStatusEl.textContent = msg.testSent;
        } else if (result.kind === "no_active_subscriptions") {
          testStatusEl.textContent = msg.testNoSubs;
        } else if (result.kind === "rate_limited") {
          testStatusEl.textContent = msg.testRateLimited;
        } else if (result.reason) {
          testStatusEl.textContent = messageForReason(result.reason, msg);
        } else {
          testStatusEl.textContent = msg.testFailed;
        }
      } catch {
        testStatusEl.textContent = msg.testFailed;
      } finally {
        testBtn.textContent = msg.sendTest;
        testBtn.disabled = false;
        enableBtn.disabled = !configured();
        await refresh();
      }
    });

    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "visible") void refresh();
    });
    void refresh();
  }
}
