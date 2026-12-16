import { cookies } from 'next/headers';
import { detectLanguageFromAcceptLanguage, LANGUAGE_COOKIE_KEY, normalizePreferredLanguage } from '@/lib/i18n';
import { err, ok, parseJsonRecord, requireAuth } from '@/lib/api/helpers';
import { readNeutralPush, setNeutralPush } from '@/lib/notifications/push-privacy';

const headers = { 'Cache-Control': 'private, no-store', Vary: 'Cookie' };

export async function GET() {
  const auth = await requireAuth();
  if (auth.error) return auth.error;
  try {
    return ok({ neutral: await readNeutralPush(auth.systemId) }, 200, { headers });
  } catch {
    return err('Could not read push preference', 503);
  }
}

export async function PUT(request: Request) {
  const auth = await requireAuth();
  if (auth.error) return auth.error;
  const parsed = await parseJsonRecord(request);
  if (parsed.error) return parsed.error;
  const { neutral } = parsed.data;
  if (typeof neutral !== 'boolean') return err('Expected a boolean', 400);
  try {
    const language = normalizePreferredLanguage((await cookies()).get(LANGUAGE_COOKIE_KEY)?.value)
      ?? detectLanguageFromAcceptLanguage(request.headers.get('accept-language'));
    await setNeutralPush(auth.systemId, neutral, language);
    return ok({ neutral }, 200, { headers });
  } catch {
    return err('Could not save push preference', 503);
  }
}
