import { and, eq, gt } from 'drizzle-orm';
import { db } from '@/lib/db';
import { notifications } from '@/lib/db/schema';
import { requireAuth } from '@/lib/api/helpers';
import { subscribeToNotifications } from '@/lib/notifications/realtime-broker';

import { loadLiveFront, formatFront } from '@/lib/notifications/front-list-presentation';

// Server-Sent Events stream of new notifications for the current system.
//
// Two-layer delivery, designed for serverless:
//   1. The in-process broker fires `notify` events when the SAME instance
//      creates a notification. Instant in the common single-user case.
//   2. A 30-second DB poll catches notifications created on a DIFFERENT
//      Vercel instance from the one holding this SSE connection. 30s keeps
//      Vercel Fluid CPU usage low; push notifications remain instant.
//
// Connection is held open and yields heartbeats every 25s so proxies don't
// kill it. Client uses EventSource, which auto-reconnects on close.

export const dynamic = 'force-dynamic';
export const runtime = 'nodejs';
// Vercel hobby plan caps function duration at 60s. We auto-close at 55s and
// the client EventSource reconnects automatically.
export const maxDuration = 60;

// This stream is a FALLBACK for push-denied sessions only — push-granted tabs
// and the native app never open it (lib/notifications/sse-gate.ts). Each open
// stream is a continuous serverless invocation, so the poll is deliberately
// coarse: 30s keeps the fallback UX at "under half a minute" while halving
// the per-connection DB query load (docs/SYSTEM_DESIGN.md §5).
const POLL_INTERVAL_MS = 30_000;
const HEARTBEAT_INTERVAL_MS = 25_000;

export async function GET() {
  const auth = await requireAuth();
  if (auth.error) return auth.error;
  const systemId = auth.systemId;

  const encoder = new TextEncoder();
  // Track what we've sent. We dedupe by notification id (cheap & precise).
  // The cursor starts 10s in the past: EventSource auto-reconnects ~1s after
  // our 55s auto-close, and a notification created on another instance
  // during that gap has createdAt <= connect time — the poll's strict `gt`
  // cursor would miss it forever. The replay window covers the gap and the
  // per-connection id dedupe below makes the overlap harmless.
  let lastSentAt = new Date(Date.now() - 10_000);
  const seenIds = new Set<string>();
  let cleanup = () => {};

  const stream = new ReadableStream<Uint8Array>({
    start(controller) {
      let closed = false;
      const safeEnqueue = (chunk: string) => {
        if (closed) return;
        try { controller.enqueue(encoder.encode(chunk)); } catch { cleanup(); }
      };

      const sendNotification = (
        notification: { id: string; type: string; title: string; body: string; createdAt: string }
      ) => {
        const key = notification.type === 'friend_front_changed'
          ? notification.id + '/' + notification.createdAt : notification.id;
        if (seenIds.has(key)) return;
        seenIds.add(key);
        // Bound seenIds to avoid unbounded growth on a long-lived connection.
        if (seenIds.size > 500) {
          const iter = seenIds.values();
          for (let i = 0; i < 100; i++) {
            const next = iter.next();
            if (next.done) break;
            seenIds.delete(next.value);
          }
        }
        safeEnqueue(`event: notification\ndata: ${JSON.stringify(notification)}\n\n`);
      };

      // 1) Subscribe to the in-process broker for instant local delivery.
      const unsubscribe = subscribeToNotifications(systemId, (notification) => {
        sendNotification(notification);
      });

      // 2) Poll the DB so we still catch notifications from other instances.
      const pollDb = async () => {
        try {
          const rows = await db.select({
            actorSystemId: notifications.actorSystemId,
            id: notifications.id,
            type: notifications.type,
            title: notifications.title,
            body: notifications.body,
            createdAt: notifications.createdAt,
          })
            .from(notifications)
            .where(and(
              eq(notifications.recipientSystemId, systemId),
              gt(notifications.createdAt, lastSentAt),
            ))
            .orderBy(notifications.createdAt)
            .limit(20);

          for (const row of rows) {
            const createdAt = row.createdAt instanceof Date
              ? row.createdAt
              : new Date((row.createdAt as unknown as number) * 1000);
            if (createdAt > lastSentAt) lastSentAt = createdAt;
            if (row.type === 'friend_front_changed') {
              if (!row.actorSystemId || seenIds.has(row.id + '/' + createdAt.toISOString())) continue;
              const live = await loadLiveFront(systemId, row.actorSystemId);
              if (!live) continue;
              const current = formatFront(live);
              row.title = current.title;
              row.body = current.body;
            }
            sendNotification({
              id: row.id,
              type: row.type,
              title: row.title,
              body: row.body,
              createdAt: createdAt.toISOString(),
            });
          }
        } catch (error) {
          console.error('[notifications] SSE poll failed', error);
        }
      };

      const pollInterval = setInterval(() => { void pollDb(); }, POLL_INTERVAL_MS);
      const heartbeat = setInterval(() => safeEnqueue(`: heartbeat\n\n`), HEARTBEAT_INTERVAL_MS);
      // Auto-close before Vercel's function limit to let EventSource reconnect.
      const expires = setTimeout(() => cleanup(), 55_000);

      cleanup = () => {
        if (closed) return;
        closed = true;
        clearTimeout(expires);
        clearInterval(pollInterval);
        clearInterval(heartbeat);
        unsubscribe();
        try { controller.close(); } catch { /* already closed */ }
      };

      // Tell the browser to reconnect quickly (~1s) after a clean close, then
      // send an initial hello so the client knows the connection is live.
      safeEnqueue(`retry: 1000\n\n`);
      safeEnqueue(`event: ready\ndata: {}\n\n`);

    },
    cancel() {
      cleanup();
    },
  });

  return new Response(stream, {
    status: 200,
    headers: {
      'Content-Type': 'text/event-stream',
      'Cache-Control': 'no-cache, no-transform',
      'Connection': 'keep-alive',
      'X-Accel-Buffering': 'no',
    },
  });
}
