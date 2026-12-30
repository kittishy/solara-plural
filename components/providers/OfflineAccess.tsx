'use client';

import { useEffect, useState } from 'react';
import { useLanguage } from './LanguageProvider';
import { currentAccount, forgetCopy } from '@/public/offline-store';

export function OfflineAccess({ systemId }: { systemId: string }) {
  const { language } = useLanguage();
  const [offline, setOffline] = useState(false);
  useEffect(() => {
    try {
      if (currentAccount() && currentAccount() !== systemId) void forgetCopy().catch(() => {});
    } catch {
      /* device storage disabled */
    }
    const update = () => setOffline(!navigator.onLine);
    update();
    window.addEventListener('online', update);
    window.addEventListener('offline', update);
    return () => {
      window.removeEventListener('online', update);
      window.removeEventListener('offline', update);
    };
  }, [systemId]);
  if (!offline) return null;
  return (
    <a
      className="fixed bottom-24 left-1/2 z-50 -translate-x-1/2 rounded-full bg-foreground px-4 py-3 text-background shadow-lg"
      href="/offline.html"
    >
      {language === 'en'
        ? 'Open offline copy'
        : language === 'es'
          ? 'Abrir copia sin conexión'
          : 'Abrir cópia offline'}
    </a>
  );
}
