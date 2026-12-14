import { and, eq } from 'drizzle-orm';
import { createId } from '@paralleldrive/cuid2';
import { db } from '@/lib/db';
import { notificationPushTokens } from '@/lib/db/schema';
import { err, ok, requireAuth, parseJsonRecord, parseJsonBody } from '@/lib/api/helpers';
import { encryptPushSubscription, hashPushEndpoint } from '@/lib/notifications/tokens';

type PushSubscriptionPayload = {
  endpoint?: unknown;
  keys?: {
    p256dh?: unknown;
    auth?: unknown;
  };
};

// The server POSTs VAPID-signed payloads to whatever endpoint is stored, so
// the endpoint is effectively an attacker-controlled URL fetched from our
// egress. Only real browser push services are accepted (the ones Chrome,
// Firefox, Safari/Edge and TWA/FCM actually issue); everything else —
// including IP literals and look-alike hosts — is rejected.
const ALLOWED_PUSH_HOSTS = new Set([
  'fcm.googleapis.com',
  'android.googleapis.com',
  'updates.push.services.mozilla.com',
  'web.push.apple.com',
  'notify.windows.com',
]);

function isAllowedPushEndpoint(endpoint: string): boolean {
  if (endpoint.length > 2048) return false;
  let url: URL;
  try {
    url = new URL(endpoint);
  } catch {
    return false;
  }
  if (url.protocol !== 'https:') return false;
  const host = url.hostname.toLowerCase();
  return ALLOWED_PUSH_HOSTS.has(host) || host.endsWith('.notify.windows.com');
}

function readSubscription(value: unknown): { endpoint: string; json: string } | null {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return null;
  const payload = value as PushSubscriptionPayload;
  const endpoint = typeof payload.endpoint === 'string' ? payload.endpoint.trim() : '';
  const p256dh = typeof payload.keys?.p256dh === 'string' ? payload.keys.p256dh.trim() : '';
  const auth = typeof payload.keys?.auth === 'string' ? payload.keys.auth.trim() : '';
  if (!endpoint || !p256dh || !auth) return null;
  if (p256dh.length > 512 || auth.length > 512) return null;
  if (!isAllowedPushEndpoint(endpoint)) return null;

  return {
    endpoint,
    json: JSON.stringify({
      endpoint,
      keys: { p256dh, auth },
    }),
  };
}

export async function POST(request: Request) {
  const auth = await requireAuth();
  if (auth.error) return auth.error;

  const parsed = await parseJsonRecord(request);
  if (parsed.error) return parsed.error;
  const subscription = readSubscription(parsed.data.subscription);
  if (!subscription) return err('Missing or invalid push subscription.');

  // Where the subscription was created: 'twa' (installed Android app),
  // 'standalone' (installed PWA), or 'web' (plain browser tab). Lets us tell
  // whether real users actually have the push-capable app installed.
  const allowedContexts = ['twa', 'standalone', 'web'] as const;
  const rawContext = parsed.data.context;
  const platform = typeof rawContext === 'string'
    && (allowedContexts as readonly string[]).includes(rawContext)
    ? rawContext
    : 'web';

  const now = new Date();
  const tokenHash = hashPushEndpoint(subscription.endpoint);
  const userAgent = request.headers.get('user-agent')?.slice(0, 500) ?? null;

  const proposedId = createId();
  const registration = {
    encryptedToken: encryptPushSubscription(subscription.json),
    platform,
    userAgent,
    lastSeenAt: now,
    revokedAt: null,
    updatedAt: now,
  };
  const [saved] = await db.insert(notificationPushTokens).values({
    ...registration,
    id: proposedId,
    systemId: auth.systemId,
    tokenHash,
    createdAt: now,
  }).onConflictDoUpdate({
    target: [notificationPushTokens.systemId, notificationPushTokens.tokenHash],
    set: registration,
  }).returning();

  return ok({ id: saved.id, lastSeenAt: saved.lastSeenAt }, saved.id === proposedId ? 201 : 200);
}

export async function DELETE(request: Request) {
  const auth = await requireAuth();
  if (auth.error) return auth.error;

  const parsedDel = await parseJsonBody<{ endpoint?: unknown }>(request);
  const endpoint = !parsedDel.error && typeof parsedDel.data.endpoint === 'string'
    ? parsedDel.data.endpoint.trim()
    : '';
  if (!endpoint) return err('Missing push endpoint.');

  const now = new Date();
  const tokenHash = hashPushEndpoint(endpoint);
  await db.update(notificationPushTokens)
    .set({ revokedAt: now, updatedAt: now })
    .where(and(
      eq(notificationPushTokens.systemId, auth.systemId),
      eq(notificationPushTokens.tokenHash, tokenHash),
    ));

  return ok({ revoked: true });
}
