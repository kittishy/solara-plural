import {
  defaultFieldVisibilityForLevel,
  friendShareFieldKeys,
  parseFriendMemberVisibility,
  parseStoredFieldVisibilityJson,
  type FriendMemberFieldVisibility,
  type FriendMemberVisibility,
} from './friends';

// Temporary sharing metadata makes no schema migration necessary: the expiry
// timestamp lives beside the boolean flags inside the existing
// `field_visibility` JSON payload. Unknown keys are ignored by the legacy
// parser, and every friend-facing read goes through `resolveShare` so an
// expired share can never leak fields even if a stale row remains.
export const SHARE_EXPIRY_META_KEY = 'expiresAt';
export const MAX_TEMP_SHARE_HOURS = 24 * 30;
export const TEMP_SHARE_DURATION_HOURS = [1, 24, 168] as const;

export type FriendSharePresetId = 'private' | 'essential' | 'profile' | 'full';
export const friendSharePresetIds: readonly FriendSharePresetId[] = [
  'private',
  'essential',
  'profile',
  'full',
];

export type FriendSharePreset = {
  id: FriendSharePresetId;
  visibility: FriendMemberVisibility;
  fieldVisibility: FriendMemberFieldVisibility;
};

const essentialFieldVisibility: FriendMemberFieldVisibility = {
  pronouns: true,
  description: false,
  avatarUrl: true,
  color: true,
  role: false,
  tags: false,
  notes: false,
};

export const friendSharePresets: Record<FriendSharePresetId, FriendSharePreset> = {
  private: {
    id: 'private',
    visibility: 'hidden',
    fieldVisibility: defaultFieldVisibilityForLevel('hidden'),
  },
  essential: {
    id: 'essential',
    visibility: 'profile',
    fieldVisibility: essentialFieldVisibility,
  },
  profile: {
    id: 'profile',
    visibility: 'profile',
    fieldVisibility: { ...essentialFieldVisibility, description: true },
  },
  full: {
    id: 'full',
    visibility: 'full',
    fieldVisibility: defaultFieldVisibilityForLevel('full'),
  },
};

export function parseFriendSharePreset(value: unknown): FriendSharePresetId | null {
  if (typeof value !== 'string') return null;
  return (friendSharePresetIds as readonly string[]).includes(value)
    ? (value as FriendSharePresetId)
    : null;
}

export function friendSharePresetList(): FriendSharePreset[] {
  return friendSharePresetIds.map((id) => friendSharePresets[id]);
}

export type ParseShareDurationResult =
  | { ok: true; hours: number | null }
  | { ok: false };

export function parseShareDurationHours(value: unknown): ParseShareDurationResult {
  if (value === undefined || value === null) return { ok: true, hours: null };
  if (
    typeof value !== 'number' ||
    !Number.isInteger(value) ||
    value < 1 ||
    value > MAX_TEMP_SHARE_HOURS
  ) {
    return { ok: false };
  }
  return { ok: true, hours: value };
}

export function shareExpiryFromHours(hours: number, now: Date = new Date()): Date {
  return new Date(now.getTime() + hours * 60 * 60 * 1000);
}

export function serializeShareFieldVisibility(
  fieldVisibility: FriendMemberFieldVisibility,
  expiresAt: Date | null = null,
): string {
  const payload: Record<string, boolean | string> = {};
  for (const key of friendShareFieldKeys) {
    payload[key] = fieldVisibility[key];
  }
  if (expiresAt) {
    payload[SHARE_EXPIRY_META_KEY] = expiresAt.toISOString();
  }
  return JSON.stringify(payload);
}

export function parseShareExpiresAt(fieldVisibilityJson: string | null): Date | null {
  if (!fieldVisibilityJson) return null;
  try {
    const parsed: unknown = JSON.parse(fieldVisibilityJson);
    if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) return null;
    const raw = (parsed as Record<string, unknown>)[SHARE_EXPIRY_META_KEY];
    if (typeof raw !== 'string') return null;
    const date = new Date(raw);
    return Number.isFinite(date.getTime()) && raw === date.toISOString() ? date : null;
  } catch {
    return null;
  }
}

export type StoredShareLike = {
  visibility: string | null;
  fieldVisibility: string | null;
};

