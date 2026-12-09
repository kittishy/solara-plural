# Retomada da reescrita Rust

Branch `solara/rust-web`. Referência funcional e visual `022bbe6`, árvore Git idêntica a `9a8af63`. Leia este arquivo e a fase correspondente em MIGRATION_PLAN.md antes de editar.

## Checkpoint de fundação · 9 de dezembro de 2026

- Autorizada a implementação full-stack em Rust. Produção depende de autorização futura. A branch desabilita deploys Git da Vercel.
- O plano atualizado está aqui, em docs/rust. O UPDATE_PLAN.md do checkout Next descreve outro trabalho.
- Cinco crates: domain, auth, store, ui, server. O Cargo.lock na raiz do workspace é a resolução canônica.
- CI e testes completos em validação. Os protótipos de sessões opacas, notas e SSR ainda não certificam paridade.
- F1 em andamento: cadastro com as regras do handler TypeScript. Portes isolados também em andamento para listagem de membros e páginas de notas.
- Preservar a aparência e o comportamento da referência, inclusive sessões existentes, ou registrar discrepância para decisão antes do corte. A referência não possui o fluxo de arquivar/reativar do PR revertido.
- Usar somente PostgreSQL descartável. Nunca importar ambientes de produção. O journal ativo está em drizzle/migrations/meta; a entrada manual de hardening é testada separadamente.
- Próximo passo: executar a suíte de workspace e o teste de Postgres isolado e registrar resultados. Não interpretar partes implementadas como fases aprovadas.
