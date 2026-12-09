import pathlib, re, json

MAIN = pathlib.Path(__file__).resolve().parents[3]
WT = pathlib.Path(__file__).resolve().parents[3]

# ---------- API routes ----------
rows = []
for route in sorted((MAIN / "app/api").rglob("route.ts")):
    text = route.read_text(encoding="utf-8", errors="replace")
    rel = route.parent.relative_to(MAIN / "app/api")
    path = "/api" + ("" if str(rel) == "." else "/" + rel.as_posix())
    methods = sorted(set(re.findall(r"export\s+(?:async\s+function|const)\s+(GET|POST|PUT|PATCH|DELETE)\b", text)))
    auth = "session/auth" if re.search(r"\bauth\b|session|getServerSession|requireAuth", text, re.I) else "—"
    fields = sorted(set(re.findall(r"\b(?:body|payload|input|parsed)\.(\w+)", text)))
    statuses = sorted(set(re.findall(r"status:\s*(\d{3})", text)))
    rows.append({
        "path": path, "methods": ",".join(m for m in ["GET","POST","PUT","PATCH","DELETE"] if m in methods),
        "auth": auth, "fields": ", ".join(fields) or "—", "statuses": "/".join(statuses) or "—",
    })

api_md = []
api_md.append("# API_CONTRACT.md — Contrato de API congelado (extração mecânica, 2026-12-08)\n")
api_md.append("Fonte: handlers atuais em `app/api/**/route.ts` na master @ `9a8af63`.")
api_md.append("Extração mecânica por script: métodos exportados, menção a sessão/auth, campos lidos de `body/payload/input/parsed.*` e status visíveis no texto.")
api_md.append("**Revisar fatia a fatia antes de implementar**: campos podem ter falsos positivos/negativos (ex.: validação via Zod em `lib/`).")
api_md.append("Este arquivo congela o *inventário*; o contrato fino (tipos, obrigatoriedade, erros) é fechado na fatia correspondente do `MIGRATION_PLAN.md` com testes golden dos dois lados.\n")
api_md.append("## Regras do envelope (verificadas no código Rust atual e nos handlers)")
api_md.append("- Sucesso: `{ success: true, data: ... }`; erro: `{ success: false, error: \"...\" }` (espelhado em `rust/server/src/notes_http.rs`).")
api_md.append("- `systemId`/dono vem **sempre da sessão**, nunca do corpo da requisição.")
api_md.append("- Rotas mutáveis exigem JSON; forms HTML (UI Rust) exigem proteção CSRF equivalente.")
api_md.append("- Respostas autenticadas: `Cache-Control: private, no-store` (já no middleware do server Rust).")
api_md.append("- IDs e timestamps seguem o formato atual do banco — ver `DATA_COMPAT.md`.\n")
api_md.append("## Inventário por rota\n")
api_md.append("| Rota | Métodos | Auth no handler | Campos lidos do corpo (mecânico) | Status vistos |")
api_md.append("|---|---|---|---|---|")
for r in rows:
    api_md.append(f"| `{r['path']}` | {r['methods']} | {r['auth']} | {r['fields']} | {r['statuses']} |")
api_md.append("")
api_md.append("## Template para fechar o contrato de cada fatia")
api_md.append("```markdown")
api_md.append("### METHOD /api/... — Nome da operação")
api_md.append("- Auth: sessão obrigatória? tipo de conta? (system/singlet/admin)")
api_md.append("- Request: campos, tipos, obrigatórios, limites (medir nos handlers/`lib/validate`)")
api_md.append("- Response 2xx: forma exata de `data`")
api_md.append("- Erros: status + mensagem para cada falha (não encontrado, sem permissão, conflito, validação)")
api_md.append("- Efeitos: linhas/tabelas escritas, jobs/push disparados")
api_md.append("- Golden test: fixture TS → resposta esperada; mesmo fixture no Rust → mesma resposta")
api_md.append("```")
(WT / "docs/rust/API_CONTRACT.md").write_text("\n".join(api_md), encoding="utf-8")

