# AUDIT.md — Auditoria do planejamento Rust (2026-12-08)

> **Veredito: NÃO está pronto para executar a troca.** O que existe é uma fundação
> de boa qualidade (auth + notas) e um plano de aceitação honesto (`PARITY.md`),
> não uma migração pronta. Esta auditoria foi feita por leitura integral do
> código + comandos executados, sem subagentes.
>
> Referência: `master` @ `9a8af63` (conteúdo idêntico a `022bbe6` — medido com
> `git diff 022bbe6..master`, vazio). Trabalho Rust auditado no worktree
> `solara/rust-web` @ `022bbe6`, **não commitado**.

## 1. Estado do trabalho

| Item | Medido |
|---|---|
| Commits do Rust | **0** — tudo untracked neste worktree (`docs/rust/`, `rust/`), `.gitignore` +2 linhas |
| Outros worktrees/master | limpos, exceto `docs/UPDATE_PLAN.md` untracked na master |
| Decisão registrada | **Nenhuma** — "rust" não aparece em `DECISIONS.md`, `ARCHITECTURE.md`, `ROADMAP.md`, `KNOWN_ISSUES.md` (só falsos positivos de "trust") |
| `mobile-app/` | **Não existe** em nenhum checkout — a superfície APK é a web/PWA via WebView |

## 2. Escopo real vs. implementado

App atual (medido): 184 arquivos TS/TSX, ~22.928 linhas, **43 rotas de API,
34 páginas**, **30 tabelas** em `lib/db/schema.ts`.

Rust hoje (~1.300 linhas, 5 crates sem workspace):

| Crate | Implementa | Não implementa |
|---|---|---|
| `auth` | login/logout com bcrypt, sessão opaca (digest SHA-256), rate-limit na tabela existente | cadastro, reset de senha, troca de e-mail/tipo, exclusão de conta |
| `domain` | normalização de notas e de frente (CAST/timestamp), busca sem acentos | persistência de frente, conflito concorrente |
| `store` | CRUD de notas + pin atômico, escopo por `system_id` | membros, frente, amigos, notificações, admin, integrações (25 das 30 tabelas intocadas) |
| `server` | 7 endpoints: `POST /api/auth/login|logout`, `GET/POST /api/notes`, `GET /api/notes/pinned`, `GET/PUT/DELETE /api/notes/{id}` + `/health` | as outras ~36 APIs; preview `/{locale}/notes` serve **fixture sintética** em loopback `127.0.0.1:39180` |
| `ui` | SSR Leptos: lista/detalhe de notas; funções de login/editor **existem mas não são chamadas pelo servidor** (verificado por grep — só `render_notes_page`/`render_note_page` do preview) | qualquer outra página; design system (CSS é standalone mínimo, não o `PROJECT_STYLE_GUIDE.md`) |

`PARITY.md`: inventário confere com o app (43/34/34 medidos = inventário),
mas as **10 linhas da matriz de aceitação estão todas "Pendente"** e o próprio
documento afirma que presença de rota/teste na referência não certifica
paridade em Rust.

## 3. Qualidade do código que existe

Boa para protótipo, sem achados bloqueantes de segurança no escopo implementado:

- SQL 100% parametrizado em todos os crates; ownership sempre via `system_id`
  derivado da sessão, nunca do corpo da requisição.
- bcrypt com hash dummy para e-mail inexistente (mitiga timing de enumeração);
  sessão de 32 bytes com apenas o digest no banco; cookie `__Host-`, HttpOnly,
  Secure, SameSite=Lax; `rust_sessions.sql` com RLS + `REVOKE` de `anon`/`authenticated`.
- Sem `todo!`/`unimplemented!`; `unwrap()` só em testes.
- `domain` espelha semântica JS (trim, contagem UTF-16, ordem de validação)
  com testes de paridade dedicados.

## 4. Testes e build — executados nesta auditoria

| Comando | Resultado |
|---|---|
| `cargo test --manifest-path rust/domain/Cargo.toml` | **5 passed** (4 paridade + 1 busca) |
| `cargo test --manifest-path rust/auth/Cargo.toml` | **2 passed**, 1 Postgres `ignored` (exige `SOLARA_AUTH_TEST_DB`) |
| `cargo test --manifest-path rust/ui/Cargo.toml` | **3 passed** |
| `cargo check --manifest-path rust/server/Cargo.toml --all-targets` (toolchain default GNU) | **FALHA**: `dlltool.exe` não encontrado (`chrono`, `windows-sys`, `parking_lot_core`) |
| `cargo +stable-x86_64-pc-windows-msvc check …/server` | **FALHA**: Visual Studio Build Tools (C++) não instalado |
| `store` | idem — o teste Postgres dele está `ignored` e o crate não compila neste ambiente |