export type ResolvedShare = {
  effectiveVisibility: FriendMemberVisibility;
  storedVisibility: FriendMemberVisibility;
  fieldVisibility: FriendMemberFieldVisibility;
  expiresAt: Date | null;
  expired: boolean;
};

export function resolveShare(
  share: StoredShareLike | null | undefined,
  now: Date = new Date(),
): ResolvedShare {
  if (!share) {
    return {
      effectiveVisibility: 'hidden',
      storedVisibility: 'hidden',
      fieldVisibility: defaultFieldVisibilityForLevel('hidden'),
      expiresAt: null,
      expired: false,
    };
  }

  const storedVisibility = parseFriendMemberVisibility(share.visibility) ?? 'hidden';
  const expiresAt = parseShareExpiresAt(share.fieldVisibility);
  // A corrupt time limit must not turn a temporary grant into a permanent one.
  if (share.fieldVisibility && !expiresAt) {
    try {
      const raw: unknown = JSON.parse(share.fieldVisibility);
      if (!raw || typeof raw !== 'object' || Array.isArray(raw) || SHARE_EXPIRY_META_KEY in raw) return resolveShare(null, now);
    } catch { return resolveShare(null, now); }
  }
  const expired = storedVisibility !== 'hidden' && Boolean(
    expiresAt && expiresAt.getTime() <= now.getTime(),
  );
  const effectiveVisibility: FriendMemberVisibility =
    storedVisibility === 'hidden' || expired ? 'hidden' : storedVisibility;

  const fieldVisibility = effectiveVisibility === 'hidden'
    ? defaultFieldVisibilityForLevel('hidden')
    : parseStoredFieldVisibilityJson(share.fieldVisibility, effectiveVisibility);

  return {
    effectiveVisibility,
    storedVisibility,
    fieldVisibility,
    expiresAt,
    expired,
  };
}

export function isShareActive(
  share: StoredShareLike | null | undefined,
  now: Date = new Date(),
): boolean {
  return resolveShare(share, now).effectiveVisibility !== 'hidden';
}

export type ShareableMemberRecord = {
  id: string;
  name: string;
  pronouns: string | null;
  avatarUrl: string | null;
  description: string | null;
  color: string | null;
  role: string | null;
  tags: string | null;
  isArchived?: number | boolean | null;
};

export type FriendShareRow = {
  memberId: string;
  visibility: string;
  fieldVisibility: string | null;
};

export type VisibleFriendMember = {
  id: string;
  name: string;
  pronouns: string | null;
  avatarUrl: string | null;
  description: string | null;
  color: string | null;
  role: string | null;
  tags: string[];
  visibility: 'profile' | 'full';
  expiresAt: string | null;
};

export function parseMemberTagsJson(value: string | null): string[] {
  if (!value) return [];
  try {
    const parsed: unknown = JSON.parse(value);
    return Array.isArray(parsed)
      ? parsed.filter((tag): tag is string => typeof tag === 'string')
      : [];
  } catch {
    return [];
  }
}

// Single source of truth for what a friend may see about one member. Both the
// friend API routes and the owner-facing privacy preview call this function,
// so the preview can never drift from real enforcement.
export function visibleMemberFromShare<T extends ShareableMemberRecord>(
  member: T,
  share: FriendShareRow | undefined,
  now: Date = new Date(),
): VisibleFriendMember | null {
  if (member.isArchived === 1 || member.isArchived === true) return null;
  if (!share || share.memberId !== member.id) return null;

  const resolved = resolveShare(share, now);
  if (resolved.effectiveVisibility === 'hidden') return null;

  const fields = resolved.fieldVisibility;
  return {
    id: member.id,
    name: member.name,
    pronouns: fields.pronouns ? member.pronouns : null,
    avatarUrl: fields.avatarUrl ? member.avatarUrl : null,
    description: fields.description ? member.description : null,
    color: fields.color ? member.color : null,
    role: fields.role ? member.role : null,
    tags: fields.tags ? parseMemberTagsJson(member.tags) : [],
    visibility: resolved.effectiveVisibility,
    expiresAt: resolved.expiresAt ? resolved.expiresAt.toISOString() : null,
  };
}
