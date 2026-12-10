# ROLLBACK_REHEARSAL.md — Ensaio de rollback via HTTP (2026-12-10)

Repetição do ensaio de rollback da camada de dados **via HTTP real** (o ensaio anterior, 2026-12-09, provou compatibilidade só na camada de store porque o binário Rust então panickava na subida — rota duplicada `POST /{locale}/front/end`, já deduplicada e verificada em `HANDOFF.md:24`). Este ensaio exercita os dois binários de verdade, contra o **mesmo** PostgreSQL descartável, nos dois sentidos.

## Ambiente (medido, não herdado)

| Item | Valor |
|---|---|
| Worktree Rust | `C:\Users\isand\.codex\worktrees\rust-web\solara-plural` @ `e15ae5667fb4421e55fa7edc08260b8e4ce0d2e9` |
| Referência TS | `F:\Solara\coding\solara-plural` @ `9a8af63679698fcf3cf53c5da961343b00c07862` (somente execução; nenhum commit/edição) |
| PostgreSQL descartável | `127.0.0.1:55433`, banco `solara_rollback2` (drop/create; nada de produção tocado) |
| Portas | Rust `39182`, TS `next dev` `39183` (39180 é do agente irmão — sem colisão) |
| Harness | `%TEMP%\solara-rollback-http2\http-flow.mjs` (modos `seed-rust`, `read-rust`, `ts-read-write`, `crosscheck`, `rust-final`) + `setup-db.mjs`; saídas em `*.out.txt` na mesma pasta |
| Credenciais sintéticas | A `rollback2-a@sample.test` / `synthetic-pass-123`; B `rollback2-b@sample.test` / `synthetic-pass-456` |

IDs gerados neste ensaio: system A `1435221ef6a4a32bfc5635c71b9f4c02`; M1 `09cbc29cb7824f7f898572a313a341ef`; M2 `79b67a6236ad44df932dd447d71d0fe9`; front `df3d458b3466432cbc9cec844021fda3`; nota fixada `b7c925463ec646d590b07a1632b85b9b`; system B `vkvf85d4yfc49l4ay8cjyhve`.

## Tabela de passos

