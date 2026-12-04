import { afterEach, describe, expect, it, vi } from 'vitest';
import { getPushEnabledState, requestAndSavePushToken } from '../browser';

function setupBrowser(serviceWorker: object) {
  vi.stubGlobal('window', { Notification: {}, PushManager: {}, atob });
  vi.stubGlobal('Notification', { permission: 'granted' });
  vi.stubGlobal('navigator', { serviceWorker });
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.unstubAllEnvs();
});

describe('browser push', () => {
  it('reports that a granted browser has no subscription even when the service worker is inactive', async () => {
    setupBrowser({
      getRegistration: async () => undefined,
      ready: new Promise(() => {}),
    });

    const state = await Promise.race([
      getPushEnabledState(),
      new Promise((resolve) => setTimeout(resolve, 50, 'pending')),
    ]);
    expect(state).toBe('granted-no-sub');
  });

  it('returns a retryable failure when the device registration cannot be saved', async () => {
    vi.stubEnv('NEXT_PUBLIC_WEB_PUSH_VAPID_PUBLIC_KEY', 'dGVzdA');
    const subscribe = vi.fn(async () => ({
      endpoint: 'https://example.test/device',
      toJSON: () => ({ endpoint: 'https://example.test/device' }),
    }));
    const registration = { active: {}, pushManager: { getSubscription: async () => null, subscribe } };
    setupBrowser({ register: async () => registration, ready: Promise.resolve(registration) });
    vi.stubGlobal('fetch', async () => { throw new TypeError('Offline'); });

    expect(await requestAndSavePushToken()).toEqual({ success: false, reason: 'subscription_save_failed' });
  });
});
