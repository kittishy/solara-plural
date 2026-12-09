# API_CONTRACT.md — Contrato de API congelado (extração mecânica, 2026-12-08)

Fonte: handlers atuais em `app/api/**/route.ts` na master @ `9a8af63`.
Extração mecânica por script: métodos exportados, menção a sessão/auth, campos lidos de `body/payload/input/parsed.*` e status visíveis no texto.
**Revisar fatia a fatia antes de implementar**: campos podem ter falsos positivos/negativos (ex.: validação via Zod em `lib/`).
Este arquivo congela o *inventário*; o contrato fino (tipos, obrigatoriedade, erros) é fechado na fatia correspondente do `MIGRATION_PLAN.md` com testes golden dos dois lados.

## Regras do envelope (verificadas no código Rust atual e nos handlers)
- Sucesso: `{ success: true, data: ... }`; erro: `{ success: false, error: "..." }` (espelhado em `rust/server/src/notes_http.rs`).
- `systemId`/dono vem **sempre da sessão**, nunca do corpo da requisição.
- Rotas mutáveis exigem JSON; forms HTML (UI Rust) exigem proteção CSRF equivalente.
- Respostas autenticadas: `Cache-Control: private, no-store` (já no middleware do server Rust).
- IDs e timestamps seguem o formato atual do banco — ver `DATA_COMPAT.md`.

## Inventário por rota

| Rota | Métodos | Auth no handler | Campos lidos do corpo (mecânico) | Status vistos |
|---|---|---|---|---|
| `/api/account/deletion` | POST,DELETE | session/auth | acknowledgeRecoveryWindow, confirmEmail | — |
| `/api/account/profile` | GET,PUT | session/auth | avatarEmoji, avatarMode, avatarUrl, description, name | — |
| `/api/account/type` | PUT | session/auth | accountType, acknowledgeDataRisk | — |
| `/api/admin/announcements/[id]` | PATCH,DELETE | session/auth | active | — |
| `/api/admin/announcements` | GET,POST | session/auth | level, push, title | — |
| `/api/admin/metrics` | GET | session/auth | — | — |
| `/api/admin/settings` | GET,PUT | session/auth | maintenanceEnabled, maintenanceMessage | — |
| `/api/admin/users/[id]/reset-password` | POST | session/auth | — | — |
| `/api/admin/users/[id]` | GET,PATCH,DELETE | session/auth | reason, suspended | — |
| `/api/admin/users` | GET | session/auth | — | — |
| `/api/auth/[...nextauth]` |  | session/auth | — | — |
| `/api/cron/maintenance` | GET | — | — | 401/503 |
| `/api/custom-fields/[id]` | PATCH,DELETE | session/auth | description, name, options, type | — |
| `/api/custom-fields` | GET,POST | session/auth | description, name, options, type | — |
| `/api/export` | GET | session/auth | — | 404 |
| `/api/friends/[friendSystemId]` | GET,DELETE | session/auth | filter | — |
| `/api/friends/blocks/[blockedSystemId]` | DELETE | session/auth | — | — |
| `/api/friends/blocks` | POST | session/auth | blockedSystemId | — |
| `/api/friends/requests/[id]` | POST | session/auth | — | — |
| `/api/friends` | GET,POST | session/auth | email, filter, message | — |
| `/api/friends/sharing/[friendSystemId]` | GET,PUT,PATCH | session/auth | fieldVisibility, memberId, visibility | — |
| `/api/front/history/[id]` | PUT | session/auth | endedAt, memberIds, memberTiers, note, startedAt | — |
| `/api/front/history` | GET,POST | session/auth | endedAt, memberIds, memberTiers, note, startedAt | — |
| `/api/front` | GET,POST,DELETE | session/auth | expectedFrontId, expectedFrontSignature, memberIds, memberTiers, note | — |
| `/api/import` | POST | session/auth | — | — |
| `/api/integrations/member-sync` | POST | session/auth | apply, avatar_url, color, description, direction, includeFrontState, options, pronouns, provider, token | — |
| `/api/members/[id]` | GET,PUT,DELETE | session/auth | avatarUrl, color, customFieldValues, description, name, notes, pronouns, role, tags | — |
| `/api/members` | GET,POST | session/auth | avatarUrl, color, customFieldValues, description, name, notes, pronouns, role, tags | — |
| `/api/notes/[id]` | GET,PUT,DELETE | session/auth | category, content, isPinned, isPrivate, memberId, title | — |
| `/api/notes/pinned` | GET | session/auth | — | — |
| `/api/notes` | GET,POST | session/auth | category, content, isPinned, isPrivate, memberId, title | — |
| `/api/notifications/[id]` | PATCH | session/auth | — | — |
| `/api/notifications/native-tokens` | POST,DELETE | session/auth | — | — |
| `/api/notifications/read-all` | POST | session/auth | — | — |
| `/api/notifications` | GET | session/auth | — | — |
| `/api/notifications/stream` | GET | session/auth | — | 200/401 |
| `/api/notifications/test` | POST | session/auth | provider, token | 409/429/500 |
| `/api/notifications/tokens` | POST,DELETE | session/auth | endpoint | — |
| `/api/password-reset/confirm` | POST | session/auth | — | 400/429 |
| `/api/password-reset/request` | POST | session/auth | — | 429/503 |
| `/api/register` | POST | — | accountType, description, email, name, password | — |
| `/api/sse-token` | GET | session/auth | — | 401 |
| `/api/well-known/assetlinks` |  | — | — | — |

## Template para fechar o contrato de cada fatia
```markdown
### METHOD /api/... — Nome da operação
- Auth: sessão obrigatória? tipo de conta? (system/singlet/admin)
- Request: campos, tipos, obrigatórios, limites (medir nos handlers/`lib/validate`)
- Response 2xx: forma exata de `data`
- Erros: status + mensagem para cada falha (não encontrado, sem permissão, conflito, validação)
- Efeitos: linhas/tabelas escritas, jobs/push disparados
- Golden test: fixture TS → resposta esperada; mesmo fixture no Rust → mesma resposta
```