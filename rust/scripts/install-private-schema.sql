-- psql -X -f scripts/install-private-schema.sql using the schema owner's connection.
-- Existing Next schema required. Fail atomically on lock contention or unsafe grants.
\set ON_ERROR_STOP on
BEGIN;
SET LOCAL lock_timeout = '3s';
SET LOCAL statement_timeout = '30s';
\ir ../auth/sql/sessions.sql
\ir ../store/sql/notification_sse_tokens.sql
\ir ../store/sql/import_uploads.sql
\ir server-role.sql
\ir check-private-schema.sql
COMMIT;
