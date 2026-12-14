import { describe, expect, it, vi } from 'vitest';

const unsubscribe = vi.hoisted(() => vi.fn());

vi.mock('@/lib/api/helpers', () => ({
  getSystemId: async () => 'system-a',
  requireAuth: async () => ({ systemId: 'system-a' }),
}));
vi.mock('@/lib/db', () => ({ db: {} }));
vi.mock('@/lib/notifications/realtime-broker', () => ({
  subscribeToNotifications: () => unsubscribe,
}));

import { GET } from '../route';

describe('notification stream', () => {
  it('releases the broker and polling timers when the tab closes the stream', async () => {
    vi.useFakeTimers();
    try {
      const response = await GET();
      const reader = response.body!.getReader();
      await reader.read();
      await reader.cancel();

      expect(unsubscribe).toHaveBeenCalledOnce();
      expect(vi.getTimerCount()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });
});
