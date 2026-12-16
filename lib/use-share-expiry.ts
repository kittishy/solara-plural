'use client';

import { useEffect, useState } from 'react';

type Grant = { expiresAt?: string | null };

// Cached friend data may outlive a grant (SWR, offline, suspended tab).
// Re-render at the next boundary even if a new request cannot be made.
export function useShareExpiry(grants: Grant[]) {
  const [tick, setTick] = useState(0);
  const now = Date.now();
  const isCurrent = (grant: Grant) => grant.expiresAt == null || Date.parse(grant.expiresAt) > now;
  const next = grants.reduce((earliest, grant) => {
    const at = grant.expiresAt ? Date.parse(grant.expiresAt) : Infinity;
    return at > now ? Math.min(earliest, at) : earliest;
  }, Infinity);
  useEffect(() => {
    if (!Number.isFinite(next)) return;
    const refresh = () => setTick((value) => value + 1);
    const timer = setTimeout(refresh, Math.min(2147483647, Math.max(0, next - Date.now() + 1)));
    document.addEventListener('visibilitychange', refresh);
    return () => {
      clearTimeout(timer);
      document.removeEventListener('visibilitychange', refresh);
    };
  }, [next, tick]);
  return isCurrent;
}
