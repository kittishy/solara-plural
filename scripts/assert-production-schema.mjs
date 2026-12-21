import postgres from 'postgres';

const EXPECTED_SCHEMA_VERSION = '20260913_03';

if (process.env.VERCEL_ENV !== 'production') {
  console.log('[schema-gate] non-production build; production schema assertion skipped');
  process.exit(0);
}

const url = process.env.SUPABASE_DATABASE_URL;
if (!url) {
  console.error('[schema-gate] SUPABASE_DATABASE_URL is required for production builds');
  process.exit(1);
}

const sql = postgres(url, {
  max: 1,
  idle_timeout: 2,
  connect_timeout: 8,
  prepare: false,
});

try {
  const rows = await sql`
    select value
    from public.app_settings
    where key = 'schema_version'
    limit 1
  `;
  const actual = rows[0]?.value ?? null;
  if (actual !== EXPECTED_SCHEMA_VERSION) {
    console.error(
      `[schema-gate] production database is behind: expected ${EXPECTED_SCHEMA_VERSION}, got ${actual ?? 'missing'}`
    );
    process.exitCode = 1;
  } else {
    // The previous release checks the same marker. Verify this additive
    // migration independently so deploying it also remains rollback-compatible.
    await sql`select pinned_note_id from public.systems limit 0`;
    await sql`select id, system_id, member_id, kind, title, body, date, extra, created_at, updated_at
              from public.continuity_records limit 0`;
    await sql`select default_share_a, default_share_b from public.system_friendships limit 0`;
    const [defaults] = await sql`
      select count(*) = 2 as ready
      from pg_attribute
      where attrelid = 'public.system_friendships'::regclass
        and attname in ('default_share_a', 'default_share_b')
        and not attisdropped and not attnotnull and atttypid = 'text'::regtype
        and has_column_privilege(current_user, attrelid, attname, 'UPDATE')
    `;
    if (defaults?.ready !== true) throw new Error('Missing or inaccessible friendship defaults');
    const [protection] = await sql`
      select c.relrowsecurity
        and has_table_privilege(current_user, c.oid, 'SELECT')
        and has_table_privilege(current_user, c.oid, 'INSERT')
        and has_table_privilege(current_user, c.oid, 'UPDATE')
        and has_table_privilege(current_user, c.oid, 'DELETE')
        and (not row_security_active(c.oid) or exists (
          select 1 from pg_policies p
          where p.schemaname = 'public' and p.tablename = 'continuity_records'
            and p.policyname = 'continuity_server' and p.cmd = 'ALL'
            and p.roles = array['solara_app']::name[]
            and pg_has_role(current_user, 'solara_app', 'USAGE')
            and p.qual = 'true' and p.with_check = 'true'
        ))
        and not exists (
          select 1 from pg_roles r where r.rolname in ('anon', 'authenticated')
            and has_table_privilege(r.oid, c.oid, 'SELECT, INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER')
        ) as safe
      from pg_class c where c.oid = 'public.continuity_records'::regclass
    `;
    if (protection?.safe !== true) throw new Error('Unsafe or inaccessible continuity_records');
    console.log(`[schema-gate] production schema ${actual} confirmed`);
  }
} catch (error) {
  console.error('[schema-gate] could not verify production schema', error);
  process.exitCode = 1;
} finally {
  await sql.end({ timeout: 2 });
}
