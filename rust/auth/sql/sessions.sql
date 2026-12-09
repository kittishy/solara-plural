CREATE TABLE IF NOT EXISTS public.rust_sessions (
    token_digest bytea PRIMARY KEY CHECK (octet_length(token_digest) = 32),
    system_id text NOT NULL REFERENCES public.systems(id) ON DELETE CASCADE,
    expires_at timestamptz NOT NULL
);
CREATE INDEX IF NOT EXISTS rust_sessions_expiry ON public.rust_sessions(expires_at);
CREATE INDEX IF NOT EXISTS rust_sessions_system ON public.rust_sessions(system_id);
ALTER TABLE public.rust_sessions ENABLE ROW LEVEL SECURITY;
REVOKE ALL PRIVILEGES ON public.rust_sessions FROM PUBLIC;
DO $$
BEGIN
    IF EXISTS (SELECT FROM pg_roles WHERE rolname = 'anon') THEN
        REVOKE ALL ON public.rust_sessions FROM anon;
    END IF;
    IF EXISTS (SELECT FROM pg_roles WHERE rolname = 'authenticated') THEN
        REVOKE ALL ON public.rust_sessions FROM authenticated;
    END IF;
END $$;
