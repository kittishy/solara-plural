# HOSTING_SPIKE — onde rodar o `solara-server` pagando zero

**Data:** 2026-12-09 · **Tipo:** spike somente-leitura (produção intocada)
**Worktree medido:** `C:\Users\isand\.codex\worktrees\rust-web\solara-plural`
(branch `solara/rust-web`, HEAD `146b719`, `git status --short` limpo no início)
**Único arquivo alterado por este spike:** este documento.
Nenhum deploy, promoção, merge ou mudança de env de produção foi feito.

## Resumo executivo

O `solara-server` atual **não é deployável como está em nenhum host**:
ele escuta só em loopback e rejeita POSTs de qualquer origem que não seja
`localhost:39180` em texto literal (detalhes na §1). Corrigidos bind +
check de origem, o menor corte preservando comportamento é **um único
container long-lived** (modelo atual `TcpListener` + pool + broker em
memória intactos).

Ranking para custo-zero (free tiers verificados na doc oficial em 2026-12-09):

| # | Opção | Veredito | Bloqueio principal |
| --- | --- | --- | --- |
| 1 | **Koyeb free instance** (container) | Melhor encaixe comportamental: processo longo, SSE nativo, broker intacto | Exige cartão na conta ($29 de pré-autorização, doc oficial); free dorme após 1h sem tráfego e não dá para desligar; só Frankfurt/Washington |
| 2 | **Render free web service** (container) | Idem, sem cartão para começar | Dorme em 15 min (~1 min para acordar); **SMTP 587 bloqueado no free quebra password-reset**; doc desaconselha produção no free |
| 3 | **Vercel Rust Functions** (Beta, 1 função catch-all Axum) | Mantém domínio/cron na Vercel; SSE no formato atual compila e roda em `vercel dev --local` (provado, §2) | Runtime Beta; SSE hospedado **não provado**; pool ×3 por instância contra pooler Supabase; import de 16 MiB > limite de 4,5 MB da Function; broker cross-instance cai para poll de 30 s |
| 4 | Fly.io Free plan | Tecnicamente ótimo (Machine always-on cabe nos US$5) | **Não é custo-zero garantido**: ao estourar US$5 vira Pay As You Go cobrando o mês inteiro desde o primeiro centavo |
| — | Cloudflare Containers | **Excluído** | Não tem free: exige Workers Paid (US$5/mês); coluna Free é "N/A" na doc oficial |

