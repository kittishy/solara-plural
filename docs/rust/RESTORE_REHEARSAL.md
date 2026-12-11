# RESTORE_REHEARSAL.md — Ensaio de backup e restore lógico (2026-12-11)

Ensaio de **backup/restore lógico com dados artificiais** em PostgreSQL descartável
exclusivamente local. **Não é a restauração de um backup real**: nenhum backup de
produção foi gerado, lido ou restaurado; nenhum banco hospedado foi acessado; nenhum
segredo (`.env*`, URL de produção) foi lido. O procedimento prova apenas que a
exportação dos dados deste schema, a detecção de adulteração do artefato, a carga
num banco recém-criado a partir do schema do repositório e a recuperação após uma
perda simulada reproduzem as linhas de origem.

## Ambiente (medido, não herdado)

| Item | Valor |
|---|---|
| Worktree Rust | `C:\Users\isand\.codex\worktrees\rust-web\solara-plural`, branch `solara/rust-web` |
| HEAD no início do ensaio | `fafab6faf8dd17408b697f9937a7d3e2d72147e6`; commits de agentes irmãos durante o ensaio foram de docs + um fix de origin gate, e `git diff --name-only fafab6f..HEAD -- drizzle rust/auth/sql rust/store/sql rust/scripts/test-schema.mjs` foi **vazio** (schema inalterado) |
| PostgreSQL descartável | Embedded PostgreSQL já em execução em `127.0.0.1:55433` (`%TEMP%\solara-maintenance-qa\node_modules\@embedded-postgres\windows-x64\native\bin\postgres.exe`, data dir em `%TEMP%\solara-maintenance-qa\pg-*`); `version()` → `PostgreSQL 19.0 on x86_64-windows` |
| Bancos do ensaio | `solara_restore_qa_src` (origem) e `solara_restore_qa_dst` (destino), criados por drop/create e **dropados ao fim** (`remaining rows: 0` nos dois); extensões em ambos: só `plpgsql@1.0` |
| Schema aplicado | Journal de `drizzle/migrations/` + `0003_solara_db_hardening.sql` + `rust/auth/sql/sessions.sql` + `notification_sse_tokens.sql` + `import_uploads.sql` (mesmo conjunto de `rust/scripts/test-schema.mjs:3-11`) → **33 tabelas** públicas |
| Harness | `%TEMP%\solara-restore-qa\rehearsal.mjs` (modos `setup|inspect|seed|backup|check-backup|restore|verify`) + `corrupt.mjs`/`tamper-src.mjs`/`drop-dbs.mjs`; saídas `*.out.txt` na mesma pasta; driver `pg` de `%TEMP%\solara-maintenance-qa\node_modules\pg` (mesmo padrão de `%TEMP%\solara-rollback-http2\setup-db.mjs`) |
| Ferramentas **ausentes** (medido) | `psql`, `pg_dump`, `pg_restore`, `postgres`, `initdb` **não estão no PATH**; o `native\bin` do embedded-postgres contém apenas `postgres.exe`, `initdb.exe` e `pg_ctl.exe` (sem cliente); `docker` não resolvido por `Get-Command` — logo `rust/compose.test.yml` (Docker) não é utilizável nesta máquina e **não há binário `pg_dump`/`pg_restore` disponível**, a custo zero ou não |

IDs sintéticos semeados: system `11111111-…-111111111101`; membros `22222222-…-222222222201` e `…202`; nota `33333333-…-333333333301`; front `44444444-…-444444444401`; e-mail `restore-qa@sample.test`, hash de senha fictício `$2b$synthetic-hash-not-real` (não é credencial utilizável, só uma string sintética).

## Método (o que o artefato de backup é — e o que não é)

- **Backup** = exportação lógica via `SELECT *` com o driver `pg`, serializada em
  JSON canônico por tabela: chaves ordenadas, `Date` → `{"__date": ISO}`, `bytea`
  (Buffer) → `{"__buf b64": base64}`. O manifesto guarda, por tabela, nº de linhas
  e SHA-256 das linhas canônicas ordenadas (tabela vazia → `e3b0c44298fc…`, o
  SHA-256 de string vazia), os `last_value` das sequences públicas (medido: **nenhuma**),
  e um SHA-256 geral sobre `tabela:linhas:sha` ordenado por tabela.
  Artefato gerado: `backup.json`, **8.550 bytes**, SHA-256 do arquivo
  `8846193e3b60a45abcbaf6ad755352bdf8ce3d3bb88ae7a404d54240973dc193`; SHA-256 geral do
  manifesto `518ca81e6c011cb0a957de503322b524ca5c34b05a5d896789a21eab9768f561`.
