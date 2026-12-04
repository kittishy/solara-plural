import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

describe('native push registration', () => {
  const token = 'test-device-token-for-android';
  let listeners: Map<string, Set<(value: unknown) => void>>;
  let permission: 'granted' | 'prompt';
  const requestPermissions = vi.fn(async () => ({ receive: 'granted' }));
  const register = vi.fn(async () => {
    listeners.get('registration')?.forEach((listener) => listener({ value: token }));
  });

  beforeEach(() => {
    vi.resetModules();
    vi.useFakeTimers();
    vi.clearAllMocks();
    permission = 'granted';
    listeners = new Map();
    vi.stubGlobal('window', {
      setTimeout,
      clearTimeout,
      Capacitor: {
        isNativePlatform: () => true,
        Plugins: {
          PushNotifications: {
            checkPermissions: async () => ({ receive: permission }),
            requestPermissions,
            register,
            addListener: async (event: string, listener: (value: unknown) => void) => {
              await new Promise<void>((resolve) => setTimeout(resolve, 1));
              const callbacks = listeners.get(event) ?? new Set();
              listeners.set(event, callbacks);
              callbacks.add(listener);
              return { remove: () => { callbacks.delete(listener); } };
            },
          },
        },
      },
    });
    vi.stubGlobal('fetch', vi.fn(async () => Response.json({ success: true, data: { id: 'device-a' } })));
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it('attaches the native listeners before requesting a token and removes them after registration', async () => {
    const { registerNativePush } = await import('../native-push');
    const result = registerNativePush();
    await vi.runAllTimersAsync();

    expect(await result).toEqual({ success: true, id: 'device-a' });
    expect(listeners.get('registration')?.size).toBe(0);
    expect(listeners.get('registrationError')?.size).toBe(0);
  });

  it('leaves the permission prompt to the explicit enable action', async () => {
    permission = 'prompt';
    const { registerNativePush } = await import('../native-push');
    const result = registerNativePush({ prompt: false });
    await vi.runAllTimersAsync();

    expect(await result).toEqual({ success: false, reason: 'permission_denied' });
    expect(requestPermissions).not.toHaveBeenCalled();
    expect(register).not.toHaveBeenCalled();
  });
});
