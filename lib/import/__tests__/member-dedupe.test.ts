import { describe, expect, it } from 'vitest';
import { normalizeImportedMember, normalizeOptionalText } from '../member-dedupe';

describe('normalizeOptionalText with untrusted import input', () => {
  it('returns null for non-string values instead of throwing', () => {
    expect(normalizeOptionalText(123 as unknown as string)).toBeNull();
    expect(normalizeOptionalText({} as unknown as string)).toBeNull();
    expect(normalizeOptionalText(['a'] as unknown as string)).toBeNull();
  });

  it('normalizeImportedMember survives non-string optional fields', () => {
    const member = {
      name: 'Alex',
      pronouns: 42,
      role: null,
    } as unknown as Parameters<typeof normalizeImportedMember>[0];
    expect(() => normalizeImportedMember(member)).not.toThrow();
    expect(normalizeImportedMember(member).pronouns).toBeNull();
  });
});
