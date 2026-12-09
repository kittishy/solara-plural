# SECURITY_REVIEW.md — Revisão de segurança pré-corte do rewrite Rust

Data: 2026-12-09 · Papel: security reviewer (read-only) · Worktree:
`C:\Users\isand\.codex\worktrees\rust-web\solara-plural`

Escopo lido: `rust/server/src/**`, `rust/store/src/**`, `rust/auth/src/**` e o
wiring em `rust/server/src/main.rs`. Invariantes de referência:
`docs/rust/HANDOFF.md`, `docs/rust/AUTH_PLAN.md`, `docs/rust/EXECUTION.md`
(mais `AUDIT.md` para o estado anterior). O crate `rust/ui/src/**` foi apenas
graduado por grep (leitura) para a pergunta de escaping/XSS, sem auditoria
linha a linha — está fora do escopo de edição desta revisão.

Método: leitura direta dos arquivos citados + greps/scripts reproduzíveis
(listados no apêndice). **Nada foi executado em runtime** (sem servidor, sem
banco, sem navegador, sem acesso a produção, sem git). Onde o comportamento
depende de runtime ou de configuração de deploy, o achado está rotulado
**hipótese** ou **condicional**. Comparações com o TS foram medidas no
checkout TS do mesmo worktree (`app/api/**`, `lib/**`, `next.config.mjs`),
não herdadas de `CONTEXT`.

## Veredito: NO-GO para o corte

A fundação de auth/AuthZ/SQL está sólida e vários invariantes do
`AUTH_PLAN.md` estão de fato implementados e verificáveis por leitura
(sessão opaca com digest, dummy-bcrypt, `system_id` da sessão, SQL
parametrizado, gate admin por allowlist). O corte deve esperar, porém,
por três bloqueadores objetivos:

1. **Headers de segurança ausentes** em `main.rs` (sem CSP/HSTS/
   X-Frame-Options/Referrer-Policy/COOP/Permissions-Policy) — regressão
   direta contra `next.config.mjs` do TS.
2. **Topologia de produção não resolvida no código**: bind em loopback,
   `check_origin` fixo em `localhost:39180`, e rate-limit por IP usando
   apenas o peer TCP. Atrás de qualquer proxy real, os POSTs SSR retornam
   403 e todos os usuários dividem o IP do proxy nos limites de
   login/register/reset. É a decisão pendente do `AUTH_PLAN.md:15-16`,
   ainda aberta.
3. **CSRF nas APIs JSON**: apesar de o `AUTH_PLAN.md:18` afirmar que
   "rotas JSON já mitigam por content-type", na prática todos os handlers
   mutantes de `/api/*` (exceto login/logout) leem o corpo como `Bytes`
   cru + `parse_record`, sem exigir `application/json` nem conferir
   `Origin`. POSTs sem corpo (ex.: reset de senha admin) também passam.

Há ainda 4 majors (revogação de sessão incompleta, SSRF cego via endpoint
de push, fallback plaintext de subscrições push fora de produção, e
envenenamento de Host no e-mail de reset quando `NEXTAUTH_URL` não está
setada). Nenhum deles exige redesign; todos são correções localizadas
antes do corte. A checklist final está na última seção.

## Resumo dos achados

| ID | Sev. | Achado | Evidência principal |
|---|---|---|---|
| BK-1 | blocker | Sem CSP/HSTS/X-Frame-Options/Referrer/COOP/Permissions-Policy | `rust/server/src/main.rs:44-59`; deferido em `rust/server/src/shell_http.rs:46-47` |
| BK-2 | blocker | `check_origin` loopback-only + bind loopback + IP de rate-limit = peer do proxy | `preview.rs:89-97` (+5 cópias); `main.rs:110`; `auth/src/lib.rs:37` |
| BK-3 | blocker | APIs JSON mutantes via `Bytes` sem content-type/Origin (CSRF same-site) | `password_reset.rs:145-154` e pares `parse_record` em 11 arquivos |
| MJ-1 | major | Reset de senha não revoga `rust_sessions`; suspender não deleta sessões e unsuspend as ressuscita | `password_reset.rs:371-384`; `preview.rs:748-762`; `store/src/admin_users.rs:436-469` |
| MJ-2 | major | Endpoint de push controlado pelo usuário vira destino de POST do servidor (SSRF cego autenticado, scheme qualquer, redirect seguido) | `store/src/push_tokens.rs:852-878,1100-1101`; `server/src/push_tokens_http.rs:576-588` |
| MJ-3 | major | Sem secret de push e fora de `NODE_ENV=production`, subscrição é gravada em plaintext (`plain.…`) | `store/src/push_tokens.rs:198-204,129` |
| MJ-4 | major (condicional) | URL de reset montada de `NEXTAUTH_URL` ou `http://{Host}` — envenenamento via Host se a env não estiver setada | `password_reset.rs:162-173,304-308`; idem `preview.rs` |
| MN-1 | minor | `CRON_SECRET` comparado com `==` (não constant-time) | `store/src/cron.rs:26` |
| MN-2 | minor | Erro SQL (`error.to_string()`) devolvido no corpo do cron para o chamador autorizado | `server/src/cron_http.rs:39,148` |
| MN-3 | minor | Gaps de `suspended_at`: reset (request/confirm/admin), perfil de amigo e token SSE não filtram suspensos (impacto limitado: `authenticate` bloqueia) | `password_reset.rs:274,372`; `store/src/admin_users.rs:580`; `store/src/friends.rs:680-686`; `store/src/notification_stream.rs:164-172` |
| MN-4 | minor | Parsers de cookie inconsistentes (primeiro match vs. rejeitar duplicado); cookie de hide-previews sem `Secure` | `server/src/pages_social_http.rs:835-847,1060` vs. `server/src/auth_http.rs:24-39` |
| MN-5 | minor | Login retorna antes do dummy-bcrypt para senha vazia/rate-limited (canal de timing residual) | `auth/src/lib.rs:34-41,51-57` |
| MN-6 | minor | Log forging: `requestId`/`remote.message` interpolados sem sanitizar espaços/quebras nos `eprintln!` de front-sync | `server/src/front_http.rs:46-56`; `server/src/pk_front_sync.rs:128,287-288` |
| MN-7 | minor | `derive(Debug)` em structs com segredos (sem site de log encontrado — hardening) | `store/src/push_tokens.rs:104-105`; `store/src/member_sync.rs:70`; `store/src/push_tokens.rs:785,1139` |
| MN-8 | minor | Avatar: import grava `avatarUrl` sem `is_valid_avatar_url`; render-side inconsistente entre páginas da UI | `store/src/import.rs:201,1125`; `rust/ui/src/pages_friend.rs:151` (verificado por leitura) |
| MN-9 | minor | Snapshot de notificação de frente usa `IS DISTINCT FROM 'hidden'`; leitura live usa `<> 'hidden'` (NULL diverge) | `store/src/front.rs:437-439` vs. `store/src/notifications.rs:288-295` |
| MN-10 | minor | `/health` responde `ok` mesmo sem `SOLARA_RUST_DATABASE_URL` (rotas DB nem montam) | `server/src/main.rs:63-64` |
| MN-11 | minor | Deriva entre implementações duplicadas (reset JSON×SSR, crypto push×PK, resolve_admin×2, `check_origin`×6) | passim — ver seção de limpos |
| MN-12 | minor | `LIKE` de busca admin sem escapar `%/_` do `q` (só admin autenticado) | `store/src/admin_users.rs:252,257-260` |
| MN-13 | minor | Limite por e-mail no login permite lockout distribuído da vítima (10/15 min renováveis); sem limite durável em deletion/import/admin/profile-writes (paridade com TS) | `auth/src/lib.rs:38`; inventário abaixo |

