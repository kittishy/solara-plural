# Evidência de navegador — frente (duas abas) e revogação de amizade / URL antiga

Data: 2026-12-11. Escopo: regressões priorizadas das linhas **Frente** e
**Amizades e compartilhamento** de `docs/rust/PARITY.md`, em navegador real
(Chromium/Playwright) contra o binário Rust desta worktree
(`solara/rust-web`), com PostgreSQL local descartável e contas sintéticas.
Nenhuma produção, nenhuma conta/dado privado, nenhum custo novo.

## Como reproduzir

```powershell
# 1) Banco descartável (embedded-postgres, cluster novo a cada corrida):
#    schema = journal drizzle + 0003_solara_db_hardening + rust/auth/sql/sessions.sql
#    + rust/store/sql/notification_sse_tokens.sql + rust/store/sql/import_uploads.sql
#    (o mesmo conjunto de rust/scripts/test-schema.mjs), porta 55439.
node <harness>/rust-frontfriend-db.mjs   # imprime "Synthetic PostgreSQL ready on port 55439"

# 2) Servidor desta worktree em 127.0.0.1:39182
#    SOLARA_RUST_DATABASE_URL=postgres://postgres:***@127.0.0.1:55439/postgres PORT=39182 solara-server

# 3) Matriz (contas @example.test aleatórias por corrida; telas fora do repo
#    em %TEMP%\solara-frontfriend-shots):
node docs/rust/scripts/front-friend-browser.cjs
```

Nota de reexecução: repetir a matriz **no mesmo banco** falha no setup com
`register B 429` (cota durável de cadastro por IP/hora, comportamento do
produto). Cada corrida limpa exige cluster descartável novo.

## Resultado verificado — 16/16 PASS (`SCRIPT_EXIT=0`, banco fresco)

Ambiente da corrida verde: HEAD de partida `7e0d8e1` (+ correções abaixo),
Chromium viewport 390×844, duas páginas na **mesma** contexto de navegador
para a conta A (duas abas de verdade, não dois contextos).

### Frente — duas abas / conflito

| Cenário | Evidência |
|---|---|
| tab1 e tab2 leem o mesmo estado inicial | ambas "Ninguém na frente agora"; `expected_front_id` oculto vazio nas duas |
| tab1 inicia a frente (click real) | `POST 303`, Origin tupla `http://127.0.0.1:39182`; `GET /api/front` nota "aba um inicia a frente", membros `[m1]` |
| tab2 obsoleta salva | `POST 409`; alerta pt-BR "A frente mudou em outro dispositivo. Seu rascunho continua aqui. Carregar a frente atual substitui este rascunho."; rascunho (nota + m2 marcado, m1 desmarcado) preservado; servidor intacto |
| tab2 "Carregar frente atual" | rascunho passa a espelhar a frente vencedora (nota/membros da tab1), `expected_front_id` oculto atualizado, alerta some |
| tab2 salva sobre a vencedora (m1+m2) | `POST 303`; API confirma nota nova e `[m1,m2]` |
| tab1 encerra com assinatura obsoleta | `POST 409`; alerta "O front mudou em outro dispositivo. A versão mais recente foi carregada; confira e tente de novo."; frente do servidor intacta |
| tab1 re-renderizada encerra | `POST 303`; `GET /api/front` → `data=null` |
| reinício com m1 | `POST 303`; frente ativa para a linha de base do perfil amigo |

### Amizade — revogação / URL antiga

| Cenário | Evidência |
|---|---|
| convite + aceite + share `profile` de m1 | invite `201`, accept `200`, PUT sharing `200` |
| BASELINE: B abre `/pt-BR/systems/{A}` | `200`; seção "Membros compartilhados" com m1, "No front agora" visível; m2 (não compartilhado) ausente; `Cache-Control: private, no-store` |
| A revoga pelo form SSR real "Remover" | `POST 303` (Origin tupla); lista de amigos de A sem B |
| B volta (back) ao perfil revogado | nenhuma ressurreição: corpo é o refusal "Amizade não encontrada." (sem m1, sem front) — página `private, no-store` é refetch, não bfcache |
| B navegação nova para a URL antiga | `404` "Amizade não encontrada."; zero vazamento (sem nome do sistema, sem membros, sem seção de front); `GET /api/friends/{A}` como B → `404` |
| direção inversa + sharing | A em `/pt-BR/systems/{B}` → `404`; API detalhe dos dois lados → `404`; `/pt-BR/friends/sharing/{id}` → `404` nos dois lados; lista de B limpa |
| banco após revogar | `system_friendships` do par = 0 e `system_friend_member_shares` dos dois sentidos = 0; frente de A intacta |

## Bug real encontrado e corrigido (dentro do módulo)

**Status "pelado" virava download no navegador.** `PageError::Status` de
`pages_social_http`, `pages_front_http` e `pages_friend_http` respondia só o
status (sem corpo nem `Content-Type`). Chromium trata navegação direta a uma
resposta sem corpo/Content-Type como **download**:

