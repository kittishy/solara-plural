# CUTOVER.md — Corte de produção Next.js → Rust (Vercel Functions, projeto novo)

**Data:** 2026-12-10 · **Estado: NÃO EXECUTADO.** Este documento foi escrito sem
executar nenhum passo abaixo: nenhum projeto Vercel foi criado, nenhuma env foi
setada, nenhum SQL foi aplicado, nenhum domínio foi movido. Cada passo traz o
seu estado; onde o estado é "não executado", o executor deve tratar o passo
como trabalho por fazer, não como fato.

**Caminho escolhido:** Vercel Rust Functions em **projeto Vercel novo e
separado**, com root directory `rust/`. Motivo registrado no spike
(`HOSTING_SPIKE.md`, seção "Spike hospedado executado em 2026-12-10",
Mission A): o signup da Koyeb parou na verificação humana antes de
senha/e-mail/cartão — sem ação manual da titular, esse caminho não é
executável. A Vercel Rust é o único caminho executável sem signup manual nem
cartão. O ranking comportamental do spike (§4) **não muda**: Koyeb continua
melhor encaixe teórico; este corte aceita conscientemente os riscos da
Function (§8).

**Invariantes (não negociáveis neste corte):**

1. O projeto Next de produção (`solara-plural`, `vercel.json` da raiz do repo:
   `framework: nextjs`, região `gru1`, cron `0 6 * * *`, e
   `"git.deploymentEnabled": {"solara/rust-web": false}`) **não é alterado**
   por este runbook até o §5.3 (troca de domínio). Linkar, deployar ou setar env
   a partir da raiz do repo contra esse projeto é **STOP** imediato.
2. Servidor Rust e Next compartilham o mesmo Postgres/Supabase. O corte é
   troca de origem pública (domínio), não migração de dados.
3. Nenhum valor de secret é impresso, colado em chat, log ou commit. Valores
   entram só no dashboard da Vercel (ou prompt interativo de CLI). Este
   documento contém apenas **nomes** de variáveis.
4. Sessões não cruzam entre Next e Rust nos dois sentidos (medido:
   `ROLLBACK_REHEARSAL.md` passo 5, 401/401). Todo usuário refaz login no
   corte — e de novo num rollback. Isso é esperado, não é defeito.
5. Se qualquer gate de §1 falhar, **não** improvisar correção neste
   procedimento: parar, registrar a saída exata e devolver ao orquestrador.

---

## 1. Precondições (gates — todos NÃO EXECUTADOS em 2026-12-10)

Medido ao escrever este documento no worktree
`C:\Users\isand\.codex\worktrees\rust-web\solara-plural`:
`rust/vercel.json` ausente, `rust/api/index.rs` e `rust/api/axum.rs` ausentes,
nenhuma dependência `vercel_runtime` em `rust/` (grep vazio). Ou seja: o
refactor de entry-point **não está mergeado**. O executor re-mede cada item
antes de começar; divergência = STOP.

### 1.1 Entry refactor mergeado [NÃO EXECUTADO]

Forma planejada esperada (shape do template oficial, provado no harness do
spike §2.4/§5.3 item 9):

- [ ] `rust/server/src/lib.rs` (ou equivalente) expondo
      `pub fn routes(pool: PgPool) -> Router` — hoje tudo está em
      `rust/server/src/main.rs:1-236` com `mod`s privados e `TcpListener`.
- [ ] `rust/api/index.rs` fino: monta o router com `VercelLayer` e chama
      `vercel_runtime::run(app)`. **Nome do arquivo:** este runbook usa
      `index.rs`; o spike planejou `axum.rs`. O executor confirma o nome real
      do merge e usa **esse** nome em todos os lugares abaixo (rewrite,
      `functions`, este documento §6) — única adaptação permitida, sem
      renomear por conta própria.
- [ ] `rust/Cargo.toml` (raiz do projeto Vercel = `rust/`) com
      `[package]`/workspace resolvível pelo builder Rust e
      `[[bin]] name = "index"` (ou o nome confirmado acima) apontando para
      `api/index.rs`; dependência `vercel_runtime` 2.x com feature `axum`.
- [ ] Handler de login sem `ConnectInfo<SocketAddr>` obrigatório: hoje
      `rust/server/src/auth_http.rs:97` exige `ConnectInfo(peer)` para
      rate-limit por IP. Na Function não há `TcpListener`; o entry precisa
      prover um `ConnectInfo` substituto ou a rota deve aceitar a ausência.
      Gate: `POST /api/auth/login` não pode dar 500/panic no entry Vercel.
- [ ] `rust/vercel.json` presente com rewrite catch-all
      `/(.*) → /api/index`, `regions: ["gru1"]`,
      `functions: {"api/index.rs": {"maxDuration": 300}}` e o cron de §6.
      (Hoje ausente — medido.)
