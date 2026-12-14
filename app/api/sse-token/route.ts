import { NextResponse } from 'next/server';
import { auth } from '@/lib/auth/config';
import { SignJWT } from 'jose';

const SSE_URL = process.env.SSE_URL ?? '';
const SECRET = process.env.NEXTAUTH_SECRET ?? '';

export async function GET() {
  const session = await auth();
  const systemId = session?.user?.id;
  if (!systemId) {
    return NextResponse.json({ error: 'Unauthorized' }, { status: 401 });
  }

  if (!SSE_URL) {
    return NextResponse.json({ sseUrl: '', token: '' });
  }

  // Fail closed: never sign with an empty/short secret (jose would happily
  // HS256-sign with a trivially guessable key).
  const signingSecret = SECRET || process.env.AUTH_SECRET || '';
  if (signingSecret.length < 32) {
    return NextResponse.json({ error: 'SSE token signing is not configured' }, { status: 503 });
  }

  const secret = new TextEncoder().encode(signingSecret);
  const token = await new SignJWT({ systemId })
    .setProtectedHeader({ alg: 'HS256' })
    .setExpirationTime('30m')
    .sign(secret);

  return NextResponse.json({ sseUrl: SSE_URL, token });
}
