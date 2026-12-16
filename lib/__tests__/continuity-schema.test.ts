import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const migration = readFileSync('drizzle/migrations/0006_continuity_records.sql', 'utf8');
const snapshot = JSON.parse(readFileSync('drizzle/migrations/meta/0006_snapshot.json', 'utf8'));
const gate = readFileSync('scripts/assert-production-schema.mjs', 'utf8');

describe('continuity records production protection', () => {
  it('enables RLS in the migration and Drizzle schema snapshot', () => {
    expect(migration).toMatch(/ALTER TABLE public\.continuity_records ENABLE ROW LEVEL SECURITY/i);
    expect(snapshot.tables['public.continuity_records'].isRLSEnabled).toBe(true);
    expect(snapshot.tables['public.continuity_records'].policies.continuity_server.to).toEqual(['solara_app']);
    expect(migration).toContain('FOR ALL TO solara_app USING (true) WITH CHECK (true)');
    expect(migration).toContain('GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE public.continuity_records TO solara_app');
    expect(migration).toContain("IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'solara_app')");
  });
  it('removes table access for PUBLIC and optional Supabase client roles', () => {
    for (const role of ['PUBLIC', 'anon', 'authenticated']) {
      expect(migration).toContain('REVOKE ALL ON TABLE public.continuity_records FROM ' + role);
    }
    for (const role of ['anon', 'authenticated']) {
      expect(migration).toContain("IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '" + role + "')");
    }
  });
  it('checks server access and row protection without reading customer rows', () => {
    expect(gate).toMatch(/from public\.continuity_records limit 0/i);
    expect(gate).toContain('relrowsecurity');
    expect(gate).toContain('row_security_active');
    expect(gate).toContain('has_table_privilege');
    expect(gate).toContain('protection?.safe !== true');
  });
});