- [ ] Ícones estáticos: o Rust serve `/manifest.json` e `/service-worker.js`
      embutidos, mas **não** serve `/icons/*` nem `favicon.ico`
      (`rust/server/src/shell_http.rs:41-45`); o precache do SW inclui
      `/icons/icon-192.png` etc. Confirmar que o merge coloca
      `public/icons/` + `favicon.ico` sob `rust/` como estáticos do projeto
      novo. Sem isso, §4.6 falha e o corte **para** (§8).

### 1.2 Pool lazy + modo de conexão provado [NÃO EXECUTADO]

- [ ] Pool de boot substituído por inicialização lazy única por instância
      (`OnceCell<PgPool>`), começando em `max_connections(1)` — hoje ainda é
      o boot sequencial `max_connections(3)` em
      `rust/server/src/main.rs:178-182` (spike §5.3 item 10). Sem DB, o entry
      deve responder erro explícito nas rotas DB, não sumir com elas
      silenciosamente além de `/health`.
- [ ] `SOLARA_RUST_DATABASE_URL` de produção em **session mode** (porta
      5432 do pooler compartilhado) para este corte. Transaction mode
      (6543) **não** usar até provar o desligamento de prepared statements
      no sqlx (spike §3.5; setting exato não verificado). Session mode
      suporta prepared statements; o teto continua sendo o pool size do
      pooler (default 15 backends no Nano) — ver §8.

### 1.3 Spike re-proof hospedado COM banco [NÃO EXECUTADO]

O executado em 2026-12-10 (spike, seção datada) prova apenas: harness mínimo
sem banco entregando SSE curto pela URL pública. Continuam **não provados**:
stream ≥55s com heartbeat/reconnect no Fluid, pool sqlx × instâncias contra
o pooler. Antes do §5 (domínio), o executor executa hospedado, com banco
descartável (ver §4, rodada A):

- [ ] Stream SSE autenticado ≥55s: frames `retry: 1000` + `event: ready`,
      heartbeat `: heartbeat` a cada 25s **recebido a tempo real** (não
      buffered no fim), auto-close ~55s e reconnect com novo `ready`.
      Constantes atuais: `notifications_stream_http.rs:67,70`
      (HEARTBEAT 25s, AUTO_CLOSE 55s).
- [ ] Login real via `POST /api/auth/login` contra o banco descartável
      hospedado (conta de teste criada nesse banco), cookie de sessão
      funcionando em `GET /api/members` e no stream.
- [ ] Tamanho do bundle da Function no log do deploy < 250 MB (o harness
      mínimo mediu 680,26 KB; o `solara-server` real release Linux **não**
      foi medido — spike §1/§6 item 4). Se o build estourar, STOP.

### 1.4 Check de origem em domínio público [parcialmente medido]

O spike §1/§5.1 descreve origem literal `localhost:39180` nos 6 módulos SSR.
**O código atual já mudou** (medido em 2026-12-10): os seis
`check_origin` aceitam `Origin == "{scheme}://{host}"`, com scheme de
`x-forwarded-proto` (fallback `http`) — ex.:
`rust/server/src/pages_home_http.rs:116-130`, e idênticos em
`preview.rs:89`, `pages_members_http.rs:126`, `pages_front_http.rs:112`,
`pages_social_http.rs:220`, `admin_pages_http.rs:125`. O gate que falta é
operacional, não de código:

- [ ] No smoke pré-domínio (§4.5), um POST SSR com `Origin: https://<alias>`
      passa (não-403) através do proxy da Vercel — prova que o
      `x-forwarded-proto` chega certo no entry. Sem essa prova, páginas SSR
      respondem 403 em produção (troca de front, perfil, admin, pin).

### 1.5 Demais gates

- [ ] `cargo fmt --check`, `cargo clippy --workspace -- -D warnings` e a
      suíte `cargo test` verdes no commit que será deployado (colar a saída
      real no relatório do executor; não herdado deste documento).
- [ ] Backup do Supabase de produção verificado **e restore testado**
      (`docs/rust/DATA_COMPAT.md` item 5). Estado hoje: **não executado**
      neste runbook.
- [ ] Decisão registrada sobre o import de 16 MiB (§8): aceitar a quebra
      declarada para payloads >4,5 MB, ou adiar o corte. Sem esse registro,
      STOP.
- [ ] `vercel.json` da raiz relido e intacto (linhas 1-11 como no início
      deste documento) e alias `solara-plural.vercel.app` ainda apontando
      para o Next. Se já estiver diferente, STOP e re-planejar.

---

## 2. Criar o projeto Vercel novo (root `rust/`) [NÃO EXECUTADO]

Nenhum comando desta seção foi executado ao escrever este documento.

### 2.1 Nome e criação

Nome sugerido: **`solara-plural-rust`**. Se o nome estiver indisponível no
scope, usar `solara-rust-prod-<AAAA-MM-DD>` da data do corte e registrar o
nome final no relatório. Nunca reutilizar `solara-plural` (é o projeto Next).

