import { createHash } from 'node:crypto';
import { and, eq } from 'drizzle-orm';
import { db } from '@/lib/db';
import { continuityRecords } from '@/lib/db/schema';

const kind = 'push_privacy';
const preferenceId = (systemId: string) => 'push-privacy:' + systemId;

export async function readNeutralPush(systemId: string): Promise<boolean> {
  const row = await db.query.continuityRecords.findFirst({
    columns: { extra: true },
    where: and(
      eq(continuityRecords.systemId, systemId),
      eq(continuityRecords.id, preferenceId(systemId)),
      eq(continuityRecords.kind, kind),
    ),
  });
  if (!row) return false;
  const saved: unknown = JSON.parse(row.extra);
  if (!saved || typeof saved !== 'object' || !('neutral' in saved) || typeof saved.neutral !== 'boolean') {
    throw new Error('Invalid push preference');
  }
  return saved.neutral;
}

export async function setNeutralPush(systemId: string, neutral: boolean) {
  const extra = JSON.stringify({ neutral });
  await db.insert(continuityRecords).values({
    id: preferenceId(systemId), systemId, kind, title: 'Push', extra,
  }).onConflictDoUpdate({
    target: continuityRecords.id,
    set: { extra, updatedAt: new Date() },
  });
}

type PushContent = { notificationId: string; title: string; body: string; url: string };

export async function deliveryContent(systemId: string, content: PushContent): Promise<PushContent> {
  // Never expose details if the setting cannot be retrieved. Keep the front
  // tag stable for short TTL / replacement, without embedding either ID.
  const neutral = await readNeutralPush(systemId).catch(() => true);
  if (!neutral) return content;
  const tag = createHash('sha256').update(content.notificationId).digest('base64url');
  return {
    notificationId: content.notificationId.startsWith('front:') ? 'front:' + tag : tag,
    title: 'Solara',
    body: 'Você tem uma nova atualização.',
    url: '/notifications',
  };
}
