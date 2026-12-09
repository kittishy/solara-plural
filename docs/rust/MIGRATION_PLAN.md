# MIGRATION_PLAN.md — Fases e fatias da migração para Rust

Sequência executável. Esforço é estimativa de planejamento (XS <1h, S meio dia,
M 1–3 dias, L ≥1 semana), não medição. Cada fatia fecha com a definição de
pronto: contrato golden TS×Rust, `cargo fmt --check && cargo clippy -D warnings
&& cargo test` verdes, evidência em navegador+banco descartável, coluna de
evidência da `PARITY.md` preenchida e commit convencional em inglês.

## Execução em sessões: tokens, janela de limite e retomada

O plano foi desenhado para sobreviver a pausas (limite de janela, ex.: 5h do
Codex) e a trocas de modelo sem perda de contexto — protocolo completo em
`EXECUTION.md`, estado vivo em `HANDOFF.md`. Regras que valem para todas as fases:

- **Unidade de sessão ≤ fatia**: cada sessão executa no máximo uma fatia pequena
  ou metade de uma grande, sempre com folga na janela — nunca uma unidade que
  só fecha "se der tempo". Fatias marcadas como L (F3, F6, F9) são fatiadas em
  unidades menores **antes** de começar, registradas no `HANDOFF.md`.
- **Checkpoint obrigatório** ao pausar: commit (pode ser `wip:`) + `HANDOFF.md`
  com último comando/resultado e próximo passo exato. Estado quebrado só é
  aceitável declarado no handoff, nunca implícito.
- **Retomada barata**: ler `HANDOFF.md` + brief da fatia, rodar `git status`/`log -3`
  e o teste-checagem do checkpoint, e seguir do passo exato — sem reauditar o repo.
- **Modelo certo por unidade**: janela escassa ou modelo de alto consumo →
  unidades mecânicas com brief pronto (F0, CRUDs seguindo o padrão de `notes`,
  contratos via scripts de `docs/rust/scripts/`); janela cheia → F1/F3/F10.
  Troca de modelo **somente em checkpoint**; limite caindo no meio impõe a
  reconciliação do `EXECUTION.md` §4 antes de qualquer código novo.
- **Economia de contexto**: briefs e inventários gerados (não releitura de
  handlers); verificação pelo menor comando (`cargo test -p <crate>` da fatia).

## F0 — Fundação (pré-requisito de tudo)

- Aprovação do `ADR-0001-rust-target.md` e registro em `docs/DECISIONS.md`.
- Committar `docs/rust/` + `rust/` (sem `target/`) na branch `solara/rust-web`.
- Workspace único em `rust/Cargo.toml`, `rust/rust-toolchain.toml` pinado,
  CI Rust (fmt/clippy/test) em `.github/workflows/rust.yml`.
- Postgres descartável versionado (compose) + seeds sintéticas; testes
  `#[ignore]` de `auth`/`store` rodando contra ele no CI.
- Reaplicar o journal PostgreSQL ativo e o SQL histórico de hardening em banco descartável. O incidente do journal Turso arquivado não exige alterar migrações de produção.
- **Saída:** CI verde; `cargo test --workspace` passa em ambiente limpo.
- **Rollback:** nada em produção tocado ainda.

## F1 — Auth e conta

Rotas: register, password-reset request/confirm, account profile/type/deletion,
logout já existente; cleanup de sessões expiradas no cron; limites por endpoint.
Depende de: `AUTH_PLAN.md` aprovado. Saída: fluxo completo de conta em banco
descartável com senhas bcrypt antigas (login de usuário pré-corte).

## F2 — Membros e campos customizados

Rotas: members CRUD, custom-fields CRUD; telas `/members`, `/members/new`,
`/members/[id]`, `/members/[id]/edit`, `/settings/custom-fields`.
Depende de: F1. Saída: busca sem acentos e exclusão de registros já arquivados da lista ativa validadas (≥500 membros nos testes).

## F3 — Frente completa

Store+HTTP sobre o `normalize` já existente: conflito entre dois clientes/abas
a partir da mesma leitura, rascunho preservado no perdedor, edição retroativa
com fuso local. Depende de: F2. É a fatia de maior risco de concorrência — teste dedicado.

## F4 — Amizades e compartilhamento

Rotas: friends, requests, blocks, sharing (níveis por membro e por amigo),
perfil de singlet. Depende de: F1. Saída: revogação barra acesso por URL antiga.

## F5 — Notas na UI e Início

Ligar as telas que já existem (`render_login_page`, `render_editor_page`,
listas editáveis) aos handlers: editor, fixar/desafixar, prévia oculta; home `/`.
Depende de: F1–F3. Saída: cenários de pin da `PARITY.md` (fixar A, B substitui,
aba antiga não remove B) demonstrados no navegador.

## F6 — Notificações, SSE e push

Rotas: notifications, read-all, stream, sse-token, tokens/native-tokens;
gate de SSE atual (`lib/notifications/sse-gate.ts`) portado com a mesma política.
Depende de: F1, F4 (notificações de amizade). Saída: push com aba fechada e
contador após reconexão, sem vazar entre contas.

## F7 — Integrações e portabilidade

Export/import (round-trip com IDs, privacidade, campos desconhecidos),
PluralKit indisponível/token inválido/repetição idempotente, member-sync.
Depende de: F2, F3, F5.

## F8 — Administração e cron

Rotas/páginas `/admin*` (users, announcements, settings, metrics, audit,
reset-password), maintenance mode, cron idempotente com lotes limitados.
Depende de: F1–F6. Saída: sessão comum **não** acessa `/admin` (allowlist provada por teste).

## F9 — Shell, PWA e design

Middleware de idioma (/chat legado), service worker/manifesto, instalação e
atualização a partir do SW anterior, temas, i18n único pt-BR/en/es (substituir
`Labels`+`FormLabels` duplicados), tradução do `PROJECT_STYLE_GUIDE.md`,
acessibilidade (teclado/leitor de tela/fonte ampliada) e budgets de performance
da `PARITY.md` com alvos numéricos aprovados. Depende de: F5.

## F10 — Aceitação integral e corte

Executar a matriz inteira da `PARITY.md` (0/10 hoje) com banco sintético:
dois bancos, relógio/IDs congelados onde aplicável, ensaio de rollback
(candidato grava → versão anterior lê/escreve no mesmo banco), verificação de
custo zero na conta destino. **Corte só com aprovação explícita da usuária**,
incluindo comunicação do novo login. Rollback do corte = religar o Next
(contrato de dados compatível por desenho das F0–F9).

## Ordem e dependências (resumo)

F0 → F1 → F2 → F3 → F4 → F5 → F6 → F7 → F8 → F9 → F10.
F4 pode adiantar com F2; F7/F8 só depois das fatias de dados que tocam.
Nunca duas fatias com escrita em produção ao mesmo tempo.
