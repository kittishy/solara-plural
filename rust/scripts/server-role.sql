-- Run as schema owner. Only the backend login may access these tables.
DO $server$
DECLARE
    t text;
BEGIN
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'solara_app') THEN
        RETURN; -- local owner-only installations
    END IF;
    IF EXISTS (
        SELECT FROM pg_roles
        WHERE rolname IN ('anon', 'authenticated', 'authenticator')
          AND pg_has_role(oid, 'solara_app', 'MEMBER')
    ) THEN
        RAISE EXCEPTION 'Unexpected membership in the server role';
    END IF;
    FOREACH t IN ARRAY ARRAY['rust_sessions','notification_sse_tokens','import_uploads'] LOOP
        EXECUTE format('GRANT SELECT, INSERT, UPDATE, DELETE ON public.%I TO solara_app', t);
        IF NOT EXISTS (
            SELECT FROM pg_policies WHERE schemaname = 'public'
              AND tablename = t AND policyname = 'solara_server_access'
        ) THEN
            EXECUTE format('CREATE POLICY solara_server_access ON public.%I FOR ALL TO solara_app USING (true) WITH CHECK (true)', t);
        END IF;
    END LOOP;
END $server$;
