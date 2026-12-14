#!/usr/bin/env bash
# Native pg_dump/pg_restore rehearsal against a disposable PostgreSQL service.
#
# Creates two throwaway databases on the PostgreSQL endpoint given by
# PGHOST/PGPORT/PGUSER/PGPASSWORD (the existing Rust CI service), seeds the
# source exclusively through the application HTTP API (scripts/restore-smoke.mjs),
# dumps it with pg_dump (custom format), restores into a brand-new empty
# database with pg_restore, then verifies data digests, schema fingerprints and
# an authenticated smoke of the real server binary against the restored DB.
#
# Isolation rules: database names are the fixed literals below, no hosted or
# production endpoint is ever contacted (everything goes through PG* env), and
# no DSN is printed. Both databases are dropped on exit unless
# RESTORE_REHEARSAL_KEEP=1.
#
# Client/server version match: a pg_dump newer than the server can emit
# settings the server rejects on restore (e.g. transaction_timeout against
# PG16). If the host client major exceeds the server major and Docker is
# available, the client tools run from the service image itself
# (postgres:16-alpine, RESTORE_PG_CLIENT_IMAGE) on the host network.
set -euo pipefail

SRC_DB="solara_restore_src"
DST_DB="solara_restore_dst"
PORT_SRC="${RESTORE_REHEARSAL_PORT_SRC:-39191}"
PORT_DST="${RESTORE_REHEARSAL_PORT_DST:-39192}"
TMP_DIR="${RESTORE_REHEARSAL_TMP:-$(mktemp -d)}"
mkdir -p "$TMP_DIR"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUST_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) SERVER_BIN="$RUST_DIR/target/debug/solara-server.exe" ;;
  *) SERVER_BIN="$RUST_DIR/target/debug/solara-server" ;;
esac

: "${PGHOST:?PGHOST is required (disposable PostgreSQL host)}"
: "${PGPORT:?PGPORT is required}"
: "${PGUSER:?PGUSER is required}"
: "${PGPASSWORD:?PGPASSWORD is required}"
export PGCONNECT_TIMEOUT="${PGCONNECT_TIMEOUT:-5}"

SERVER_PID=""
cleanup() {
  if [ -n "$SERVER_PID" ]; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
    SERVER_PID=""
  fi
  if [ "${RESTORE_REHEARSAL_KEEP:-0}" != "1" ]; then
    PGDATABASE=postgres psql -X -q -c "DROP DATABASE IF EXISTS $DST_DB WITH (FORCE)" >/dev/null 2>&1 || true
    PGDATABASE=postgres psql -X -q -c "DROP DATABASE IF EXISTS $SRC_DB WITH (FORCE)" >/dev/null 2>&1 || true
  fi
}
trap cleanup EXIT

step() { printf '\n== %s ==\n' "$1"; }

