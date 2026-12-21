import { describe, expect, it } from 'vitest';
import {
  MAX_TEMP_SHARE_HOURS,
  friendSharePresets,
  isShareActive,
  parseFriendSharePreset,
  parseShareDurationHours,
  parseShareExpiresAt,
  resolveShare,
  defaultShareForOwner,
  resolveFriendDefault,
  serializeFriendDefault,
  shareForConfirmedFriend,
  serializeShareFieldVisibility,
  shareExpiryFromHours,
  visibleMemberFromShare,
  type FriendShareRow,
} from '@/lib/friend-visibility';

const NOW = new Date('2026-12-16T12:00:00.000Z');

const member = {
  id: 'mem-1',
  name: 'Ana',
  pronouns: 'ela/dela',
  avatarUrl: 'https://example.test/ana.png',
  description: 'Gosta de chá',
  color: '#ff8800',
  role: 'protetora',
  tags: JSON.stringify(['calma', 'arte']),
  isArchived: 0,
};

function share(overrides: Partial<FriendShareRow> = {}): FriendShareRow {
  return {
    memberId: 'mem-1',
    visibility: 'profile',
    fieldVisibility: JSON.stringify({
      pronouns: true,
      description: true,
      avatarUrl: true,
      color: true,
      role: true,
      tags: true,
      notes: false,
    }),
    ...overrides,
  };
}

describe('friend visibility presets', () => {
  it('exposes private, essential, profile and full presets', () => {
    expect(parseFriendSharePreset('private')).toBe('private');
    expect(parseFriendSharePreset('essential')).toBe('essential');
    expect(parseFriendSharePreset('profile')).toBe('profile');
    expect(parseFriendSharePreset('full')).toBe('full');
    expect(parseFriendSharePreset('hidden')).toBeNull();
    expect(parseFriendSharePreset(42)).toBeNull();
  });

  it('keeps the essential preset minimal and explicit', () => {
    const essential = friendSharePresets.essential;
    expect(essential.visibility).toBe('profile');
    expect(essential.fieldVisibility).toEqual({
      pronouns: true,
      description: false,
      avatarUrl: true,
      color: true,
      role: false,
      tags: false,
      notes: false,
    });
  });

  it('shares all six profile fields in full mode while keeping notes private', () => {
    expect(friendSharePresets.private.visibility).toBe('hidden');
    expect(friendSharePresets.full.visibility).toBe('full');
    expect(friendSharePresets.full.fieldVisibility).toEqual({
      pronouns: true,
      description: true,
      avatarUrl: true,
      color: true,
      role: true,
      tags: true,
      notes: false,
    });
  });
});

describe('share duration parsing', () => {
  it('treats missing values as no expiry', () => {
    expect(parseShareDurationHours(undefined)).toEqual({ ok: true, hours: null });
    expect(parseShareDurationHours(null)).toEqual({ ok: true, hours: null });
  });

  it('accepts whole hours within the allowed window', () => {
    expect(parseShareDurationHours(1)).toEqual({ ok: true, hours: 1 });
    expect(parseShareDurationHours(24)).toEqual({ ok: true, hours: 24 });
    expect(parseShareDurationHours(MAX_TEMP_SHARE_HOURS)).toEqual({
      ok: true,
      hours: MAX_TEMP_SHARE_HOURS,
    });
  });

  it('rejects invalid durations', () => {
    for (const value of [0, -1, 1.5, MAX_TEMP_SHARE_HOURS + 1, '24', Number.NaN, true]) {
      expect(parseShareDurationHours(value), String(value)).toEqual({ ok: false });
    }
  });

  it('computes expiry from hours without mutating the base date', () => {
    const expiry = shareExpiryFromHours(24, NOW);
    expect(expiry.toISOString()).toBe('2026-12-17T12:00:00.000Z');
    expect(NOW.toISOString()).toBe('2026-12-16T12:00:00.000Z');
  });
});