Via CLI (escopo medido no spike: `julia-santinis-projects`), a partir de um
diretório temporário vazio para o `project add`, depois link **dentro de
`rust/`**:

```powershell
vercel whoami
vercel project ls                      # confirmar solara-plural presente e intocado
vercel project add solara-plural-rust
cd C:\Users\isand\.codex\worktrees\rust-web\solara-plural\rust
vercel link --yes --project solara-plural-rust --scope julia-santinis-projects
```

- [ ] Confirmar em `rust/.vercel/project.json` que `projectName` é o nome
      novo e **≠ `solara-plural`**. Se for igual, STOP: não deployar.
- [ ] A 1ª tentativa de `link` sem `--scope` pode retornar `missing_scope`
      (medido no spike); repetir com o comando exato acima.

Via dashboard (alternativa equivalente): Add New → Project → importar o repo
`kittishy/solara-plural`, branch que contém o merge de §1.1, **Root
Directory = `rust`**, Framework Preset = **Other** (se a UI oferecer Rust e
detectar `api/*.rs` + `Cargo.toml` na raiz `rust/`, é esse runtime; não
selecionar Next.js). Build/Output: deixar o default do runtime Rust —
se a UI exigir build command de Next, STOP.

### 2.2 Envs do projeto novo (antes do primeiro deploy)

Setar **antes** de deployar: sem `SOLARA_RUST_DATABASE_URL` o servidor sobe
degradado só com `/health` (padrão atual `main.rs:177-178`), e o primeiro
deploy distrairia o smoke. Método: dashboard do projeto novo →
Settings → Environment Variables → **Production**. Para variáveis não
secretas pode-se usar `vercel env add <NOME> production` a partir de `rust/`
(linkado no projeto novo); para **secretas, usar o dashboard** (prompt de
CLI também serve, mas nunca ecoar o valor em terminal/chat/log).
**Nunca** `vercel env pull` neste projeto (grava secrets em arquivo local).
Depois de qualquer mudança de env: redeploy (§2.3) — env nova não vale para
deploy já feito.

Escopo inicial (§4, rodada A): `SOLARA_RUST_DATABASE_URL` aponta para o
**banco descartável**, não o de produção. A troca para produção acontece em
§5.1, com redeploy. Preview: só com banco descartável; nunca linkar o DB de
produção em Preview.

| Var | Obrigatória | Valor / orientação (nome apenas — valor nunca neste doc) |
|---|---|---|
| `SOLARA_RUST_DATABASE_URL` | sim | URL do pooler Supabase em **session mode, porta 5432** (prepared statements OK). Não usar transaction mode 6543 neste corte (§1.2). Rodada A: banco descartável; rodada produção: §5.2. |
| `SOLARA_PUBLIC_URL` | sim | `https://solara-plural.vercel.app` (sem barra final). Origem dos links de reset — nunca o `Host` da requisição. |
| `NEXTAUTH_URL` | sim | Mesmo valor de `SOLARA_PUBLIC_URL`. O código dá precedência a `NEXTAUTH_URL` sobre `SOLARA_PUBLIC_URL` (`password_reset.rs:164-169`, `preview.rs:449-454`); setar as duas idênticas elimina ambiguidade. |
| `NODE_ENV` | sim | `production` (literal). Controla `Secure` de cookie e a mensagem do cron (`cron_http.rs:69`, `shell_http.rs:665`). |
| `CRON_SECRET` | sim p/ cron | Gerar novo localmente (`openssl rand -hex 32`), colar só no dashboard. Sem ela: cron 503 em produção; header divergente: 401 (`cron_http.rs:62-79`). É também esta env que faz a Vercel Cron enviar `Authorization: Bearer $CRON_SECRET` (§6). |
| `ADMIN_EMAILS` | sim p/ admin | Lista separada por vírgula/espaço. Copiar o valor atual do projeto Next (Settings → Env, sem exibir em chat) se existir lá; senão, e-mail da dona + demais admins conhecidos. |
| `PUSH_SUBSCRIPTION_SECRET` | sim* | Segredo dedicado novo **ou** cópia do valor atual do projeto Next se existir — ver regra abaixo. Sem nenhum segredo da cadeia, registro de push falha fechado. |
| `INTEGRATIONS_TOKEN_SECRET` | sim* | Idem `PUSH_SUBSCRIPTION_SECRET`. Em produção, PluralKit sync falha fechado sem ele (`rust/store/src/member_sync.rs:90-92`). |
| `NEXTAUTH_SECRET` | se existir no Next | Fallback final da cadeia de push/integrações. Copiar por nome do projeto Next somente se já existir lá; não inventar um terceiro valor novo sem registrar a decisão. |
| `SMTP_HOST`, `SMTP_USER`, `SMTP_PASS` | reset por e-mail | Copiar por nome do projeto Next. Sem elas, reset responde 503 `EMAIL_NOT_CONFIGURED` (mesmo comportamento do TS). |
| `SMTP_PORT` | não (default 587) | Setar explicitamente `587` para não depender de default. |
| `SMTP_FROM` | não | Copiar do Next se existir; default do código deriva do `SMTP_USER`. |
| `NEXT_PUBLIC_WEB_PUSH_VAPID_PUBLIC_KEY`, `WEB_PUSH_VAPID_PRIVATE_KEY`, `WEB_PUSH_VAPID_SUBJECT` | push web | Trio copiado por nome do projeto Next (a chave pública precisa ser a mesma dos navegadores já inscritos, senão todo device reinscreve). Sem o trio: `web_push_not_configured`. |
| `FIREBASE_SERVICE_ACCOUNT_JSON` | push Android | Alternativa única-preferida, ou o trio abaixo. Copiar do Next por nome. Sem elas: `fcm_not_configured`. |
| `FIREBASE_PROJECT_ID`, `FIREBASE_CLIENT_EMAIL`, `FIREBASE_PRIVATE_KEY` | push Android | Alternativa ao JSON único — setar um dos dois formatos, nunca os dois pela metade. |
| `TWA_PACKAGE_NAME`, `TWA_SHA256_FINGERPRINTS` | assetlinks/TWA | Copiar por nome do Next se existirem. Sem elas, `/.well-known/assetlinks.json` sai vazio (`assetlinks_http.rs:49-50`) e a verificação Android quebra. |