```
# antes da correção (probe mínimo, conta sintética nova):
RESP 404 /pt-BR/friends/sharing/nonexistent-id {"content-length":"0", ...}  # sem content-type
goto sharing THREW: Error: page.goto: Download is starting
```

Ou seja: a URL antiga de compartilhamento após a revogação (e qualquer
navegação direta a 404/400/503 pelado dessas páginas) baixava um arquivo em
vez de mostrar o erro. Correção, espelhando o precedente já existente em
`rust/server/src/preview.rs:60` — corpo plain-text com a razão canônica:

- `rust/server/src/pages_social_http.rs:184`
- `rust/server/src/pages_front_http.rs:89`
- `rust/server/src/pages_friend_http.rs:77`

Teste de regressão unitário novo:
`pages_social_http::tests::bare_status_responses_carry_a_plain_text_body`
(status 404 + `content-type: text/plain` + corpo `Not Found`).

Depois da correção a matriz completa passou 16/16 na corrida limpa acima
(incluindo o passo que falhava: sharing antigo → 404 navegável).

## Gates executados nesta sessão

| Comando | Resultado |
|---|---|
| `node docs/rust/scripts/front-friend-browser.cjs` (banco fresco) | `TOTAL: 16/16 PASS`, exit 0 |
| probe mínimo sharing (antes da correção) | reproduz `Download is starting` (evidência acima) |
| `cargo test --locked -p solara-server` | `125 passed; 0 failed; 7 ignored` (inclui o teste novo) |
| `cargo clippy --locked -p solara-server --all-targets -- -D warnings` | exit 0 |
| `cargo fmt --all -- --check` | exit 0 |

## Rodada 2 (2026-12-11) — lacunas fechadas em navegador

Matriz nova: `docs/rust/scripts/front-gaps-browser.cjs` — **17/17 PASS**
exit 0 em banco fresco (Chromium 390×844; contextos com `timezoneId`
`America/Sao_Paulo` e `Asia/Tokyo`). Regressão: a matriz da rodada 1
reexecutada em outro banco fresco = **16/16 PASS** (scripts novos nas
páginas não quebram o fluxo anterior).

### Erro de rede → recuperação do rascunho

Medido antes da correção: submit offline cai em `chrome-error://`, o back
volta para `/pt-BR` (o POST falho nunca comita entrada no histórico) e o
rascunho se perde — no TS, a mutação falha mantém a sheet com o estado.
Correção: `/front-draft.js` persiste o rascunho do editor em
`sessionStorage` no submit (com as expectativas CAS) e restaura ao
reentrar na página; limpa sozinho quando o servidor já renderiza os mesmos
valores (redirect de sucesso / re-render de conflito). Provado: offline →
nenhum POST chega (frente continua `null` no servidor) → reentrada restaura
nota+membro+papel → retry com click real = 303, frente criada com o
rascunho. Sem JavaScript, reload perde o rascunho (degradação SSR).

### Edição retroativa em fuso local

Medido antes: com contexto `America/Sao_Paulo`, digitar 09:30 guardava
`09:30Z` (UTC) — o TS trata `datetime-local` como hora local do aparelho.
Correção: `/front-history-tz.js` converte UTC↔local só nas strings do
formulário (servidor inalterado; round-trip exato quando nada muda, então
a preservação do instante exato com segundos continua valendo).
Provado: SP 09:30→`12:30:00.000Z`; Tokyo 00:30→`2026-01-02T15:30:00.000Z`;
edição sem mudar o horário em SP mostra 09:30 e mantém
`2026-01-02T12:30:45.000Z`. Sem JavaScript, volta o comportamento UTC.

### Bloqueio e singlet

- Bloqueio: `POST /api/friends/blocks` (fetch in-page) → 201; cascata no
  banco (friendship/shares zerados, block=1); perfil antigo → 403 "Este
  perfil não está disponível." nos dois sentidos (SSR+API) sem vazamento;
  convite bloqueado → 403; unblock pelo form SSR real → 303; depois, URL
  antiga → 404 (amizade **não** é restaurada) e reconvite → 201. Criar
  bloqueio não tem UI nem no TS (só API) — mesma ausência dos dois lados.
- Singlet: registro pelo form SSR com o radio singlet → 303 e
  `account_type=singlet` no banco; amizade A↔C aceita; perfil do singlet
  para A = 200 só com o nome (`sharedMembers=[]`, sem seção de membros);
  singlet como viewer vê o share de A (200 com m1); settings exibe
  "Singlet"; `POST /api/members` como singlet → 201, porque os gates TS
  `requireSystemAuth`/`requireSystemAccount` são definidos e **não usados**
  em lugar nenhum (medido por busca em `app/`+`lib/`) — paridade mantida,
  nenhum gate inventado.

### Gates da rodada 2