## Bloqueadores

### BK-1 — Headers de segurança ausentes no Rust

- Evidência: o único middleware global é `private_response`
  (`rust/server/src/main.rs:44-59`), que adiciona apenas
  `Cache-Control: private, no-store` (quando o handler não setou) e
  `X-Content-Type-Options: nosniff`. Grep por
  `Content-Security-Policy|X-Frame|Strict-Transport|Referrer-Policy|Permissions-Policy|CSP`
  em `rust/server/src|store/src|auth/src` retornou **um único hit**, que é um
  comentário: `rust/server/src/shell_http.rs:46-47` diz que os headers de
  `next.config.mjs` são "a global-middleware concern for the orchestrator" —
  e o middleware em `main.rs` não os implementa.
- Contraste medido (TS): `next.config.mjs` emite CSP completa
  (`default-src 'self'` … `frame-ancestors 'none'`, `upgrade-insecure-requests`
  em produção), `X-Frame-Options: DENY`, `Referrer-Policy:
  strict-origin-when-cross-origin`, COOP `same-origin`, Permissions-Policy
  restritiva e HSTS em produção.
- Cenário de falha: sem `frame-ancestors 'none'` nem `X-Frame-Options`, as
  páginas SSR (incl. admin e settings) podem ser emolduradas por qualquer
  origem (clickjacking de ações POST via form auto-submit em iframe).
  Sem CSP, perde-se a segunda camada contra injeção futura e contra
  exfiltração via `<img>`/fetch mesmo se aparecer um sink de XSS.
- Correção esperada: portar os headers do `next.config.mjs` para
  `private_response` (ou middleware dedicado), ajustando `script-src` para
  o que o Leptos SSR realmente emite, e provar no navegador (matriz F10)
  que manifest/service-worker/fontes/imagens e o SSE continuam funcionando.
  **Hipótese não verificada em runtime:** se o SSR emite scripts/styles
  inline, a CSP do TS pode precisar de `'unsafe-inline'` também — só o
  teste em navegador do F10 estabelece isso.

### BK-2 — Origem/IP/hosting fixos em loopback (decisão pendente do AUTH_PLAN)

- Evidência:
  - Bind: `rust/server/src/main.rs:110` — `("127.0.0.1", 39180)` fixo.
  - `check_origin` (6 cópias idênticas: `preview.rs:89-97`,
    `admin_pages_http.rs:125-133`, `pages_front_http.rs:111`,
    `pages_home_http.rs:115`, `pages_members_http.rs:126`,
    `pages_social_http.rs:220`) aceita **somente**
    `(Host=localhost:39180|127.0.0.1:39180, Origin=http://mesma-host:39180)`.
    Origin ausente ⇒ 403 (fail-closed, correto para loopback).
  - Rate-limit por IP usa `peer.ip()` de `ConnectInfo<SocketAddr>`
    (`auth_http.rs:61-64`, `password_reset.rs:242,322`,
    `preview.rs:276,627,783`, `register.rs:19-22`). Nenhum código lê
    `X-Forwarded-For`/`X-Real-IP` (grep = 0 hits nesses headers).
- Contraste medido: o TS usa `getClientIp()` com XFF[0]→X-Real-IP→
  CF-Connecting-IP (`lib/rate-limit.ts`), que na Vercel é preenchido pela
  plataforma. O `AUTH_PLAN.md:15-16` registra a decisão como pendente:
  "Fonte confiável de IP atrás de proxy no hosting escolhido (hoje o peer
  do servidor local); sem ela, limite por IP perde precisão."
- Cenário de falha (deploy real atrás de proxy, seja mesma máquina ou
  plataforma): (a) todo POST SSR (login, notas, membros, frente, admin,
  settings) recebe `Origin: https://<domínio-real>` ⇒ 403 em massa — o
  app "morre" no primeiro formulário; (b) mesmo se um proxy reescrever
  Host/Origin para loopback (não documentado em lugar algum), o IP de
  register (5/h) e login (30/15 min) passa a ser o IP do proxy:
  **um único atacante (ou 5 cadastros legítimos) esgota a cota global**
  e nega login/registro a todos por uma janela inteira; (c) risco
  procedimental: diante do 403 em massa, a "correção"pressentida em
  produção é remover/burlar o `check_origin` — abrindo o CSRF que ele
  fecha hoje (ver "verificado limpo" §SSR).
- Correção esperada: decidir a topologia (proxy/TLS na frente do bind
  loopback, ou bind público com TLS na plataforma), tornar a origem
  pública configurável (env com a lista de origens permitidas; comparar
  `Origin` com `https://{Host}` esperado, não com literais de dev) e
  extrair o IP do cliente apenas de header confiável quando o peer é o
  proxy conhecido. Testar com o proxy real antes do corte (F10).

### BK-3 — CSRF nas APIs JSON: content-type não é exigido

