'use client';

// Native Android push via the Capacitor @capacitor/push-notifications plugin.
// This path is independent from browser Web Push: the installed APK registers
// directly with FCM and the server targets the device token with Firebase Admin.

type PermResult = { receive?: 'prompt' | 'prompt-with-rationale' | 'granted' | 'denied' };
type ListenerHandle = { remove: () => void | Promise<void> };

type PushNotificationSchema = {
  id?: string;
  title?: string;
  body?: string;
  data?: {
    notificationId?: string;
    url?: string;
  };
};

type PushPlugin = {
  checkPermissions: () => Promise<PermResult>;
  requestPermissions: () => Promise<PermResult>;
  register: () => Promise<void>;
  addListener: (
    event: string,
    cb: (data: unknown) => void,
  ) => Promise<ListenerHandle> | ListenerHandle;
};

type CapacitorGlobal = {
  isNativePlatform?: () => boolean;
  getPlatform?: () => string;
  Plugins?: { PushNotifications?: PushPlugin };
};

export type NativePushRegistrationResult =
  | { success: true; id: string }
  | {
      success: false;
      reason:
        | 'native_push_unavailable'
        | 'permission_denied'
        | 'registration_failed'
        | 'registration_timeout'
        | 'token_save_failed';
    };

function getCapacitor(): CapacitorGlobal | null {
  if (typeof window === 'undefined') return null;
  return (window as Window & { Capacitor?: CapacitorGlobal }).Capacitor ?? null;
}

function getPlugin(): PushPlugin | null {
  return getCapacitor()?.Plugins?.PushNotifications ?? null;
}

export function isCapacitorNative(): boolean {
  const cap = getCapacitor();
  if (!cap) return false;
  if (typeof cap.isNativePlatform === 'function' && cap.isNativePlatform()) return true;
  return Boolean(cap.Plugins?.PushNotifications);
}

async function saveNativeToken(token: string): Promise<string | null> {
  const res = await fetch('/api/notifications/native-tokens', {
    method: 'POST',
    credentials: 'same-origin',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ token, platform: 'android-fcm' }),
  }).catch(() => null);

  if (!res?.ok) return null;
  const json = await res.json().catch(() => null) as { success?: unknown; data?: { id?: unknown } } | null;
  return json?.success === true && typeof json.data?.id === 'string' ? json.data.id : null;
}

function dispatchForegroundNotification(notification: PushNotificationSchema) {
  try {
    window.dispatchEvent(new CustomEvent('solara:notification', {
      detail: {
        id: notification.data?.notificationId || notification.id || String(Date.now()),
        type: 'native_push',
        title: notification.title || 'Solara',
        body: notification.body || '',
        createdAt: new Date().toISOString(),
      },
    }));
  } catch {
    // The in-app toast is best-effort; FCM delivery itself already happened.
  }
}

let registrationPromise: Promise<NativePushRegistrationResult> | null = null;
let registeredDeviceId: string | null = null;
let listenersInstalled = false;

function installForegroundListeners(plugin: PushPlugin) {
  if (listenersInstalled) return;
  listenersInstalled = true;

  void Promise.resolve(plugin.addListener('pushNotificationActionPerformed', (data) => {
    const action = data as { notification?: { data?: Record<string, string> } };
    const url = action.notification?.data?.url || '/notifications';
    try {
      window.location.assign(url);
    } catch {
      // Ignore navigation failures; the user is still in the app.
    }
  })).catch(() => {});

  void Promise.resolve(plugin.addListener('pushNotificationReceived', (data) => {
    dispatchForegroundNotification(data as PushNotificationSchema);
  })).catch(() => {});
}

export async function registerNativePush({ prompt = true } = {}): Promise<NativePushRegistrationResult> {
  const plugin = getPlugin();
  if (!plugin) return { success: false, reason: 'native_push_unavailable' };
  installForegroundListeners(plugin);
  if (registrationPromise) return registrationPromise;

  const attempt = (async (): Promise<NativePushRegistrationResult> => {
    let perm = await plugin.checkPermissions().catch(() => ({ receive: 'prompt' } as PermResult));
    if (prompt && perm.receive !== 'granted' && perm.receive !== 'denied') {
      perm = await plugin.requestPermissions();
    }
    if (perm.receive !== 'granted') {
      registeredDeviceId = null;
      return { success: false, reason: 'permission_denied' };
    }

    const result = await requestNativeToken(plugin);
    registeredDeviceId = result.success ? result.id : null;
    return result;
  })().catch(() => {
    registeredDeviceId = null;
    return { success: false, reason: 'registration_failed' } as const;
  });
  registrationPromise = attempt;
  try {
    return await attempt;
  } finally {
    registrationPromise = null;
  }
}

function requestNativeToken(plugin: PushPlugin): Promise<NativePushRegistrationResult> {
  return new Promise((resolve) => {
    const handles: ListenerHandle[] = [];
    let settled = false;
    let saving = false;
    const remove = (handle: ListenerHandle) => {
      void Promise.resolve().then(() => handle.remove()).catch(() => {});
    };
    const finish = (result: NativePushRegistrationResult) => {
      if (settled) return;
      settled = true;
      window.clearTimeout(timeout);
      handles.forEach(remove);
      resolve(result);
    };
    const fail = () => finish({ success: false, reason: 'registration_failed' });
    const timeout = window.setTimeout(() => {
      finish({ success: false, reason: 'registration_timeout' });
    }, 15_000);

    async function listen(event: string, callback: (data: unknown) => void) {
      const handle = await plugin.addListener(event, callback);
      if (settled) remove(handle);
      else handles.push(handle);
    }

    void (async () => {
      await listen('registration', (data) => {
        if (settled || saving) return;
        const value = (data as { value?: unknown } | null)?.value;
        const token = typeof value === 'string' ? value.trim() : '';
        if (!token) {
          fail();
          return;
        }
        saving = true;
        void saveNativeToken(token).then((id) => finish(id
          ? { success: true, id }
          : { success: false, reason: 'token_save_failed' }), fail);
      });
      if (settled) return;
      await listen('registrationError', fail);
      if (!settled && !saving) await plugin.register();
    })().catch(fail);
  });
}

export async function getNativePushState(): Promise<'enabled' | 'granted-no-token' | 'denied' | 'prompt' | 'unavailable'> {
  const plugin = getPlugin();
  if (!plugin) return 'unavailable';
  try {
    const perm = await plugin.checkPermissions();
    if (perm.receive === 'granted') return registeredDeviceId ? 'enabled' : 'granted-no-token';
    if (perm.receive === 'denied') return 'denied';
    return 'prompt';
  } catch {
    return 'unavailable';
  }
}
