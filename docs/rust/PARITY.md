# Paridade da web e da PWA

Referência: commit `022bbe6`. O inventário abaixo identifica superfícies do produto Next.js. A presença de uma rota ou de um teste na referência não certifica o comportamento equivalente em Rust. Em cada linha, a aceitação exige evidência do binário Rust, do navegador e do banco isolado quando aplicável.

## Matriz de aceitação

| Fluxo | Cenários a demonstrar com dados sintéticos | Estado de paridade integral | Evidência (commit + comando + saída) |
|---|---|---|
| Sessão e conta | Cadastro e login com credenciais antigas, expiração, logout, e-mail de recuperação para caixa local, token vencido ou usado, alteração de tipo e exclusão. Registrar se sessões pré-corte sobrevivem. | Pendente | — |
| Início e membros | Nome longo, sem avatar, 500 membros, busca sem acentos, filtro de registros arquivados, campos personalizados, abrir perfil e voltar ao filtro/posição. | Pendente | — |
| Frente | Duas sessões leem o mesmo estado. A primeira muda membros e papéis; a segunda recebe conflito e mantém o rascunho. Repetir em duas abas, após erro de rede e com edição retroativa em fuso local. | Pendente | — |
| Notas | Criar privada, editar audiência, fixar A, substituir por B, desafixar A em aba antiga sem remover B, excluir B e abrir Início. Segunda conta não lê nem altera a nota. Prévia oculta no aparelho volta a recolher em segundo plano. | Pendente | — |
| Amizades e compartilhamento | Convite, aceitação, revogação, níveis por membro e por amigo, bloqueio, perfil de singlet, acesso por URL antiga após revogação. | Pendente | — |
| Integração e portabilidade | Exportar uma base sintética antiga e importar em banco limpo. Comparar IDs, vínculos, privacidade, horários, campos desconhecidos e formatos suportados. Simular PluralKit indisponível, token inválido e repetição de requisição. | Pendente | — |
| Notificações | Permissão por aparelho, assinatura repetida, revogação, push com aba aberta/fechada, contador e leitura após reconexão. SSE somente nas condições do cliente atual. | Pendente | — |
| Administração | Sessão comum e administrativa, manutenção e retorno, auditoria, usuários e anúncios. Cron autorizado, repetição segura e lotes limitados. | Pendente | — |
| PWA e navegação | Instalação, atualização partindo do service worker anterior, voltar do detalhe, links localizados, atalho legado /chat, logout e troca de conta offline. Cache exclui respostas privadas. | Pendente | — |
| Interface | pt-BR, en e es, temas e personalizações, teclado e leitor de tela, fonte ampliada, viewport estreito e desktop. Medir tempo até primeira ação em rede lenta e bytes HTML/CSS/JS/WASM com cache frio e quente. | Pendente | — |

> **Divergência deliberada (2026-12-09, pedido da usuária) — não reverter:** na linha "Notificações", o comportamento aceito para `friend_front_changed` **diverge** do TS de propósito: a lista recalcula título/corpo/contagem a partir da frente **atual** do dono (respeitando compartilhamento visível), em vez de exibir o retrato gravado no evento. Motivo: retratos empilhados confundiam os usuários sobre quem está na frente naquele momento. Detalhe completo no `HANDOFF.md` ("DIVERGÊNCIA DELIBERADA") e comentário em `rust/store/src/notifications.rs`.

## Como obter evidência

1. Iniciar dois bancos locais com o mesmo esquema e fixtures sintéticas. Servir o código de referência e o candidato em origens distintas. Criar contas A e B. Congelar relógio e IDs nos testes que comparam exportações ou histórico.
2. Executar os comportamentos por HTTP e pelo navegador. Comparar status, resposta JSON, novas linhas no banco e decisão de acesso. Nos testes de concorrência, sincronizar as duas escritas a partir da mesma leitura inicial.
3. Salvar commit, comando, resultado, viewport e diferenças conhecidas por fluxo. Executar a suíte Rust, lint, formatação e build de release. Um teste unitário de regra cobre somente essa regra.
4. Ensaiar rollback em banco sintético: executar o candidato, gravar uma nota e uma frente, iniciar a versão anterior no mesmo banco e verificar leitura e próximas escritas. Verificar também cliente PWA com recursos da versão anterior.

