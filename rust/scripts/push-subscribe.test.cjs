const { test } = require("node:test");
const assert = require("node:assert/strict");
const {
  urlBase64ToUint8Array,
  detectRuntimeContext,
  getPushEnabledState,
  requestAndSavePushToken,
  sendTestNotification,
  messageForReason,
} = require("../server/src/push-subscribe.js");

// base64url of bytes [0, 1, 2, 3] — short stand-in for a VAPID public key.
const KEY = "AAECAw";
const KEY_BYTES = [0, 1, 2, 3];

function fakeSubscription({ applicationServerKey = null, endpoint = "https://push.example/sub" } = {}) {
  return {
    options: { applicationServerKey },
    unsubscribed: false,
    async unsubscribe() { this.unsubscribed = true; return true; },
    toJSON() {
      return { endpoint, keys: { p256dh: "p", auth: "a" } };
    },
  };
}

function fakeEnv({
  permission = "default",
  existing = null,
  subscribeImpl = null,
  registerImpl = null,
  fetchImpl = null,
  getRegistrationImpl = null,
  withNotification = true,
  withPushManager = true,
  withServiceWorker = true,
  referrer = "",
  standalone = false,
} = {}) {
  const calls = { subscribe: [], fetch: [], register: [], unsubscribed: [] };
  const NotificationFake = { permission };
  const registration = {
    active: {},
    pushManager: {
      async getSubscription() { return existing; },
      async subscribe(options) {
        calls.subscribe.push(options);
        if (subscribeImpl) return subscribeImpl(options);
        return fakeSubscription({ applicationServerKey: options.applicationServerKey });
      },
    },
  };
  const serviceWorker = {
    async register(url, options) {
      calls.register.push([url, options]);
      if (registerImpl) return registerImpl(url, options);
      return registration;
    },
    ready: Promise.resolve(registration),
    async getRegistration() {
      if (getRegistrationImpl) return getRegistrationImpl();
      return registration;
    },
  };
  const windowFake = {};
  if (withNotification) windowFake.Notification = NotificationFake;
  if (withPushManager) windowFake.PushManager = function PushManager() {};
  windowFake.matchMedia = (query) => ({ matches: standalone && query === "(display-mode: standalone)" });
  windowFake.navigator = { standalone };

  const fetchFake = async (url, init) => {
    calls.fetch.push([url, init]);
    if (fetchImpl) return fetchImpl(url, init);
    return {
      ok: true,
      status: 201,
      json: async () => ({ success: true, data: { id: "device-1" } }),
    };
  };

  const env = {
    window: windowFake,
    navigator: withServiceWorker ? { serviceWorker } : {},
    document: { referrer },
    fetch: fetchFake,
    Notification: NotificationFake,
    setTimeout,
    clearTimeout,
  };
  return { env, calls, registration, NotificationFake };
}

test("urlBase64ToUint8Array decodes base64url with missing padding", () => {
  assert.deepEqual([...urlBase64ToUint8Array(KEY)], KEY_BYTES);
  assert.deepEqual([...urlBase64ToUint8Array("AAECAw==")], KEY_BYTES);
  assert.deepEqual([...urlBase64ToUint8Array("-_8")], [251, 255]);
});

test("detectRuntimeContext mirrors the TS classification", () => {
  assert.equal(detectRuntimeContext({ window: null }), "web");
  const twa = fakeEnv({ referrer: "android-app://com.solara.plural/" }).env;
  assert.equal(detectRuntimeContext(twa), "twa");
  const standaloneEnv = fakeEnv({ standalone: true }).env;
  assert.equal(detectRuntimeContext(standaloneEnv), "standalone");
  const navStandalone = fakeEnv({}).env;
  navStandalone.navigator.standalone = true;
  assert.equal(detectRuntimeContext(navStandalone), "standalone");
  assert.equal(detectRuntimeContext(fakeEnv({}).env), "web");
});

