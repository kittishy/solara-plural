import { cache } from 'react';
import { redirect } from 'next/navigation';
import { eq } from 'drizzle-orm';
import { db } from '@/lib/db';
import { systems } from '@/lib/db/schema';
import { auth } from './config';

export const getCachedSession = cache(async () => auth());

export const requireDashboardAccount = cache(async () => {
  const session = await getCachedSession();
  const systemId = session?.user?.id;

  if (!systemId) {
    redirect('/login');
  }

  // Server pages must not trust a stale JWT either: a suspended or deleted
  // account loses access immediately, mirroring requireAuth() in the API.
  const account = await db.query.systems.findFirst({
    columns: { suspendedAt: true, accountType: true, name: true },
    where: eq(systems.id, systemId),
  });
  if (!account || account.suspendedAt) {
    redirect('/login');
  }

  const accountType: 'system' | 'singlet' = account.accountType === 'system' ? 'system' : 'singlet';
  return { systemId, accountType, name: account.name };
});

export const requireSystemId = async () => (await requireDashboardAccount()).systemId;
export const getAccountType = async () => (await requireDashboardAccount()).accountType;

export const requireSystemAccount = cache(async () => {
  const { systemId, accountType } = await requireDashboardAccount();
  if (accountType !== 'system') redirect('/');
  return systemId;
});
