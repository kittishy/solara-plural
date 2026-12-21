import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { systemFriendships } from '@/lib/db/schema';

it('adds nullable directional fields without mutating existing friendships', () => {
  const path = 'drizzle/migrations/';
  const sql = readFileSync(path + '0007_friend_share_defaults.sql', 'utf8');
  const previous = JSON.parse(readFileSync(path + 'meta/0006_snapshot.json', 'utf8'));
  const snapshot = JSON.parse(readFileSync(path + 'meta/0007_snapshot.json', 'utf8'));
  const journal = JSON.parse(readFileSync(path + 'meta/_journal.json', 'utf8'));
  const gate = readFileSync('scripts/assert-production-schema.mjs', 'utf8');
  expect(journal.entries.at(-1)).toMatchObject({ idx: 7, tag: '0007_friend_share_defaults' });
  expect(snapshot.prevId).toBe(previous.id);
  expect(sql).not.toMatch(/DELETE|INSERT|UPDATE|DROP|NOT NULL/i);
  for (const column of [systemFriendships.defaultShareA, systemFriendships.defaultShareB]) {
    expect(column.notNull).toBe(false);
    expect(sql).toContain('ADD COLUMN IF NOT EXISTS ' + column.name + ' text');
    expect(snapshot.tables['public.system_friendships'].columns[column.name]).toMatchObject({
      name: column.name, type: 'text', notNull: false,
    });
    expect(gate).toContain(column.name);
  }
  expect(gate).toContain('from public.system_friendships limit 0');
  expect(gate).toContain('has_column_privilege');
});
