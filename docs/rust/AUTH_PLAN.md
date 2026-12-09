# AUTH_PLAN.md — Sessão e autenticação na migração (consolidado 2026-12-08)

Consolida `rust/auth/README.md` + pendências marcadas no material. O código
atual já implementa: login com bcrypt existente, sessão opaca de 32 bytes com
digest SHA-256, cookie `__Host-solara_session` (HttpOnly, Secure, SameSite=Lax,
30 dias fixos), revogação no logout, bloqueio de conta suspensa nas duas
verificações, rate-limit persistente (30/IP e 10/e-mail por 15 min) reaproveitando
a tabela `rate_limits` atual, e `rust_sessions` com RLS + revoke de papéis públicos.

## Decisões pendentes (marcar antes da F1 do `MIGRATION_PLAN.md`)

- [ ] **Novo login no corte**: sessões Auth.js (JWT) **não** migram; todos
      fazem login de novo. Inclui texto de comunicação aos usuários.
- [ ] Expiração **fixa** (30 dias, atual) vs **deslizante** (o JWT do Auth.js renova com o uso).
- [ ] Fonte confiável de IP atrás de proxy no hosting escolhido (hoje o peer do
      servidor local); sem ela, limite por IP perde precisão.
- [ ] Limpeza de sessões expiradas: incorporar ao cron existente (índice por `expires_at` já existe).
- [ ] Proteção CSRF para forms HTML mutáveis da UI Rust (login/editor) — rotas JSON já mitigam por content-type.
- [ ] Rate-limit para register, password-reset e demais endpoints sensíveis (hoje só login).
- [ ] Allowlist de admin: paridade com `lib/auth/__tests__/admin-allowlist.test.ts` provada por teste.
- [ ] E-mail de recuperação em preview/teste: caixa local, nunca real (exigência da `PARITY.md`).
- [ ] Cadastro, alteração de tipo de conta e exclusão: continuam na matriz por desenhar (F1).

## Invariantes (não negociáveis em nenhuma fatia)

- `system_id` para qualquer leitura/escrita vem **da sessão validada**, nunca do corpo.
- Senhas e cookies nunca em log; erros genéricos ao cliente (`401`/`503` atuais).
- Login de e-mail inexistente custa o mesmo bcrypt (anti-enumeração) — manter.
- Sessão revogada/expirada/suspensa falha fechado, sem fallback para cookie antigo do Auth.js.
