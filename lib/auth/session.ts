import { cache } from 'react';
import { redirect } from 'next/navigation';
import { eq } from 'drizzle-orm';
import { db } from '@/lib/db';
import { systems } from '@/lib/db/schema';
import { auth } from './config';

export const getCachedSession = cache(async () => auth());

export const requireSystemId = cache(async () => {
  const session = await getCachedSession();
  const systemId = session?.user?.id;

  if (!systemId) {
    redirect('/login');
  }

  // Server pages must not trust a stale JWT either: a suspended or deleted
  // account loses access immediately, mirroring requireAuth() in the API.
  const account = await db.query.systems.findFirst({
    columns: { suspendedAt: true },
    where: eq(systems.id, systemId),
  });
  if (!account || account.suspendedAt) {
    redirect('/login');
  }

  return systemId;
});

export const getAccountType = cache(async (): Promise<'system' | 'singlet'> => {
  const session = await getCachedSession();
  const systemId = session?.user?.id;
  if (systemId) {
    const account = await db.query.systems.findFirst({
      columns: { accountType: true },
      where: eq(systems.id, systemId),
    });
    if (account) {
      return account.accountType === 'singlet' ? 'singlet' : 'system';
    }
  }
  return session?.user?.accountType === 'singlet' ? 'singlet' : 'system';
});

export const requireSystemAccount = cache(async () => {
  const systemId = await requireSystemId();
  const accountType = await getAccountType();
  if (accountType === 'singlet') {
    redirect('/');
  }
  return systemId;
});