- **O backup não contém DDL.** Nada de `pg_dump`: o schema do restore é reaplicado
  do SQL versionado do repositório (conjunto acima) num banco vazio. Isso é válido
  enquanto o schema for reproduzível a partir do repo, mas **não** equivale a um
  dump autossuficiente nem prova restauração entre versões de schema.
- **Restore** = (1) portão de integridade: recalcula os hashes a partir dos dados do
  artefato e compara com o manifesto **antes** de tocar o destino; (2) cria o banco
  destino e reaplica o schema; (3) `TRUNCATE` de todas as tabelas do destino;
  (4) carga com `INSERT` parametrizado sob `session_replication_role = replica`
  (superuser local descartável), em ordem topológica de FK derivada dos metadados
  — o ciclo `systems.pinned_note_id → system_notes.id` é absorvido pelo modo
  replica; (5) `setval` nas sequences (nenhuma neste schema).
- **Verificação** = contagem + SHA-256 por tabela (linhas canônicas ordenadas)
  origem × destino, conjunto de tabelas e spot-checks das linhas sintéticas.

## Tabela de passos

| # | Passo / comando | Resultado | Valores exatos |
|---|---|---|---|
| 0 | `node rehearsal.mjs setup solara_restore_qa_src` | `created db solara_restore_qa_src; public tables: 33`, exit 0 | `inspect`: `PostgreSQL 19.0`; FKs incluem o ciclo `systems.pinned_note_id -> system_notes.id`; `sequences: (none)` |
| 1 | `node rehearsal.mjs seed solara_restore_qa_src` | exit 0 | `systems: 1`, `members: 2`, `system_notes: 1`, `front_entries: 1`, `rust_sessions: 1` (bytea de 32 bytes: `CHECK (octet_length(token_digest) = 32)` em `rust/auth/sql/sessions.sql:2`; um digest de 8 bytes foi rejeitado com `23514` numa primeira tentativa) |
| 2 | `node rehearsal.mjs backup solara_restore_qa_src backup.json` | exit 0; 33 tabelas exportadas | Linhas: `systems=1 sha 8388f272a3d8…`, `members=2 c6f247978814…`, `system_notes=1 586cfe269bec…`, `front_entries=1 03d1cda3caf4…`, `rust_sessions=1 e3bcc10858bf…`, `app_settings=1 b2d6d92ee4f5…` (linha `schema_version` semeada pela migração de hardening, não pelo seed), demais 27 tabelas com 0 linhas; total 7 linhas |
| 3 | `node rehearsal.mjs check-backup backup.json` → exit 0; cópia adulterada (`corrupt.mjs`: `members[0].name` → `Restore Member TAMPERED`) → exit **2** | Íntegro: `overallOk: true tablesOk: true`. Adulterado: `TABLE_CHECK_FAIL members rows=2 sha=c4cc1f2ed542 manifest=c6f247978814` | A detecção é por hash de tabela; o hash geral é recalculado dos hashes das tabelas do manifesto |
| 4 | `node rehearsal.mjs restore backup-corrupt.json solara_restore_qa_dst` | exit **2**, destino **não tocado** | `BACKUP_INTEGRITY_FAIL recomputed=f3971084… manifest=518ca81e…` |
| 5 | `node rehearsal.mjs restore backup.json solara_restore_qa_dst` | exit 0 | 1ª tentativa falhou com `23505 duplicate key app_settings_pkey (key=schema_version)`: o schema fresco já semeia essa linha, então o harness passou a `TRUNCATE` o destino antes da carga (`truncated 33 destination tables before load`); sem essa etapa, um restore ingênuo quebra na única linha pré-semeada |
| 6 | `node rehearsal.mjs verify solara_restore_qa_src solara_restore_qa_dst` | exit 0 — **33/33 `MATCH`** | Spot: system `Restore QA System` / `restore-qa@sample.test`; nota `conteúdo sintético de restore 456`, `is_private=1`; inclui a linha bytea de `rust_sessions` (digest `e3bcc10858bf…` idêntico nos dois lados) |
| 7 | Perda simulada na origem (`tamper-src.mjs`: nota → `LOST - overwritten after backup`, membro …202 deletado) + `verify src dst` | exit **1** — sensibilidade provada | `MISMATCH members rows src=1 dst=2`, `MISMATCH system_notes … sha b28cdf7e6ff3 vs 586cfe269bec`, `VERIFY_FAIL 2 mismatched tables` |
| 8 | `node rehearsal.mjs restore backup.json solara_restore_qa_src` (recuperação sobre a própria origem) + `verify dst src` | exit 0 — **33/33 `MATCH`** | A origem, após drop/recreate + carga do backup, volta a ser idêntica ao destino restaurado no passo 6 |

