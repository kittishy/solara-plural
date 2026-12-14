-- Run as the application's database role after applying the three Rust migrations.
-- Does not access account data. An exception makes psql -v ON_ERROR_STOP=1 fail.
DO $$
DECLARE
    required_table text;
    target regclass;
BEGIN
    FOREACH required_table IN ARRAY ARRAY['rust_sessions', 'notification_sse_tokens', 'import_uploads'] LOOP
        target := to_regclass(format('public.%I', required_table));
        IF target IS NULL THEN
            RAISE EXCEPTION 'Missing public.%', required_table;
        END IF;
        IF NOT (SELECT relrowsecurity FROM pg_class WHERE oid = target) THEN
            RAISE EXCEPTION 'RLS disabled for public.%', required_table;
        END IF;
        -- The production login is not the owner. Allow only the dedicated
        -- server policy, never a public grant or a blanket BYPASSRLS role.
        IF row_security_active(target) AND (
            current_user <> 'solara_app'
            OR NOT EXISTS (
                SELECT FROM pg_policies
                WHERE schemaname = 'public' AND tablename = required_table
                  AND policyname = 'solara_server_access'
                  AND roles = ARRAY['solara_app']::name[]
                  AND cmd = 'ALL' AND permissive = 'PERMISSIVE'
                  AND qual = 'true' AND with_check = 'true'
            )
            OR EXISTS (
                SELECT FROM pg_policies
                WHERE schemaname = 'public' AND tablename = required_table
                  AND permissive = 'RESTRICTIVE'
            )
        ) THEN
            RAISE EXCEPTION 'RLS filters application role on public.%', required_table;
        END IF;
        IF EXISTS (
            SELECT FROM pg_roles
            WHERE rolname IN ('anon', 'authenticated', 'authenticator')
              AND pg_has_role(oid, current_user, 'MEMBER')
        ) THEN
            RAISE EXCEPTION 'Client inherits application access';
        END IF;
        IF EXISTS (
            SELECT FROM pg_class c,
                LATERAL aclexplode(coalesce(c.relacl, acldefault('r', c.relowner))) a
            WHERE c.oid = target AND a.grantee = 0
        ) OR EXISTS (
            SELECT FROM pg_roles p
            WHERE p.rolname IN ('anon', 'authenticated')
              AND has_table_privilege(p.oid, target, 'SELECT, INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER')
        ) THEN
            RAISE EXCEPTION 'Public client privileges on public.%', required_table;
        END IF;
        IF EXISTS (
            SELECT FROM unnest(ARRAY['SELECT','INSERT','UPDATE','DELETE']) privilege
            WHERE NOT has_table_privilege(current_user, target, privilege)
        ) THEN
            RAISE EXCEPTION 'Application role lacks table privileges on public.%', required_table;
        END IF;
    END LOOP;
END $$;