- Evidência: grep por `CONTENT_TYPE` em `rust/server/src` só acha
  respostas (shell/export/assetlinks) e o cliente PluralKit. Todos os
  handlers mutantes de API, exceto `login`/`logout` (que usam o extractor
  `Json<>`, `auth_http.rs:62,74`), recebem `body: Bytes` e chamam
  `parse_record` (`serde_json::from_slice` direto, sem checar
  `Content-Type` nem `Origin`): definições em
  `account_deletion.rs:52`, `admin_content_http.rs:51`,
  `admin_users_http.rs:53`, `custom_fields_http.rs:32`,
  `friends_http.rs:25`, `front_history_http.rs:42`,
  `member_sync_http.rs:290`, `members_http.rs:53`,
  `password_reset.rs:145`, `push_tokens_http.rs:59`, `sharing_http.rs:47`
  — mais usos diretos de `Bytes` em `account_profile.rs:402`,
  `account_type.rs:81`, `front_http.rs:119`, `front_history_http.rs:227,243`,
  `import_http.rs:48`, `notifications_http.rs:75`, `register.rs:20`,
  `sharing_http.rs:91,115,160` etc. Nenhum handler `/api/*` chama
  `check_origin` (as únicas chamadas estão nos módulos `pages_*`,
  `preview` e `admin_pages`).