describe('share field visibility serialization and expiry metadata', () => {
  it('round-trips field visibility without adding expiry by default', () => {
    const json = serializeShareFieldVisibility(friendSharePresets.essential.fieldVisibility);
    expect(JSON.parse(json)).not.toHaveProperty('expiresAt');
    expect(parseShareExpiresAt(json)).toBeNull();
  });

  it('embeds expiresAt without changing the boolean fields', () => {
    const expiry = new Date('2026-12-17T12:00:00.000Z');
    const json = serializeShareFieldVisibility(friendSharePresets.essential.fieldVisibility, expiry);
    expect(parseShareExpiresAt(json)?.toISOString()).toBe(expiry.toISOString());
    const parsed = JSON.parse(json) as Record<string, unknown>;
    expect(parsed.pronouns).toBe(true);
    expect(parsed.description).toBe(false);
  });

  it('ignores malformed expiry metadata', () => {
    expect(parseShareExpiresAt(null)).toBeNull();
    expect(parseShareExpiresAt('not json')).toBeNull();
    expect(parseShareExpiresAt('[]')).toBeNull();
    expect(parseShareExpiresAt(JSON.stringify({ expiresAt: 123 }))).toBeNull();
    expect(parseShareExpiresAt(JSON.stringify({ expiresAt: 'not-a-date' }))).toBeNull();
  });
});

describe('resolveShare', () => {
  it('treats missing shares as hidden', () => {
    const resolved = resolveShare(undefined, NOW);
    expect(resolved.effectiveVisibility).toBe('hidden');
    expect(resolved.expired).toBe(false);
    expect(resolved.expiresAt).toBeNull();
  });

  it('keeps active permanent shares active', () => {
    const resolved = resolveShare(share(), NOW);
    expect(resolved.effectiveVisibility).toBe('profile');
    expect(resolved.storedVisibility).toBe('profile');
    expect(resolved.expired).toBe(false);
    expect(resolved.fieldVisibility.description).toBe(true);
  });

  it('hides expired shares while preserving metadata for the owner', () => {
    const expiry = new Date('2026-12-16T11:59:59.000Z');
    const resolved = resolveShare(
      share({
        visibility: 'full',
        fieldVisibility: serializeShareFieldVisibility(friendSharePresets.full.fieldVisibility, expiry),
      }),
      NOW,
    );
    expect(resolved.effectiveVisibility).toBe('hidden');
    expect(resolved.storedVisibility).toBe('full');
    expect(resolved.expired).toBe(true);
    expect(resolved.expiresAt?.toISOString()).toBe(expiry.toISOString());
    expect(resolved.fieldVisibility.pronouns).toBe(false);
  });

  it('treats expiry equal to now as expired', () => {
    const resolved = resolveShare(
      share({
        fieldVisibility: serializeShareFieldVisibility(friendSharePresets.profile.fieldVisibility, NOW),
      }),
      NOW,
    );
    expect(resolved.effectiveVisibility).toBe('hidden');
    expect(resolved.expired).toBe(true);
  });

  it('does not flag hidden stored shares as expired', () => {
    const resolved = resolveShare(
      share({
        visibility: 'hidden',
        fieldVisibility: serializeShareFieldVisibility(
          friendSharePresets.private.fieldVisibility,
          new Date('2026-12-16T11:00:00.000Z'),
        ),
      }),
      NOW,
    );
    expect(resolved.effectiveVisibility).toBe('hidden');
    expect(resolved.expired).toBe(false);
  });

  it('falls back to hidden for unknown visibility values', () => {
    expect(resolveShare(share({ visibility: 'public' }), NOW).effectiveVisibility).toBe('hidden');
  });

  it('reports activity through isShareActive', () => {
    expect(isShareActive(share(), NOW)).toBe(true);
    expect(isShareActive(share({ visibility: 'hidden' }), NOW)).toBe(false);
    expect(isShareActive(null, NOW)).toBe(false);
  });
});

