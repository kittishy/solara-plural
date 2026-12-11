CREATE TABLE IF NOT EXISTS public.import_uploads (
    system_id text NOT NULL REFERENCES public.systems(id) ON DELETE CASCADE,
    upload_id uuid NOT NULL,
    total_bytes integer NOT NULL CHECK (total_bytes BETWEEN 1 AND 16777216),
    payload bytea NOT NULL DEFAULT '' CHECK (octet_length(payload) <= total_bytes),
    receipt text,
    expires_at timestamptz NOT NULL DEFAULT now() + interval '1 hour',
    PRIMARY KEY (system_id, upload_id)
);
CREATE INDEX IF NOT EXISTS import_uploads_expiry ON public.import_uploads(expires_at);
ALTER TABLE public.import_uploads ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON public.import_uploads FROM PUBLIC;
DO $$
BEGIN
    IF EXISTS (SELECT FROM pg_roles WHERE rolname = 'anon') THEN
        REVOKE ALL ON public.import_uploads FROM anon;
    END IF;
    IF EXISTS (SELECT FROM pg_roles WHERE rolname = 'authenticated') THEN
        REVOKE ALL ON public.import_uploads FROM authenticated;
    END IF;
END $$;