urlencode() {
  local s="$1" out="" i c esc
  for ((i = 0; i < ${#s}; i++)); do
    c="${s:i:1}"
    case "$c" in
      [A-Za-z0-9._~-]) out="$out$c" ;;
      *) printf -v esc '%%%02X' "'$c"; out="$out$esc" ;;
    esac
  done
  printf '%s' "$out"
}

server_dsn() { # $1 = database name; printed nowhere except into the child env
  printf 'postgres://%s:%s@%s:%s/%s' \
    "$(urlencode "$PGUSER")" "$(urlencode "$PGPASSWORD")" \
    "$(urlencode "$PGHOST")" "$PGPORT" "$1"
}

wait_for_postgres() {
  local attempt
  for attempt in $(seq 1 30); do
    if pg_isready -h "$PGHOST" -p "$PGPORT" >/dev/null 2>&1; then
      return 0
    fi
    sleep 1
  done
  echo "PostgreSQL at configured PG endpoint did not become ready" >&2
  return 1
}

reset_database() { # $1 = name; schema is NOT applied here
  PGDATABASE=postgres psql -X -q -v ON_ERROR_STOP=1 \
    -c "DROP DATABASE IF EXISTS $1 WITH (FORCE)" \
    -c "CREATE DATABASE $1" >/dev/null
}

apply_schema() { # $1 = database name
  (cd "$RUST_DIR" && node scripts/test-schema.mjs) |
    PGDATABASE="$1" psql -X -q --single-transaction -v ON_ERROR_STOP=1 >/dev/null
  PGDATABASE="$1" psql -X -q -v ON_ERROR_STOP=1 -f "$RUST_DIR/scripts/check-private-schema.sql" >/dev/null
}

start_server() { # $1 = database, $2 = port, $3 = log file
  SOLARA_RUST_DATABASE_URL="$(server_dsn "$1")" \
  SOLARA_BIND_HOST=127.0.0.1 PORT="$2" \
    "$SERVER_BIN" >"$3" 2>&1 &
  SERVER_PID=$!
  local attempt
  for attempt in $(seq 1 60); do
    if curl -fsS "http://127.0.0.1:$2/health" >/dev/null 2>&1; then
      return 0
    fi
    if ! kill -0 "$SERVER_PID" 2>/dev/null; then
      echo "server exited during startup; log tail (DSNs redacted):" >&2
      tail -20 "$3" 2>/dev/null | sed -E 's/postgres(ql)?:\/\/[^ ]+/postgres:\/\/[redacted]/g' >&2 || true
      return 1
    fi
    sleep 1
  done
  echo "server on port $2 did not become healthy" >&2
  return 1
}

stop_server() {
  if [ -n "$SERVER_PID" ]; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
    SERVER_PID=""
  fi
}

db_digests() { # $1 = database, $2 = output file: table|count|md5-of-ordered-row-texts
  local db="$1" out="$2" tables t line
  : >"$out"
  tables="$(PGDATABASE="$db" psql -X -At -v ON_ERROR_STOP=1 -c \
    "SELECT table_name FROM information_schema.tables
     WHERE table_schema='public' AND table_type='BASE TABLE' ORDER BY table_name")"
  for t in $tables; do
    case "$t" in
      *[!a-z0-9_]*)
        echo "unexpected table name: $t" >&2
        return 1
        ;;
    esac
    line="$(PGDATABASE="$db" psql -X -At -F '|' -v ON_ERROR_STOP=1 -c \
      "SELECT (SELECT count(*) FROM public.\"$t\") || '|' ||
              COALESCE((SELECT md5(string_agg(md5(x::text), ',' ORDER BY md5(x::text)))
                          FROM public.\"$t\" x), 'empty')")"
    printf '%s|%s\n' "$t" "$line" >>"$out"
  done
}

db_schema_fingerprint() { # $1 = database; prints sha256 hex only
  (
    PGDATABASE="$1" psql -X -At -F '|' -v ON_ERROR_STOP=1 -c \
      "SELECT table_name||'|'||column_name||'|'||ordinal_position||'|'||data_type||'|'||
              COALESCE(udt_name,'')||'|'||is_nullable||'|'||COALESCE(column_default,'')
         FROM information_schema.columns WHERE table_schema='public'
        ORDER BY table_name, ordinal_position" || exit 1
    PGDATABASE="$1" psql -X -At -F '|' -v ON_ERROR_STOP=1 -c \
      "SELECT tablename||'|'||indexname||'|'||indexdef FROM pg_indexes
        WHERE schemaname='public' ORDER BY tablename, indexname" || exit 1
    PGDATABASE="$1" psql -X -At -F '|' -v ON_ERROR_STOP=1 -c \
      "SELECT c.conname||'|'||rel.relname||'|'||c.contype::text||'|'||pg_get_constraintdef(c.oid)
         FROM pg_constraint c
         JOIN pg_class rel ON rel.oid = c.conrelid
         JOIN pg_namespace n ON n.oid = rel.relnamespace
        WHERE n.nspname='public' ORDER BY 1" || exit 1
    PGDATABASE="$1" psql -X -At -F '|' -v ON_ERROR_STOP=1 -c \
      "SELECT sequencename||'|'||data_type FROM pg_sequences
        WHERE schemaname='public' ORDER BY 1" || exit 1
  ) | sha256sum | cut -d" " -f1
}

prefer_version_matched_client() {
  # A pg_dump newer than the server can emit settings the older server
  # rejects on restore (e.g. transaction_timeout, PG17+ GUC, against PG16).
  # Prefer an explicitly installed client matching the service major (16).
  if [ -x /usr/lib/postgresql/16/bin/pg_dump ] && [ -x /usr/lib/postgresql/16/bin/pg_restore ]; then
    PATH="/usr/lib/postgresql/16/bin:$PATH"
    export PATH
  fi
}

CLIENT_MODE="host"
CLIENT_IMAGE="${RESTORE_PG_CLIENT_IMAGE:-postgres:16-alpine}"

client_host() {
  if [ "$CLIENT_MODE" = "docker" ] && [ "$PGHOST" = "localhost" ]; then
    printf '127.0.0.1'
  else
    printf '%s' "$PGHOST"
  fi
}

client_path() { # $1 = host path under TMP_DIR
  if [ "$CLIENT_MODE" = "docker" ]; then
    printf '/restore-work/%s' "$(basename -- "$1")"
  else
    printf '%s' "$1"
  fi
}

run_client() { # $1 = pg_dump|pg_restore, rest = args (connection opts at call sites)
  local tool="$1"
  shift
  if [ "$CLIENT_MODE" = "docker" ]; then
    # --entrypoint bypasses the image's docker-entrypoint.sh (which expects
    # a postgres server command); host networking reaches the CI service.
    docker run --rm --entrypoint "$tool" --network host -e PGPASSWORD \
      -v "$TMP_DIR:/restore-work" "$CLIENT_IMAGE" "$@"
  else
    "$tool" "$@"
  fi
}

CLIENT_CONN_ARGS=()
set_client_conn_args() { # connection options for dump/restore call sites
  CLIENT_CONN_ARGS=(-h "$(client_host)" -p "$PGPORT" -U "$PGUSER")
}

decide_client_mode() {
  # A pg_dump newer than the server can emit settings the older server
  # rejects on restore (e.g. transaction_timeout, PG17+ GUC, against PG16).
  # When the host client is newer than the server, run the client tools from
  # the same image as the service (postgres:16-alpine by default) via Docker
  # on the host network, so client and server majors always match.
  local server_num client_major server_major
  server_num="$(PGDATABASE=postgres psql -X -At -v ON_ERROR_STOP=1 -c 'SHOW server_version_num')"
  server_major=$((server_num / 10000))
  client_major="$(pg_dump --version | grep -oE '[0-9]+' | head -1)"
  [ -n "$client_major" ] || client_major=999
  echo "server major=$server_major host pg_dump major=$client_major"
  if [ "$client_major" -le "$server_major" ]; then
    CLIENT_MODE="host"
    return 0
  fi
  if command -v docker >/dev/null 2>&1 && docker info >/dev/null 2>&1; then
    CLIENT_MODE="docker"
    echo "host client newer than server; using $CLIENT_IMAGE client tools via docker"
    return 0
  fi
  echo "FAIL pg_dump major ($client_major) is newer than server major ($server_major)" >&2
  echo "and Docker is unavailable to run the version-matched client image." >&2
  echo "Install a client with major <= $server_major (e.g. /usr/lib/postgresql/16/bin) and retry." >&2
  return 1
}

spot_counts() { # $1 = database; prints counts only for the seeded tables
  PGDATABASE="$1" psql -X -At -F '|' -v ON_ERROR_STOP=1 -c \
    "SELECT 'systems', count(*) FROM public.systems
     UNION ALL SELECT 'members', count(*) FROM public.members
     UNION ALL SELECT 'system_notes', count(*) FROM public.system_notes
     UNION ALL SELECT 'front_entries', count(*) FROM public.front_entries
     UNION ALL SELECT 'rust_sessions', count(*) FROM public.rust_sessions
     UNION ALL SELECT 'app_settings', count(*) FROM public.app_settings
     ORDER BY 1" | tr '\n' ' '
  printf '\n'
}

prefer_version_matched_client

step "wait for disposable PostgreSQL"
wait_for_postgres
echo "postgresql endpoint ready (host/port from PG* env)"

decide_client_mode
set_client_conn_args

step "client tool versions"
run_client pg_dump --version | head -1
run_client pg_restore --version | head -1
psql --version | head -1

step "create source database and apply schema"
reset_database "$SRC_DB"
apply_schema "$SRC_DB"
echo "schema applied to source database"

step "build server binary"
cargo build --locked --manifest-path "$RUST_DIR/Cargo.toml" -p solara-server >/dev/null
echo "server binary built"

step "seed source exclusively through the application API"
start_server "$SRC_DB" "$PORT_SRC" "$TMP_DIR/server-src.log"
RESTORE_SMOKE_BASE_URL="http://127.0.0.1:$PORT_SRC" \
RESTORE_SMOKE_STATE="$TMP_DIR/smoke-state.json" \
  node "$RUST_DIR/scripts/restore-smoke.mjs" seed
stop_server
echo "seed spot counts (source): $(spot_counts "$SRC_DB")"

step "capture source data digests and schema fingerprint"
db_digests "$SRC_DB" "$TMP_DIR/digests-src.txt"
SRC_FP="$(db_schema_fingerprint "$SRC_DB")"
echo "source tables fingerprinted: $(wc -l <"$TMP_DIR/digests-src.txt" | tr -d ' ')"
echo "source schema fingerprint: $SRC_FP"

step "pg_dump source (custom format)"
DUMP_FILE="$TMP_DIR/solara-restore.dump"
run_client pg_dump -d "$SRC_DB" -Fc --no-owner --no-privileges "${CLIENT_CONN_ARGS[@]}" -f "$(client_path "$DUMP_FILE")"
echo "dump bytes: $(wc -c <"$DUMP_FILE" | tr -d ' ')"
echo "dump sha256: $(sha256sum "$DUMP_FILE" | cut -d" " -f1)"
echo "dump toc entries: $(run_client pg_restore --list "$(client_path "$DUMP_FILE")" | wc -l | tr -d ' ')"

step "negative check: truncated dump is rejected"
head -c 64 "$DUMP_FILE" >"$TMP_DIR/truncated.dump"
if run_client pg_restore --list "$(client_path "$TMP_DIR/truncated.dump")" >/dev/null 2>&1; then
  echo "FAIL truncated dump was accepted by pg_restore --list" >&2
  exit 1
fi
echo "PASS truncated dump rejected"

step "create empty destination and pg_restore"
reset_database "$DST_DB"
run_client pg_restore --exit-on-error --no-owner --no-privileges "${CLIENT_CONN_ARGS[@]}" \
  --dbname="$DST_DB" "$(client_path "$DUMP_FILE")"
echo "restore completed into empty destination database"
echo "seed spot counts (destination): $(spot_counts "$DST_DB")"

step "verify destination data digests and schema fingerprint"
db_digests "$DST_DB" "$TMP_DIR/digests-dst.txt"
DST_FP="$(db_schema_fingerprint "$DST_DB")"
echo "destination schema fingerprint: $DST_FP"
if ! diff -u "$TMP_DIR/digests-src.txt" "$TMP_DIR/digests-dst.txt"; then
  echo "FAIL data digests differ between source and restored destination" >&2
  exit 1
fi
echo "PASS all table digests identical ($(wc -l <"$TMP_DIR/digests-dst.txt" | tr -d ' ') tables)"
if [ "$SRC_FP" != "$DST_FP" ]; then
  echo "FAIL schema fingerprints differ: src=$SRC_FP dst=$DST_FP" >&2
  exit 1
fi
echo "PASS schema fingerprints identical"

step "authenticated smoke against restored database"
# Public Android association only, scoped to this disposable server.
export TWA_PACKAGE_NAME=com.solara.plural
export TWA_SHA256_FINGERPRINTS=3F:2E:08:B7:60:91:E0:2B:58:75:F3:98:D6:81:CF:71:EB:17:B7:23:C6:A6:9E:EB:8F:4A:E8:AC:D5:9E:98:A1
start_server "$DST_DB" "$PORT_DST" "$TMP_DIR/server-dst.log"
RESTORE_SMOKE_BASE_URL="http://127.0.0.1:$PORT_DST" \
RESTORE_SMOKE_STATE="$TMP_DIR/smoke-state.json" \
  node "$RUST_DIR/scripts/restore-smoke.mjs" check
step "verify actual Rust login, PWA and TWA routes on restored server"
node "$RUST_DIR/scripts/web-release.mjs" "http://127.0.0.1:$PORT_DST"
stop_server

step "result"
echo "RESTORE_REHEARSAL_PASS dump_sha256=$(sha256sum "$DUMP_FILE" | cut -d" " -f1) schema_fingerprint=$SRC_FP"
