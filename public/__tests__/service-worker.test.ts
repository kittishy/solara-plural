import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const source = readFileSync(resolve(process.cwd(), 'public/service-worker.js'), 'utf8');

describe('service worker privacy and offline policy', () => {
  it('bypasses authenticated Next.js Flight payloads', () => {
    expect(source).toContain("url.searchParams.has('_rsc')");
    expect(source).toContain("request.headers.get('rsc') === '1'");
    expect(source).toContain("request.headers.has('next-router-prefetch')");
    expect(source).toContain('if (isNextFlightRequest(request, url)) return;');
  });

  it('does not have a generic runtime cache for unclassified responses', () => {
    expect(source).not.toContain('RUNTIME_CACHE');
    expect(source).not.toContain('API_CACHE');
  });

  it('uses only the public offline shell as navigation fallback', () => {
    expect(source).toContain("'/offline.html'");
    expect(source).toContain("caches.match('/offline.html')");
    expect(
      readFileSync(resolve(process.cwd(), 'public/offline.html'), 'utf8')
    ).toContain('id="gate" hidden');
  });
});

describe('protected offline copy', () => {
  it('installs both scripts together with the shell before replacing the worker', () => {
    for (const path of ['/offline-app.js', '/offline-store.js']) {
      expect(source.split('const CACHE_BUCKETS')[0]).toContain(path);
    }
    expect(source.indexOf('cacheFirst(url.pathname')).toBeLessThan(source.indexOf("request.cache === 'no-store'"));
  });

  it('does not store a password or plaintext in the public shell', () => {
    const html = readFileSync(resolve(process.cwd(), 'public/offline.html'), 'utf8');
    expect(html).toContain('id="workspace" hidden');
    expect(html).toContain('type="password"');
    expect(html).not.toContain('value=');
  });
});