| Comando | Resultado |
|---|---|
| `node docs/rust/scripts/front-gaps-browser.cjs` (banco fresco) | `TOTAL: 17/17 PASS`, exit 0 |
| `node docs/rust/scripts/front-friend-browser.cjs` (banco fresco, regressão) | `TOTAL: 16/16 PASS`, exit 0 |
| `cargo test --locked -p solara-server -p solara-ui` | server `125 passed`, ui `46+3 passed`, 0 falhas |
| `node --test rust/scripts/front-history-tz.test.cjs rust/scripts/front-draft.test.cjs rust/scripts/import-upload.test.cjs` | `8 pass, 0 fail` |
| `cargo clippy --locked -p solara-server -p solara-ui --all-targets -- -D warnings` | exit 0 |
| `cargo fmt --all -- --check` | exit 0 (após `cargo fmt` só no assert novo) |

## Rodada 3 (2026-12-11) — revisão defensiva do draft, rótulo "desde", en/es

`front-gaps-browser.cjs` ampliada: **24/24 PASS** (banco fresco). Regressão
`front-friend-browser.cjs` em outro banco fresco: **16/16 PASS**.

### Vazamento entre contas na mesma aba — encontrado, corrigido

Antes da correção a chave era só `solara.front-draft:<path>`, sem vínculo
com a conta. Como `sessionStorage` sobrevive a logout/login na mesma aba,
o cenário A (draft offline) → logout → B (mesma aba) restaurava nota e
membros de A no editor de B:

```
FAIL vazamento: LEAK: B editor restored A note: "VAZAMENTO-A-31337 nota privada"
FAIL vazamento back: storage=[["solara.front-draft:/pt-BR/front","{\"memberIds\":[\"69838501…\"],…\"note\":\"VAZAMENTO-A-31337…\"}"]]
```

Correção (servidor SSR + script): o form renderiza o hidden `draft_scope`
(system id do dono da sessão — identificador público, aparece em URLs de
amigo, não é credencial); a chave vira
`solara.front-draft:<path>:<scope>`; sem escopo o script não persiste nem
restaura (fail-closed); ao carregar, apaga chaves do mesmo path de outras
contas e a legada sem escopo. Provado: B na mesma aba vê só o próprio
editor (membro B presente, nota vazia), storage sem marcador nem id de A,
e 2× back-navigation sem ressurreição. Helpers puros
(`draftStorageKey`/`keysToClean`) cobertos em
`rust/scripts/front-draft.test.cjs` e **incluídos no job existente**
`.github/workflows/rust.yml` (passo único de node tests, junto de
`import-upload`/`front-history-tz`).

### Rótulo "desde" e labels do histórico em hora local

Os instantes renderizados ganharam `data-utc-instant` (+ `data-instant-format`)
e o `front-history-tz.js` os formata via `Intl` no fuso/locale do navegador
(texto do servidor segue como fallback sem JS). Provado em contexto
`America/Sao_Paulo`: página de frente mostra o "desde" local do `startedAt`
da API; lista do histórico mostra 09:30 para a entrada semeada em 12:30Z.

### Conflito 409 em en/es no navegador

Duas abas em `/en/front` e `/es/front`: save vencedor 303, save obsoleto
409 com as cópias "Your draft is still here…"/"Tu borrador sigue aquí…",
rascunho preservado e servidor intacto (antes só unitários de render).

### Gates da rodada 3

| Comando | Resultado |
|---|---|
| `node docs/rust/scripts/front-gaps-browser.cjs` (banco fresco) | `TOTAL: 24/24 PASS`, exit 0 |
| `node docs/rust/scripts/front-friend-browser.cjs` (banco fresco) | `TOTAL: 16/16 PASS`, exit 0 |
| `cargo test --locked -p solara-server -p solara-ui` | server `125 passed`, ui `46+3 passed` |
| `node --test` (import-upload + tz + draft) | `11 pass, 0 fail` |
| `cargo clippy -p solara-server -p solara-ui -D warnings` / `cargo fmt --check` | exit 0 / exit 0 |

## O que esta evidência ainda NÃO fecha (PARITY segue Pendente nesses itens)

- Frente: sem JavaScript, labels em UTC e rascunho perdido no reload
  (degradação SSR documentada nos dois scripts). Com JS, os cenários da
  célula estão demonstrados em navegador.
- Amizades: os cenários da célula estão demonstrados em navegador; o
  integral segue Pendente até revisão consolidada das demais superfícies.
  Convite/aceite/share foram via API nas duas matrizes (a revogação e o
  unblock, por form SSR real).
- Demais fluxos em en/es em navegador (o conflito de frente está provado;
  o resto segue com unitários de renderização).

## Higiene

- Banco e servidor usados foram exclusivamente locais/descartáveis
  (127.0.0.1:55439 / 127.0.0.1:39182); ambos encerrados ao fim
  (`PORTS_39182_55439_DOWN` confirmado). O servidor pré-existente da porta
  39180 não foi tocado (health 200 antes e depois).
- Screenshots fora do repositório (`%TEMP%\solara-frontfriend-shots\01…04`, rodada 2: `101…104`).
- Nenhum dado privado: contas `@example.test` aleatórias, membros sintéticos.