Recomendação: se a dona aceitar cartão em arquivo na Koyeb só para a
instância free, o corte #1 é o menor e o mais fiel. Sem cartão, Render
free (#2) aceitando acorda-em-~1-min e password-reset sem e-mail.
Vercel Rust (#3) só deve vencer se ficar no mesmo domínio valer mais que
os riscos Beta/pooler/body-limit — e exige refator de entry-point (§5.2).

---

## 1. O que foi medido no código (não herdado do brief)

Worktree `rust-web`, crate `rust/server` (binário único, sem `lib.rs`,
sem Dockerfile — glob `rust/**/Dockerfile*` vazio; único compose é
`rust/compose.test.yml` de teste).

| Constraint | Evidência (`path:line`) | Consequência para qualquer host |
| --- | --- | --- |
| Bind hardcoded loopback | `rust/server/src/main.rs:110` — `TcpListener::bind(("127.0.0.1", 39180))` | Inalcançável fora da máquina. Todo host exige `0.0.0.0:$PORT` |
| Pool PG máx. 3, criada no boot | `main.rs:64-68` — só sobe rotas DB se `SOLARA_RUST_DATABASE_URL` existir; `PgPoolOptions::new().max_connections(3)` | Sem a env, só `/health` (linha 63). Em serverless, pool nasce por instância → N×3 conexões |
| SSE 55 s + reconnect | `notifications_stream_http.rs:68-70` (`AUTO_CLOSE=55s`, comentário "ahead of Vercel's 60s function cap"), heartbeat 25 s (linha 67), poll DB 30 s (linha 65), `retry: 1000` + evento `ready` (linhas 210-222) | Qualquer Function cap ≥55 s serve; container serve sem cap (auto-close vira desnecessário, mas inofensivo) |
| Broker SSE em memória do processo | `notifications_stream_http.rs:5-13` — "Publishing is not persisted; the broker is process-local memory" | Multi-instância/multi-réplica: evento instantâneo só na instância que publicou; resto chega pelo poll de 30 s (dedup por id, linhas 240-247) |
| Cron fail-closed por bearer | `cron_http.rs:53-70` — sem `CRON_SECRET`: 503; header divergente: 401. Rota `GET /api/cron/maintenance` (linha 20) | Scheduler externo precisa mandar `Authorization: Bearer $CRON_SECRET`. 8 passos sequenciais de purge (linhas 77-131) |
| Agenda atual | `vercel.json:5-10` — `"schedule": "0 6 * * *"`, path `/api/cron/maintenance`; `framework: nextjs` (linha 3); região `gru1` (linha 4); `"git.deploymentEnabled": {"solara/rust-web": false}` (linha 2) | Diário cabe no Hobby (1×/dia). O `deploymentEnabled:false` desta branch é intencional e **não** foi alterado neste spike |
| Check de origem localhost literal em POSTs de página | `preview.rs:93-94`, `pages_home_http.rs:119-120`, `pages_members_http.rs:130-131`, `pages_front_http.rs:115-116`, `pages_social_http.rs:224-225`, `admin_pages_http.rs:129-130` — só aceita `(localhost:39180, http://localhost:39180)` ou o par `127.0.0.1` | **Em qualquer domínio público essas páginas respondem 403 nos POSTs.** É o segundo conserto obrigatório, não só o bind |
| Fallbacks localhost restantes | `password_reset.rs:171` e `preview.rs:450` — host default `127.0.0.1:39180` quando `NEXTAUTH_URL` ausente | Setar `NEXTAUTH_URL` em produção resolve; sem ela, link de reset sai errado |
| Body limits da app | global 128 KiB (`main.rs:108`); auth 16 KiB (`auth_http.rs:89`); perfil 2 MiB (`account_profile.rs:27`); **import 16 MiB** (`import_http.rs:20`, `pages_social_http.rs:83`) | 16 MiB estoura o limite de request de Vercel Function (4,5 MB, §2) |
| Export PluralKit com budget de 45 s | `member_sync_http.rs:44` (`EXPORT_BUDGET_MS = 45_000`), escritas sequenciais | Cabe em Function de 300 s; no cron TS atual o teto era 60 s (`app/api/cron/maintenance/route.ts:17`) |
| Shell PWA embutida como bytes | `shell_http.rs:412-414` serve `/manifest.json`, `/service-worker.js`, `/offline.html` embutidos; ícones/`public/` ficam de fora por design (linhas 41-45) | Host precisa servir `/icons/*` e `favicon.ico` do `public/` ou o precache do SW quebra (install prossegue com catch, mas perde precache) |
| Assetlinks duplo path | `assetlinks_http.rs:12,17` — `/api/well-known/assetlinks` **e** `/.well-known/assetlinks.json`; vars `TWA_PACKAGE_NAME`/`TWA_SHA256_FINGERPRINTS` (linhas 49-50), vazio vira `[]` | Verificador Android busca na raiz do domínio público → ou o Rust é a origem pública, ou o front (Next/Vercel) mantém o rewrite (`next.config.mjs:67-74` medido) apontando para ele |
| `Secure` de cookie e tom do erro de cron dependem de `NODE_ENV=production` | `shell_http.rs:665`, `cron_http.rs:60`, `admin_pages_http.rs:609` | Host precisa exportar `NODE_ENV=production` explicitamente (containers não setam sozinhos) |
| Env vars de produção do binário | `SOLARA_RUST_DATABASE_URL` (`main.rs:64`), `CRON_SECRET` (`cron_http.rs:53`), `ADMIN_EMAILS` (`admin_pages_http.rs:136`), `TWA_*` (`assetlinks_http.rs:49-50`), `NEXTAUTH_URL` (`password_reset.rs:163`), `SMTP_HOST/USER/PASS/PORT/FROM` (`password_reset.rs:185-195`, porta default **587**, linha 193) | Inventário completo para qualquer host; `SOLARA_AUTH_TEST_DB` é só de testes ignorados |
| Tamanho do binário local | `Get-ChildItem` mediu `rust\target\debug\solara-server.exe` = **165,78 MB** e `rust\server\target\debug\solara-server.exe` = **162,58 MB** (debug, Windows) | Release Linux **não medido** — gate antes de Vercel (bundle máx. 250 MB, §2) |

`POST` de páginas SSR e o stream aceitam cookie de sessão ou token
(`notifications_stream_http.rs:23-32,145-170`); nada disso muda por host,
mas o `Host`/`Origin` público muda — daí o conserto da linha "check de
origem" acima.

---

## 2. Vercel Rust runtime (Beta) — o que a doc diz e o que foi provado

### 2.1 CLI e conta (medido, sem login)

```
$ vercel --version        → 50.37.3 (exit 0)
$ vercel whoami           → kittishy (exit 0)   # AUTENTICADO, não foi feito login
$ vercel project ls       → projeto `solara-plural` / https://solara-plural.vercel.app
                            sob o scope `julia-santinis-projects` (exit 0)
$ Test-Path .vercel\project.json  → False no worktree (sem link local)
```

**Não verificado:** o plano da conta/scope (Hobby ou Pro). O CLI não
mostra plano em `project ls`; nenhum comando de billing foi rodado.
Todos os limites abaixo são os **documentados para Hobby** — se o scope
for Pro, duração sobe para 800 s e nada muda nas conclusões de custo-zero.

### 2.2 Modelo do runtime (doc oficial, lida em 2026-12-09)

- Runtime em **Beta em todos os planos**, sobre Fluid compute:
  <https://vercel.com/docs/functions/runtimes/rust>
  ("The Rust runtime is available in Beta on all plans").
- **Não é um processo long-lived com `TcpListener`.** Cada arquivo em
  `api/*.rs` vira uma Vercel Function via crate `vercel_runtime` 2.x;
  handler Axum usa `VercelLayer` sob `vercel_runtime::run(app)`
  (guia oficial <https://vercel.com/kb/guide/vercel-functions-on-rust>,
  publicado 2026-12-04). Template oficial:
  <https://github.com/vercel/examples/tree/main/rust/axum>
  (arquivos `api/axum.rs`, `Cargo.toml`, `vercel.json` lidos via raw).
- SSE: o guia diz que `VercelLayer` faz streaming de corpos com
  `content-type` contendo `text/event-stream` ou `application/json`,
  e que SSE via canal deve usar `stream_response(...)` do
  `vercel_runtime::axum`. Ou seja: **o handler `Sse` atual da Solara não
  é o caminho documentado** — precisa de adaptação ou de prova hospedada.
- Limitações declaradas no guia: filesystem read-only exceto 500 MB em
  `/tmp`; Rust nativo **não consome service bindings**; o beta de
  duração estendida (1800 s) **não cobre Rust**; prebuilt só de
  Linux/macOS (Windows só deploya source para a Vercel buildar).
- Template Axum usa **uma única Function catch-all** com rewrite
  `/(.*) → /api/axum` — o guia nota que isso também folga o limite de
  12 Functions do Hobby.

### 2.3 Limites Hobby relevantes (doc oficial)

Fonte: <https://vercel.com/docs/functions/limitations> e
<https://vercel.com/docs/plans/hobby>

| Limite | Hobby (doc) | Encaixe na Solara |
| --- | --- | --- |
| Duração máx. de Function | **300 s default e máximo** (streaming incluso no tempo) | SSE de 55 s cabe com folga; export de 45 s cabe |
| Memória | **2 GB / 1 vCPU** default e máximo | Binário Rust leve; folga |
| Bundle (uncompressed) | **250 MB** | Release não medido (§1) — risco até provar |
| Request body | **4,5 MB** default (20 MiB só beta Node/Python/Bun com 4 GB/Pro) | **Import de 16 MiB quebra** (`import_http.rs:20`) |
| Response body | 4,5 MB, exceto respostas em streaming | SSE streamado ok em tese |
| Cron | Hobby: **1×/dia**, precisão por hora (±59 min) — <https://vercel.com/docs/cron-jobs/usage-and-pricing> | `0 6 * * *` atual cabe; horário exato não garantido |
| Cotas gratuitas | 1M invocations, 4 CPU-hrs ativas, 360 GB-hrs de memória provisionada, 100 GB transfer (página Hobby) | SSE ocioso segurando instância provisionada consome GB-hrs — magnitude **não medida** |
| Região | 1 região por projeto no Hobby | `gru1` já está no `vercel.json:4` |

Cron na Vercel chama a **URL de produção do próprio projeto** com
`Authorization: Bearer $CRON_SECRET` quando a env existe
(<https://vercel.com/docs/cron-jobs>) — exatamente o contrato que
`cron_http.rs:53-70` já implementa. Se o Rust for um projeto Vercel
separado, o cron precisa morar nesse projeto (ou num scheduler externo
chamando a URL pública dele).

### 2.4 O que foi provado localmente (harness descartável, fora do repo)

Harness em `%TEMP%\opencode\solara-hosting-spike-harness` (cópia mínima
do template oficial + um handler no formato exato da Solara:
`Sse::new(stream customizado).keep_alive(25s).text("heartbeat")` com
`retry: 1000` e evento `ready`). Comandos reais executados:

```
# 1) cargo check — exit 0
    Checking vercel_runtime v2.4.1
    Checking vercel-rust-axum-spike ... 
    Finished `dev` profile in 42.90s

# 2) cargo build SEM o PATH corrigido — exit 101
    error: error calling dlltool 'dlltool.exe': program not found
    (toolchain default local é gnu; dlltool existe em C:\msys64\mingw64\bin)

# 3) cargo build COM C:\msys64\mingw64\bin no PATH — exit 0 em 33.46s

# 4) vercel dev --local --listen 127.0.0.1:39777  (sem linkar projeto)
    health 200 ok
    --- /stream ---
    HTTP/1.1 200 OK  content-type: text/event-stream
    data: tick-1 ... data: tick-5        (curl exit 0)
    --- /solara-sse ---
    HTTP/1.1 200 OK  content-type: text/event-stream
    retry: 1000 / event: ready data: {} / event: notification {"tick":1..3}
    (curl exit 0)
```

Também registrado honestamente: a **primeira** tentativa de
`vercel dev --local` falhou com
`ENOENT: scandir '...\target\debug\deps\.tmp*.temp-archive'` antes da
correção de PATH; a segunda, após `cargo build` verde, subiu e respondeu.
A causa do ENOENT não foi isolada — não afirmo que o PATH foi a cura,
só que o estado final repetível foi: build verde → dev responde.

**O que isto prova:** o formato de handler da Solara (Axum 0.8 + `Sse`)
compila contra `vercel_runtime` 2.4.1 com feature `axum` e entrega
eventos SSE corretos sob `VercelLayer` no runtime **local** da Vercel.
**O que NÃO prova:** buffering/duração/reuso de instância no Fluid
compute hospedado, nem comportamento do pool sqlx sob concorrência de
instâncias. SSE hospedado permanece **não verificado**.

### 2.5 Por que NÃO houve preview deploy (bloqueador, não preguiça)

O brief permitia preview descartável **“nunca production alias”**.
O guia oficial (lido neste spike) afirma, sobre `vercel deploy` sem
`--prod`:

> "without it, a new project's first deployment still goes to production
> and subsequent deployments are previews"
> — <https://vercel.com/kb/guide/vercel-functions-on-rust> §4

O worktree não tem link local (`.vercel/project.json` ausente) e criar
projeto novo pelo CLI colocaria o primeiro deploy no alias de produção
desse projeto novo — violando a restrição do brief. `vercel build`
exige link/pull prévio, mesmo problema. Portanto: **deploy hospedado
não executado**. Desbloqueio exige a dona criar (ou autorizar) um
projeto Vercel de spike separado, sem tocar o `solara-plural`, e aceitar
a semântica do primeiro deploy — aí sim o harness §2.4 vira preview real
com env descartável (banco descartável, nunca o de produção).

---

## 3. Alternativas free (doc oficial, verificadas em 2026-12-09)

### 3.1 Koyeb — free instance (container)

<https://www.koyeb.com/docs/faqs/pricing> ("Is there a free tier?"):
1 web service free por organização, Frankfurt ou Washington D.C.,
**512 MB RAM, 0.1 vCPU, 2 GB SSD**; Postgres free separado limitado a
5 h ativas/1 GB (não usar: o PG continua sendo o Supabase atual).
"Isto" cobre: `vercel whoami` etc. não se aplicam — nenhum recurso foi
criado.

<https://www.koyeb.com/docs/run-and-scale/scale-to-zero>:
a free instance **escala para zero após 1 h sem tráfego, não dá para
desabilitar** nem customizar o período; acordar de deep sleep leva
1-5 s típicos de cold start (light sleep de ~200 ms é preview e não se
aplica ao free). Doc de Rust deles usa o padrão `PORT` + `0.0.0.0`
(<https://www.koyeb.com/docs/deploy/rust>) — exatamente o conserto §5.1.

Ressalvas medidas: a mesma FAQ de pricing diz que a Koyeb **exige cartão**
("We require a credit card to prevent fraud and abuse", com hold de
US$29) e que ao assinar o plano padrão é Pro (cobrado pro-rata) até
fazer downgrade para Starter — o custo-zero depende de a dona executar
esse downgrade e não criar recurso pago. Região free não inclui
São Paulo (`gru1` atual) → latência até o Supabase **não verificada**.
Encaixe: processo único long-lived preserva broker SSE instantâneo e
pool de 3 conexões trivial contra o teto do Supabase (§3.5).

### 3.2 Render — free web service (container)

<https://render.com/docs/free>:
**750 instance-hours/mês** por workspace; **spin-down após 15 min sem
tráfego inbound** (HTTP ou WebSocket), wake em ~1 min com página de
loading; filesystem efêmero; 0.1 CPU/512 MB no plano free; "Do not use
them for production applications" (texto literal da doc). Free não
suporta persistent disk, scaling além de 1 instância, one-off jobs,
shell. **SMTP: free não envia saída nas portas 25/465/587** — a porta
default da Solara é 587 (`password_reset.rs:193`), então
password-reset por e-mail **quebra no Render free** sem trocar de
provedor (API HTTPS de e-mail transacional, fora do escopo).
Cron externo diário acorda a instância (~1 min antes de responder ao
scheduler seguinte). Sem sleep, o teto de 750 h < 744 h de um mês de
31 dias só por 6 h — na prática o spin-down economiza horas, mas
estourar o teto **suspende todos os free services até o mês seguinte**.

### 3.3 Fly.io — Free plan (não é custo-zero à prova de esquecimento)

<https://fly.io/docs/about/free-plan/>: conta nova ganha **US$1 por
7 dias sem cartão** (máquinas param após 5 min contínuos); com cartão,
**US$5/mês** cobrindo Machines/volumes/transfer e 1 Managed Postgres
Developer (US$4). <https://fly.io/docs/about/pricing/>: a menor Machine
always-on (`shared-cpu-1x` 256 MB, iad/ewr) custa **US$2.19/mês** —
cabe nos US$5 **se** nada mais for criado nem houver egress relevante.
O risco está escrito na doc do free plan: ao passar de US$5 a org
migra para Pay As You Go e **"the whole month's usage is billed at
standard rates from the first cent, not just the usage above $5"**.
Para um requisito de custo-zero estrito, isso reprova o Fly como
recomendação primária, apesar de ser tecnicamente o melhor container
always-on barato. Limites do free: até 3 Machines, 1 membro.

### 3.4 Cloudflare Containers — excluído por custo

<https://developers.cloudflare.com/containers/platform/pricing/>:
Containers são cobrados por vCPU/memória/disco **dentro do Workers
Paid (US$5/mês)**; a coluna "Free" da tabela de preços é **N/A**.
Instância `lite` (1/16 vCPU, 256 MiB, 2 GB) caberia na Solara, mas o
plano pago viola o requisito. arquitetura Workers+Durable Object
também mudaria o modelo de deploy (Worker roteando para container).
**Fora do ranking.**

### 3.5 Supabase (banco atual) — o teto de conexões manda no desenho

<https://supabase.com/docs/guides/platform/compute-and-disk>:
compute **Nano (free)**: 60 conexões diretas máx., 200 clientes de
pooler, **pool size default do pooler = 15** conexões backend.

<https://supabase.com/docs/guides/database/connecting-to-postgres>:
- backend persistente/container → **direct connection** (IPv6 no free;
  IPv4 exige add-on de plano pago) ou **shared pooler session mode**
  (porta 5432, IPv4, suporta prepared statements);
- serverless/edge → **shared pooler transaction mode** (porta 6543),
  que **não suporta prepared statements** (desligar no driver), nem
  cursores além da transação, nem estado de sessão (advisory lock,
  LISTEN/NOTIFY, temp tables), nem query pipelining.

Implicações medidas, não opinadas:
- **Container único (Koyeb/Render/Fly):** pool da app = 3 (§1), folga
  enorme no teto de 60/200. Session mode ou direct servem; sqlx com
  prepared statements fica no caminho suportado (session/direct).
- **Vercel Functions:** cada instância aquecida abre seu pool de 3.
  Contra o pool size default 15 do shared pooler, **5 instâncias
  aquecidas saturam os backends** — e o nº de instâncias não é
  controlável. Transaction mode exigiria desligar prepared statements
  no sqlx (setting equivalente **não verificado** para sqlx; a tabela
  da doc cobre postgres.js/Prisma/asyncpg/JDBC e manda Rust ver a
  página de KB "Disabling prepared statements"). Session mode alivia
  prepared statements, mas o teto de 15 backends continua.
  Mitigação típica (pool = 1 por instância) serializaria as 3 conexões
  atuais em 1 por instância — mudança de comportamento sob carga,
  **não provada** neste spike.
- Manter **uma** instância quente (container) elimina a classe inteira
  de problema. É o argumento técnico mais forte contra Function-por-
  request para este servidor.

### 3.6 Topologia "static+API split" (vale para #1/#2/#4)

Manter o Next na Vercel (domínio público, assetlinks/manifest já
funcionando) e o Rust num container free, com **rewrite da Vercel
proxando `/api/*` (e as páginas SSR) para a origem Rust**: o padrão já
existe no repo (`next.config.mjs:67-74`, rewrite de assetlinks).
Vantagens: cookies/EventSource same-origin sem CORS novo; assetlinks e
`/manifest.json` continuam na raiz pública; o cron pode continuar na
Vercel chamando `/api/cron/maintenance` (que o rewrite encaminha ao
Rust com o mesmo `CRON_SECRET`). Custo: uma chamada extra Vercel→host
por request (latência **não medida**) e o rewrite precisa excluir o que
é do Next. Alternativa inversa (Rust como origem pública inteira) exige
servir `/icons/*` do `public/` no container (§1, linha shell).

---

## 4. Matriz comparativa (síntese do medido)

| Critério | Koyeb free | Render free | Vercel Rust (Hobby) | Fly free c/ cartão |
| --- | --- | --- | --- | --- |
| Processo long-lived | Sim (dorme 1 h idle) | Sim (dorme 15 min idle) | **Não** — Function por invocation, Fluid reusa instância sem garantia | Sim (Machine) |
| SSE 55 s + reconnect | Nativo, sem cap | Nativo; 1ª conexão após sleep espera ~1 min | Cap 300 s; formato provado **local**, hospedado não | Nativo, sem cap |
| Broker em memória | Intacto (1 instância) | Intacto (1 instância free) | Degrada cross-instance p/ poll 30 s | Intacto (1 Machine) |
| Pool PG vs Supabase Nano | 3 ≪ 60/200, session/direct ok | Idem | N×3 por instância vs backend 15 do pooler; transaction mode quebra prepared stmt | 3 ≪ teto, direct ok |
| Cron diário | Scheduler externo acorda (1-5 s) | Scheduler externo acorda (~1 min) | Cron Vercel nativo 1×/dia ±59 min chama o próprio projeto | Scheduler externo (flyNow/acorda Machine) |
| Cold start | 1-5 s após sleep | ~1 min após spin-down | ms-segundos de Function (bytecode cache só prod) | ~segundos se auto-stop |
| SMTP password-reset (587) | **Não verificado** | **Bloqueado no free (25/465/587)** | **Não verificado** | **Não verificado** |
| Custo-zero estrito | Free instance nunca cobra; exige cartão+hold na conta | Free dentro de 750 h; sem cartão suspende no estouro em vez de cobrar | Hobby grátis dentro das cotas; Beta pode mudar | **Não**: estouro de US$5 cobra o mês inteiro |
| Região perto de `gru1` | Não (fra/was free) | Há opções (não verificadas) | Sim, `gru1` já configurado | Há (preço varia por região) |
| Mudança de código p/ provar | Bind `PORT` + origem (§5.1) | Idem | Entry `VercelLayer` + pool lazy + origem + import 16 MiB (§5.2) | Bind `PORT` + origem |

---

## 5. Mudanças mínimas exatas do corte (por caminho)

Nada disto foi aplicado — é o inventário do que o corte precisará.
Ordem = obrigatória para **todos** os caminhos primeiro.

### 5.1 Comum a qualquer host (container ou Function)

1. **Bind fora do loopback** — `rust/server/src/main.rs:110`:
   ler `PORT` (fallback `39180`), bindar `0.0.0.0`. Padrão igual ao
   example oficial da Koyeb (env `PORT`, bind `0.0.0.0`) — em Function
   Vercel este item é substituído pelo entry §5.2.
2. **Check de origem configurável** — substituir o par literal
   `localhost:39180`/`127.0.0.1:39180` nos 6 módulos da §1 por:
   origem pública vinda de env (ex.: `SOLARA_PUBLIC_ORIGIN`) aceita
   junto do loopback de dev, **ou** comparação `Origin.host == Host`.
   Sem isto, POST SSR 403 em produção (inclui troca de front, perfil,
   admin) mesmo com o bind certo.
3. **Env de produção completas** (§1): `NODE_ENV=production`,
   `SOLARA_RUST_DATABASE_URL`, `CRON_SECRET` (segredo novo do host —
   não reutilizar sem rotação consciente), `NEXTAUTH_URL` (origem
   pública), `ADMIN_EMAILS`, `TWA_PACKAGE_NAME`,
   `TWA_SHA256_FINGERPRINTS`, `SMTP_*` onde o host permite a porta.
4. **Connection string conforme o modo** (§3.5): container →
   direct/session (5432); Function → decidir transaction (6543,
   prepared off no sqlx) vs session e **provar com banco descartável**
   antes de qualquer dado real.
5. **Health check** já existe: `GET /health` (`main.rs:63`) — apontar
   o probe da plataforma para ele. Sem `SOLARA_RUST_DATABASE_URL` o
   processo sobe degradado só com `/health` (63+64) — o probe **não**
   pode ser só esse path se quiser detectar DB fora; usar também um
   request autenticado de smoke no pós-deploy.

### 5.2 Se for container (Koyeb/Render/Fly) — o corte menor

6. **Dockerfile novo** (não existe hoje): multi-stage
   `rust:bookworm` → `cargo build --release` no workspace
   `rust/Cargo.toml`, stage final `debian:bookworm-slim` copiando
   `solara-server`; `CMD` só executa (a porta vem da env). Copiar
   também `public/icons/` + `favicon.ico` para a imagem **ou** manter
   o split §3.6 (Next/Vercel servindo os estáticos).
7. **Scheduler externo** para `GET /api/cron/maintenance` com
   `Authorization: Bearer $CRON_SECRET` 1×/dia (ou manter o cron da
   Vercel via rewrite §3.6). Sem scheduler, purge de contas/expirados
   **para** — é garantia de privacidade, não telemetria.
8. **SMTP**: Koyeb/Fly não verificados quanto à porta 587; Render
   free bloqueado (§3.2) → no Render, trocar para provedor com API
   HTTPS ou aceitar reset só via admin. Decidir **antes** do corte.

### 5.3 Se for Vercel Rust Functions — refator maior, provar antes

9. **Virar o crate em lib + entry fino**: hoje `server/src/main.rs`
   concentra `mod`s e o `TcpListener` (linhas 1-117), sem `lib.rs`.
   Extrair `pub fn routes(pool) -> Router` para uma lib e criar
   `api/axum.rs` com `VercelLayer` + `vercel_runtime::run` (shape do
   template oficial, provada no harness §2.4). `Cargo.toml` na **raiz
   do projeto Vercel** com `[[bin]]` por handler — hoje a raiz é o
   Next (`package.json`), então ou o projeto Vercel do Rust é
   **separado** (subdomínio + rewrite do Next, §3.6), ou o monorepo
   precisa de configuração de builds por path não trivial.
   **Não verificado** como o builder Rust da Vercel resolve workspace
   aninhado em `rust/` — provar no spike de preview (§2.5).
10. **Pool lazy por instância**: trocar o boot sequencial de
    `main.rs:64-68` por inicialização única preguiçosa
    (`OnceCell<PgPool>`), `max_connections(1)` inicial recomendado
    pela doc de serverless do Supabase (§3.5), subindo só com
    evidência de fila. Sem DB, as rotas atuais somem silenciosamente
    (só `/health`) — em Function isso vira 404 em tudo em vez de erro
    de boot; manter comportamento explícito (503) é decisão do corte.
11. **SSE via canal**: adaptar `notifications_stream_http.rs:184-201`
    para o caminho documentado (`stream_response`, §2.2) **ou** provar
    em preview que o `Sse` atual entrega sem buffering com os headers
    `no-cache, no-transform` + `x-accel-buffering: no` (linhas
    191-199). Localmente o formato passou (§2.4); hospedado, não sei.
12. **Import 16 MiB**: fora do limite de 4,5 MB da Function (§2.3).
    Opções: aceitar a quebra declarada, reduzir o limite (muda
    produto — não é decisão deste spike), ou deixar import só no
    container. **Decisão consciente exigida.**
13. **`vercel.json` do projeto Rust**: rewrite catch-all, `regions:
    ["gru1"]`, `functions: {"api/axum.rs": {"maxDuration": 300}}`
    (teto Hobby), cron diário se o projeto for o público, envs
    Preview/Production separadas (nunca linkar o DB de produção no
    preview). E reverter o espírito de `deploymentEnabled:false` só
    no projeto novo — o `vercel.json:2` atual do repo **fica como
    está** até ordem explícita de corte.
14. **Gate de bundle**: buildar `--release` Linux e medir o binário
    antes de prometer 250 MB (§1 mediu só debug Windows).

### 5.4 Rollback do corte (qualquer caminho)

O corte é aditivo enquanto o Next atual continuar sendo a produção:
voltar = remover rewrite/alias e o scheduler do host novo; nada no
banco muda (mesmas tabelas, escrita simultânea já é o estado atual do
plano em `docs/rust/DATA_COMPAT.md`). O único passo irreversível
possível é rotacionar `CRON_SECRET`/senha do DB — não fazer no spike.

---

## 6. Não verificado (bloqueadores honestos)

1. **Deploy hospedado Vercel não executado** — semântica de primeiro
   deploy (§2.5). Plano da conta Vercel/Supabase também não medido.
2. **Comportamento SSE hospedado** (buffering, corte aos 300 s,
   reuso de instância Fluid) — só local provado.
3. **sqlx + Supavisor transaction mode (6543)** — prepared statements
   desligáveis? setting exato? Não testado (sem banco descartável
   Supabase neste spike; o PG local de teste do repo está em
   `rust/compose.test.yml`, não subido para não gastar o envelope).
4. **Tamanho release Linux** do `solara-server` vs 250 MB.
5. **SMTP 587** em Koyeb/Fly/Vercel Functions (Render free: bloqueado,
   medido).
6. **Latência Koyeb fra/was → Supabase** (região do projeto Supabase
   não consultada — não abrir dashboard de produção para isto).
7. **Consumo real de cotas Hobby** com SSE conectado (GB-hrs de
   memória provisionada por hora de stream ocioso).
8. Preços/limites citados são de **2026-12-09** nas páginas oficiais
   listadas; free tiers mudam sem aviso (a própria doc do Supabase
   avisa que Nano "resources are subject to change").

---

## Apêndice A — comandos e saídas (resumo fiel)

```
$ vercel --version            → Vercel CLI 50.37.3 / exit 0
$ vercel whoami               → kittishy / exit 0
$ vercel project ls           → solara-plural.vercel.app sob julia-santinis-projects
$ git status --short          → (limpo) · git branch → solara/rust-web · HEAD 146b719
$ rustc --version             → rustc 1.94.1 (toolchain default local: gnu;
                                dlltool só via C:\msys64\mingw64\bin no PATH)
$ docker --version            → não reconhecido neste host (sem Docker local;
                                nenhum Dockerfile foi buildado aqui)

(harness %TEMP%\opencode\solara-hosting-spike-harness)
$ cargo check                 → exit 0, 42.90s (vercel_runtime v2.4.1)
$ cargo build (sem PATH fix)  → exit 101 dlltool.exe not found
$ cargo build (PATH fix)      → exit 0, 33.46s
$ vercel dev --local -l 127.0.0.1:39777
  /health     → 200 "ok"
  /stream     → 200 text/event-stream, 5 ticks (stream_response)
  /solara-sse → 200 text/event-stream, retry/ready/notification (formato Solara)
```

## Apêndice B — reproduzir o harness

1. Criar pasta com `Cargo.toml` do template oficial
   (`vercel_runtime 2.4` feature `axum`, `axum 0.8`, `[[bin]] axum →
   api/axum.rs`) — fonte:
   <https://raw.githubusercontent.com/vercel/examples/main/rust/axum/Cargo.toml>
2. `api/axum.rs` a partir de
   <https://raw.githubusercontent.com/vercel/examples/main/rust/axum/api/axum.rs>
   trocando os handlers por `/health`, `/stream` (`stream_response`) e
   um `Sse` no formato de `notifications_stream_http.rs`.
3. `vercel.json` com rewrite `/(.*) → /api/axum` (template oficial).
4. `cargo check && vercel dev --local --listen 127.0.0.1:39777`,
   depois `curl -m 8 /health /stream /solara-sse`.
   Em Windows de toolchain gnu: incluir `C:\msys64\mingw64\bin` no PATH
   (dlltool) ou usar toolchain MSVC.

Fontes oficiais usadas (todas lidas/fetchadas neste spike):
vercel.com/docs/functions/runtimes/rust ·
vercel.com/kb/guide/vercel-functions-on-rust ·
vercel.com/docs/functions/limitations ·
vercel.com/docs/plans/hobby ·
vercel.com/docs/cron-jobs/usage-and-pricing ·
vercel.com/docs/fluid-compute ·
vercel.com/docs/functions/streaming-functions ·
render.com/docs/free ·
koyeb.com/docs/faqs/pricing ·
koyeb.com/docs/run-and-scale/scale-to-zero ·
koyeb.com/docs/deploy/rust ·
fly.io/docs/about/pricing/ · fly.io/docs/about/free-plan/ ·
developers.cloudflare.com/containers/platform/pricing/ ·
supabase.com/docs/guides/database/connecting-to-postgres ·
supabase.com/docs/guides/database/connecting-to-postgres/pooling-and-limits ·
supabase.com/docs/guides/platform/compute-and-disk

---

## Spike hospedado executado em 2026-12-10

Execução autorizada em 2026-12-10, fora do repo do produto: harness em
`C:\Users\isand\AppData\Local\Temp\opencode\solara-hosting-spike2`
(cópia só-fonte do harness §2.4 — `Cargo.toml`/`Cargo.lock`/`api/axum.rs`/
`vercel.json`, sem `target/`; `.vercelignore` com `target`), projeto Vercel
descartável separado, sem env de produção, sem banco, sem tocar
`solara-plural`. Esta seção **substitui** o estado "não executado" de
§2.5/§6 itens 1–2 apenas no escopo abaixo; §§ anteriores ficam intactos
como registro do que era sabido em 2026-12-09.

### Mission A — Koyeb (tentativa timeboxed: PARADA na verificação humana)

Via Playwright, uma passada só, sem loops de retry:

1. `https://www.koyeb.com/sign-up` → **404** "Page not found".
2. `https://www.koyeb.com/` → links "Get Started" apontam para
   `https://app.koyeb.com/auth/signup`.
3. Signup abre (redirect WorkOS para `signin.koyeb.com/sign-up`):
   formulário **First name / Last name / Email / Continue**, alternativas
   "Continue with Google/GitHub", e — no snapshot de acessibilidade, nó
   `aria-hidden` — o texto **"Before continuing, we need to be sure you
   are human."** (widget de verificação humana/bot antes de continuar).

Parada ali, conforme a regra do spike (CAPTCHA/verificação → STOP):
nada foi preenchido nem submetido; o passo seguinte (senha — valor em
***, não reproduzido aqui —, verificação de e-mail e o cartão/hold
documentados em §3.1) **não foi alcançado**. Nenhuma conta criada,
nenhum recurso pago. Desbloqueio exige humano completar nome/sobrenome,
passar a verificação humana e concluir verificação de e-mail/cartão.

### Mission B — Vercel hospedado (prova principal: EXECUTADA e apagada)

CLI autenticado medido de novo: `vercel whoami` → `kittishy` (exit 0),
`vercel project ls` → `solara-plural` presente sob
`julia-santinis-projects`. Harness §2.4 reusado como estava (Axum 0.8 +
`vercel_runtime` 2.4.1, `VercelLayer`, rotas `/health`, `/stream` via
`stream_response` e `/solara-sse` no formato Solara) — `cargo check` na
cópia spike2 (PATH com `C:/msys64/mingw64/bin`, toolchain
`1.94.1-x86_64-pc-windows-gnu`): exit 0 em 45.17s.

| Etapa | Evidência medida |
| --- | --- |
| Projeto descartável | `vercel project add solara-rust-spike-20261210` → exit 0; `vercel link --yes --project solara-rust-spike-20261210 --scope julia-santinis-projects` → exit 0 (a 1ª tentativa sem `--scope` retornou `missing_scope` com o comando exato, repetido); `.vercel/project.json` → `projectName: solara-rust-spike-20261210` (≠ `solara-plural`) |
| Deploy | `vercel deploy --yes` (dir temporário, sem `--prod`) → exit 0; upload 24.9 KB; `Build Completed in /vercel/output [1m]` (Washington iad1); `λ api/axum (680.26KB) [iad1]`; deployment `dpl_9WZjtJCCg6yAZbJQJVxSJy4QBNbP`, `readyState READY`, `target production` — semântica de 1º deploy (§2.5) aplicada **só ao projeto spike**, que foi apagado em seguida |
| URL única (imutável) | `https://solara-rust-spike-20261210-9i6e22w3n-julia-santinis-projects.vercel.app` — curl puro a `/health`, `/stream`, `/solara-sse` → **302** `Location: https://vercel.com/sso-api?...`, corpo "Protected by Vercel Authentication" (Deployment Protection ativo na URL única) |
| URL única autenticada | `vercel curl /health --deployment dpl_9WZjtJCCg6yAZbJQJVxSJy4QBNbP` → corpo `ok`, exit 0 (token de bypass gerado automaticamente pelo CLI para o projeto spike; valor **não registrado**). Uma tentativa com flag `--max-time` após `--` falhou (`unknown or unexpected option: --max-time`, exit 1) antes do curl puro funcionar |
| Alias público `/health` | `GET https://solara-rust-spike-20261210.vercel.app/health` → **200**, `text/plain`, `Content-Length: 2`, corpo `ok`, `X-Vercel-Id: gru1::iad1::...` |
| Alias público `/stream` | **200**, `Content-Type: text/event-stream`, `Cache-Control: no-cache`, frames `data: tick-1` … `data: tick-5`, curl exit 0 |
| Alias público `/solara-sse` | **200**, `Content-Type: text/event-stream`, frames exatos do formato Solara: `retry: 1000`, `event: ready` `data: {}`, `event: notification` `{"tick":1..3}`, curl exit 0 |
| Exclusão do spike | 1ª `vercel project remove solara-rust-spike-20261210` parou no prompt `Are you sure? (y/N)` (default Não — projeto conferido ainda existente); confirmado com `y` via stdin → `Success! Project solara-rust-spike-20261210 removed [789ms]`. Verificação: `vercel project inspect solara-rust-spike-20261210` → `Error: There is no project for "solara-rust-spike-20261210"` (exit 1); `project ls` sem o spike e com `solara-plural` intacto; alias: 200 imediato pós-remoção (lag de edge) → **404 em +20s** → **404 `DEPLOYMENT_NOT_FOUND`** em +40s |

O que isto prova (e só isto): o runtime Rust Beta da Vercel builda do
fonte Windows→nuvem, hospeda a Function catch-all Axum (deployment
READY, bundle do **harness** 680,26 KB) e entrega SSE hospedado —
inclusive o handler `Sse` no formato da Solara, não só `stream_response`
— na URL pública do domínio do projeto. Fecha o item "SSE hospedado não
provado" de §2.4/§6 **para streams curtos** (frames em ~0,6s até fechar).

O que continua **não provado**: stream longo de 55s com heartbeat de 25s
e reconnect sob Fluid (as rotas do harness fecham após 3–5 frames; nenhum
drip de 55s foi executado); reuso de instância e custo em GB-hrs com
cliente conectado; pool sqlx ×N instâncias contra o pooler (§3.5); import
de 16 MiB vs limite de 4,5 MB (§2.3 — inalterado); tamanho do release
Linux do `solara-server` real (680 KB é o harness mínimo). Deployment
Protection na URL única também passa a ser fato operacional: smoke tests
externos precisam de `vercel curl`/bypass ou do alias público — em
produção real com domínio próprio isso se resolve na configuração do
projeto, mas não foi testado aqui.

### Recomendação atualizada (2026-12-10)

O ranking de §Resumo/§4 **não muda** com esta evidência — o que muda é o
risco nº 1 do caminho Vercel: "SSE hospedado não provado" cai para
streams curtos no formato exato, via alias público. Restam para a Vercel
os riscos que já eram os demais: Beta, pool ×3 por instância vs backend
15 do pooler, transaction mode sem prepared statements, import 16 MiB
fora do limite e broker cross-instance em poll de 30s.

- **Koyeb (#1 comportamental)** segue dependendo de aceite humano:
  Mission A parou na verificação humana antes de qualquer senha/e-mail/
  cartão — sem uma pessoa concluir o signup (e o downgrade p/ não-Pro de
  §3.1), #1 continua teórico.
- **Vercel (#3)** deixa de ser "só local provado" e vira "hospedado
  provado no formato"; se o mesmo domínio + cron nativo pesarem mais,
  a próxima prova obrigatória antes de qualquer corte é: (a) stream
  ≥55s com heartbeat/reconnect medidos no Fluid, (b) pool lazy=1 contra
  banco descartável via pooler, (c) decisão registrada sobre o import
  de 16 MiB (§5.3 itens 10–12) — nada disso foi feito neste spike.
- **Render (#2)** inalterado: sem cartão, mas dorme em 15 min e perde
  SMTP 587 no free (§3.2).

Nenhum projeto, env ou domínio de produção foi alterado; o projeto
spike deixou de existir (verificação acima) e `solara-plural` foi só
lido (`inspect`/`ls`) antes e depois.

## Spike hospedado do código real (2026-12-10)

Deploy do `solara-server` dual-mode **real** (worktree
`rust-web\solara-plural` @ `a567d03`, raiz do projeto `rust/` com
`vercel.json` — rewrite catch-all para `/api/index`, `maxDuration: 300`,
região `gru1` — e `api/index.rs` usando
`solara_server::serverless_app_from_env()` com pool lazy) num projeto
descartável novo, **sem nenhuma env de banco** (modo health-only, o
ponto do spike). `vercel whoami` → `kittishy`. O projeto de produção
`solara-plural` nunca foi linkado nem deployado.

| Etapa | Evidência medida |
| --- | --- |
| Projeto descartável | `vercel link --yes --project solara-server-spike-20261210` (em `rust/`) → exit 1 `missing_scope` com o comando exato sugerido; repetido com `--scope julia-santinis-projects` → exit 0, `projectName: solara-server-spike-20261210` em `.vercel/project.json` (≠ `solara-plural`) |
| 1ª tentativa de deploy | `vercel deploy --yes` → exit 1 `Error: Request body too large. Limit: 10mb`. Causa medida: o CLI não aplicou o `/rust/target/` do `.gitignore` da raiz do repo quando a raiz do projeto é o subdir `rust/` (o `.dockerignore` também não é consultado) e tentou subir `rust/target/` local (**31.265 MB medidos**); o payload sem `target/` é só 117 arquivos / 1,9 MB. Contorno **temporário só deste spike**: `rust/.vercelignore` com `target/` + `.vercel`, apagado ao fim (ver abaixo) — deploy real a partir de `rust/` precisa de um `.vercelignore` permanente, decisão fora do escopo desta seção |
| Deploy (2ª tentativa) | `vercel deploy --yes` → exit 0; upload 1,9 MB; deployment `dpl_CwDVZMuNbRV2qJRPnpAMgfv65M5o`, `readyState READY`, `target production` (semântica de 1º deploy aplicada só ao spike, já apagado); log de build (`vercel inspect <deployment> --logs`): build em iad1 (2 cores, 8 GB), 122 arquivos, `Build Completed in /vercel/output [7m]`, cache de build de 342,55 MB enviado; `vercel inspect` lista `λ api/index (8.91MB) [gru1]`; alias `https://solara-server-spike-20261210.vercel.app` atribuído em ~8 min |
| Resolução do bin aninhado (§5.3(9)) | **Resolvido.** O builder partindo da raiz `rust/` encontrou `api/index.rs` e compilou o workspace (build de 7 min + cache cargo de 342,55 MB): a Function `api/index` de 8,91 MB (vs 680,26 KB do harness mínimo) só existe se o `[[bin]] name = "index", path = "../api/index.rs"` declarado em `rust/server/Cargo.toml` foi resolvido contra a lib `solara_server` do workspace — e o `/health` hospedado responde com os headers do app (cadeia completa abaixo). Ressalva honesta: as linhas verbosas do cargo foram elididas pelo builder no stdout do deploy; a prova é `inspect` (build listada) + build concluído + comportamento em runtime, não linhas de log do cargo |
| Alias público `/health` | `GET https://solara-server-spike-20261210.vercel.app/health` (curl puro, sem bypass) → **200**, corpo `ok` (`Content-Length: 2`), `Content-Type: text/plain; charset=utf-8` — prova o modo health-only: nenhum env de banco e o pool lazy nunca abre |
| Alias público `/en/login` | **404**, `Content-Length: 0`, corpo vazio (headers do app presentes — o router do `solara-server` foi atingido; a rota não foi servida neste modo sem banco). Registrado como observado; causa não isolada neste spike (nenhum env foi setado por desenho) |
| Alias público `/manifest.json` | **404**, `Content-Length: 0`, corpo vazio, mesmos headers do app |
| Headers observados (nas 3 respostas) | `Content-Security-Policy: default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https:; font-src 'self' data:; connect-src 'self'; worker-src 'self'; manifest-src 'self'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'` · `Strict-Transport-Security: max-age=31536000; includeSubDomains` · `X-Frame-Options: DENY` · `X-Content-Type-Options: nosniff` · `Cross-Origin-Opener-Policy: same-origin` · `Referrer-Policy: same-origin` · `Permissions-Policy: camera=(), microphone=(), geolocation=()` · `Cache-Control: private, no-store` · `Server: Vercel` · `X-Vercel-Cache: MISS` · `X-Vercel-Id: gru1::gru1::…` (execução em gru1, como configurado no `vercel.json`) |
| Exclusão do spike | `'y' \| vercel project remove solara-server-spike-20261210 --scope julia-santinis-projects` → `Success! Project solara-server-spike-20261210 removed [738ms]`. Verificação: `vercel project inspect solara-server-spike-20261210` → `Error: There is no project for "solara-server-spike-20261210"` (exit 1); `vercel project ls` sem o spike e com `solara-plural` intacto (1ª linha, `https://solara-plural.vercel.app`, atualizado há 2d); alias: **404 imediato** pós-remoção → **404 `DEPLOYMENT_NOT_FOUND`** em +25s (body `The deployment could not be found on Vercel.` — HSTS de plataforma `max-age=63072000; includeSubDomains; preload`, distinto dos headers do app acima) |
| Limpeza local | Removidos `rust/.vercel/`, o `.vercelignore` temporário e o `rust/.gitignore` criado pelo `vercel link`; `git status --short` no worktree limpo antes desta seção (única modificação posterior: este arquivo) |

O que isto prova (e só isto): o código real dual-mode builda e roda
hospedado como **uma** Function catch-all a partir da raiz `rust/` —
incluindo a resolução do `[[bin]]` aninhado no workspace (§5.3(9),
fechado) — e o modo health-only responde 200 sem env de banco, já com
o conjunto completo de headers de segurança do app, na região gru1.

O que continua **não provado**: rotas com banco hospedadas (nenhum env
de DB foi exercitado — exige banco descartável via pooler,
`SOLARA_PG_STATEMENT_CACHE=off` em transaction mode, e reabriria a
pergunta do pool lazy=1); SSE longo hospedado no código real (este
spike só curlou `/health`, `/en/login`, `/manifest.json` — a evidência
de SSE segue sendo a do harness de streams curtos, §acima); pool
sqlx ×N instâncias contra o pooler e custo GB-hrs/concorrência;
import de 16 MiB vs limite de 4,5 MB do corpo da Function (inalterado;
`maxDuration: 300` não muda o limite de payload); rotas de UI
(`/en/login` e `/manifest.json` deram 404 neste modo); cold start (não
medido — o primeiro curl foi pós-alias, `Age: 0`); e o `.vercelignore`
permanente para `target/` num deploy real a partir de `rust/`.