\* **Regra dos segredos de push/integração (não improvisar):** push tokens e
integration tokens já gravados foram criptografados com os valores atuais do
projeto Next. Portanto: se `PUSH_SUBSCRIPTION_SECRET`,
`INTEGRATIONS_TOKEN_SECRET` ou `NEXTAUTH_SECRET` existirem no projeto Next,
copiar **os mesmos valores, por nome, via dashboard, sem exibi-los**.
Se algum deles não existir no Next, gerar valor novo dedicado (dois segredos
distintos para `PUSH_SUBSCRIPTION_SECRET` e `INTEGRATIONS_TOKEN_SECRET`) e
registrar que devices/tokens antigos precisarão se reinscrever/revincular.

**Não setar** no projeto Vercel: `SOLARA_BIND_HOST` e `PORT` (são do caminho
container/`TcpListener`, `main.rs:227-229`; a Function não escuta porta) nem
`SOLARA_TRUSTED_PROXY` (só ligar com proxy que sobrescreva `X-Forwarded-For`;
o comportamento de IP no entry é gate de §1.1, não env para ligar por
tentativa).

### 2.3 Primeiro deploy do projeto novo — semântica especial [NÃO EXECUTADO]

Fato medido no spike (§2.5 e seção datada): sem `--prod`, o **primeiro**
deploy de um projeto novo ainda vai para **production**; os seguintes são
preview. No projeto novo isso é desejado e não toca o Next:

```powershell
cd C:\Users\isand\.codex\worktrees\rust-web\solara-plural\rust
vercel deploy --yes
vercel project inspect solara-plural-rust   # confirmar projeto novo,≠ solara-plural
```

- [ ] Registrar: deployment id, URL do alias do projeto
      (`https://solara-plural-rust.vercel.app`), tamanho do bundle no log
      (`λ api/index …`), `readyState`.
- [ ] Se o build do runtime Rust falhar por workspace aninhado não resolvido
      (risco aberto do spike §5.3 item 9), STOP — é defeito do merge de §1.1,
      não se contorna neste runbook.
- [ ] Deployments seguintes (antes da troca de domínio): `vercel deploy --yes`
      gera preview; usar o alias de produção do projeto novo para o smoke de
      §4. Depois de qualquer mudança de env ou código: redeploy e repetir
      `GET /health` antes de prosseguir.

---

## 3. Banco — rodada descartável (pré-smoke) [NÃO EXECUTADO]

Usar um Postgres/Supabase **descartável** (projeto Supabase free temporário
ou o `rust/compose.test.yml` local). Nunca o banco de produção nesta rodada.

1. Aplicar o schema completo de teste, que já inclui
   `rust/auth/sql/sessions.sql`:

   ```powershell
   node rust/scripts/test-schema.mjs   # drizzle migrations + hardening + sessions.sql (test-schema.mjs:9)
   ```

   (Saída em UTF-8; o redirect `>` do PowerShell grava UTF-16LE e o `pg`
   rejeita — armadilha medida em `ROLLBACK_REHEARSAL.md` passo 0: gerar via
   `cmd /c "node ... > arquivo"` ou aplicar pelo cliente SQL.)

2. Aplicar `rust/store/sql/notification_sse_tokens.sql` (token SSE é caminho
   aditivo; o cookie funciona sem ele, mas o smoke de §4.4 com token exige a
   tabela).