Ou seja: `server` e `store` **não têm build reproduzível nesta máquina hoje**
(os artefatos em `target/` são de outro ambiente/sessão), não há
`rust-toolchain.toml`, e o CI (`.github/workflows/ci.yml`) só tem job Node —
**nenhum job Rust**.

## 5. Deploy e hospedagem

- `vercel.json` atual: framework Next.js + cron diário. Não há Dockerfile,
  compose ou workspace; são 5 manifestos/locks independentes.
- O servidor Axum é long-lived com SSE no horizonte — o modelo serverless
  atual não o hospeda sem decisão nova de hosting.
- A seção "condição de custo zero" da `PARITY.md` está explicitamente
  **não verificada** (conta/plano não conferidos).

## 6. Decisões de corte ainda abertas (marcadas no próprio material)

1. Sessões Auth.js (JWT) **não sobrevivem** ao corte — novo cookie exige novo
   login de todos; aprovação da usuária pendente (`rust/auth/README.md`).
2. Rate-limit por IP: peer local não serve atrás de proxy; fonte confiável
   da plataforma é decisão de hosting pendente.
3. Limpeza de sessões expiradas: "o job ainda precisa incorporar essa operação".
4. Forms mutáveis (login/editor da UI) precisam de proteção CSRF equivalente.
5. Ensaio de rollback da `PARITY.md` (§"Como obter evidência", passo 4) não executado.

## 7. Checklist mínimo antes de executar a troca

- [ ] Committar `docs/rust/` + `rust/` (sem `target/`) e registrar a decisão em `docs/DECISIONS.md`.
- [ ] `rust-toolchain.toml` + workspace único + job Rust no CI; build limpo reproduzível.
- [ ] Completar as fatias faltantes: members, front (store+HTTP+conflito), friends/sharing,
      notificações/push/SSE, admin, cron, import/export, PluralKit, cadastro/reset,
      middleware de idioma, PWA/service worker, telas de login/editor ligadas.
- [ ] Decidir hosting (Axum + SSE + cron) e verificar custo zero na conta destino.
- [ ] Executar a matriz da `PARITY.md` (hoje 0/10): 2 bancos sintéticos, evidência
      por fluxo, ensaio de rollback com a versão anterior no mesmo banco.
- [ ] Aprovação explícita do corte com novo login para todos os usuários.

## 8. Resumo

O planejamento está bem feito **como plano de verificação**, e o código
existente é uma fundação sólida — mas cobre ~7 dos 43 endpoints, ~5 das 30
tabelas e nenhuma página real ligada ao servidor. Tratar isso como "pronto
para trocar" substituiria um sistema funcionando por um preview.

## 9. Melhorias recomendadas ao planejamento

Manter como está: o formato da matriz da `PARITY.md`, o estado honesto
"Pendente" em tudo, o ensaio de rollback e a seção de custo zero. O que falta
é transformar o plano de *verificação* num plano de *execução*. Por prioridade:

### P0 — antes de escrever mais código

1. **ADR da arquitetura alvo.** Hoje o destino final está ambíguo: a `PARITY.md`
   fala em paridade de web/PWA, o `server` tem um preview Leptos SSR, mas nada
   fecha se a troca é (a) só o backend com o frontend React atual consumindo a
   API Rust, (b) rewrite completo em Leptos, ou (c) híbrido. Essa decisão muda
   todo o restante — registrá-la em `docs/DECISIONS.md` (formato D0xx já usado).
2. **Contrato de API congelado.** O inventário de rotas existe; falta o contrato
   campo a campo de cada uma das 43 rotas (request/response, códigos, formato
   `{success,data|error}`, headers, formato SSE/push), extraído dos handlers TS
   atuais, virando testes golden nos dois lados. Sem contrato, "paridade" vira interpretação.
3. **Plano de migração faseado (strangler).** A `PARITY.md` é a matriz final,
   não a sequência. Falta: ordem das fatias verticais, como Next e Rust coexistem
   no mesmo banco durante a transição (o cookie distinto já está previsto — bom),
   feature flag por rota para voltar atrás sem rollback total, e critério de
   entrada/saída por fase.
4. **Dono do schema + compatibilidade de dados.** O journal do Drizzle está
   quebrado (`ISSUE-013` no `UPDATE_PLAN.md`); o plano precisa dizer quem é o
   dono do schema na nova stack e como as 30 tabelas coexistem (tipos como
   `is_private int`, timestamps naive UTC vs `timestamptz`, FK de pin) enquanto
   os dois lados escrevem.
5. **Reprodutibilidade:** committar o pacote, `rust-toolchain.toml`, workspace
   único (hoje 5 manifestos/locks, edições misturadas 2021/2024, sem MSRV) e
   job Rust no CI com `fmt + clippy -D warnings + test`.

