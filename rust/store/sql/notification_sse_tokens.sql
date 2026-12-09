-- Additive table for SSE bearer tokens (hash-only storage, 30-min TTL).
-- Apply to the target database before enabling the token path of
-- GET /api/notifications/stream; the cookie path works without it.
CREATE TABLE IF NOT EXISTS public.notification_sse_tokens (
    token_hash text PRIMARY KEY CHECK (char_length(token_hash) = 64),
    system_id text NOT NULL REFERENCES public.systems(id) ON DELETE CASCADE,
    expires_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS notification_sse_tokens_expiry
    ON public.notification_sse_tokens(expires_at);
CREATE INDEX IF NOT EXISTS notification_sse_tokens_system
    ON public.notification_sse_tokens(system_id);
ALTER TABLE public.notification_sse_tokens ENABLE ROW LEVEL SECURITY;
REVOKE ALL PRIVILEGES ON public.notification_sse_tokens FROM PUBLIC;
DO $$
BEGIN
    IF EXISTS (SELECT FROM pg_roles WHERE rolname = 'anon') THEN
        REVOKE ALL ON public.notification_sse_tokens FROM anon;
    END IF;
    IF EXISTS (SELECT FROM pg_roles WHERE rolname = 'authenticated') THEN
        REVOKE ALL ON public.notification_sse_tokens FROM authenticated;
    END IF;
END $$;
