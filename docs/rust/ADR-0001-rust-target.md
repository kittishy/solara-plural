# ADR-0001 — Arquitetura alvo da migração para Rust

**Status:** alvo full-stack autorizado para implementação na branch em 2026-12-09. Estratégia de sessão, hospedagem e corte dependem de paridade demonstrada.

## Contexto

O app atual é Next.js 15 (App Router) + Auth.js (JWT) + Drizzle/Postgres,
184 arquivos TS/TSX, 43 rotas de API, 34 páginas, 30 tabelas (`AUDIT.md` §2).
Já existe fundação Rust não-publicada: Axum + sqlx + Leptos 0.8 SSR
(auth por sessão opaca, notas ponta a ponta, preview de UI).

## Decisão proposta

1. **Alvo full-stack em Rust**: Axum (API + SSR), Leptos SSR (UI), sqlx/Postgres
   sobre o **mesmo banco e o mesmo schema** da aplicação atual.
2. **Troca faseada (strangler)**, fatia vertical por vez (`MIGRATION_PLAN.md`):
   Next e Rust coexistem no mesmo banco; cada fatia migra rotas+páginas juntas
   e só avança com evidência na `PARITY.md`.
3. **Auth por sessão opaca** (cookie `__Host-solara_session`, digest SHA-256 no
   banco, 30 dias) substituindo o JWT do Auth.js — implica **novo login de todos
   os usuários no corte** (detalhes e pendências em `AUTH_PLAN.md`).
4. **Contratos preservados**: envelope `{success,data|error}`, mesmos caminhos
   de API e mesmas regras de negócio das rotas atuais (`API_CONTRACT.md`).

## Alternativas consideradas

- **Só backend Rust, frontend React/Next mantido**: rejeitada na proposta porque
  as páginas atuais dependem de Server Components/Actions acopladas ao Drizzle;
  manter o Next como casca exigiria reescrever a camada de dados de qualquer
  forma e manter dois runtimes para sempre. Se a usuária preferir esta opção,
  este ADR muda — é a decisão mais importante do pacote.
- **Big bang** (trocar tudo de uma vez): rejeitado por risco e irreversibilidade;
  a `PARITY.md` já foi desenhada para aceitação fatia a fatia.
- **Manter Auth.js como frontdoor**: rejeitado porque o Rust precisaria validar
  JWT do NextAuth e as sessões continuariam presas ao runtime antigo.

## Consequências

- O design system (`docs/PROJECT_STYLE_GUIDE.md`) precisa de tradução planejada
  para o CSS do Rust (`MIGRATION_PLAN.md` F9) — não é port automático.
- Hospedagem nova para processo long-lived (Axum + SSE + cron): decisão de
  hosting e custo zero em aberto (`PARITY.md`, seção de custo).
- Até o corte, o schema tem dois leitores/escritores: regras em `DATA_COMPAT.md`.