### P1 — documentos e peças a criar

6. **`docs/rust/README.md` como índice único** ligando `PARITY.md`, este
   `AUDIT.md` e os novos documentos; ninguém precisa caçar arquivos soltos.
7. **Evidência como coluna na matriz:** linha só sai de "Pendente" com link
   para commit + comando + saída (a `PARITY.md` já exige salvar isso — virar
   campo auditável na tabela, não só instrução no texto).
8. **Ambientes descartáveis versionados:** compose com Postgres, seeds
   sintéticos no repo e os testes Postgres (`ignored` hoje) rodando no CI.
   Sem isso, metade da matriz nunca será executável por quem chegar depois.
9. **ADR de auth consolidando** o que hoje está espalhado no README do crate:
   novo login no corte, expiração fixa vs deslizante, revogação, CSRF em forms,
   IP confiável por hosting, limpeza de sessões expiradas no cron.
10. **Segurança e operação no plano:** threat model curto (sessão, IDOR via
    `system_id`, export/import, tokens de push criptografados), rate-limit por
    endpoint (hoje só login), especificação de headers/CSP, logs sem segredos,
    `/health` virar readiness real, `cargo audit` no CI.
11. **Frontend/PWA:** decisão de UI tomada (item 1), plano de tradução do design
    system (`PROJECT_STYLE_GUIDE.md` → CSS do Rust), i18n único — hoje duplicado
    em `Labels` (`ui/src/lib.rs:32`) e `FormLabels` (`ui/src/forms.rs:37`) —
    service worker/manifesto, budgets numéricos de performance (a `PARITY.md`
    pede medir, falta o alvo) e Playwright contra o binário Rust.

### P2 — robustez do processo

12. **Inventário gerado por script** a partir do App Router (falha se divergir
    da `PARITY.md`), em vez de lista manual que envelhece em silêncio.
13. **Definição de pronto por fatia** (compila limpo, contrato, evidência em
    navegador+banco, doc atualizada) + rollback intermediário por rota, backup
    com restore testado antes de qualquer escrita nova em produção.
14. **Backlog ordenado com esforço por fatia** (no espírito do `UPDATE_PLAN.md`)
    ligado às linhas da matriz — é o que transforma a matriz de aceitação em
    plano executável semana a semana.

## 10. Ajustes aplicados ao planejamento (2026-12-08)

Aplicados no worktree `solara/rust-web`, ainda **não commitados**:

- `docs/rust/README.md` — índice único + regras de execução para o modelo executor.
- `docs/rust/ADR-0001-rust-target.md` — arquitetura alvo como **proposta** (aprovação pendente).
- `docs/rust/MIGRATION_PLAN.md` — fases F0–F10 com dependências, saída e rollback por fatia.
- `docs/rust/API_CONTRACT.md` — inventário mecânico das 43 rotas + template de contrato por fatia.
- `docs/rust/DATA_COMPAT.md` — as 30 tabelas, posse do schema e escrita simultânea.
- `docs/rust/AUTH_PLAN.md` — decisões de auth consolidadas com checklist pendente.
- `PARITY.md` — coluna **Evidência** adicionada à matriz (10/10 linhas).
- `rust/Cargo.toml` — workspace único (validado por `cargo metadata`: 5 membros).
- `rust/rust-toolchain.toml` — canal 1.94.1 pinado (versão medida nesta máquina).
- `.github/workflows/rust.yml` — CI Rust: fmt, clippy `-D warnings`, testes e
  testes Postgres opt-in contra Postgres efêmero.

Não resolvidos por desenho (dependem de decisão/proprietário, não de documento):
aprovação do ADR-0001; checklist do `AUTH_PLAN.md`; reconciliação do journal
Drizzle (`ISSUE-013`); hosting/custo zero; committar o pacote. Build limpo do
workspace **não** foi comprovado nesta máquina (faltam compilador C/`dlltool`/
VS Build Tools — ver §4); a prova cabe ao CI da F0 em ambiente limpo.

**Ajuste tokens/limites (2026-12-08, pedido da usuária):** criados
`EXECUTION.md` (economia de tokens, unidade de sessão, checkpoint, pausa por
limite de janela e retomada entre modelos) e `HANDOFF.md` (estado vivo que o
executor lê ao retomar, em qualquer modelo); `MIGRATION_PLAN.md` ganhou a seção
de execução em sessões (fatias L fatiadas em unidades antes de começar, troca
de modelo só em checkpoint); `README.md` passou a mandar retomar pelo
`HANDOFF.md`. Os scripts de extração do inventário foram salvos em
`docs/rust/scripts/` para regenerar sem releitura cara.