| # | Passo / comando | Resultado | Valores exatos comparados |
|---|---|---|---|
| 0 | `node %TEMP%\solara-rollback-http2\setup-db.mjs` — drop/create `solara_rollback2`, schema de `node rust/scripts/test-schema.mjs` (que já inclui `rust/auth/sql/sessions.sql`, `test-schema.mjs:9`) + reaplicação idempotente de `sessions.sql` | `created db solara_rollback2`, `schema applied OK`, **31 tabelas** públicas, `rust_sessions` 0 linhas | —. Armadilha registrada: redirect `>` do PowerShell grava UTF-16LE (BOM `255,254`) e o `pg` responde `invalid message format`; corrigido regerando via `cmd /c "node ... > arquivo"` (UTF-8) |
| 1 | `$env:Path='C:/msys64/mingw64/bin;'+$env:Path; $env:RUSTUP_TOOLCHAIN='1.94.1-x86_64-pc-windows-gnu'; cargo build --locked --manifest-path rust/Cargo.toml -p solara-server` | `Finished dev profile in 0.97s`, exit 0 (build em cache; binário `rust/target/debug/solara-server.exe`, 544.489.544 bytes). Binário **sobe e escuta** com `SOLARA_RUST_DATABASE_URL` — regressão do panic não reproduz | `GET /api/members` sem cookie → `401 {"success":false,"error":"Unauthorized"}` em todas as 3 subidas |
| 2 | Rust via HTTP (`seed-rust`): `POST /api/register` A → `POST /api/auth/login` → `POST /api/members` ×2 → `POST /api/front` (tiers+note) → `POST /api/notes` (fixada) → GETs | register `201`; login `204` + cookie `__Host-solara_session`; membros `201`/`201`; front `201`; nota `201` com `isPinned:true` no detail; todos os GETs `200` | M1 `createdAt=updatedAt=2026-12-10T13:07:50.562Z`, tags `["tag-a","tag-b"]`, `color=#2f7d5b`; M2 `2026-12-10T13:07:50.575Z`, tags `["tag-c"]`; front `startedAt=createdAt=2026-12-10T13:07:50.583Z`, `endedAt=null`, tiers `{M1:"primary", M2:"cofront"}`, note `rust front note v1 rollback2`; nota `createdAt=updatedAt=2026-12-10T13:07:50.620Z`, `isPrivate=1`, `memberId=M1`, `category=qa-rollback2`, content `conteudo rust rollback2 123` |
| 3 | Restart Rust nº1: kill do PID + relaunch com o mesmo env; `read-rust` reutilizando o **mesmo cookie** | Processo volta limpo; todos os GETs `200` com o cookie pré-restart (sessão em `rust_sessions` sobrevive a restart do processo) | 6/6 `MATCH`: `members[0].id`, `front.id`, `front.startedAt=2026-12-10T13:07:50.583Z`, `front.note`, `note.updatedAt`, `note.content` — idênticos ao passo 2 |
| 4a | TS sobe com `SUPABASE_DATABASE_URL` exportado p/ `solara_rollback2` + `NEXTAUTH_SECRET`/`AUTH_SECRET` sintéticos; login NextAuth (`GET /api/auth/csrf` → `POST /api/auth/callback/credentials`) com a credencial bcrypt **criada pelo Rust** | csrf `200` (token 64 chars); login `302`, cookie `authjs.session-token` — bcrypt do Rust aceito pelo `bcryptjs` do TS | Segurança do override de env: verificado no fonte instalado `@next/env` (`populate` com `override=false`: "already defined and was NOT overwritten"; `processEnv` só injeta chave ausente do env inicial) — a variável exportada vence `.env.local`, logo o TS **não** tocou a URL de `.env.local` |
| 4b | TS lê via HTTP: `GET /api/members`, `/api/members/{M1}`, `/api/front`, `/api/notes`, `/api/notes/pinned`, `/api/notes/{id}` | Todos `200`; **21/21 compares `MATCH`** (byte a byte) | `front.id/startedAt/createdAt/note/memberIds/memberTiers` idênticos ao passo 2 (startedAt `2026-12-10T13:07:50.583Z`); nota: `content`, `title`, `category`, `memberId`, `isPrivate=1`, `createdAt`, `updatedAt=2026-12-10T13:07:50.620Z`, `isPinned=true`; pinned id idêntico; M1: `name`, `createdAt/updatedAt=2026-12-10T13:07:50.562Z`, `description`, `notes`, `tags` idênticos |
| 4c | TS escreve via HTTP: `POST /api/front` (mesmos membros, M2 `cofront→background`, note nova) + `PUT /api/notes/{id}` (title/content/category novos, `isPrivate:false`) + `POST /api/register` conta B | front `200` **in-place** (`reasonCode:"session_details_updated"`, **mesmo id**, startedAt preservado); nota `200`; register B `201 {"registered":true}` | front pós-TS: `id=df3d458b…21fda3` (inalterado), `startedAt=2026-12-10T13:07:50.583Z` (inalterado), tiers `{M1:"primary", M2:"background"}`, note `ts front note v2 rollback2`; nota pós-TS: content `conteudo editado pelo TS rollback2 456`, `isPrivate=0`, `updatedAt=2026-12-10T13:08:49.139Z`, `createdAt` inalterado, continua fixada |
| 5 | Cross-cookie (spot check, ambos no ar): cookie Rust → TS; cookie TS (JWT) → Rust | `CROSS1 rust cookie on TS GET /api/members => 401`; `CROSS2 TS cookie on Rust GET /api/members => 401` — sessões **não** sobrevivem ao corte/rollback em nenhum sentido; re-login é obrigatório após cortar e após voltar | Corpos: `{"success":false,"error":"Unauthorized"}` nos dois |
| 6 | TS encerra; restart Rust nº2 (kill + relaunch, mesmo env); `rust-final`: login fresco A → GETs; login **B** (criado pelo TS) → members/profile | Rust volta limpo; login A `204`, login B `204` (bcryptjs do TS verificado pelo Rust); B: members `200` vazio (`total:0`, sistema novo), profile `200` com `name="Rollback2 System B (TS)"`, `description="created by TS rollback2"`, `accountType="system"` | **14/14 compares `MATCH`** contra as escritas do TS: `front.id`, `front.startedAt=2026-12-10T13:07:50.583Z`, `front.createdAt`, `front.note="ts front note v2 rollback2"`, `front.memberIds`, `front.memberTiers={M1:"primary",M2:"background"}`, `front.endedAt=null`; nota: `content`, `title`, `category`, `isPrivate=0`, `updatedAt=2026-12-10T13:08:49.139Z`, `createdAt`, pinned id |

