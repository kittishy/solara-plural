# KOYEB_DEPLOY.md — Deploy do `solara-server` na Koyeb (free)

Escolhido no spike (`HOSTING_SPIKE.md`, ranking #1): container long-lived,
encaixe fiel ao comportamento atual (SSE nativo, broker em memória, pool fixo).
Este documento é o passo a passo executável. **Nada aqui foi aplicado** —
não há CLI/token Koyeb nesta máquina; a parte de conta é manual da usuária.

## 0. O que já está pronto no repo

- `rust/Dockerfile` (multi-stage, binário release, usuário não-root) +
  `rust/.dockerignore`; o CI constrói a imagem a cada push (`container` job).
- Bind por env: `SOLARA_BIND_HOST` (default `127.0.0.1`) e `PORT`
  (default `39180`) — a Koyeb injeta `PORT`; o Dockerfile fixa o host em `0.0.0.0`.
- `GET /health` responde `ok` mesmo sem banco (modo degradado de boot).

## 1. Conta (manual, uma vez)

1. Criar conta em <https://www.koyeb.com> e adicionar cartão — **exige**
   pré-autorização de US$29 (hold antifraude, não é cobrança se ficar no free).
2. **Conferir o plano logo após criar**: o padrão ao assinar é **Pro**
   (cobrado pro-rata). Fazer downgrade para o plano com a free instance
   **antes** de criar qualquer serviço pago.
3. Região da free instance: Frankfurt ou Washington (não há São Paulo;
   a latência até o Supabase fica para o spike validar).

## 2. Criar o serviço

Via painel (sem CLI): New Web Service → GitHub → repo
`kittishy/solara-plural`, branch `solara/rust-web`, diretório raiz `rust/`,
método de build **Dockerfile**. Porta: a que a plataforma injetar via `PORT`
(não fixar porta manualmente). Health check path: `/health`.

Via CLI (alternativa, conferir flags na versão instalada com
`koyeb service create --help`): criar a partir do mesmo repo/branch/diretório
e definir as envs da §3 como secrets.

## 3. Variáveis de ambiente

### Spike health-only (prova de boot, sem banco)

Nenhuma env é obrigatória: sem `SOLARA_RUST_DATABASE_URL` o servidor sobe
em modo degradado e só `/health` responde. Isso prova imagem, bind e boot.

### Operação real (com banco)

| Var | Obrigatória | Notas |
|---|---|---|
| `SOLARA_RUST_DATABASE_URL` | sim | Conexão Postgres/Supabase. Preferir porta **session/direct** do pooler: o sqlx usa prepared statements, que o transaction mode não suporta (ver spike §3.5). |
| `SOLARA_PUBLIC_URL` (ou `NEXTAUTH_URL`) | sim | Origem pública p/ links de reset de senha (nunca o Host da requisição). |
| `CRON_SECRET` | sim p/ cron | Bearer exigido em `GET /api/cron/maintenance`. Cron diário: agendador externo da Koyeb batendo nesse endpoint 1×/dia. |
| `ADMIN_EMAILS` | sim p/ admin | Lista separada por vírgula/espaço; o e-mail da dona já é fixo no código. |
| `PUSH_SUBSCRIPTION_SECRET` | sim* | Um dos três segredos serve (`PUSH_SUBSCRIPTION_SECRET` → `INTEGRATIONS_TOKEN_SECRET` → `NEXTAUTH_SECRET`); sem nenhum, registro de push falha fechado. Gerar um valor novo dedicado. |
| `SMTP_HOST`, `SMTP_USER`, `SMTP_PASS` | reset por e-mail | Opcionais `SMTP_PORT` (default 587), `SMTP_FROM`. Sem elas, o reset responde 503 `EMAIL_NOT_CONFIGURED` (mesmo comportamento do TS). |
| `NEXT_PUBLIC_WEB_PUSH_VAPID_PUBLIC_KEY`, `WEB_PUSH_VAPID_PRIVATE_KEY`, `WEB_PUSH_VAPID_SUBJECT` | push web | Sem o trio, entrega web responde `web_push_not_configured` por dispositivo. |
| `FIREBASE_SERVICE_ACCOUNT_JSON` (ou `FIREBASE_PROJECT_ID` + `FIREBASE_CLIENT_EMAIL` + `FIREBASE_PRIVATE_KEY`) | push Android | Sem elas, `fcm_not_configured`. |
| `SOLARA_TRUSTED_PROXY=1` | só se houver proxy HTTP na frente | Libera `X-Forwarded-For` p/ rate-limit por IP. Não ligar sem um proxy que sobrescreva o header. |
| `NODE_ENV=production` | recomendado | Flags de cookie `Secure` em fluxos auxiliares. |

Segredos gerados localmente (ex.: `openssl rand -hex 32`) e colados no
painel da Koyeb como secrets — nunca no repo.

## 4. Spike hospedado (antes de qualquer dado real)

1. Deploy health-only (§3) → `GET /health` 200 prova imagem/bind/boot na Koyeb.
2. Banco descartável **na nuvem** (ex.: projeto Supabase free temporário ou
   Postgres free da Koyeb, 5h/1GB): aplicar `rust/scripts/test-schema.mjs`
   + `rust/auth/sql/sessions.sql` + `rust/store/sql/notification_sse_tokens.sql`,
   apontar `SOLARA_RUST_DATABASE_URL`, subir o serviço e repetir os probes
   de `parity-browser.cjs` contra a URL pública (mede latência fra/was → PG,
   SSE real, cold start após 1h dormindo).
3. Só depois: decisão de corte (-domínio, cron externo, comunicação de novo
   login) com aprovação explícita — rollback de dados já ensaiado
   (`ROLLBACK_REHEARSAL.md`).

## 5. Ressalvas do free que afetam o uso real

- Dorme após 1h sem tráfego (não dá para desligar); acordar leva 1–5s.
  A primeira notificação/página após o sono paga esse atraso.
- SMTP na free da Koyeb **não verificado** no spike — validar no passo 2
  (Render bloqueia 587; se a Koyeb bloquear, o reset por e-mail precisa de
  provedor transacional ou relay).
- 512 MB de RAM / 0.1 vCPU: o import de 16 MiB e exports grandes devem ser
  observados no spike com o banco descartável.
