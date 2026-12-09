# Retomada da reescrita Rust

Branch `solara/rust-web`. Referência funcional e visual `022bbe6`, árvore Git idêntica a `9a8af63`. Leia este arquivo e a fase correspondente em MIGRATION_PLAN.md antes de editar.

## Checkpoint de fundação · 9 de dezembro de 2026

- Autorizada a implementação full-stack em Rust. Produção depende de autorização futura. A branch desabilita deploys Git da Vercel.
- O plano atualizado está aqui, em docs/rust. O UPDATE_PLAN.md do checkout Next descreve outro trabalho.
- Cinco crates: domain, auth, store, ui, server. O Cargo.lock na raiz do workspace é a resolução canônica.
- CI e testes completos em validação. Os protótipos de sessões opacas, notas e SSR ainda não certificam paridade.
- F1 em andamento: cadastro, troca de tipo de conta e perfil (GET/PUT `/api/account/profile`, body limit 2 MiB) implementados e ligados ao servidor; listagem de membros (GET) e notas também ligadas. Envelope JSON compartilhado em `rust/server/src/api.rs`.
- Verificação local de 2026-12-09 (toolchain GNU/MSYS2): `cargo fmt --check`, `cargo clippy --workspace -- -D warnings`, suíte do workspace (31 testes) e testes Postgres `--ignored` contra instância descartável local — **todos verdes**. Registro completo exigido por fatia na `PARITY.md`.
- Preservar a aparência e o comportamento da referência, inclusive sessões existentes, ou registrar discrepância para decisão antes do corte. A referência não possui o fluxo de arquivar/reativar do PR revertido.
- Usar somente PostgreSQL descartável. Nunca importar ambientes de produção. O journal ativo está em drizzle/migrations/meta; a entrada manual de hardening é testada separadamente.
- F1 concluída em 2026-12-09: cadastro, login/logout, tipo de conta, perfil, reset de senha (request+confirm, SMTP real via `lettre` com as envs `SMTP_*` do TS), exclusão com janela de 72h (agendar/cancelar) e limpeza de sessões no crate `auth` — cada endpoint com teste Postgres descartável verde; commits `f6ea488`, `de2de2c`, `24e4325`.
- F2 parcial: `POST /api/members` criado com caps/tags/avatar do TS, valores de campos customizados (save/delete por campo, select validado) e testes de domínio+Postgres verdes.
- Próximo passo (F2): `GET|PUT|DELETE /api/members/{id}` seguindo o mesmo padrão (leitura com `customFieldValues`, edição com caps, exclusão verificando frente). Não interpretar partes implementadas como fases aprovadas.
- 2026-12-09 (Muse Spark, retomada pós-limite do Astra/Codex): perfil de conta integrado ao `api.rs` compartilhado, defeitos do porte corrigidos (fixture sem `suspended_at`, expectativa 401), suíte + Postgres verdes; verificado localmente, CI da branch é a prova em ambiente limpo.