describe('visibleMemberFromShare', () => {
  it('respects an explicit allowlist even for full shares', () => {
    const record = visibleMemberFromShare(
      member,
      share({ visibility: 'full', fieldVisibility: JSON.stringify({ description: true }) }),
      NOW,
    );
    expect(record).toMatchObject({
      description: member.description,
      pronouns: null,
      avatarUrl: null,
      role: null,
      tags: [],
      color: null,
    });
  });
  it('does not fall back to public fields when all flags are invalid', () => {
    expect(
      visibleMemberFromShare(
        member,
        share({ fieldVisibility: JSON.stringify({ description: 'false' }) }),
        NOW,
      ),
    ).toBeNull();
  });
  it('returns null for archived members', () => {
    expect(visibleMemberFromShare({ ...member, isArchived: 1 }, share(), NOW)).toBeNull();
  });

  it('returns null without a matching active share', () => {
    expect(visibleMemberFromShare(member, undefined, NOW)).toBeNull();
    expect(visibleMemberFromShare(member, share({ memberId: 'other' }), NOW)).toBeNull();
    expect(visibleMemberFromShare(member, share({ visibility: 'hidden' }), NOW)).toBeNull();
  });

  it('returns null when the temporary share expired', () => {
    const expired = share({
      fieldVisibility: serializeShareFieldVisibility(
        friendSharePresets.full.fieldVisibility,
        new Date('2026-12-16T11:00:00.000Z'),
      ),
    });
    expect(visibleMemberFromShare(member, expired, NOW)).toBeNull();
  });

  it('filters every field according to the essential preset', () => {
    const visible = visibleMemberFromShare(
      member,
      share({
        fieldVisibility: serializeShareFieldVisibility(friendSharePresets.essential.fieldVisibility),
      }),
      NOW,
    );
    expect(visible).toEqual({
      id: 'mem-1',
      name: 'Ana',
      pronouns: 'ela/dela',
      avatarUrl: 'https://example.test/ana.png',
      description: null,
      color: '#ff8800',
      role: null,
      tags: [],
      visibility: 'profile',
      expiresAt: null,
    });
  });

  it('keeps full public fields and parses tags without exposing notes', () => {
    const visible = visibleMemberFromShare(
      member,
      share({
        visibility: 'full',
        fieldVisibility: serializeShareFieldVisibility(
          friendSharePresets.full.fieldVisibility,
          new Date('2026-12-17T12:00:00.000Z'),
        ),
      }),
      NOW,
    );
    expect(visible).not.toBeNull();
    expect(visible).not.toHaveProperty('notes');
    expect(visible?.description).toBe('Gosta de chá');
    expect(visible?.role).toBe('protetora');
    expect(visible?.tags).toEqual(['calma', 'arte']);
    expect(visible?.visibility).toBe('full');
    expect(visible?.expiresAt).toBe('2026-12-17T12:00:00.000Z');
  });

  it('tolerates malformed tags payloads', () => {
    const visible = visibleMemberFromShare({ ...member, tags: '{bad' }, share(), NOW);
    expect(visible?.tags).toEqual([]);
  });
});
describe('corrupt grants', () => {
  it.each(['not-a-date', '2035', '2035-02-31T15:30:00.000Z', true, 123, null])(
    'hides malformed expiry %j',
    (expiresAt) => {
      expect(isShareActive(share({ fieldVisibility: JSON.stringify({ expiresAt }) }), NOW)).toBe(false);
    },
  );
});

