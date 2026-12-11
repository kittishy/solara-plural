import { readFile } from "node:fs/promises";

const migrations = new URL("../../drizzle/migrations/", import.meta.url);
const journal = JSON.parse(await readFile(new URL("meta/_journal.json", migrations), "utf8"));

// The legacy hardening SQL is applied outside the PostgreSQL journal by the web release.
const files = journal.entries.map(({ tag }) => new URL(tag + ".sql", migrations));
files.push(new URL("0003_solara_db_hardening.sql", migrations));
files.push(new URL("../auth/sql/sessions.sql", import.meta.url));
files.push(new URL("../store/sql/notification_sse_tokens.sql", import.meta.url));
files.push(new URL("../store/sql/import_uploads.sql", import.meta.url));

for (const file of files) {
  process.stdout.write(await readFile(file, "utf8"));
  process.stdout.write("\n");
}