test("requestAndSavePushToken reports the TS reason ladder before touching subscribe", async () => {
  // not_in_browser
  assert.deepEqual(
    await requestAndSavePushToken({ window: null }, KEY),
    { success: false, reason: "not_in_browser" },
  );

  // notifications_unsupported: no Notification on window
  {
    const { env, calls } = fakeEnv({ withNotification: false });
    assert.deepEqual(await requestAndSavePushToken(env, KEY), {
      success: false,
      reason: "notifications_unsupported",
    });
    assert.equal(calls.subscribe.length, 0);
  }

  // push_unsupported: no PushManager
  {
    const { env, calls } = fakeEnv({ withPushManager: false });
    assert.deepEqual(await requestAndSavePushToken(env, KEY), {
      success: false,
      reason: "push_unsupported",
    });
    assert.equal(calls.subscribe.length, 0);
  }

  // push_unsupported: no serviceWorker
  {
    const { env } = fakeEnv({ withServiceWorker: false });
    assert.deepEqual(await requestAndSavePushToken(env, KEY), {
      success: false,
      reason: "push_unsupported",
    });
  }

  // web_push_not_configured: blank or missing key, subscribe never attempted
  for (const badKey of ["", "   ", null, undefined]) {
    const { env, calls } = fakeEnv({});
    assert.deepEqual(await requestAndSavePushToken(env, badKey), {
      success: false,
      reason: "web_push_not_configured",
    });
    assert.equal(calls.subscribe.length, 0);
    assert.equal(calls.register.length, 0);
  }

  // permission_not_granted: permission already denied
  {
    const { env, calls } = fakeEnv({ permission: "denied" });
    assert.deepEqual(await requestAndSavePushToken(env, KEY), {
      success: false,
      reason: "permission_not_granted",
    });
    assert.equal(calls.subscribe.length, 0);
    assert.equal(calls.register.length, 0);
  }
});

test("fresh subscribe saves the token with userVisibleOnly and detected context", async () => {
  const { env, calls } = fakeEnv({ referrer: "android-app://com.solara.plural/" });
  const result = await requestAndSavePushToken(env, KEY);
  assert.deepEqual(result, { success: true, id: "device-1" });

  assert.deepEqual(calls.register, [["/service-worker.js", { scope: "/" }]]);
  assert.equal(calls.subscribe.length, 1);
  const options = calls.subscribe[0];
  assert.equal(options.userVisibleOnly, true);
  assert.ok(options.applicationServerKey instanceof Uint8Array);
  assert.deepEqual([...options.applicationServerKey], KEY_BYTES);

  assert.equal(calls.fetch.length, 1);
  const [url, init] = calls.fetch[0];
  assert.equal(url, "/api/notifications/tokens");
  assert.equal(init.method, "POST");
  assert.equal(init.credentials, "same-origin");
  assert.equal(init.headers["Content-Type"], "application/json");
  const body = JSON.parse(init.body);
  assert.equal(body.context, "twa");
  assert.equal(body.subscription.endpoint, "https://push.example/sub");
});

test("existing subscription with the same key is reused without subscribe", async () => {
  const existing = fakeSubscription({
    applicationServerKey: new Uint8Array(KEY_BYTES).buffer,
  });
  const { env, calls } = fakeEnv({ existing });
  const result = await requestAndSavePushToken(env, KEY);
  assert.deepEqual(result, { success: true, id: "device-1" });
  assert.equal(calls.subscribe.length, 0);
  assert.equal(existing.unsubscribed, false);
  assert.equal(calls.fetch.length, 1);
});

test("existing subscription with a hidden key (null) is kept, like Samsung Internet", async () => {
  const existing = fakeSubscription({ applicationServerKey: null });
  const { env, calls } = fakeEnv({ existing });
  const result = await requestAndSavePushToken(env, KEY);
  assert.deepEqual(result, { success: true, id: "device-1" });
  assert.equal(calls.subscribe.length, 0);
  assert.equal(existing.unsubscribed, false);
});

test("existing subscription with a different exposed key is dropped and re-subscribed", async () => {
  const existing = fakeSubscription({
    applicationServerKey: new Uint8Array([9, 9, 9]).buffer,
  });
  const { env, calls } = fakeEnv({ existing });
  const result = await requestAndSavePushToken(env, KEY);
  assert.deepEqual(result, { success: true, id: "device-1" });
  assert.equal(existing.unsubscribed, true);
  assert.equal(calls.subscribe.length, 1);
});

test("prompt:false without grant or subscription does not subscribe", async () => {
  const { env, calls } = fakeEnv({ permission: "default" });
  const result = await requestAndSavePushToken(env, KEY, { prompt: false });
  assert.deepEqual(result, { success: false, reason: "permission_not_granted" });
  assert.equal(calls.subscribe.length, 0);
});

test("subscribe rejection (AbortError in headless Chromium) maps to permission_not_granted", async () => {
  const abort = new Error("Registration failed - no sender ID");
  abort.name = "AbortError";
  const { env } = fakeEnv({
    subscribeImpl: async () => { throw abort; },
  });
  const result = await requestAndSavePushToken(env, KEY);
  assert.deepEqual(result, { success: false, reason: "permission_not_granted" });
});

test("token POST without data.id is subscription_save_failed", async () => {
  const { env } = fakeEnv({
    fetchImpl: async () => ({ ok: true, status: 200, json: async () => ({ success: true }) }),
  });
  assert.deepEqual(await requestAndSavePushToken(env, KEY), {
    success: false,
    reason: "subscription_save_failed",
  });

  const rejecting = fakeEnv({
    fetchImpl: async () => { throw new Error("network down"); },
  });
  assert.deepEqual(await requestAndSavePushToken(rejecting.env, KEY), {
    success: false,
    reason: "subscription_save_failed",
  });
});

