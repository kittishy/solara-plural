import pathlib, re
MAIN = pathlib.Path(__file__).resolve().parents[3]
WT = pathlib.Path(__file__).resolve().parents[3]

# PARITY fix: append evidence cell to matrix rows missing it
p = WT / "docs/rust/PARITY.md"
lines = p.read_text(encoding="utf-8").splitlines()
out, in_matrix = [], False
for ln in lines:
    if ln.startswith("| Fluxo |"): in_matrix = True
    elif in_matrix and not ln.startswith("|"): in_matrix = False
    if in_matrix and ln.startswith("| ") and "Pendente" in ln and ln.count("|") == 4:
        ln = ln.rstrip() + " — |"
    out.append(ln)
p.write_text("\n".join(out) + "\n", encoding="utf-8")

# API_CONTRACT regenerate with generic fields filtered
GENERIC = {"data","error","body","value","result","response","json","keys"}
rows = []
for route in sorted((MAIN / "app/api").rglob("route.ts")):
    text = route.read_text(encoding="utf-8", errors="replace")
    rel = route.parent.relative_to(MAIN / "app/api")
    path = "/api" + ("" if str(rel) == "." else "/" + rel.as_posix())
    methods = sorted(set(re.findall(r"export\s+(?:async\s+function|const)\s+(GET|POST|PUT|PATCH|DELETE)\b", text)))
    auth = "session/auth" if re.search(r"\bauth\b|session|getServerSession|requireAuth", text, re.I) else "—"
    fields = sorted(set(re.findall(r"\b(?:body|payload|input|parsed)\.(\w+)", text)) - GENERIC)
    statuses = sorted(set(re.findall(r"status:\s*(\d{3})", text)))
    rows.append((path, ",".join(m for m in ["GET","POST","PUT","PATCH","DELETE"] if m in methods), auth, ", ".join(fields) or "—", "/".join(statuses) or "—"))

old = (WT / "docs/rust/API_CONTRACT.md").read_text(encoding="utf-8")
head = old.split("## Inventário por rota")[0]
tail = old.split("## Template")[1]
body = ["## Inventário por rota\n", "| Rota | Métodos | Auth no handler | Campos lidos do corpo (mecânico) | Status vistos |", "|---|---|---|---|---|"]
for r in rows: body.append(f"| `{r[0]}` | {r[1]} | {r[2]} | {r[3]} | {r[4]} |")
(WT / "docs/rust/API_CONTRACT.md").write_text(head + "\n".join(body) + "\n\n## Template" + tail, encoding="utf-8")

# DATA_COMPAT regenerate columns without index vars
schema = (MAIN / "lib/db/schema.ts").read_text(encoding="utf-8", errors="replace")
blocks = re.split(r"(?=export const \w+ = pgTable\()", schema)
tables = []
for b in blocks:
    m = re.search(r"pgTable\('(\w+)'", b)
    if not m: continue
    cols = [c for c in re.findall(r"^\s*(\w+):\s*\w+\(", b, re.M) if not c.endswith("Idx") and not c.endswith("Unique")]
    tables.append((m.group(1), cols))
rust_tables = set()
for rs in (WT / "rust").rglob("*.rs"):
    if "target" in rs.parts: continue
    rust_tables.update(t.lower() for t in re.findall(r"\b(?:FROM|JOIN|INTO|UPDATE)\s+(\w+)", rs.read_text(encoding="utf-8", errors="replace"), re.I))
old = (WT / "docs/rust/DATA_COMPAT.md").read_text(encoding="utf-8")
head = old.split("## Matriz tabela a tabela")[0]
new = [head + "## Matriz tabela a tabela (colunas do schema TS; índices omitidos)\n", "| Tabela | Colunas (TS) | Rust toca hoje? |", "|---|---|---|"]
for name, cols in sorted(tables):
    new.append(f"| `{name}` | {', '.join(cols)} | {'**sim**' if name in rust_tables else 'não'} |")
new.append(f"\nTabelas tocadas pelo Rust hoje: {sorted(rust_tables & {n for n,_ in tables})} + `rust_sessions` (nova).")
(WT / "docs/rust/DATA_COMPAT.md").write_text("\n".join(new), encoding="utf-8")
print("fixed parity/api/data")