# ---------- Schema ----------
schema = (MAIN / "lib/db/schema.ts").read_text(encoding="utf-8", errors="replace")
blocks = re.split(r"(?=export const \w+ = pgTable\()", schema)
tables = []
for b in blocks:
    m = re.search(r"pgTable\('(\w+)'", b)
    if not m: continue
    cols = re.findall(r"^\s*(\w+):\s*\w+\(", b, re.M)
    tables.append((m.group(1), cols))

rust_tables = set()
for rs in (WT / "rust").rglob("*.rs"):
    if "target" in rs.parts: continue
    t = rs.read_text(encoding="utf-8", errors="replace")
    rust_tables.update(re.findall(r"\b(?:FROM|JOIN|INTO|UPDATE)\s+(\w+)", t, re.I))
rust_tables = {t.lower() for t in rust_tables}

data_md = []
data_md.append("# DATA_COMPAT.md — Schema, posse e compatibilidade de dados (2026-12-08)\n")
data_md.append("Fonte: `lib/db/schema.ts` atual (30 tabelas) + SQL do Rust (`rust/**/*.rs`, `rust/auth/sql/sessions.sql`).\n")
data_md.append("## Decisões que este documento prepara (aprovar na F0 do `MIGRATION_PLAN.md`)")
data_md.append("1. **Quem é o dono do schema** durante e depois da transição: Drizzle continua gerando migrações, ou o Rust (sqlx-migrate) assume? O journal do Drizzle está quebrado (`ISSUE-013` no `UPDATE_PLAN.md`) — reconciliar **antes** de qualquer escrita nova.")
data_md.append("2. **Escrita simultânea:** enquanto Next e Rust coexistirem, os dois escrevem no mesmo banco. Regra: todo acesso escopado por `system_id`; nenhuma tabela muda de tipo/coluna sem os dois lados compatíveis.")
data_md.append("3. **Tipos traiçoeiros já mapeados:** `is_private` é inteiro (0/1) em `system_notes`; timestamps TS naive-UTC vs `timestamptz` no Rust (`now() AT TIME ZONE 'UTC'`); IDs são UUID/texto conforme a tabela.")
data_md.append("4. **`rust_sessions` é nova e aditiva** (some fácil no rollback); nenhuma tabela atual é renomeada/removida pela migração.")
data_md.append("5. Backup verificado + restore testado antes da primeira escrita do Rust em banco compartilhado.\n")
data_md.append("## Matriz tabela a tabela\n")
data_md.append("| Tabela | Colunas (TS) | Rust toca hoje? |")
data_md.append("|---|---|---|")
for name, cols in sorted(tables):
    data_md.append(f"| `{name}` | {', '.join(cols)} | {'**sim**' if name in rust_tables else 'não'} |")
data_md.append("")
data_md.append(f"Tabelas tocadas pelo Rust hoje: {sorted(rust_tables & {n for n,_ in tables})} + `rust_sessions` (nova).")
(WT / "docs/rust/DATA_COMPAT.md").write_text("\n".join(data_md), encoding="utf-8")

# ---------- PARITY evidence column ----------
parity = WT / "docs/rust/PARITY.md"
lines = parity.read_text(encoding="utf-8").splitlines()
out = []
for ln in lines:
    if ln.startswith("| Fluxo |"):
        out.append("| Fluxo | Cenários a demonstrar com dados sintéticos | Estado de paridade integral | Evidência (commit + comando + saída) |")
    elif re.match(r"^\| (Sessão|Início|Frente|Notas|Amizades|Integração|Notificações|Administração|PWA|Interface) \|.*\| Pendente \|$", ln):
        out.append(ln + " — |")
    else:
        out.append(ln)
parity.write_text("\n".join(out) + "\n", encoding="utf-8")

print(f"routes={len(rows)} tables={len(tables)} rust_tables={sorted(rust_tables)}")
print("wrote API_CONTRACT.md, DATA_COMPAT.md, patched PARITY.md")
