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

## O que esta evidência NÃO fecha (PARITY segue Pendente nesses itens)

- Frente: erro de rede no meio do save e edição retroativa em fuso local em
  navegador (a matriz cobre o CAS de duas abas e o end-front obsoleto).
- Amizades: bloqueio e perfil de singlet em navegador; convite pela UI SSR
  (o convite/aceite/share da matriz foram via API, a revogação foi pelo form
  SSR real).
- Locales en/es para o conflito em navegador (cobertos hoje só por unitários
  de renderização).

## Higiene

- Banco e servidor usados foram exclusivamente locais/descartáveis
  (127.0.0.1:55439 / 127.0.0.1:39182); ambos encerrados ao fim
  (`PORTS_39182_55439_DOWN` confirmado). O servidor pré-existente da porta
  39180 não foi tocado (health 200 antes e depois).
- Screenshots fora do repositório (`%TEMP%\solara-frontfriend-shots\01…04`).
- Nenhum dado privado: contas `@example.test` aleatórias, membros sintéticos.