## Limitações (o que este ensaio não prova)

- **Sem `pg_dump`/`pg_restore`**: nenhum binário cliente existe nesta máquina (acima).
  Qualquer runbook de produção baseado em `pg_dump` custom-format/`pg_restore`
  continua **não exercitado**; é preciso uma máquina com PostgreSQL client (ou o
  container de `rust/compose.test.yml` com Docker) para ensaiá-lo.
- **DDL fora do artefato**: o restore depende de reaplicar o SQL do repositório.
  Mudança de schema entre backup e restore não é tratada nem detectada pelo manifesto.
- **Timestamps naive**: várias colunas são `timestamp without time zone`; a
  canonicalização via `Date` do driver `pg` interpreta/fusos na máquina local
  (`America/Sao_Paulo`). Origem e destino correram no mesmo fuso/processo; um
  restore cruzando fusos com este método poderia deslocar esses valores — o ensaio
  não cobre esse caso. (Um dump SQL preservaria o texto literal.)
- **Sem escrita concorrente durante o backup**: exportação por `SELECT *` tabela a
  tabela não é um snapshot transacional único; uma escrita entre tabelas poderia
  gerar um artefato internamente inconsistente que só as FKs/chaves revelariam.
- **Sem smoke de aplicação sobre o banco restaurado**: a verificação foi no nível
  do banco (contagens/hashes/spot-checks). Subir o `solara-server` contra o banco
  restaurado e exercitar login/leitura é o próximo gate natural, não executado aqui.
- Sequences: nenhuma sequence pública existe neste schema (medido), então o caminho
  `setval` não foi exercitado com valores reais.

## Veredito

**Backup lógico e restore reproduzem fielmente os dados sintéticos deste schema**
(33/33 tabelas, incluindo `bytea`, JSON-em-texto de tags/tiers e a linha semeada
`app_settings`), o artefato adulterado é recusado antes de tocar o destino, e a
recuperação após perda simulada restaura o estado pré-perda. O preço/lacuna
conhecida: o método depende de reaplicar o schema do repositório e do driver `pg`
local — não substitui um ensaio com `pg_dump`/`pg_restore` reais, que segue pendente
por ausência da ferramenta nesta máquina (Docker também ausente).

Comandos centrais (saídas completas em `%TEMP%\solara-restore-qa\*.out.txt`):

```powershell
node $env:TEMP\solara-restore-qa\rehearsal.mjs setup solara_restore_qa_src
node $env:TEMP\solara-restore-qa\rehearsal.mjs inspect solara_restore_qa_src
node $env:TEMP\solara-restore-qa\rehearsal.mjs seed solara_restore_qa_src
node $env:TEMP\solara-restore-qa\rehearsal.mjs backup solara_restore_qa_src $env:TEMP\solara-restore-qa\backup.json
node $env:TEMP\solara-restore-qa\rehearsal.mjs check-backup $env:TEMP\solara-restore-qa\backup.json
node $env:TEMP\solara-restore-qa\rehearsal.mjs restore $env:TEMP\solara-restore-qa\backup.json solara_restore_qa_dst
node $env:TEMP\solara-restore-qa\rehearsal.mjs verify solara_restore_qa_src solara_restore_qa_dst
node $env:TEMP\solara-restore-qa\tamper-src.mjs   # perda simulada; verify src dst volta exit 1
node $env:TEMP\solara-restore-qa\rehearsal.mjs restore $env:TEMP\solara-restore-qa\backup.json solara_restore_qa_src
node $env:TEMP\solara-restore-qa\rehearsal.mjs verify solara_restore_qa_dst solara_restore_qa_src
node $env:TEMP\solara-restore-qa\drop-dbs.mjs    # dropa src/dst descartáveis ao fim
```

Higiene pós-ensaio: bancos `solara_restore_qa_src`/`solara_restore_qa_dst` dropados
(verificado `remaining rows: 0`); nenhum arquivo do repositório foi tocado pelo
ensaio além deste documento; nenhuma conexão fora de `127.0.0.1:55433`.
