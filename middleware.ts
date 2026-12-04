import type { NextRequest } from 'next/server';
import { NextResponse } from 'next/server';
import {
  DEFAULT_LANGUAGE,
  LANGUAGE_COOKIE_KEY,
  detectLanguageFromAcceptLanguage,
  getLanguageFromPathname,
  isLanguage,
  localizePathname,
} from '@/lib/i18n';

export default function middleware(req: NextRequest) {
  const { nextUrl } = req;

  const pathname = nextUrl.pathname;
  const { language: pathLanguage, pathnameWithoutLanguage } = getLanguageFromPathname(pathname);
  const isApiPath = pathname.startsWith('/api') || pathnameWithoutLanguage.startsWith('/api');
  const cookieLanguage = req.cookies.get(LANGUAGE_COOKIE_KEY)?.value;

  // Older Android launchers still have a shortcut for the retired Chat screen.
  const isLegacyChat = pathnameWithoutLanguage === '/chat';
  if (isLegacyChat || (!pathLanguage && !isApiPath)) {
    const preferredLanguage =
      pathLanguage ?? (isLanguage(cookieLanguage) ? cookieLanguage : null) ??
      detectLanguageFromAcceptLanguage(req.headers.get('accept-language'));

    const redirectLanguage = preferredLanguage || DEFAULT_LANGUAGE;
    const redirectUrl = new URL(localizePathname(isLegacyChat ? '/' : pathname, redirectLanguage), nextUrl);
    if (!isLegacyChat) redirectUrl.search = nextUrl.search;

    const redirectResponse = NextResponse.redirect(redirectUrl);
    redirectResponse.cookies.set(LANGUAGE_COOKIE_KEY, redirectLanguage, {
      path: '/',
      maxAge: 60 * 60 * 24 * 365,
      sameSite: 'lax',
      secure: process.env.NODE_ENV === 'production',
    });
    return redirectResponse;
  }

  const rewriteUrl = new URL(pathnameWithoutLanguage, nextUrl);
  rewriteUrl.search = nextUrl.search;
  const responseWithLocale = pathnameWithoutLanguage !== pathname
    ? NextResponse.rewrite(rewriteUrl)
    : NextResponse.next();

  if (pathLanguage) {
    responseWithLocale.cookies.set(LANGUAGE_COOKIE_KEY, pathLanguage, {
      path: '/',
      maxAge: 60 * 60 * 24 * 365,
      sameSite: 'lax',
      secure: process.env.NODE_ENV === 'production',
    });
  }

  const isAuthRoute =
    pathnameWithoutLanguage.startsWith('/login') ||
    pathnameWithoutLanguage.startsWith('/register') ||
    pathnameWithoutLanguage.startsWith('/forgot-password') ||
    pathnameWithoutLanguage.startsWith('/reset-password');
  const isApiAuthRoute = pathnameWithoutLanguage.startsWith('/api/auth');
  const isApiRoute = pathnameWithoutLanguage.startsWith('/api');
  const isPublicApiRoute = pathnameWithoutLanguage.startsWith('/api/register');

  // API route handlers own their auth checks so fetch() callers get JSON errors
  // without paying for a second session decode in middleware.
  if (isApiRoute || isApiAuthRoute || isPublicApiRoute) return responseWithLocale;

  if (isAuthRoute) return responseWithLocale;

  return responseWithLocale;
}

export const config = {
  matcher: [
    '/((?!_next/static|_next/image|favicon.ico|manifest.json|.*\\..*).*)',
  ],
};