3. Apontar a env `SOLARA_RUST_DATABASE_URL` **Production do projeto novo**
   para este banco descartável (§2.2), redeployar, e só então rodar o §4.

---

## 4. Smoke pré-domínio no `*.vercel.app` (rodada A — descartável) [NÃO EXECUTADO]

Usar o **alias público do projeto novo** (ex.:
`https://solara-plural-rust.vercel.app`). Fato operacional medido no spike
(seção datada): a URL única do deployment pode voltar 302 para SSO do
Deployment Protection ("Protected by Vercel Authentication"), enquanto o
alias público responde 200. Se acontecer 302 na URL única, usar o alias ou:

```powershell
vercel curl /health --deployment <deployment-id>   # a partir de rust/ linkado; não registrar token
```

Não registrar nenhum token de bypass em relatório/chat.

Conta de teste (só no banco descartável): registrar via API neste alias —
`POST /api/register` com e-mail/senha sintéticos de teste, depois login.
Nunca credencial real, nunca no banco de produção.

| # | Passo | Esperado (medido nas rotas atuais) |
|---|---|---|
| 4.1 | `GET /health` no alias | `200`, corpo `ok`. **Não prova banco**: sem DB as demais rotas somem — os passos seguintes são obrigatórios. |
| 4.2 | `GET /pt-BR/login` (e `/en/login`) | `200` HTML da página de login SSR, com headers de segurança do shell. |
| 4.3 | `POST /api/auth/login` JSON `{email, password}` da conta de teste descartável | `204` + `Set-Cookie: __Host-solara_session=…` (`auth_http.rs:87-110`; ensaio de rollback passo 2 mediu `204`). Depois `GET /api/members` com o cookie → `200`. Sem cookie → `401`. |
| 4.4 | SSE 60s+: com o cookie de 4.3, `curl -N -m 70 -b <cookie-jar> https://<alias>/api/notifications/stream` | Em tempo real: `retry: 1000`, `event: ready` `data: {}`, `: heartbeat` a cada ~25s, fechamento ~55s (auto-close). Repetir uma 2ª vez: novo `ready` (reconnect). Buffered-tudo-no-fim = FAIL. Sem cookie → `401`. Rota: `notifications_stream_http.rs:60,184-201`. |
| 4.5 | POST SSR same-origin: submeter o form de login da página (browser, conta de teste) em vez de curl cru | Login SSR conclui (redirect pós-login), sem `403`. Prova §1.4 (`Origin == https://<alias>` via `x-forwarded-proto`). |
| 4.6 | `GET /manifest.json`, `GET /service-worker.js`, `GET /icons/icon-192.png`, `GET /favicon.ico` | Todos `200`. Ícone/favicon `404` = gate §1.1 pendente → STOP antes do domínio. |
| 4.7 | Cron com secret no descartável: `GET /api/cron/maintenance` com `Authorization: Bearer <CRON_SECRET do projeto novo>` (valor só na sessão do executor) | `200` com `summary` contendo as etapas (`accountPurge`, `expiredSessions`, `notifications`, … — `cron_http.rs:86-135`). Sem header → `401`; secret removida → `503`. Nenhuma etapa com `error` nesta rodada. |
| 4.8 | Import pequeno: importar um bundle de teste < 4,5 MB pela rota de import | Sucesso. Bundle >4,5 MB deve falhar de forma limpa — registrar comportamento exato para o §8 (não é gate de corte se a decisão de §1.5 aceitou). |

Qualquer FAIL em 4.1–4.7: **não** prosseguir para o §5. Corrigir via merge de
§1.1 (novo deploy do projeto novo), nunca mexendo no projeto Next.

---

## 5. Banco de produção + troca de env [NÃO EXECUTADO]

Só executar depois de §4 inteiro verde na rodada descartável.

### 5.1 Aplicar o SQL aditivo no Supabase de produção

Janela de manutenção agendada com a dona (§5.3). Aplicar **exatamente dois**
arquivos, nesta ordem, pelo SQL Editor do Supabase de produção (colar o
conteúdo do arquivo; não usar redirect de PowerShell — ver armadilha UTF-16
em §3):

1. `rust/auth/sql/sessions.sql` — cria `public.rust_sessions`
   (`CREATE TABLE IF NOT EXISTS` + índices + RLS + REVOKE de
   `anon`/`authenticated`). **Obrigatória**: o login insere em
   `rust_sessions` (`rust/auth/src/lib.rs:65-74`); sem ela, login na Rust
   falha contra o banco real. Include-a-ou-não estava subinformado no resumo
   de handoff — `docs/rust/DATA_COMPAT.md:9` e `KOYEB_DEPLOY.md:67` já a
   listavam; este runbook corrige explicitamente (ver Apêndice).
