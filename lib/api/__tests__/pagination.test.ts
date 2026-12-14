import { describe, expect, it } from 'vitest';
import { parsePaginationParams } from '../pagination';

function params(entries: Record<string, string>) {
  return new URLSearchParams(entries);
}

describe('parsePaginationParams', () => {
  it('defaults when params are missing', () => {
    expect(parsePaginationParams(params({}))).toEqual({ limit: 50, offset: 0 });
  });

  it('falls back to defaults for non-numeric values', () => {
    expect(parsePaginationParams(params({ limit: 'abc', offset: 'xyz' }))).toEqual({
      limit: 50,
      offset: 0,
    });
  });

  it('clamps negative limit to 1 and negative offset to 0', () => {
    expect(parsePaginationParams(params({ limit: '-5', offset: '-3' }))).toEqual({
      limit: 1,
      offset: 0,
    });
  });

  it('clamps limit to the maximum and truncates floats', () => {
    expect(parsePaginationParams(params({ limit: '9999', offset: '2.7' }))).toEqual({
      limit: 100,
      offset: 2,
    });
  });

  it('honors explicit bounds', () => {
    expect(
      parsePaginationParams(params({ limit: '10', offset: '20' }), { defaultLimit: 25, maxLimit: 30 }),
    ).toEqual({ limit: 10, offset: 20 });
    expect(
      parsePaginationParams(params({ limit: '999' }), { defaultLimit: 25, maxLimit: 30 }),
    ).toEqual({ limit: 30, offset: 0 });
  });
});
