import { expect, it, vi } from 'vitest';
import { clearPersistentSwrCache, createPersistentProvider } from '../swr-cache-provider';

it('does not re-save system data during the reload after switching account type', () => {
  const browser = new EventTarget();
  const persisted = new Map<string, string>();
  vi.stubGlobal('window', browser);
  vi.stubGlobal('document', new EventTarget());
  vi.stubGlobal('localStorage', {
    get length() { return persisted.size; },
    key: (index: number) => Array.from(persisted.keys())[index],
    getItem: (key: string) => persisted.get(key),
    setItem: (key: string, value: string) => persisted.set(key, value),
    removeItem: (key: string) => persisted.delete(key),
  });
  try {
    const provider = createPersistentProvider('owner')();
    provider.set('/api/front', { data: { id: 'active' } });
    browser.dispatchEvent(new Event('pagehide'));
    expect(persisted.size).toBeGreaterThan(0);
    clearPersistentSwrCache();
    browser.dispatchEvent(new Event('beforeunload'));
    expect(persisted.size).toBe(0);
  } finally {
    vi.unstubAllGlobals();
  }
});