- Isso contradiz o invariante registrado no `AUTH_PLAN.md:18` ("rotas
  JSON já mitigam por content-type") — **premissa falsa quando medida**,
  apenas para as rotas com extractor `Json` (login/logout). Para o resto
  da API, a mitigação por content-type não existe no código Rust.
  (O TS também não exigia content-type — `parseJsonBody` usa
  `request.json()` —, mas lá a sessão Auth.js + SameSite era a barreira;
  no Rust a sessão própria `SameSite=Lax` é a mesma barreira, e o
  `AUTH_PLAN` explicitamente prometia a camada de content-type.)
- Cenário de falha: um form cross-origin com `enctype="text/plain"` pode
  montar um corpo JSON válido (request "simples", sem preflight) contra
  `POST /api/...`. O cookie `__Host-solara_session` é `SameSite=Lax`:
  cross-**site** POST não carrega o cookie na maioria dos browsers —
  mas **same-site** carrega (Lax só bloqueia cross-site), então qualquer
  subdomínio comprometido/controlado pelo atacante emite CSRF completo
  contra todas essas rotas; e browsers com a janela "Lax-Allow-Unsafe"
  (~2 min após o cookie ser setado, em cookies sem `SameSite` explícito —
  aqui há `SameSite=Lax` explícito, então este sub-cenário é hipótese
  fraca) ampliam a janela. Alvos concretos sem corpo ou com corpo
  moldável: `POST /api/admin/users/{id}/reset-password` (bodyless —
  invalida tokens pendentes e polui auditoria; `admin_users_http.rs:122-129`),
  `POST /api/notifications/read-all`, criação de anúncios admin,
  schedule/cancel de deleção de conta (exige `confirmEmail` — moldável
  via text/plain se o atacante souber o e-mail), e qualquer POST de
  members/notes/front/friends/sharing sob a sessão da vítima.
  Métodos PUT/PATCH/DELETE via `fetch` cross-origin disparam preflight
  (sem CORS configurado — grep `Access-Control` = 0 hits — o browser
  bloqueia), então o vetor prático é POST simples-request.
- Correção esperada: middleware para `/api/*` mutante exigindo
  `Content-Type: application/json` (ou `Origin` same-origin quando
  aplicável — rotas bodyless e DELETEs precisam da checagem de Origin,
  content-type não as cobre), aplicado antes dos handlers. Custo baixo,
  fecha a classe inteira.

## Majors

### MJ-1 — Revogação de sessão incompleta: reset não derruba sessões; suspensão é reversível sem custo

- Reset de senha (JSON): o `confirm` troca o hash e marca tokens usados
  (`password_reset.rs:371-384`), mas **não deleta nenhuma linha de
  `rust_sessions`**. A versão SSR é idêntica (`preview.rs:748-762`).
  Grep por `DELETE FROM rust_sessions` em todo o workspace acha apenas
  logout (`auth/src/lib.rs:98`) e expiração (`auth/src/lib.rs:109`,
  `store/src/cron.rs:85`).
- Suspensão: `patch_user(suspended=true)` só seta `suspended_at`
  (`store/src/admin_users.rs:436-445`); `suspended=false` limpa a coluna
  (`admin_users.rs:461-469`) **sem tocar nas sessões**. Como
  `authenticate` filtra `suspended_at IS NULL` (`auth/src/lib.rs:84`),
  suspender bloqueia na hora — mas **unsuspender ressuscita todos os
  tokens emitidos antes da suspensão** (válidos por até 30 dias).
- Cenário: sessão roubada (XSS em outro contexto, dispositivo perdido,
  log acidental) sobrevive à troca de senha pela vítima via "esqueci
  minha senha" — justamente o fluxo que deveria encerrar o incidente.
  No TS (Auth.js JWT) revogar era estruturalmente difícil; com sessão
  opaca no banco, não há desculpa estrutural — o custo da revogação é
  um `DELETE … WHERE system_id = $1`.
- Correção esperada: deletar as sessões do sistema dentro da mesma
  transação do confirm (nos dois caminhos: `password_reset.rs` e
  `preview.rs`), e deletar ao suspender (ou, no mínimo, registar a
  decisão de ressuscitar como deliberada em `DECISIONS.md`).

### MJ-2 — SSRF cego autenticado via endpoint de push

- O registro de subscrição web aceita qualquer string não-vazia como
  `endpoint` (`push_tokens_http.rs` `read_subscription` — só trim/não-vazio;
  `register_web` grava via `register_web_token`). Na entrega,
  `build_web_push_request` usa `subscription.endpoint.clone()` como URL
  (`store/src/push_tokens.rs:1100-1101`) e
  `execute_built_request` faz `client.post(&request.url)` com o cliente
  reqwest padrão (`push_tokens_http.rs:566-588`, redirect policy default
  do reqwest — até 10 redirects). `vapid_audience` (`push_tokens.rs:852-878`)
  aceita **qualquer scheme** (`http`, `https`, …) e qualquer host.
- Cenário: usuário autenticado registra subscrição com
  `endpoint = http://169.254.169.254/…` ou `http://127.0.0.1:<porta-interna>/…`
  (com chaves p256dh/auth válidas geradas por ele — a criptografia de
  entrega usa as chaves dele) e dispara o teste de push
  (limite 5/10 min) ou uma notificação para si mesmo. O servidor faz POST
  com corpo criptografado + header `Authorization: vapid t=<JWT>` para o
  destino interno: SSRF cego (a resposta não é devolvida ao atacante;
  só o status é classificado), capaz de martelar serviços internos que
  aceitam POST sem autenticação própria. Em serverless o alcance é
  menor; num host Rust long-lived (VPS/container), metadata endpoint e
  serviços da rede são alcançáveis.
- Nota de paridade: o TS tem o mesmo desenho (web-push envia ao endpoint
  da subscrição como veio). Isto é dívida herdada, não regressão — mas
  o corte para um binário long-lived muda a superfície (host sempre-no-ar
  com rede interna). **Hipótese**: exploração concreta depende da rede
  do hosting, não executada aqui.
- Correção esperada: validar no registro (e na entrega): scheme `https`
  apenas, bloquear IPs privados/link-local/loopback (resolver e checar,
  ou allowlist de hosts conhecidos de push), `redirect_policy(none)` no
  cliente de entrega.

### MJ-3 — Fallback plaintext de subscrições push fora de produção

- `encrypt_push_subscription` (`store/src/push_tokens.rs:198-204`): sem
  nenhum secret candidato e com `production == false`, grava
  `plain.{base64(json)}` — ou seja, endpoint + chaves `p256dh`/`auth` da
  subscrição em plaintext no banco. `production` é
  `NODE_ENV == "production"` lido do env (`push_tokens.rs:129`).
  `decrypt` aceita o prefixo `plain.` sempre (`push_tokens.rs:221-225`).
- Cenário: se o ambiente de corte esquecer `NODE_ENV=production` (ou o
  hosting usar outro valor), o sistema roda "normal" gravando segredos
  de push em plaintext silenciosamente — nenhum erro, nenhum log.
  O mesmo vale, em menor grau, para o fallback `NEXTAUTH_SECRET` em
  `legacy_primary` fora de produção (`push_tokens.rs:161-178`).
- Correção esperada: gate de deploy — `NODE_ENV=production` +
  `PUSH_SUBSCRIPTION_SECRET` (ou `INTEGRATIONS_TOKEN_SECRET`) presentes
  e testados no ambiente destino antes do corte; idealmente, em
  produção, ausência de secret = erro mesmo com env errada (fail-closed
  por presença de secret, não por label de ambiente).

### MJ-4 — Envenenamento de Host no link de reset (condicional a `NEXTAUTH_URL`)

- `reset_base_url` (`password_reset.rs:162-173`): se `NEXTAUTH_URL`
  estiver vazia/ausente, usa o header `Host` da requisição e monta
  `http://{host}/reset-password?token=…` (`password_reset.rs:304-308`;
  a cópia SSR em `preview.rs` segue o mesmo padrão). O TS faz o
  equivalente com `request.url` (`app/api/password-reset/request/route.ts`,
  medido) — paridade de desenho, regressão de detalhe: o Rust força
  `http://` mesmo atrás de terminador TLS.
- Cenário (condicional): atacante dispara `POST /api/password-reset/request`
  para a conta da vítima com `Host: evil.example` (se o proxy do hosting
  repassar Host arbitrário). A vítima recebe o e-mail com link para o
  domínio do atacante contendo o token de reset (30 min). Se ela clicar
  e concluir o fluxo no site falso, o atacante captura o token e troca a
  senha. Exige: `NEXTAUTH_URL` unset **e** proxy que não normalize Host.
  Rotulado condicional porque ambos dependem do deploy.
- Correção esperada: exigir `NEXTAUTH_URL` (ou a origem pública
  configurável do BK-2) em produção; nunca derivar URL absoluta com
  token do header `Host` bruto.

## Minors

- **MN-1** `store/src/cron.rs:26` — `header == format!("Bearer {secret}")`:
  comparação não-constant-time (vaza comprimento/bytes por timing, com
  jitter de rede o ganho é baixo) e alocação por request. O TS faz o
  mesmo `!==`. Trocar por comparação constant-time sobre os bytes é
  higiene barata. O comportamento fail-closed está correto (sem secret
  ⇒ 503 em `cron_http.rs:57-71`).
- **MN-2** `server/src/cron_http.rs:39,148` — `error.to_string()` de
  sqlx entra no JSON de sumário do cron (destinatário: quem já tem o
  `CRON_SECRET`). Erros sqlx podem conter host/nome de banco. Baixo
  impacto; preferir mensagem genérica + log no servidor.
- **MN-3** Filtro de suspenso ausente em fluxos secundários (nenhum
  concede sessão — `authenticate` é a barreira, `auth/src/lib.rs:84`):
  reset request seleciona por e-mail sem `suspended_at`
  (`password_reset.rs:274`), confirm troca a senha sem olhar suspenso
  (`password_reset.rs:372`, `preview.rs:749`), reset admin idem
  (`admin_users.rs:580`), perfil de amigo lê perfil sem filtro
  (`friends.rs:680-686` — amigo de conta suspensa continua vendo
  perfil/membros compartilhados), e `validate_token` do SSE não checa
  suspenso (`notification_stream.rs:164-172`) combinado com o caminho
  por token do stream, que só recusa se a sessão cookie for válida **e**
  de outro sistema (`notifications_stream_http.rs:151-163`) — conta
  suspensa com token SSE prévio (30 min) continua recebendo o stream.
  Observação: **não encontrei rota que minte token SSE no servidor**
  (grep `create_token` = só definição + testes), então esse caminho é
  latente enquanto não houver emissor. Todos têm paridade provável com
  o TS (medido para reset); registrar como dívida, não regressão.
- **MN-4** Parses de cookie divergentes: o canônico
  (`auth_http.rs:24-39`) **rejeita duplicados** e qualquer header não-UTF8
  (fail-closed); o parser de logout SSR (`pages_social_http.rs:835-847`)
  aceita o **primeiro** match — duplicatas silenciosas, logout pode
  revogar o token errado/não-revogar o segundo. E o cookie
  `solara.hide-previews` é setado sem `Secure`
  (`pages_social_http.rs:1060`) — baixo impacto (é preferência
  `"true"/"false"`), mas é inconsistência com o padrão `__Secure`-adjacente
  do resto. Defaults de hide-previews também divergem entre parsers
  (`preview.rs:108-119` default escondido vs. `pages_social_http.rs:1028`
  default visível na página de privacidade) — cosmético/privacidade de
  preferência, não de conteúdo.
- **MN-5** `auth/src/lib.rs:34-41` — e-mail vazio/>1024 ou senha vazia
  retorna `None` **antes** de consumir rate-limit e **antes** do
  dummy-bcrypt; caminho rate-limited também retorna sem bcrypt. Quem
  mede timing distingue "vazio/rate-limited" de "credencial errada".
  Impacto prático baixo (a informação é sobre a própria requisição),
  mas quebra a invariante literal "login de e-mail inexistente custa o
  mesmo bcrypt" para entradas degeneradas.
- **MN-6** Front-sync loga `requestId` vindo do header
  `x-request-id`/`x-correlation-id` do cliente
  (`front_http.rs:46-56`, trim + cap 120, sem remover espaços) e
  `remote.message` do provedor PluralKit (`pk_front_sync.rs:287-288`),
  interpolados em linhas `key=value` via `eprintln!`. CRLF é barrado
  pelo parser HTTP, mas espaços permitem forjar pares `chave=valor`
  na linha de log (log injection leve, origem é o próprio usuário
  autenticado/provedor). Sanitizar para `[A-Za-z0-9_-]` ou logar como
  campo quotado.
- **MN-7** `derive(Debug)` em `PushCryptoSecrets`
  (`push_tokens.rs:104-105`), `IntegrationTokenSecrets`
  (`member_sync.rs:70`), `VapidConfig` (contém private key,
  `push_tokens.rs:785`) e `FcmServiceAccount` (`push_tokens.rs:1139`).
  Grep por `{:?}`/`{error:?}` envolvendo secret/token/config = 0 sites
  de log atuais. É hardening: trocar por `Debug` manual que omite campos.
- **MN-8** Avatar: os writes principais validam bem
  (`account_profile.rs:185` `is_valid_avatar_url` — `https://` parseável
  ou data-URL de prefixos allowlisted, com caps; reusado em
  `members_http.rs:108`). Mas o **import** grava `avatarUrl` verbatim
  (`store/src/import.rs:201` parse, `:1125` bind) e o sync PluralKit
  aceita `http://` (`member_sync.rs` `normalize_url`). No render (UI,
  leitura por grep): `pages_friend.rs:151` e `pages_social.rs:1199`
  emitem `<img src>` de **qualquer** `avatar_url` não-vazio;
  `pages_home` aceita `http://`; só `pages_members` filtra
  `https://`/`data:image/`. **Hipótese, não provada**: `javascript:` em
  `<img src>` não executa nos browsers atuais e o Leptos escapa
  atributos, então o risco real é principalmente `http://` (tracking/mixed
  content) e data-URLs gigantes importados. Unificar a validação na
  escrita (import incluso) elimina a classe.
- **MN-9** `store/src/front.rs:439` usa
  `visibility IS DISTINCT FROM 'hidden'` (NULL conta como visível) ao
  criar o snapshot da notificação; a leitura live usa
  `visibility <> 'hidden'` (NULL conta como oculto)
  (`notifications.rs:288-295`). Se existirem linhas legadas com
  `visibility` NULL, o snapshot (push/SSE, que **não** passam pela
  re-leitura live) pode nomear membro que a inbox ocultaria.
  **Hipótese dependente de dados legados**; os writes atuais de sharing
  sempre setam visibility. Alinhar os dois predicados.
- **MN-10** `main.rs:63-64`: sem `SOLARA_RUST_DATABASE_URL`, o servidor
  sobe só com `/health → "ok"` e nenhuma rota de API (404 em tudo).
  Readiness falso-positivo para qualquer health-check de plataforma.
  Logar erro fatal ou responder 503 no health quando as rotas DB não
  montarem.
- **MN-11** Implementações duplicadas que precisam andar juntas em
  qualquer correção de segurança: reset de senha existe em
  `password_reset.rs` (JSON) e reimplementado em `preview.rs` (SSR,
  comentário admite a duplicação em `preview.rs:310-315`); crypto de
  token duplicada em `push_tokens.rs`×`member_sync.rs`; `resolve_admin`
  duplicado em `admin_content.rs:99`×`admin_users.rs:94` (mesma
  semântica hoje); `check_origin` copiado 6×; parsers de cookie em 5
  lugares. O BK-2/MJ-1 exigem tocar todas as cópias — risco de correção
  parcial é o achado.
- **MN-12** Busca admin: `format!("%{q}%")` vira **valor bound** (não é
  injeção — verificado limpo abaixo), mas `%`/`_` dentro de `q` não são
  escapados, então `q=%` casa tudo. Só admin autenticado; cosmético.
- **MN-13** Limites e lockout: o limite por e-mail (10/15 min) é
  consumido independente da origem — atacante distribuído renova o
  lockout de login da vítima indefinidamente (janelas de 15 min;
  paridade com o desenho TS). E não há limite durável em: agendar/
  cancelar deleção de conta, import (16 MiB, autenticado — dano é à
  própria conta, mas é vetor de escrita em massa), exports, writes de
  profile/members/notes/front, endpoints admin (só allowlist) e
  conexões SSE (cada uma faz poll de 30 s no banco). O TS também só
  limita login/register/reset/friends-invite/member-sync/push-test
  (grep em `app/api/**/route.ts` medido: cron, friends,
  integrations/member-sync, notifications/test, password-reset/{request,confirm},
  register + login em `lib/auth/config.ts:30-34`) — ou seja, **paridade**;
  fica como risco residual aceito-consciente, não regressão.

## Verificado limpo (com a evidência)

### AuthN / sessão

- Token: 32 bytes de `OsRng`, hex de 64 chars
  (`auth/src/session.rs:10-14`). Em repouso só o digest SHA-256 dos bytes
  crus (`session.rs:25-32` rejeita tudo que não é hex de 64 chars;
  `auth/src/lib.rs:63-75` grava o digest `bytea`, com
  `password_hash` re-conferido no INSERT e `suspended_at IS NULL`).
- Cookie `__Host-`: `session.rs:4-5` define nome + atributos
  `Path=/; HttpOnly; Secure; SameSite=Lax` — as três condições do prefixo
  `__Host-` (Secure, sem `Domain`, `Path=/`) estão presentes. **Todos** os
  sites `Set-Cookie` de sessão usam `set_cookie()`/`expired_cookie()`:
  grep encontrou os call-sites em `auth_http.rs:52,68,81`,
  `preview.rs:141-144,180,299`, `pages_social_http.rs:863-866` — nenhum
  monta o cookie de sessão à mão. `Max-Age=2592000` (30 d) no cookie casa
  com `now() + interval '30 days'` no banco (`auth/src/lib.rs:66-68`):
  expiração fixa nos dois lados.
- Revogação/expiração: `authenticate` exige `expires_at > now()` e conta
  não suspensa numa só query (`auth/src/lib.rs:82-88`); `logout` apaga a
  linha (`lib.rs:96-104`); cron apaga expiradas (`store/src/cron.rs:85`,
  ligado em `cron_http.rs:79-84`). Sem fallback para cookie antigo (o
  parser só aceita `__Host-solara_session`; grep por cookie Auth.js no
  escopo = 0 usos).
- Cookie duplicado: o parser canônico (`auth_http.rs:24-39`) retorna
  `None` se houver dois `__Host-solara_session` (fail-closed) — ver MN-4
  para o parser SSR divergente.
- Dummy-bcrypt anti-enumeração: preservado em `auth/src/lib.rs:51-57`
  (hash `$2b$12$…` constante quando a conta não existe/está suspensa;
  o token só é emitido se `record` existir **e** o verify passar,
  `lib.rs:60-62` — mesmo que alguém conheça o plaintext do hash dummy,
  não há conta para associar). Ressalva MN-5 para entradas degeneradas.
- Fail-closed em erro de banco: `identity()` mapeia erro de DB para 503
  (`auth_http.rs:41-47`); limites duráveis propagam erro como 503 em vez
  do fail-open→in-memory do TS (`lib/rate-limit.ts` medido) — mais
  restritivo que a referência, registrado como melhoria.

### AuthZ / IDOR

- `system_id` sempre da sessão: grep `identity(` em `rust/server/src`
  mostra derivação em **todos** os handlers de API e páginas
  autenticadas (centenas de sites; nenhum handler lê `system_id` de
  corpo/path como dono). Os structs de request JSON não expõem campo de
  dono (verificado nos `#[derive(Deserialize)]` de cada módulo).
  IDs do path são tratados como IDs de **objeto**, sempre com WHERE
  escopado pelo dono: members (`members.rs:189,212,233` `id=$1 AND
  system_id=$2`), notes (`notes.rs:139,164,184`), front-history
  (`front_history.rs:207,282`), custom-fields (`custom_fields.rs:228,277,300`),
  notifications (`notifications.rs:118` `recipient AND id`), admin users
  (store re-resolve admin — abaixo). Leituras internas sem `system_id`
  no WHERE (ex.: `front.rs:267-280,359-366` UPDATE por `id`) usam IDs
  lidos antes sob lock da sessão do dono na mesma transação — não são
  entrada do usuário.
- Sharing visibility: `get_friend` exige amizade ativa e ausência de
  bloqueio antes de qualquer dado (`friends.rs:696-712`), depois filtra
  membros por share row do par (dono→viewer), pula `hidden` e aplica
  field-visibility campo a campo (`friends.rs:714-767`); a frente atual
  só inclui membros visíveis (`friends.rs:769-786`). `get_sharing` e os
  writes chamam `ensure_active_friendship` (`sharing.rs:241-264,327`).
  A divergência deliberada da leitura live de `friend_front_changed`
  (`notifications.rs:172-240`, registrada no `HANDOFF.md`) recalcula
  nomes **somente** via shares `(owner, recipient)` não-hidden
  (`notifications.rs:288-295`) — a re-leitura não vaza membro revogado;
  o snapshot de evento (push/SSE) usa o filtro da criação (`front.rs:436-439`,
  ressalva MN-9).
- Admin: duas implementações de `resolve_admin` com a **mesma** semântica
  verificada linha a linha (`admin_content.rs:99-127`,
  `admin_users.rs:94-132`): relê a conta do banco, recusa suspenso,
  exige e-mail na allowlist (owner hardcoded + `ADMIN_EMAILS`,
  `admin_content.rs:41-52`), e a flag `is_admin` **nunca** concede — só é
  auto-corrigida para 1. Store re-resolve em toda entry point
  (list/detail/patch/delete/reset e announcements/settings/metrics),
  então handler esquecer o gate não abre nada; o gate no handler existe
  para preservar a ordem 401→403→400 do TS (`admin_content_http.rs:71-76`,
  `admin_users_http.rs:101`). Páginas SSR admin passam por `gate()`
  (script: 13/13 handlers). Guardas anti-auto-ação: não suspender a si
  (`admin_users.rs:428-430`), não deletar a si nem conta allowlisted
  (`admin_users.rs:483+`, `CannotDeleteOwnAccount`/`AllowlistedCannotDelete`).
  O link "admin" pode aparecer por flag (`pages_social_http.rs:777`),
  mas é só visibilidade de link — o gate re-verifica.
- Singlet: `requireSystemAuth` do TS é definido mas **não usado** em
  nenhuma rota (grep em `app/**`+`lib/**` = só a definição em
  `lib/api/helpers.ts`); logo a ausência de gate singlet no Rust não é
  regressão.
- Export/import: dono sempre da sessão (`export_http.rs:32`,
  `import_http.rs:50`); export filtra por `system_id`/`owner OR friend =
  sessão` para as próprias linhas sociais (`store/src/export.rs:420-424`);
  import nunca importa `system`/`social` do bundle (ownership da sessão).

### Injeção / XSS

- SQL: grep `format!` em queries achou ~55 sites; **todos** interpolam
  apenas constantes de colunas (`COLUMNS`, `FULL_COLUMNS`,
  `ANNOUNCEMENT_COLUMNS`, `TIMESTAMP_COLUMNS`), o formato fixo `ISO_UTC`,
  o `where_clause` literal de `admin_users.rs:257-260` ou o literal
  `filter` de dois valores em `pages_home_http.rs:210-217`. Valores do
  usuário são sempre binds `$n` (ex.: `account_deletion.rs:72-80`,
  `admin_users.rs:261-286`). Nenhum `query(&format!(…{user}…))` encontrado.
- XSS: grep `dangerously|innerHTML|RawHtml|set_inner_html` em
  server/store/auth = 0; o mesmo grep no crate `rust/ui/src` (leitura)
  = 0. Os renders do server são `Html(render_*_page(...))` do Leptos.
  **Não executado**: não afirmo comportamento de escape em runtime —
  apenas que não há sink de HTML cru no escopo e que os testes da UI
  incluem payload de quebra de atributo (`pages_members.rs:871`).
- Avatar (write): `is_valid_avatar_url` (`account_profile.rs:185-197`)
  + parser de host/porta (`:205-286`) com testes de rejeição
  (`:574-593`: javascript, http, svg+xml, portas inválidas…) e reuso em
  members (`members_http.rs:108`). Ressalvas de import/render em MN-8.

### CSRF (SSR) / rate-limits

- SSR forms: script de varredura dos handlers `Form(` em
  `rust/server/src` — **47 handlers** (preview 9 incl. create/update via
  helper `save()` que chama `check_origin` em `preview.rs:1054`,
  admin_pages 7, pages_front 4, pages_home 2, pages_members 6,
  pages_social 19) — todos chamam `check_origin` antes de `owner()`/DB.
  A regra é estrita (Origin+Host exatos, ausência ⇒ 403). O problema é
  só o BK-2 (valores fixos de dev), não ausência de checagem.
- APIs JSON: ver BK-3 — exceto login/logout (`Json<>` impõe
  `application/json` pelo extractor do axum; afirmo isso como
  comportamento do framework, não medido em runtime).
- Inventário de limites duráveis (tabela `rate_limits`, UPSERT atômico
  sem read-then-write — `auth/src/limits.rs:13-26` e equivalentes):

  | Endpoint | Limite | Onde |
  |---|---|---|
  | login IP / e-mail | 30 e 10 por 15 min | `auth/src/lib.rs:37-38` |
  | register IP | 5/h | `auth/src/registration.rs:105-106` (JSON e SSR) |
  | reset request IP / e-mail | 10/15min e 3/60min | `password_reset.rs:240-265` (+ cópia SSR `preview.rs:539`) |
  | reset confirm IP / token | 20/15min e 5/15min | `password_reset.rs:320-351` (+ `preview.rs:701`) |
  | friend invite | 20/h por sistema | `friends_http.rs:52` (+ `pages_social_http.rs:334`) |
  | member-sync | 3/10min por sistema | `member_sync_http.rs:303-334` |
  | push test | 5/10min por sistema | `push_tokens_http.rs:149,382` |

  Números espelham o TS medido (login/register/reset/friends/member-sync/
  test). Sem limite: deletion schedule/cancel, import, admin mutations,
  writes autenticados comuns, logout, conexões SSE — paridade com TS
  (MN-13).

### Segredos / logging

- `eprintln!` total no escopo: **23 sites** (grep contado).
  Inventário: `pk_front_sync.rs` ×17 (systemId, requestId, reason codes,
  contadores, `remote.message` do provedor, `details` com contagens —
  **nunca o token PK**, que só trafega como header `Authorization` no
  cliente, `member_sync_http.rs:285-295`), `notifications_stream_http.rs:250`
  (erro de poll), `password_reset.rs:310` e `preview.rs:610` (só
  `system_id` — o comentário em `password_reset.rs:175-177` bate com o
  código: URL/token nunca logados), `admin_content.rs:168,324` e
  `admin_users.rs:160` (nome da ação + erro sqlx em stderr).
  Nenhum `println!/dbg!/tracing` com payload de requisição; grep
  `password|token` nos sites de log = só os campos acima.
- Erros ao cliente: `ApiError::from(sqlx::Error)` é genérico
  (`api.rs:39-46`); os `error.to_string()` de HTTP expõem mensagens
  `thiserror` curadas dos stores ("Database request failed" etc.),
  não erros crus — exceto o cron (MN-2).
- Segredos de criptografia (precedência medida):
  - Push: `PUSH_SUBSCRIPTION_SECRET` → `INTEGRATIONS_TOKEN_SECRET` →
    `NEXTAUTH_SECRET` (`push_tokens.rs:143-157`); AES-256-GCM com HKDF,
    IV novo por mensagem (derivado de `Uuid::new_v4` — 6 bits fixos do
    UUID, entropia efetiva ~122 bits: aceitável, não é o padrão-ouro
    `OsRng`). Rows `enc.` só decriptam com o candidato atual
    (rotação quebra leitura — operacional, paridade TS).
  - PK/integrações: `INTEGRATIONS_TOKEN_SECRET` → `NEXTAUTH_SECRET`
    **somente fora de produção** (`member_sync.rs:108-125`); sem secret
    em produção o encrypt falha fechado. Token PK nunca é ecoado em
    resposta (save SSR só re-renderiza `connected/saved`,
    `pages_social_http.rs:1145-1157`) e é deletado por dono no disconnect.
  - Push: falha na ausência de secret §MJ-3 é a exceção (plaintext
    fora de produção).
- SMTP: env-only (`password_reset.rs:185-195`), cada campo trimado como
  o TS; `Tls::Opportunistic` fora da 465 (`:220-224`) = paridade com o
  `secure: port === 465` do nodemailer medido no TS — downgrade
  STARTTLS é dívida herdada, não regressão. Nada de credencial em log
  (a entrega só retorna `bool`).
- Cron: sem `CRON_SECRET` ⇒ 503 fail-closed; header diferente ⇒ 401
  (`cron_http.rs:52-71`, `store/src/cron.rs:21-29`). Ressalvas MN-1/MN-2.
- `CRON_SECRET`, `ADMIN_EMAILS`, `SMTP_*`, `NEXTAUTH_URL`, VAPID/FCM,
  `PUSH_*`/`INTEGRATIONS_*`: todos lidos de `std::env::var` nos call
  sites (grep `env::var` = call sites listados nesta seção); nenhuma
  env com valor é impressa. Strings de segredo não aparecem hardcoded
  (grep por literais de token/segredo nos sites de leitura = só nomes
  de variáveis).

## Hipóteses e limites desta revisão

- **Nenhum comportamento de runtime foi executado.** Tamanho de janela de
  timing (MN-5), escape de atributos do Leptos, política de redirect do
  reqwest (MJ-2 — afirmo o default da lib, não medi), e a semântica de
  `SameSite=Lax` same-site (BK-3) são afirmações sobre framework/browser
  padrão, não observações desta sessão.
- MJ-2/MJ-4/MN-9 dependem da rede/dados do ambiente de deploy (hosting
  ainda não decidido — F10 no `HANDOFF.md:24`); estão rotulados
  condicional/hipótese onde aplicável.
- A tabela `notification_sse_tokens` (`store/src/notification_stream.rs:147-172`)
  precisa da migration `rust/store/sql/notification_sse_tokens.sql`
  (registrado no `HANDOFF.md:20,24`): sem ela, `validate_token` erra e o
  stream por token responde 503 — o caminho por cookie (cliente real)
  não depende dela. Checklist de deploy, não achado de código.
- Não auditei: SQL de `rust/store/sql/**` (RLS das tabelas novas),
  dependências/Cargo.lock (`cargo audit`), nem o crate `rust/ui` além
  do grep de sinks. `REVOKE`/RLS de `rust_sessions` vêm do material de
  fundação descrito no `AUTH_PLAN.md:8` — não re-medido aqui.

## Checklist pré-corte (ordem sugerida)

1. [ ] Headers de segurança em `main.rs` (BK-1), validados no navegador
       na matriz F10 (CSP × Leptos SSR × service worker × SSE).
2. [ ] Topologia de hosting decidida e codificada: origem pública
       configurável substitui os literais de `check_origin` (6 cópios),
       IP de cliente via header confiável do proxy, bind/TLS coerentes
       (BK-2). Testar via proxy real: login SSR, POST de notas/membros/
       frente/admin, e rate-limit com 2 IPs distintos atrás do proxy.
3. [ ] Middleware de API exigindo `application/json` e/ou `Origin`
       same-origin em rotas mutantes `/api/*`, incluindo bodyless (BK-3).
4. [ ] Revogação de sessões no confirm de reset (JSON **e** SSR) e ao
       suspender; decidir/documentar o efeito do unsuspend (MJ-1).
5. [ ] Validação de endpoint de push (https, sem IP privado, sem
       redirect) no registro e na entrega (MJ-2).
6. [ ] Gate de ambiente de produção: `NODE_ENV=production`,
       `PUSH_SUBSCRIPTION_SECRET`/`INTEGRATIONS_TOKEN_SECRET`,
       `NEXTAUTH_URL` pública, `CRON_SECRET`, `SMTP_*` — verificados no
       destino, sem imprimir valores (MJ-3, MJ-4).
7. [ ] Aplicar `rust/store/sql/notification_sse_tokens.sql` no destino
       e confirmar o caminho por token OU remover o caminho por token
       do stream até haver emissor.
8. [ ] `/health` como readiness real (503 sem DB) (MN-10).
9. [ ] Ensaio de rollback da `PARITY.md` e aprovação explícita do novo
       login no corte (decisões ainda abertas no `AUTH_PLAN.md:12-14`) —
       fora do escopo desta revisão, registrado para não se perder.

## Apêndice — comandos executados (evidência)

Leitura integral: `docs/rust/{HANDOFF,AUTH_PLAN,EXECUTION,AUDIT}.md`,
`rust/auth/src/{lib,session,limits,registration}.rs`,
`rust/server/src/main.rs`, e trechos citados de
`auth_http, preview, password_reset, cron_http, shell_http,
admin_{content,users,pages}_http, pages_{social,friend,home,front,members}_http,
friends_http, sharing_http, member_sync_http, push_tokens_http,
pk_front_sync, front_http, account_{profile,deletion,type}, register,
members_http, notifications_stream_http, assetlinks_http,
store/src/{cron,admin_content,admin_users,friends,notifications,front,front_history,
notes,members,custom_fields,sharing,push_tokens,member_sync,notification_stream,import}.rs`.
TS de contraste (leitura): `next.config.mjs`, `vercel.json`,
`lib/rate-limit.ts`, `lib/api/helpers.ts`, `lib/auth/{config,password-reset,password-reset-email}.ts`,
`app/api/password-reset/{request,confirm}/route.ts`, `app/api/friends/route.ts`.

Greps/scripts (PowerShell + `py -c` sobre o worktree; saídas conferidas à mão):

- `set_cookie|expired_cookie|__Host|Secure|SameSite|HttpOnly` em
  server/store/auth → call-sites da seção AuthN; nenhum Set-Cookie de
  sessão montado à mão.
- `COOKIE|Cookie` parse → 5 parsers localizados (MN-4).
- `format!(` + SQL → ~55 sites; interpolados = só consts listadas em
  Injeção/XSS (script de coleta de variáveis + leitura dos sites).
- `dangerously|innerHTML|RawHtml|set_inner_html` → 0 em server/store/auth
  e 0 em `rust/ui/src`.
- `Content-Security|X-Frame|Strict-Transport|Referrer-Policy|Permissions-Policy`
  → 1 hit (comentário `shell_http.rs:46`); `Access-Control` → 0.
- `eprintln!|println!|dbg!|tracing` → 23× `eprintln!`, 0 demais nos sites
  de payload; inventário na seção Segredos.
- `env::var` → call sites inventariados na mesma seção.
- `identity(` → derivação por handler (AuthZ); `suspended_at` → sites de
  MN-3/AuthN.
- `check_origin` por handler `Form(` (script) → 47 handlers chamando
  antes de `owner()`/DB (create/update de nota via `save()` em
  `preview.rs`).
- `rate_limit|consume|allow_attempt` → inventário da tabela de limites.
- `DELETE FROM rust_sessions` → só logout+expiração (MJ-1).
- `requireSystemAuth` em `app/**`+`lib/**` (TS) → só definição (1 hit).
- Rate-limit no TS: grep `RateLimit|rate-limit` em `app/api/**/route.ts`
  → 7 rotas listadas em MN-13.