test("service worker registration failure is subscription_save_failed", async () => {
  const { env } = fakeEnv({
    registerImpl: async () => { throw new Error("sw failed"); },
  });
  assert.deepEqual(await requestAndSavePushToken(env, KEY), {
    success: false,
    reason: "subscription_save_failed",
  });
});

test("getPushEnabledState mirrors the TS precedence", async () => {
  // no window -> default (TS server-side answer)
  assert.equal(await getPushEnabledState({ window: null }), "default");
  // unsupported surfaces
  assert.equal(
    await getPushEnabledState(fakeEnv({ withNotification: false }).env),
    "unsupported",
  );
  assert.equal(
    await getPushEnabledState(fakeEnv({ withPushManager: false }).env),
    "unsupported",
  );
  // denied short-circuits even with a live subscription
  assert.equal(
    await getPushEnabledState(fakeEnv({ permission: "denied", existing: fakeSubscription() }).env),
    "denied",
  );
  // live subscription wins over a misleading "default" permission
  assert.equal(
    await getPushEnabledState(fakeEnv({ existing: fakeSubscription() }).env),
    "enabled",
  );
  assert.equal(
    await getPushEnabledState(fakeEnv({ permission: "granted" }).env),
    "granted-no-sub",
  );
  assert.equal(await getPushEnabledState(fakeEnv({}).env), "default");
});

test("sendTestNotification re-saves prompt:false then posts the test with the device id", async () => {
  const seen = [];
  const { env } = fakeEnv({
    permission: "granted",
    fetchImpl: async (url, init) => {
      seen.push([url, init]);
      if (url === "/api/notifications/tokens") {
        return { ok: true, status: 200, json: async () => ({ data: { id: "device-9" } }) };
      }
      return { ok: true, status: 200, json: async () => ({ success: true, data: { sent: 1 } }) };
    },
  });
  const result = await sendTestNotification(env, KEY);
  assert.deepEqual(result, { ok: true, kind: "sent", id: "device-9" });
  assert.equal(seen.length, 2);
  assert.equal(seen[1][0], "/api/notifications/test");
  assert.equal(seen[1][1].method, "POST");
  assert.equal(seen[1][1].cache, "no-store");
  assert.deepEqual(JSON.parse(seen[1][1].body), { deviceId: "device-9" });
});

test("sendTestNotification maps 409 no_active_subscriptions and 429", async () => {
  for (const [testResponse, kind] of [
    [
      { ok: false, status: 409, json: async () => ({ success: false, error: "no_active_subscriptions" }) },
      "no_active_subscriptions",
    ],
    [
      { ok: false, status: 429, json: async () => ({ success: false, error: "rate limited" }) },
      "rate_limited",
    ],
    [
      { ok: true, status: 200, json: async () => ({ success: false, data: { sent: 0 } }) },
      "failed",
    ],
  ]) {
    const { env } = fakeEnv({
      permission: "granted",
      fetchImpl: async (url) =>
        url === "/api/notifications/tokens"
          ? { ok: true, status: 200, json: async () => ({ data: { id: "device-9" } }) }
          : testResponse,
    });
    const result = await sendTestNotification(env, KEY);
    assert.equal(result.ok, false);
    assert.equal(result.kind, kind);
    assert.equal(result.id, "device-9");
  }
});

test("sendTestNotification surfaces the enable reason when re-save fails", async () => {
  const { env } = fakeEnv({ permission: "denied" });
  const result = await sendTestNotification(env, KEY);
  assert.deepEqual(result, { ok: false, kind: "failed", reason: "permission_not_granted" });
});

test("messageForReason follows the TS errorKeyMap", () => {
  const texts = {
    errorUnsupported: "U",
    errorPushUnsupported: "P",
    errorDenied: "D",
    errorNotConfigured: "N",
    errorSaveFailed: "S",
    errorUnknown: "?",
  };
  assert.equal(messageForReason("notifications_unsupported", texts), "U");
  assert.equal(messageForReason("push_unsupported", texts), "P");
  assert.equal(messageForReason("permission_not_granted", texts), "D");
  assert.equal(messageForReason("permission_denied", texts), "D");
  assert.equal(messageForReason("web_push_not_configured", texts), "N");
  assert.equal(messageForReason("subscription_save_failed", texts), "S");
  assert.equal(messageForReason("token_save_failed", texts), "S");
  assert.equal(messageForReason("something_else", texts), "?");
});
