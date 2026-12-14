// Shared limit/offset parsing for list endpoints.
//
// `Number(searchParams.get('limit'))` happily yields NaN / negatives /
// floats, which Drizzle then forwards to Postgres (unbounded result or a
// driver error). Parse with parseInt + fallback + clamp instead — the same
// shape GET /api/members already used inline.

export function parsePaginationParams(
  searchParams: URLSearchParams,
  options: { defaultLimit?: number; maxLimit?: number } = {},
): { limit: number; offset: number } {
  const defaultLimit = options.defaultLimit ?? 50;
  const maxLimit = options.maxLimit ?? 100;

  const rawLimit = Number.parseInt(searchParams.get('limit') ?? '', 10);
  const limit = rawLimit
    ? Math.min(Math.max(rawLimit, 1), maxLimit)
    : defaultLimit;

  const rawOffset = Number.parseInt(searchParams.get('offset') ?? '', 10);
  const offset = Number.isFinite(rawOffset) && rawOffset > 0 ? rawOffset : 0;

  return { limit, offset };
}