## Condição de custo zero e preview

Antes de criar recursos ou publicar, verificar na conta destino a elegibilidade do plano, recursos já em uso, quotas compartilhadas com produção e impossibilidade de cobrança automática. O plano Hobby tem restrição de uso pessoal e não comercial. O plano Free do Supabase tem limites de projetos e consumo. A conta e sua fatura não foram verificadas nesta auditoria. Fontes: [Vercel Hobby](https://vercel.com/docs/plans/hobby), [Supabase billing](https://supabase.com/docs/guides/platform/billing-on-supabase).

- Preview deve usar credenciais e banco isolados, sem inscrições push reais, envs de produção ou e-mails para usuários. Desligar o cron no preview. Testes locais usam e-mail e integrações simulados.
- Medir invocações, duração das conexões SSE, consultas/conexões Postgres, transferência por sessão, armazenamento e ativos gerados. Cobrir aba em segundo plano, várias abas, perda de rede e reconexão. Conferir a política existente em `lib/notifications/sse-gate.ts` e o agendamento em `vercel.json`.
- Registrar para cada serviço o teto gratuito verificado, o consumo observado e o comportamento ao esgotar a quota. Aceitação: indisponibilidade recuperável ou degradação explícita dentro dos limites, sem upgrade ou fallback pago. Gratuidade financeira e disponibilidade ilimitada são condições diferentes.
- Confirmar no preview remoto SSR e carregamento de WASM, CSP, service worker no escopo correto e atualização de cache. O corte requer aprovação explícita da usuária, evidência da matriz e ensaio de rollback.

## Inventário versionado

Rotas parametrizadas usam os nomes de pasta do App Router. Os métodos abaixo vêm dos handlers exportados. O middleware acrescenta idiomas e trata redirects, e o manifesto e o service worker também são superfícies públicas.

### API (43)

- `/api/account/deletion` DELETE, POST ([fonte](../../app/api/account/deletion/route.ts))
- `/api/account/profile` GET, PUT ([fonte](../../app/api/account/profile/route.ts))
- `/api/account/type` PUT ([fonte](../../app/api/account/type/route.ts))
- `/api/admin/announcements/[id]` PATCH, DELETE ([fonte](../../app/api/admin/announcements/[id]/route.ts))
- `/api/admin/announcements` GET, POST ([fonte](../../app/api/admin/announcements/route.ts))
- `/api/admin/metrics` GET ([fonte](../../app/api/admin/metrics/route.ts))
- `/api/admin/settings` GET, PUT ([fonte](../../app/api/admin/settings/route.ts))
- `/api/admin/users/[id]/reset-password` POST ([fonte](../../app/api/admin/users/[id]/reset-password/route.ts))
- `/api/admin/users/[id]` GET, PATCH, DELETE ([fonte](../../app/api/admin/users/[id]/route.ts))
- `/api/admin/users` GET ([fonte](../../app/api/admin/users/route.ts))
- `/api/auth/[...nextauth]` GET, POST ([fonte](../../app/api/auth/[...nextauth]/route.ts))
- `/api/cron/maintenance` GET ([fonte](../../app/api/cron/maintenance/route.ts))
- `/api/custom-fields/[id]` PATCH, DELETE ([fonte](../../app/api/custom-fields/[id]/route.ts))
- `/api/custom-fields` GET, POST ([fonte](../../app/api/custom-fields/route.ts))
- `/api/export` GET ([fonte](../../app/api/export/route.ts))
- `/api/friends/[friendSystemId]` GET, DELETE ([fonte](../../app/api/friends/[friendSystemId]/route.ts))
- `/api/friends/blocks/[blockedSystemId]` DELETE ([fonte](../../app/api/friends/blocks/[blockedSystemId]/route.ts))
- `/api/friends/blocks` POST ([fonte](../../app/api/friends/blocks/route.ts))
- `/api/friends/requests/[id]` POST ([fonte](../../app/api/friends/requests/[id]/route.ts))
- `/api/friends` GET, POST ([fonte](../../app/api/friends/route.ts))
- `/api/friends/sharing/[friendSystemId]` GET, PATCH, PUT ([fonte](../../app/api/friends/sharing/[friendSystemId]/route.ts))
- `/api/front/history/[id]` PUT ([fonte](../../app/api/front/history/[id]/route.ts))
- `/api/front/history` GET, POST ([fonte](../../app/api/front/history/route.ts))
- `/api/front` GET, POST, DELETE ([fonte](../../app/api/front/route.ts))
- `/api/import` POST ([fonte](../../app/api/import/route.ts))
- `/api/integrations/member-sync` POST ([fonte](../../app/api/integrations/member-sync/route.ts))
- `/api/members/[id]` GET, PUT, DELETE ([fonte](../../app/api/members/[id]/route.ts))
- `/api/members` GET, POST ([fonte](../../app/api/members/route.ts))
- `/api/notes/[id]` GET, PUT, DELETE ([fonte](../../app/api/notes/[id]/route.ts))
- `/api/notes/pinned` GET ([fonte](../../app/api/notes/pinned/route.ts))
- `/api/notes` GET, POST ([fonte](../../app/api/notes/route.ts))
- `/api/notifications/[id]` PATCH ([fonte](../../app/api/notifications/[id]/route.ts))
- `/api/notifications/native-tokens` POST, DELETE ([fonte](../../app/api/notifications/native-tokens/route.ts))
- `/api/notifications/read-all` POST ([fonte](../../app/api/notifications/read-all/route.ts))
- `/api/notifications` GET ([fonte](../../app/api/notifications/route.ts))
- `/api/notifications/stream` GET ([fonte](../../app/api/notifications/stream/route.ts))
- `/api/notifications/test` POST ([fonte](../../app/api/notifications/test/route.ts))
- `/api/notifications/tokens` POST, DELETE ([fonte](../../app/api/notifications/tokens/route.ts))
- `/api/password-reset/confirm` POST ([fonte](../../app/api/password-reset/confirm/route.ts))
- `/api/password-reset/request` POST ([fonte](../../app/api/password-reset/request/route.ts))
- `/api/register` POST ([fonte](../../app/api/register/route.ts))
- `/api/sse-token` GET ([fonte](../../app/api/sse-token/route.ts))
- `/api/well-known/assetlinks` GET ([fonte](../../app/api/well-known/assetlinks/route.ts))

### Páginas (34)

- `/admin/audit` ([fonte](../../app/%28admin%29/admin/audit/page.tsx))
- `/admin/maintenance` ([fonte](../../app/%28admin%29/admin/maintenance/page.tsx))
- `/admin/moderation` ([fonte](../../app/%28admin%29/admin/moderation/page.tsx))
- `/admin` ([fonte](../../app/%28admin%29/admin/page.tsx))
- `/admin/users/[id]` ([fonte](../../app/%28admin%29/admin/users/[id]/page.tsx))
- `/admin/users` ([fonte](../../app/%28admin%29/admin/users/page.tsx))
- `/forgot-password` ([fonte](../../app/%28auth%29/forgot-password/page.tsx))
- `/login` ([fonte](../../app/%28auth%29/login/page.tsx))
- `/register` ([fonte](../../app/%28auth%29/register/page.tsx))
- `/reset-password` ([fonte](../../app/%28auth%29/reset-password/page.tsx))
- `/friends` ([fonte](../../app/%28dashboard%29/friends/page.tsx))
- `/front/history` ([fonte](../../app/%28dashboard%29/front/history/page.tsx))
- `/front` ([fonte](../../app/%28dashboard%29/front/page.tsx))
- `/members/[id]/edit` ([fonte](../../app/%28dashboard%29/members/[id]/edit/page.tsx))
- `/members/[id]` ([fonte](../../app/%28dashboard%29/members/[id]/page.tsx))
- `/members/new` ([fonte](../../app/%28dashboard%29/members/new/page.tsx))
- `/members` ([fonte](../../app/%28dashboard%29/members/page.tsx))
- `/notes/[id]` ([fonte](../../app/%28dashboard%29/notes/[id]/page.tsx))
- `/notes/new` ([fonte](../../app/%28dashboard%29/notes/new/page.tsx))
- `/notes` ([fonte](../../app/%28dashboard%29/notes/page.tsx))
- `/notifications` ([fonte](../../app/%28dashboard%29/notifications/page.tsx))
- `/` ([fonte](../../app/%28dashboard%29/page.tsx))
- `/settings/custom-fields` ([fonte](../../app/%28dashboard%29/settings/custom-fields/page.tsx))
- `/settings/delete-account` ([fonte](../../app/%28dashboard%29/settings/delete-account/page.tsx))
- `/settings/import` ([fonte](../../app/%28dashboard%29/settings/import/page.tsx))
- `/settings/integrations` ([fonte](../../app/%28dashboard%29/settings/integrations/page.tsx))
- `/settings/notifications` ([fonte](../../app/%28dashboard%29/settings/notifications/page.tsx))
- `/settings` ([fonte](../../app/%28dashboard%29/settings/page.tsx))
- `/settings/privacy` ([fonte](../../app/%28dashboard%29/settings/privacy/page.tsx))
- `/settings/profile` ([fonte](../../app/%28dashboard%29/settings/profile/page.tsx))
- `/settings/theme` ([fonte](../../app/%28dashboard%29/settings/theme/page.tsx))
- `/systems/[systemId]` ([fonte](../../app/%28dashboard%29/systems/[systemId]/page.tsx))
- `/maintenance` ([fonte](../../app/maintenance/page.tsx))
- `/privacy` ([fonte](../../app/privacy/page.tsx))

### Testes de referência (34 arquivos)

- `app/(dashboard)/__tests__/home-front.test.ts`
- `app/api/cron/__tests__/maintenance.test.ts`
- `app/api/members/__tests__/member-detail.test.ts`
- `app/api/notes/__tests__/route.test.ts`
- `app/api/notifications/__tests__/device-registration.test.ts`
- `app/api/notifications/stream/__tests__/route.test.ts`
- `app/api/notifications/test/__tests__/route.test.ts`
- `components/navigation/__tests__/browser-history.test.ts`
- `components/navigation/__tests__/localized-navigation.test.ts`
- `components/providers/__tests__/LanguageProvider.test.ts`
- `lib/__tests__/account-deletion.test.ts`
- `lib/__tests__/custom-fields.test.ts`
- `lib/__tests__/format.test.ts`
- `lib/__tests__/front-draft-base.test.ts`
- `lib/__tests__/front-mutation-cache.test.ts`
- `lib/__tests__/front-snapshot.test.ts`
- `lib/__tests__/hide-previews.test.ts`
- `lib/__tests__/i18n-parity.test.ts`
- `lib/__tests__/legacy-chat-shortcut.test.ts`
- `lib/__tests__/rate-limit.test.ts`
- `lib/__tests__/realtime-broker.test.ts`
- `lib/__tests__/search-text.test.ts`
- `lib/__tests__/validate.test.ts`
- `lib/__tests__/view-transition.test.ts`
- `lib/auth/__tests__/admin-allowlist.test.ts`
- `lib/integrations/__tests__/token-crypto.test.ts`
- `lib/notifications/__tests__/browser.test.ts`
- `lib/notifications/__tests__/native-push.test.ts`
- `lib/notifications/__tests__/push-subscription-crypto.test.ts`
- `lib/notifications/__tests__/sse-gate.test.ts`
- `public/__tests__/service-worker.test.ts`
- `scripts/member-sync-core.test.cjs`
- `scripts/pluralkit-api.test.cjs`
- `scripts/pluralkit-front-sync.test.cjs`
