import { and, count, eq, isNull } from 'drizzle-orm';
import { db } from '@/lib/db';
import { notifications } from '@/lib/db/schema';
import { ok, requireAuth } from '@/lib/api/helpers';
import { enrichFriendFrontNotifications } from '@/lib/notifications/front-list-presentation';

function parseLimit(value: string | null): number {
  const parsed = Number.parseInt(value ?? '', 10);
  if (!Number.isFinite(parsed)) return 30;
  return Math.min(Math.max(parsed, 1), 80);
}

function parseData(value: string | null): Record<string, unknown> | null {
  if (!value) return null;
  try {
    const parsed = JSON.parse(value);
    return typeof parsed === 'object' && parsed !== null && !Array.isArray(parsed)
      ? parsed as Record<string, unknown>
      : null;
  } catch {
    return null;
  }
}

export async function GET(request: Request) {
  const auth = await requireAuth();
  if (auth.error) return auth.error;

  const url = new URL(request.url);
  const limit = parseLimit(url.searchParams.get('limit'));
  const unreadOnly = url.searchParams.get('unreadOnly') === '1';

  const rows = await db.query.notifications.findMany({
    where: unreadOnly
      ? and(eq(notifications.recipientSystemId, auth.systemId), isNull(notifications.readAt))
      : eq(notifications.recipientSystemId, auth.systemId),
    orderBy: (notification, { desc }) => [desc(notification.createdAt)],
    limit,
  });

  // Count in SQL instead of materializing every unread row just to read
  // `.length` — keeps the badge query cheap as history grows.
  const [unreadCountRow] = await db.select({ value: count() })
    .from(notifications)
    .where(and(
      eq(notifications.recipientSystemId, auth.systemId),
      isNull(notifications.readAt),
    ));

  const parsed = rows.map((row) => ({
    ...row,
    data: parseData(row.data),
  }));

  // friend_front_changed rows describe the actor's CURRENT front at read
  // time instead of the event-time snapshot (see front-list-presentation).
  // A failure here must never break the list: fall back to stored rows.
  let enriched = parsed;
  try {
    enriched = await enrichFriendFrontNotifications(parsed, auth.systemId);
  } catch (error) {
    console.error('Failed to enrich friend front notifications:', error);
  }

  return ok({
    notifications: enriched,
    unreadCount: unreadCountRow?.value ?? 0,
  }, 200, {
    headers: {
      'Cache-Control': 'private, max-age=0, stale-while-revalidate=20',
      'Vary': 'Cookie',
    },
  });
}
