# DATA_COMPAT.md — Schema, posse e compatibilidade de dados (2026-12-08)

Fonte: `lib/db/schema.ts` atual (30 tabelas) + SQL do Rust (`rust/**/*.rs`, `rust/auth/sql/sessions.sql`).

## Decisões que este documento prepara (aprovar na F0 do `MIGRATION_PLAN.md`)
1. **Quem é o dono do schema** durante e depois da transição: Drizzle continua gerando migrações, ou o Rust (sqlx-migrate) assume? Na branch, Drizzle continua proprietário do esquema de referência. Testar o journal ativo de PostgreSQL e o SQL manual de hardening em banco descartável. O histórico Turso é arquivado.
2. **Escrita simultânea:** enquanto Next e Rust coexistirem, os dois escrevem no mesmo banco. Regra: todo acesso escopado por `system_id`; nenhuma tabela muda de tipo/coluna sem os dois lados compatíveis.
3. **Tipos traiçoeiros já mapeados:** `is_private` é inteiro (0/1) em `system_notes`; timestamps TS naive-UTC vs `timestamptz` no Rust (`now() AT TIME ZONE 'UTC'`); IDs são UUID/texto conforme a tabela.
4. **`rust_sessions` é nova e aditiva** (some fácil no rollback); nenhuma tabela atual é renomeada/removida pela migração.
5. Backup verificado + restore testado antes da primeira escrita do Rust em banco compartilhado.

## Matriz tabela a tabela (colunas do schema TS; índices omitidos)

| Tabela | Colunas (TS) | Rust toca hoje? |
|---|---|---|
| `admin_announcements` | id, title, body, level, active, pushedAt, authorSystemId, createdAt, updatedAt | não |
| `admin_audit_log` | id, actorSystemId, actorEmail, action, targetType, targetId, metadata, createdAt | não |
| `alter_partner_pairings` | id, partnershipId, memberAId, memberBId, label, createdAt | não |
| `app_settings` | key, value, updatedBySystemId, updatedAt | não |
| `chat_channel_reads` | systemId, channelId, lastReadAt, pk | não |
| `custom_fields` | id, systemId, name, description, type, options, sortOrder, createdAt, updatedAt | não |
| `front_entries` | id, systemId, memberIds, memberTiers, startedAt, endedAt, note, createdAt | não |
| `member_external_links` | id, systemId, memberId, provider, externalId, externalSecondaryId, externalName, metadata, lastSyncedAt, createdAt, updatedAt | não |
| `member_field_values` | id, systemId, memberId, fieldId, value, createdAt, updatedAt | não |
| `members` | id, systemId, name, pronouns, avatarUrl, description, color, role, tags, notes, isArchived, createdAt, updatedAt | **sim** |
| `notification_deliveries` | id, notificationId, pushTokenId, status, errorCode, attempts, sentAt, createdAt, updatedAt | não |
| `notification_push_tokens` | id, systemId, tokenHash, encryptedToken, platform, userAgent, lastSeenAt, revokedAt, createdAt, updatedAt | não |
| `notifications` | id, recipientSystemId, actorSystemId, type, title, body, data, readAt, createdAt | não |
| `partnership_bucket_items` | id, partnershipId, title, note, category, completedAt, createdBySystemId, createdAt, updatedAt | não |
| `partnership_milestones` | id, partnershipId, title, description, occurredOn, createdAt | não |
| `partnership_notes` | id, partnershipId, authorSystemId, content, mood, createdAt, updatedAt | não |
| `password_reset_tokens` | id, systemId, tokenHash, expiresAt, usedAt, createdAt | não |
| `rate_limits` | key, count, resetAt | **sim** |
| `system_blocks` | id, blockerSystemId, blockedSystemId, createdAt | não |
| `system_chat_channels` | id, systemId, name, sortOrder, createdAt | não |
| `system_chat_messages` | id, systemId, channelId, memberId, content, createdAt | não |
| `system_friend_member_shares` | id, ownerSystemId, friendSystemId, memberId, visibility, fieldVisibility, createdAt, updatedAt | não |
| `system_friend_requests` | id, senderSystemId, receiverSystemId, status, message, createdAt, respondedAt | não |
| `system_friendships` | id, systemAId, systemBId, createdAt | não |
| `system_integrations` | id, systemId, provider, encryptedToken, createdAt, updatedAt | não |
| `system_journal` | id, systemId, title, content, mood, frontingMemberIds, isPrivate, createdAt, updatedAt | não |
| `system_notes` | id, systemId, memberId, title, content, category, isPrivate, createdAt, updatedAt | **sim** |
| `system_partner_requests` | id, senderSystemId, receiverSystemId, status, message, createdAt, respondedAt | não |
| `system_partnerships` | id, systemAId, systemBId, relationshipLabel, partneredSince, anniversaryDate, nicknameForA, nicknameForB, howWeMet, checkinIntervalDays, lastCheckinAt, createdAt | não |
| `systems` | id, name, description, pinnedNoteId, avatarMode, avatarEmoji, avatarUrl, email, passwordHash, accountType, isAdmin, suspendedAt, suspendedReason, deletionRequestedAt, deletionScheduledFor, createdAt, updatedAt | **sim** |

Tabelas tocadas pelo Rust hoje: ['members', 'rate_limits', 'system_notes', 'systems'] + `rust_sessions` (nova).