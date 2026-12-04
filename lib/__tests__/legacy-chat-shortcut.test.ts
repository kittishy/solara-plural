import { NextRequest } from 'next/server';
import { describe, expect, it } from 'vitest';
import middleware from '../../middleware';

describe('retired Android Chat shortcut', () => {
  it('opens Home using the preferred language when the APK has a legacy shortcut', () => {
    const request = new NextRequest('https://solara.test/chat?source=shortcut', {
      headers: { 'accept-language': 'pt-BR' },
    });
    const response = middleware(request);

    expect(response.headers.get('location')).toBe('https://solara.test/pt-BR');
  });

  it('keeps the explicit language for localized links', () => {
    const request = new NextRequest('https://solara.test/es/chat?source=shortcut');
    const response = middleware(request);

    expect(response.headers.get('location')).toBe('https://solara.test/es');
  });

  it('still routes the active notification shortcut with its query', () => {
    const request = new NextRequest('https://solara.test/notifications?source=shortcut', {
      headers: { 'accept-language': 'pt-BR' },
    });
    const response = middleware(request);

    expect(response.headers.get('location')).toBe(
      'https://solara.test/pt-BR/notifications?source=shortcut',
    );
  });
});
