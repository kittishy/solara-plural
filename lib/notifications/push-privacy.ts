import { createHash } from 'node:crypto';
import { and, eq } from 'drizzle-orm';
import { isLanguage, translations, type Language } from '@/lib/i18n';
import { db } from '@/lib/db';
import { continuityRecords } from '@/lib/db/schema';

const kind = 'push_privacy';
const preferenceId = (systemId: string) => 'push-privacy:' + systemId;

async function getPreference(systemId: string): Promise<{ neutral: boolean; language: Language }> {
  const row = await db.query.continuityRecords.findFirst({
    columns: { extra: true },
    where: and(
      eq(continuityRecords.systemId, systemId),
      eq(continuityRecords.id, preferenceId(systemId)),
      eq(continuityRecords.kind, kind),
    ),
  });
  if (!row) return { neutral: false, language: 'pt-BR' };
  const saved: unknown = JSON.parse(row.extra);
  if (!saved || typeof saved !== 'object' || !('neutral' in saved) || typeof saved.neutral !== 'boolean') {
    throw new Error('Invalid push preference');
  }
  const language = 'language' in saved && isLanguage(saved.language) ? saved.language : 'pt-BR';
  return { neutral: saved.neutral, language };
}

export async function readNeutralPush(systemId: string): Promise<boolean> {
  return (await getPreference(systemId)).neutral;
}

export async function setNeutralPush(systemId: string, neutral: boolean, language: Language) {
  const extra = JSON.stringify({ neutral, language });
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
  const { neutral, language } = await getPreference(systemId).catch(() => ({ neutral: true, language: 'pt-BR' as const }));
  if (!neutral) return content;
  const tag = createHash('sha256').update(content.notificationId).digest('base64url');
  return {
    notificationId: content.notificationId.startsWith('front:') ? 'front:' + tag : tag,
    title: 'Solara',
    body: translations[language].notifications.neutralPushBody,
    url: '/notifications',
  };
}