2. `rust/store/sql/notification_sse_tokens.sql` — cria
   `public.notification_sse_tokens` (hash-only, TTL 30 min, RLS + REVOKE).

- [ ] Antes: contar tabelas públicas
      (`select count(*) from information_schema.tables where table_schema='public'`).
      Depois dos dois arquivos: contagem anterior **+ 2**, nenhuma tabela
      existente alterada/removida (grep medido: estes são os únicos dois
      `CREATE TABLE` em `rust/`).
- [ ] Rollback de schema, se necessário: **deixar as tabelas no lugar** — o
      Next as ignora (aditivo). `DROP TABLE` só com aprovação explícita
      separada, fora deste runbook.

### 5.2 Trocar a env para o banco de produção

- [ ] No projeto novo, trocar **somente** `SOLARA_RUST_DATABASE_URL`
      (Production) para a URL **session mode (5432)** do Supabase de
      produção. Redeployar (`vercel deploy --yes` + promover se necessário
      conforme §2.3).
- [ ] Verificação mínima pós-troca, **sem login autenticado no banco de
      produção** (brief: nunca smoke autenticado em prod antes do corte):
      `GET /health` → `200 ok`; `GET /pt-BR/login` → `200`; `GET /api/members`
      sem cookie → `401` (prova que a rota DB existe e exige sessão);
      `GET /api/notifications/stream` sem cookie → `401`.
- [ ] `SOLARA_PUBLIC_URL`/`NEXTAUTH_URL` continuam
      `https://solara-plural.vercel.app` (alias final), não o alias do
      projeto novo.

### 5.3 Janela e troca de domínio [NÃO EXECUTADO]

Sugerida: janela curta de **30–45 min** em horário de baixo uso, dona online,
executor com o §7 (rollback) aberto. Avisar usuárias antes: "vai haver novo
login" (§ Invariante 4).

1. [ ] Registrar **antes de remover qualquer coisa** a lista de domínios do
       projeto Next atual (Settings → Domains), incluindo se existe `www` e
       se há redirect www→apex. Não presumir que `www` existe.
2. [ ] No projeto novo: Settings → Domains → Add `solara-plural.vercel.app`.
       Como é subdomínio `*.vercel.app` do mesmo scope, a UI deve oferecer
       mover o domínio do projeto Next para o novo — confirmar a transferência
       na UI. Se a UI pedir registro DNS externo para este nome, STOP
       (não é o comportamento esperado para subdomínio do mesmo scope).
3. [ ] Se existir domínio customizado (incl. `www.<custom>`): Add no projeto
       novo e aplicar **exatamente** os registros DNS que a UI mostrar
       (copiar literalmente tipo/host/valor; alvo `cname.vercel-dns.com` ou
       A conforme a tela). Propagação: minutos, tipicamente; conferir com
       `GET https://solara-plural.vercel.app/health` até `200 ok` e a página
       de login já ser a SSR Rust (§4.2), não a do Next.
4. [ ] Recriar no projeto novo o redirect www→apex, se ele existia no Next.
5. [ ] Ordem cron (§6): desativar o cron do projeto Next **antes** de ativar
       o do novo, na mesma janela.
6. [ ] Durante a transferência pode haver segundos/minutos de indisponibilidade
       do alias — aceito nesta janela; sem página de manutenção (nenhum código
       novo é criado para isso).

---

## 6. Vercel Cron no projeto novo [NÃO EXECUTADO]

Configuração planejada em **`rust/vercel.json`** (raiz do projeto novo;
arquivo hoje ausente — gate §1.1). Forma esperada, com o nome de entry
confirmado em §1.1:

```json
{
  "rewrites": [{ "source": "/(.*)", "destination": "/api/index" }],
  "functions": { "api/index.rs": { "maxDuration": 300 } },
  "regions": ["gru1"],
  "crons": [{ "path": "/api/cron/maintenance", "schedule": "0 6 * * *" }]
}
```

- Hobby: 1 cron/dia, precisão por hora (±59 min) — o `0 6 * * *` atual cabe
  (spike §2.3). A Vercel chama a URL de produção **do próprio projeto** e,
  existindo `CRON_SECRET` nas envs dele, envia
  `Authorization: Bearer $CRON_SECRET` automaticamente — exatamente o
  contrato de `cron_http.rs:53-70`.
- [ ] Após o §5.3: confirmar em Settings → Cron Jobs do projeto novo que a
      job `0 6 * * * → /api/cron/maintenance` está ativa.
- [ ] **Desativar a job correspondente no projeto Next** na mesma janela
      (Settings → Cron Jobs do projeto `solara-plural`: desativar/remover a
      job `/api/cron/maintenance`). Nunca deixar os dois ativos: purge
      duplicado no mesmo dia é desperdício e corrida desnecessária. Se a UI
      não tiver toggle, a alternativa é remover `crons` do `vercel.json` da
      raiz e redeployar o Next — **mudança separada, exige aprovação
      explícita**; não faz parte deste runbook.
