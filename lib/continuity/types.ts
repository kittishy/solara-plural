// Continuity records: system-scoped private activity/context entries.
// The kind list is the product contract shared by the API, clients, and tests.

export const CONTINUITY_KINDS = [
  'context',
  'handoff',
  'uncertain',
  'aware',
  'checkin',
  'letter',
  'board',
  'poll',
  'conditional',
  'thanks',
  'event',
  'task',
  'agreement',
  'inventory',
  'wish',
  'library',
  'diary',
  'comfort',
  'phrase',
  'orientation',
  'sensory',
  'profile',
  'memory',
  'relationship',
  'garden',
  'capsule',
  'space',
  'year',
  'preferences',
] as const;

export type ContinuityKind = (typeof CONTINUITY_KINDS)[number];

export const CONTINUITY_LIMITS = {
  titleMax: 200,
  bodyMax: 20_000,
  dateMax: 40,
  idMax: 128,
  extraJsonMax: 10_000,
  extraDepthMax: 8,
  extraKeysMax: 100,
  extraArrayMax: 100,
  extraStringMax: 4_000,
} as const;

export interface ContinuityRecordItem {
  id: string;
  kind: ContinuityKind;
  title: string;
  body: string;
  memberId: string | null;
  date: string | null;
  extra: Record<string, unknown>;
  createdAt: string;
  updatedAt: string;
}

export interface ContinuityCreateFields {
  kind: ContinuityKind;
  title: string;
  body: string;
  memberId: string | null;
  date: string | null;
  extra: Record<string, unknown>;
}

export interface ContinuityPatchFields {
  kind?: ContinuityKind;
  title?: string;
  body?: string;
  memberId?: string | null;
  date?: string | null;
  extra?: Record<string, unknown>;
}

export interface ContinuityPatch {
  id: string;
  fields: ContinuityPatchFields;
}