## Incompatibilidades

**Nenhuma incompatibilidade de dados encontrada na fatia exercitada** (contas/bcrypt nos dois sentidos, membros, frente com campos relevantes à assinatura — `id`, `startedAt`, `createdAt`, `memberIds`, `memberTiers`, `note`, `endedAt` —, nota fixada com `isPrivate` inteiro e timestamps). Diferenças de comportamento observadas, que **não** são incompatibilidades de dados:

- `POST /api/front` de criação: Rust `201`; o `POST` do TS com mesmos membros e detalhes alterados responde `200` in-place (`session_details_updated`) — paridade com o handler TS de referência, e o Rust leu o resultado sem perda.
- Login: Rust `204` + cookie opaco `__Host-solara_session`; TS NextAuth `302` + `authjs.session-token`. É exatamente por isso que sessões não cruzam (passo 5).
- Nada foi exercitado sobre: notificações, amizades/compartilhamento, campos customizados, journal, import/export, push, PluralKit sync real (resposta `deferred` não verificada contra provedor).

## Veredito

**Rollback por dados via HTTP é seguro para a fatia exercitada, nos dois sentidos**: o que o Rust escreve o TS lê byte a byte (incl. timestamps e tiers da frente) e opera sobre isso; o que o TS escreve o Rust relê byte a byte após restart; credenciais bcrypt cruzam nos dois sentidos. O preço conhecido e confirmado: **toda sessão morre no corte e no rollback** — usuários precisam refazer login nas duas transições (nada de perda de dados, só de sessão).

Higiene pós-ensaio: `tsconfig.json` reescrito pelo `next dev` foi restaurado (`git checkout -- tsconfig.json`; hash pré/pós `97707D26…D62`), o processo filho do Next na `:39183` foi encerrado, Rust encerrado; portas `39182`/`39183` confirmadas **down** ao fim. No worktree TS restou apenas `?? docs/UPDATE_PLAN.md` (não rastreado, mtime 2026-12-08 — pré-existente, intocado). No worktree Rust, `M docs/rust/scripts/parity-browser.cjs` é trabalho do agente irmão (porta 39180), intocado por este ensaio. Banco descartável `solara_rollback2` permanece apenas local, sem qualquer toque em produção.

Comandos centrais (saídas completas em `%TEMP%\solara-rollback-http2\*.out.txt`):

```powershell
node rust/scripts/test-schema.mjs   # + rust/auth/sql/sessions.sql (já incluído) → setup-db.mjs (drop/create solara_rollback2)
$env:Path='C:/msys64/mingw64/bin;'+$env:Path; $env:RUSTUP_TOOLCHAIN='1.94.1-x86_64-pc-windows-gnu'
cargo build --locked --manifest-path rust/Cargo.toml -p solara-server
# Rust: PORT=39182 SOLARA_RUST_DATABASE_URL=postgres://postgres:qa-synthetic-only@127.0.0.1:55433/solara_rollback2
node $env:TEMP\solara-rollback-http2\http-flow.mjs seed-rust
node $env:TEMP\solara-rollback-http2\http-flow.mjs read-rust        # após restart nº1
# TS: next dev -p 39183 -H 127.0.0.1  (SUPABASE_DATABASE_URL=solara_rollback2)
node $env:TEMP\solara-rollback-http2\http-flow.mjs ts-read-write
node $env:TEMP\solara-rollback-http2\http-flow.mjs crosscheck       # 401 / 401
node $env:TEMP\solara-rollback-http2\http-flow.mjs rust-final       # após restart nº2
```