- [ ] Primeira prova em produção: ou aguardar o horário agendado, ou disparar
      manualmente uma vez (`GET /api/cron/maintenance` com o Bearer, §4.7)
      já com o domínio no projeto novo — registrar se foi manual (é escrita
      real de purge, comportamento pretendido, não smoke inócuo).
- [ ] Em rollback (§7): inverter — desativar a job do projeto Rust e reativar
      a do Next (cujo `vercel.json` da raiz permanece intacto com
      `0 6 * * *` se o toggle foi usado).

---

## 7. Smoke pós-corte, critérios de rollback e rollback [NÃO EXECUTADO]

### 7.1 Checklist pós-troca de domínio (executar em até ~15 min do §5.3)

Com conta real da dona (admin) + uma conta amiga de teste conhecida:

- [ ] Login real pela página (pt-BR e en): conclui, cookie `__Host-…`,
      home carrega a frente atual.
- [ ] Troca de frente real (SSR e/ou API): persiste; a conta amiga vê a
      **frente atual viva** na notificação `friend_front_changed` (divergência
      deliberada registrada em `HANDOFF.md:17` — ler frente atual, não o
      retrato do evento).
- [ ] Nota fixada: criar/fixar nota (POST SSR com Origin do domínio final,
      prova §1.4 em produção) e conferir em `GET /api/notes/pinned`.
- [ ] Notificações: lista marca como lida; stream SSE aberto na conta amiga
      recebe evento — instantâneo se mesma instância, até ~30s se cair no
      poll cross-instance (§8). Registrar a latência observada.
- [ ] Push: enviar teste para web e para Android. Esperado honesto:
      entrega, ou código por dispositivo `web_push_not_configured` /
      `fcm_not_configured` / `web_push_failed` — registrar o código exato em
      vez de declarar sucesso. `404`/500 genérico no endpoint de teste = FAIL.
- [ ] Admin: login da conta em `ADMIN_EMAILS` alcança as páginas `/admin…`
      (seções deferidas de sheets/tabs são o comportamento atual, não falha).
- [ ] Reset de senha: solicitar para caixa de teste conhecida; o link deve
      usar `https://solara-plural.vercel.app` (nunca `localhost:39180`).
      SMTP 587 na Function é **não verificado** (spike §6) — se não chegar,
      registrar como residual §8, não como motivo automático de rollback,
      salvo decisão contrária da dona.
- [ ] `GET /.well-known/assetlinks.json` → `200` com statements se as envs
      `TWA_*` foram setadas; `GET /manifest.json` e `/icons/icon-192.png`
      → `200`.
- [ ] Cron: job ativa (§6) e, se disparada, `summary` sem etapas `error`.

### 7.2 Critérios de rollback (qualquer um dispara o §7.3)

- Login válido falhando (401/503) repetidamente por >15 min, ou
  `GET /health` não-200 por >5 min.
- POSTs SSR com 403 de origem em produção após o §7.1.
- Erros de pool/conexão recorrentes (ex.: `too many connections`, timeout de
  pool) ou 5xx repetido em `/api/*` a partir do corte.
- SSE sem `ready`/bufferizado no domínio final, ou cron com etapas em erro
  em duas execuções seguidas.
- Divergência de dados observada em membros/frente/notas entre o que foi
  escrito e o que a outra conta lê.

### 7.3 Rollback (reversível por desenho — dados compatíveis)

Base medida (`ROLLBACK_REHEARSAL.md`): o que a Rust escreve a Next lê byte a
byte na fatia exercitada (contas/bcrypt, membros, frente incl. tiers e
timestamps, nota fixada), e vice-versa; fatias **não** exercitadas lá
(notificações, amizades, journal, import/export, push) seguem risco (§8).

1. [ ] Avisar usuárias: haverá **novo login** ao voltar (sessões morrem nas
       duas transições — esperado).
2. [ ] Desativar a Vercel Cron do projeto Rust **antes** de reativar a do Next.
3. [ ] Settings → Domains do projeto Rust: remover `solara-plural.vercel.app`
       (e `www`/custom se agregados); readicionar ao projeto `solara-plural`
       (Next) — mesma transferência do §5.3, ao contrário. DNS customizado,
       se houver, voltar aos registros anteriores (mesmos valores da tela da
       Vercel).
4. [ ] Reativar a cron `0 6 * * *` do projeto Next (§6). O `vercel.json` da
       raiz não foi alterado por este runbook.
5. [ ] **Não** dropar `rust_sessions`/`notification_sse_tokens` e **não**
       rotacionar senha do DB nem `CRON_SECRET` no rollback (passo irreversível
       desnecessário — spike §5.4). Tabelas aditivas ficam inertes no Next.
6. [ ] Verificar o Next de volta: login real `200`, membros/frente legíveis,
       cron listado ativo no projeto antigo.