describe('default sharing for confirmed friends', () => {
  const confirmedPair = 'accepted-friendship';

  it('does not infer permission from a missing friendship', () => {
    expect(isShareActive(shareForConfirmedFriend(member.id, undefined, '', null))).toBe(false);
    expect(isShareActive(shareForConfirmedFriend(member.id, undefined, ' ', null))).toBe(false);
    expect(isShareActive(undefined)).toBe(false);
  });

  it('defaults a missing grant to full for any confirmed friendship, excluding notes and archived members', () => {
    const record = { ...member, notes: 'private' };
    const grant = shareForConfirmedFriend(member.id, undefined, confirmedPair, null);
    expect(visibleMemberFromShare(record, grant)).toMatchObject({
      visibility: 'full',
      role: member.role,
      description: member.description,
      tags: ['calma', 'arte'],
    });
    expect(visibleMemberFromShare(record, grant)).not.toHaveProperty('notes');
    expect(visibleMemberFromShare({ ...record, isArchived: 1 }, grant)).toBeNull();
  });

  it('never overrides hidden, expired, mismatched, restricted or malformed grants', () => {
    for (const row of [
      share({ visibility: 'hidden' }),
      share({ fieldVisibility: '{' }),
      share({ fieldVisibility: '{"pronouns":true,"expiresAt":false}' }),
      share({ fieldVisibility: '{"pronouns":true,"description":"no"}' }),
      share({ fieldVisibility: serializeShareFieldVisibility(friendSharePresets.full.fieldVisibility, NOW) }),
      share({ memberId: 'other' }),
    ]) {
      expect(isShareActive(shareForConfirmedFriend(member.id, row, confirmedPair, null), NOW)).toBe(false);
    }
    expect(shareForConfirmedFriend(member.id, share(), confirmedPair, null)).toEqual(share());
  });
});


describe('directional defaults', () => {
  it('separates both directions and rejects unrelated owners', () => {
    const pair = {
      systemAId: 'a', systemBId: 'b',
      defaultShareA: serializeFriendDefault('hidden', friendSharePresets.private.fieldVisibility),
      defaultShareB: null,
    };
    expect(resolveFriendDefault(defaultShareForOwner(pair, 'a')).effectiveVisibility).toBe('hidden');
    expect(resolveFriendDefault(defaultShareForOwner(pair, 'b')).effectiveVisibility).toBe('full');
    expect(resolveFriendDefault(defaultShareForOwner(pair, 'other')).effectiveVisibility).toBe('hidden');
  });

  it('uses one allowlist for current, future and imported members, except for explicit choices', () => {
    const preset = serializeFriendDefault('profile', friendSharePresets.essential.fieldVisibility);
    for (const id of ['existing', 'new', 'imported']) {
      const row = shareForConfirmedFriend(id, undefined, 'pair', preset);
      expect(visibleMemberFromShare({ ...member, id }, row, NOW)).toMatchObject({
        pronouns: member.pronouns, description: null, role: null, tags: [],
      });
    }
    const hidden = serializeFriendDefault('hidden', friendSharePresets.private.fieldVisibility);
    expect(isShareActive(shareForConfirmedFriend(member.id, undefined, 'pair', hidden))).toBe(false);
    expect(isShareActive(shareForConfirmedFriend(member.id, share(), 'pair', hidden))).toBe(true);
    for (const row of [
      share({ visibility: 'hidden' }),
      share({ fieldVisibility: 'malformed' }),
      share({ fieldVisibility: serializeShareFieldVisibility(friendSharePresets.full.fieldVisibility, NOW) }),
    ]) {
      expect(isShareActive(shareForConfirmedFriend(member.id, row, 'pair', preset), NOW)).toBe(false);
    }
  });

  it.each(['', '{bad', '[]', 'null', '{}', '{"visibility":"full","fieldVisibility":null}',
    '{"visibility":"profile","fieldVisibility":{"role":true}}',
    '{"visibility":"full","fieldVisibility":{"pronouns":"yes"}}',
  ])('fails closed on malformed defaults %s', (input) => {
    expect(resolveFriendDefault(input).effectiveVisibility).toBe('hidden');
    expect(isShareActive(shareForConfirmedFriend(member.id, undefined, 'pair', input))).toBe(false);
  });
});