---

## 8. Residuais conhecidos (aceitos conscientemente ou abertos)

- **Import >4,5 MB:** o app aceita import de 16 MiB
  (`import_http.rs:20`, `pages_social_http.rs:83`), mas o limite de request
  body da Vercel Function é **4,5 MB** (spike §2.3). Payloads entre 4,5 MB e
  16 MiB falham na plataforma. Sem workaround neste corte: aceitar a quebra
  declarada, ou exigir chunking/direct-upload em trabalho futuro. Decisão
  exigida em §1.5.
- **SSE 55s auto-close + reconnect:** cada conexão fecha aos ~55s e o
  `EventSource` reconecta (`retry: 1000`); heartbeat de 25s mantém viva.
  Churn contínuo e consumo de GB-hours em stream ocioso **não medidos**
  (spike §6 item 7). Broker é process-local: cross-instance degrada para
  poll de DB de 30s (§4/§7.1).
- **Pool × instâncias:** cada instância aquecida abre seu pool (planejado:
  lazy=1). Contra o pool size default 15 do pooler (Nano), poucas instâncias
  já pressionam. Monitorar no Supabase: conexões do pooler, erros 53300 e
  latência de query nas primeiras 24h; subir `max_connections` só com
  evidência de fila (spike §3.5).
- **Runtime Beta:** Rust Functions em Beta em todos os planos (spike §2.2);
  limites de 2026-12-09 podem mudar sem aviso.
- **Postura não provada em hospedado:** `ConnectInfo`/rate-limit por IP no
  entry (§1.1), SMTP 587 na Function, custo Hobby com SSE conectado, fatias
  não exercitadas no ensaio de rollback (notificações/push/import-export/
  PluralKit real — `ROLLBACK_REHEARSAL.md` §Incompatibilidades).
- **Deployment Protection:** URL única de deployment pode exigir
  `vercel curl`/bypass em smoke externo (medido no spike); o domínio final
  próprio não deve ser afetado, mas conferir §7.1 no domínio, não na URL única.

---

## Apêndice — Divergências medidas spike × código atual (2026-12-10)

Para o executor não reler o spike como verdade presente:

1. **Origem:** spike §1/§5.1 fala em literal `localhost:39180`; o código atual
   usa same-origin `scheme://host` nos 6 módulos (§1.4). O risco restante é
   operacional (`x-forwarded-proto`), não o literal.
2. **Bind:** spike §1 fala em bind hardcoded `127.0.0.1:39180`; o código atual
   lê `SOLARA_BIND_HOST`/`PORT` (`main.rs:160-173,227-229`). Irrelevante na
   Function, relevante só no caminho container abandonado neste corte.
3. **Nome do entry:** spike §5.3 planeja `api/axum.rs`; este runbook usa o
   shape pedido `api/index.rs`. Nenhum dos dois existe hoje; manda o merge.
4. **Pool:** spike §5.3 item 10 pede lazy=1; o código ainda faz boot
   sequencial com `max_connections(3)` (`main.rs:178-182`).
5. **SQL de produção:** resumo de handoff cita só
   `notification_sse_tokens.sql`; o login exige também
   `rust/auth/sql/sessions.sql` (`DATA_COMPAT.md:9`, `KOYEB_DEPLOY.md:67`,
   `rust/auth/src/lib.rs:65-74`). Este runbook aplica os dois (§5.1).
6. **Precedência de URL pública:** `KOYEB_DEPLOY.md` §3 lista
   `SOLARA_PUBLIC_URL` como primária; o código dá precedência a
   `NEXTAUTH_URL` (`password_reset.rs:168-169`). Setar as duas (§2.2).
7. **"SSE hospedado não provado" (spike §2.4/§6):** superado apenas para
   streams curtos sem banco (seção datada 2026-12-10). Stream longo ≥55s e
   pool com DB continuam gates (§1.3).
## Pré-requisito adicional: importação por partes

Com o papel usado pelo servidor, executar `psql -X -v ON_ERROR_STOP=1 -f rust/scripts/check-private-schema.sql` usando a conexão de destino já configurada no cliente. A checagem lê apenas o catálogo: falha se faltar uma tabela, RLS, privilégios de tabela para o servidor, ou se houver acesso de clientes públicos. Não substitui o smoke autenticado nem a prova de restauração do backup.

Antes de liberar o binário que atende `/api/import/uploads`, aplicar `rust/store/sql/import_uploads.sql` no banco de destino, além dos SQLs de sessões e SSE. Conferir que a tabela tem RLS ativo, não concede acesso a `PUBLIC`, `anon` ou `authenticated`, e que o papel do servidor pode ler e gravar. Sem a tabela, a importação grande e a etapa `expiredImports` do cron falham. No rollback para Next.js, preservar a tabela e os dados; apenas um cron deve ficar ativo.
