# Paridade da web e da PWA

**Importação, 11/dez — Chromium local e Vercel:** `docs/rust/scripts/import-browser.cjs` passou nos dois ambientes. Na homologação (`1a35d9d`, deployment `dpl_G7iZvNmquqTMVPhcAQdvLiU6U3i3`), o formulário enviou 16.777.216 bytes em 16 partes, a maior requisição teve 1.398.138 bytes e a exportação confirmou um único membro após repetir a finalização. Em PostgreSQL local, `docs/rust/scripts/import-resume.cjs` também comprovou retomada em nova sessão, isolamento entre contas, finalizações simultâneas, cotas e rejeição de linhas expiradas.

**PWA:** Chromium local ativou `v12 → v13 → v12` no mesmo perfil, trocou o controlador, substituiu os caches e serviu a contingência offline. O proxy de teste alterou a versão do worker: a prova cobre o navegador, não uma troca entre deployments nem instalação em aparelho Android.

Referência: commit `022bbe6`. O inventário abaixo identifica superfícies do produto Next.js. A presença de uma rota ou de um teste na referência não certifica o comportamento equivalente em Rust. Em cada linha, a aceitação exige evidência do binário Rust, do navegador e do banco isolado quando aplicável.

## Matriz de aceitação

| Fluxo | Cenários a demonstrar com dados sintéticos | Estado de paridade integral | Evidência (commit + comando + saída) |
|---|---|---|
| Sessão e conta | Cadastro e login com credenciais antigas, expiração, logout, e-mail de recuperação para caixa local, token vencido ou usado, alteração de tipo e exclusão. Registrar se sessões pré-corte sobrevivem. | Pendente | Pendente mantido — PG #[ignore] handler/auth sem socket: `rust/auth/tests/postgres.rs::bcrypt_session_lifecycle_and_durable_limits`, `::expired_sessions_are_cleaned_without_touching_live_ones`; `rust/server/src/register.rs::signup_contract_and_durable_quota`; `rust/server/src/account_profile.rs::profile_only_accesses_the_session_account`; `rust/server/src/account_type.rs::downgrade_requires_confirmation_and_only_updates_the_session_owner`; `rust/server/src/account_deletion.rs::schedule_and_cancel_only_the_session_account`; `rust/server/src/password_reset.rs::confirm_consumes_token_and_rehashes_only_its_account`; unit: `rust/auth/tests/session.rs::rejects_unissued_token_shapes`; ref TS: `lib/__tests__/account-deletion.test.ts`, `lib/__tests__/rate-limit.test.ts`; browser incidental em `docs/rust/scripts/notes-browser.cjs::newAccount` e, nesta rodada, matriz dedicada Chromium+PG descartável `docs/rust/scripts/account-members-browser.cjs` (**20/20 em 2026-12-11**, banco fresco 55443/servidor 39183, telas em `%TEMP%\solara-acctmembers-shots`): cadastro SSR por click real (303, `account_type=system`), logout pelo botão SSR "Sair da conta" (303→login, `rust_sessions` do dono = 0) e re-login SSR, troca de tipo via API (downgrade sem ack → 400 com a mensagem TS; com ack → 200 singlet; upgrade sem ack → 200) e via SSR (Confirmar → singlet → system no DB e na página), exclusão SSR com erro localizado pt-BR (correção `rust/server/src/pages_social_http.rs::deletion_validation_error` + teste unit; antes a página pt-BR exibia o erro EN da API), agendamento real (janela de 72h exata no DB) e cancelamento real (DB limpo, form de volta), link de recuperação com token expirado → 400 "Esse link de redefinição é inválido ou expirou." com senha antiga intacta, token válido → 200 "Senha atualizada" + revogação de todas as sessões da conta + reuso do mesmo link → 400 mesma mensagem, e reset sem token → "Nenhum token encontrado"; tokens semeados no DB na convenção UTC do handler (seed inicial em fuso local foi diagnosticado como causa de 400 espúrio: a coluna `expires_at` é `timestamp` naive e o pool Rust opera em UTC — provado por replay API 400→200 só trocando a convenção do seed, sem mudança de código de servidor); falta entrega por e-mail/caixa local (SMTP não configurado nesta matriz), expiração de sessão nesta matriz (coberta via fetch-form em `parity-browser.cjs`) e decisão de sessões pré-corte aberta em `AUTH_PLAN.md:12` |
| Início e membros | Nome longo, sem avatar, 500 membros, busca sem acentos, filtro de registros arquivados, campos personalizados, abrir perfil e voltar ao filtro/posição. | Pendente | Pendente mantido — PG #[ignore] store/handler: `rust/store/tests/members.rs::active_members_are_paginated_within_the_session_owner` (total 501, limite 500), `::created_member_and_custom_values_stay_within_the_owner`, `rust/store/tests/custom_fields.rs::custom_fields_lifecycle_is_owner_scoped`, `rust/server/src/members_http.rs::member_detail_only_accesses_the_session_owner`; unit: `rust/domain/tests/search.rs::preserves_non_latin_marks_and_normalizes_latin_accents_and_pasted_spaces`, `rust/server/src/pages_members_http.rs::search_is_accent_insensitive_over_name_pronouns_role_and_tags`, `rust/ui/src/pages_members.rs::list_empty_states_differ_for_search_and_archived_tab`; ref TS: `app/api/members/__tests__/member-detail.test.ts`, `lib/__tests__/custom-fields.test.ts`, `lib/__tests__/search-text.test.ts`, `app/(dashboard)/__tests__/home-front.test.ts`; nesta rodada, mesma matriz `docs/rust/scripts/account-members-browser.cjs` (**20/20 em 2026-12-11**): José Ávila criado pelo form SSR real; seed sintético 504 ativos + 2 arquivados (DB: 505 ativos/507 total) com lista 200 e 506 links de perfil renderizados; busca sem acento pelo form real (`q=jose` acha José e filtra o bulk); history-back do perfil preserva o filtro `q=jose` e o scrollY exato na lista 500+ (32908→32908, diff 0px); aba de arquivados pelo link real (José arquivado pelo botão SSR some da ativa, aparece com Alfa/Beta arquivados, restaurado depois); correção motivada: o link "Voltar para membros" perdia o filtro (href seco) — agora `back_href` derivado do Referer same-origin validado (`rust/server/src/pages_members_http.rs::member_list_back` + guarda `rust/ui/src/pages_members.rs::safe_back_href`, testes unit dos dois lados) e o cenário passou a preservar `q=jose`; falta campos personalizados, nome longo e membro sem avatar em navegador |
| Frente | Duas sessões leem o mesmo estado. A primeira muda membros e papéis; a segunda recebe conflito e mantém o rascunho. Repetir em duas abas, após erro de rede e com edição retroativa em fuso local. | Pendente | Pendente mantido (browser quase completo) — navegador Chromium+PG descartável: `docs/rust/scripts/front-friend-browser.cjs` (16/16 em 2026-12-11, commit `4659732`: duas abas na mesma contexto, save obsoleto 409 DraftConflict com rascunho preservado, load-latest e resubmit, end-front obsoleto 409 EditConflict); `docs/rust/scripts/front-gaps-browser.cjs` (17/17 em 2026-12-11: erro de rede — submit offline não chega ao servidor, rascunho recuperado ao reentrar via `front-draft.js`/sessionStorage e retry 303 sem redigitar; retroativo em `America/Sao_Paulo` e `Asia/Tokyo` via `front-history-tz.js`, com instante exato incl. segundos preservado em edição sem mudança de horário); PG #[ignore] store: `rust/store/tests/front.rs::front_lifecycle_cas_and_owner_isolation`, `rust/store/tests/front_history.rs::front_history_isolation_order_and_retroactive_edit`; unit: `rust/domain/tests/parity.rs::front_preserves_member_order_and_cas_nullability`, `rust/domain/tests/front_signature.rs::base_vector_matches_ts`, `rust/ui/src/pages_front.rs::front_page_localizes_and_shows_conflict_like_ts` (+ asserções dos dois scripts externos), `rust/scripts/front-history-tz.test.cjs`, `rust/scripts/front-draft.test.cjs`; ref TS: `lib/__tests__/front-draft-base.test.ts`, `lib/__tests__/front-snapshot.test.ts`, `lib/__tests__/front-mutation-cache.test.ts`; rodada 3 (2026-12-11): rótulo "desde" e labels do histórico formatados em hora local via `data-utc-instant`/`front-history-tz.js` (provado em `America/Sao_Paulo`); conflito 409 em en/es provado em navegador; draft em sessionStorage vinculado à conta (`draft_scope` = system id do dono, chave por conta+path, limpeza de chaves alheias/legadas ao carregar) — logout A→login B na mesma aba sem vazamento, inclusive no back (matriz `front-gaps-browser.cjs` 24/24); falta só: sem JavaScript valem UTC e perda do rascunho no reload (degradação SSR documentada) |
| Notas | Criar privada, editar audiência, fixar A, substituir por B, desafixar A em aba antiga sem remover B, excluir B e abrir Início. Segunda conta não lê nem altera a nota. Prévia oculta no aparelho volta a recolher em segundo plano. | Pendente | Pendente mantido (browser parcial) — browser Chromium+PG descartável: `docs/rust/scripts/notes-browser.cjs::verify` (2 contas, privada, fixar A e substituir por B, editor antigo mantém B fixada, busca sem acento, 2ª conta 404 em lista/detalhe/edição, rascunho inválido 422, cross-origin 403; como rodar em `TESTING.md:65`, sem log PASS commitado); PG #[ignore]: `rust/store/tests/postgres.rs::notes_lifecycle_and_ownership`; unit: `rust/ui/tests/notes.rs::list_links_encode_ids_and_treat_private_titles_as_text`, `rust/server/src/preview.rs::new_notes_default_to_private_and_updates_preserve_audience_and_member`; ref TS: `app/api/notes/__tests__/route.test.ts`, `lib/__tests__/hide-previews.test.ts`; falta excluir B e abrir Início, desafixar A explícito em aba antiga, audiência e prévia-oculta em segundo plano no navegador |
| Amizades e compartilhamento | Convite, aceitação, revogação, níveis por membro e por amigo, bloqueio, perfil de singlet, acesso por URL antiga após revogação. | Pendente | Pendente mantido (cenários da célula demonstrados em navegador) — navegador Chromium+PG descartável: `docs/rust/scripts/front-friend-browser.cjs` (16/16: convite/aceite via API, share profile, revogação pelo form SSR real, URL antiga 404 em navegação nova e back, nos dois sentidos, sharing 404); `docs/rust/scripts/front-gaps-browser.cjs` (17/17: bloqueio via API `POST /api/friends/blocks` 201 com cascata no banco — friendship/shares/requests removidos — e refusal 403 "Este perfil não está disponível." nos dois sentidos SSR+API, convite bloqueado 403, unblock pelo form SSR real 303, pós-unblock URL antiga 404 sem restaurar a amizade e reconvite 201; singlet registrado pelo form SSR com radio singlet, `account_type=singlet` no banco, perfil do singlet 200 sem seção de compartilhados (`sharedMembers=[]`), singlet como viewer vê o share, settings exibe Singlet, `POST /api/members` como singlet 201 porque os gates TS `requireSystemAuth`/`requireSystemAccount` são definidos e não usados — medido por busca); `parity-browser.cjs` (nível por amigo profile->full); PG #[ignore]: `rust/store/tests/friends.rs::friends_lifecycle_stays_within_the_pair`, `rust/store/tests/sharing.rs::sharing_lifecycle_and_block_cascade_are_owner_scoped`; unit: `rust/store/tests/sharing.rs::visibility_parsing_matches_ts`, `rust/ui/src/pages_social.rs::friends_page_localizes_and_escapes`, `rust/ui/src/pages_friend.rs::friend_profile_localizes_escapes_and_shows_front_and_shared`, `rust/server/src/pages_social_http.rs::bare_status_responses_carry_a_plain_text_body`; nota: criar bloqueio não tem UI nem no TS (só a API) — mesma ausência nos dois lados; integral mantido Pendente até revisão consolidada das demais superfícies |
| Integração e portabilidade | Exportar uma base sintética antiga e importar em banco limpo. Comparar IDs, vínculos, privacidade, horários, campos desconhecidos e formatos suportados. Simular PluralKit indisponível, token inválido e repetição de requisição. | Pendente | Pendente mantido — PG #[ignore] store: `rust/store/tests/export.rs::export_bundle_is_owner_scoped_and_matches_ts_shape`, `rust/store/tests/import.rs::import_export_bundle_round_trips_into_the_session_owner`, `rust/store/tests/member_sync.rs::apply_sync_plan_is_owner_scoped_and_idempotent`; unit sem rede (cliente fake): `rust/store/tests/member_sync.rs::token_crypto_decrypts_ts_v1_and_v2_vectors`, `::export_plan_covers_linked_name_matched_new_and_archived`, `rust/server/src/pk_front_sync.rs::pk_sync_provider_rejection_fails_with_http_status`, `::pk_deferred_retries_once_on_timeout_then_succeeds`; ref TS: `scripts/member-sync-core.test.cjs`, `scripts/pluralkit-api.test.cjs`, `scripts/pluralkit-front-sync.test.cjs`; falta round-trip TS-antigo para Rust limpo e PluralKit real indisponível/token inválido |
| Notificações | Permissão por aparelho, assinatura repetida, revogação, push com aba aberta/fechada, contador e leitura após reconexão. SSE somente nas condições do cliente atual. | Pendente | Pendente mantido — PG #[ignore] store: `rust/store/tests/notifications.rs::notifications_are_owner_scoped_ordered_and_markable` (protege a divergência da frente atual), `rust/store/tests/push_tokens.rs::push_tokens_are_encrypted_idempotent_revocable_and_owner_scoped`, `rust/store/tests/notification_stream.rs::sse_tokens_and_poll_are_system_scoped`; unit sem rede: `rust/store/tests/push_tokens.rs::web_push_encryption_matches_node_http_ece_vector`, `::vapid_jwt_signature_verifies_and_claims_match_web_push_lib`, `rust/store/src/notification_stream.rs::broker_publish_reaches_only_the_target_system`, `rust/server/src/notifications_stream_http.rs::sse_gate_matches_ts`; ref TS: `app/api/notifications/__tests__/device-registration.test.ts`, `lib/notifications/__tests__/sse-gate.test.ts`; falta permissão/push aba aberta-fechada/reconexão em aparelho e navegador (envio real só vetores sem rede) |
| Administração | Sessão comum e administrativa, manutenção e retorno, auditoria, usuários e anúncios. Cron autorizado, repetição segura e lotes limitados. | Pendente | Pendente mantido — PG #[ignore] store: `rust/store/tests/admin_users.rs::non_admin_is_refused_everywhere`, `::admin_patches_suspension_and_audits`, `::admin_deletes_account_with_guards_and_audit`, `::admin_reset_password_issues_a_hashed_one_time_token`, `rust/store/tests/admin_content.rs::admin_content_gates_announcements_settings_and_metrics`, `rust/store/tests/cron.rs::maintenance_purges_due_rows_is_idempotent_and_refuses_bad_cron_auth`; unit: `rust/store/src/admin_users.rs::allowlist_always_contains_the_owner`, `rust/ui/src/pages_admin.rs::dashboard_localizes_and_escapes`; ref TS: `lib/auth/__tests__/admin-allowlist.test.ts`, `app/api/cron/__tests__/maintenance.test.ts`; falta sessão comum/admin, manutenção-auditoria em navegador e cron por HTTP real |
| PWA e navegação | Instalação, atualização partindo do service worker anterior, voltar do detalhe, links localizados, atalho legado /chat, logout e troca de conta offline. Cache exclui respostas privadas. | Pendente | Pendente mantido — unit/handler sem DB: `rust/server/src/shell_http.rs::shell_handlers_serve_types_and_cache_policy`, `::legacy_chat_handler_redirects_307_with_cookie_and_no_query`, `::embedded_shell_files_carry_ts_contract_markers`, `::legacy_chat_opens_home_in_accept_language_and_drops_query`; ref TS: `public/__tests__/service-worker.test.ts`, `components/navigation/__tests__/browser-history.test.ts`, `components/navigation/__tests__/localized-navigation.test.ts`, `lib/__tests__/legacy-chat-shortcut.test.ts`; falta instalação, atualização do SW anterior, voltar do detalhe e troca de conta offline em navegador (só arquivos byte-idênticos e handler) |
| Interface | pt-BR, en e es, temas e personalizações, teclado e leitor de tela, fonte ampliada, viewport estreito e desktop. Medir tempo até primeira ação em rede lenta e bytes HTML/CSS/JS/WASM com cache frio e quente. | Pendente | Pendente mantido — unit: `rust/server/src/shell_http.rs::detection_order_cookie_then_header_then_default`, `::accept_language_weight_and_normalization_match_ts`, `rust/ui/src/pages_home.rs::home_localizes_greeting_fronting_and_actions`, `rust/ui/src/pages_members.rs::list_renders_localized_search_tabs_and_front_toggle_only_for_active`, `rust/domain/tests/search.rs::preserves_non_latin_marks_and_normalizes_latin_accents_and_pasted_spaces`; ref TS: `lib/__tests__/i18n-parity.test.ts`, `components/providers/__tests__/LanguageProvider.test.ts`, `lib/__tests__/format.test.ts`, `lib/__tests__/view-transition.test.ts`; browser só pt-BR 390x844 em `notes-browser.cjs`; falta en/es, temas, teclado/leitor de tela, fonte ampliada, desktop e medições de tempo/bytes frio-quente |

> **Divergência deliberada (2026-12-09, pedido da usuária) — não reverter:** na linha "Notificações", o comportamento aceito para `friend_front_changed` **diverge** do TS de propósito: a lista recalcula título/corpo/contagem a partir da frente **atual** do dono (respeitando compartilhamento visível), em vez de exibir o retrato gravado no evento. Motivo: retratos empilhados confundiam os usuários sobre quem está na frente naquele momento. Detalhe completo no `HANDOFF.md` ("DIVERGÊNCIA DELIBERADA") e comentário em `rust/store/src/notifications.rs`.

> **Compilação de evidências (2026-12-09, rodadas orquestradas 1–4; HEAD `146b719`):** nenhuma linha saiu de `Pendente` nesta compilação — os ponteiros acima foram auditados sem reexecução nesta sessão. Comandos de referência (`TESTING.md:19` e `TESTING.md:59`; CI `.github/workflows/rust.yml:54`): unitários `cargo test --locked --workspace`; PG `cargo test --locked --workspace -- --ignored` com `SOLARA_TEST_DATABASE_URL`/`SOLARA_AUTH_TEST_DB`; navegador só em Notas, `node ../docs/rust/scripts/notes-browser.cjs` a partir de `rust/` com `solara-server` no ar (`TESTING.md:65`). Gates verdes de fmt/clippy/unitários/PG por rodada estão registrados em `HANDOFF.md:19` (rodadas 1–4), sem saída de navegador commitada; testes PG de servidor chamam handlers direto (sem socket HTTP) e os de store chamam a camada store, por isso `Pendente` foi mantido mesmo onde há PG verde. As duas divergências deliberadas já registradas seguem valendo sem duplicação aqui: `friend_front_changed` com frente atual (nota acima e `HANDOFF.md:17`) e importação do bundle inteiro (segunda divergência, `HANDOFF.md:18`).

> **Verificação em navegador (2026-12-10):** a matriz `docs/rust/scripts/parity-browser.cjs` (20 cenários, Chromium, servidor Rust + PostgreSQL descartável com schema real) passou **20/20 em duas corridas limpas consecutivas** após as correções dos bloqueadores de form. Fluxos com prova de navegador: Sessão e conta, Início e membros, Frente (SSR real + CAS em 2 contextos), Notas (pin entre contextos, isolamento), Amizades e compartilhamento, Notificações (frente atual ao vivo + marcar lida). Seguem **sem** prova de navegador (evidência só de testes/PG): Integração e portabilidade com PluralKit real, Administração, PWA/SW instalado e Interface além de 390px. Rollback de dados via HTTP ensaiado e seguro nos dois sentidos — ver `ROLLBACK_REHEARSAL.md`.

> **Verificação em navegador — lacunas de frente/amizades (2026-12-11):** `docs/rust/scripts/front-gaps-browser.cjs` passou **17/17** (banco embedded descartável novo, Chromium 390×844, servidor `127.0.0.1:39182`): recuperação de rascunho após submit offline, retroativo em fuso (SP/Tokyo, instante exato preservado), bloqueio/unblock com cascata e 403→404, singlet completo. Correções que a matriz motivou: `/front-history-tz.js` e `/front-draft.js` (scripts externos 'self', padrão `import-upload.js`; servidor inalterado). Regressão: `front-friend-browser.cjs` reexecutado em banco fresco = **16/16**. Detalhe e comandos em `FRONT_FRIEND_BROWSER_EVIDENCE.md` (rodada 2).

> **Verificação em navegador — sessão/conta e membros (2026-12-11):** `docs/rust/scripts/account-members-browser.cjs` passou **20/20** (Chromium 390×844, cluster embedded fresco na 55443, servidor desta worktree na 39183): cadastro/logout/re-login SSR por click real, troca de tipo API+SSR (downgrade exige ack), exclusão agendada (72h) e cancelada pelo SSR com erro pt-BR localizado, reset com token expirado/usado/válido/ausente mostrando os erros corretos (tokens semeados UTC; sem SMTP/caixa-local), lista com 505 ativos sem erro, busca "jose" sem acento pelo form, aba de arquivados, e voltar do perfil preservando filtro (history e link) e scrollY. Correções que a matriz motivou: back-link do perfil preservando o filtro via Referer validado e erros de validação da exclusão localizados no SSR. Linhas "Sessão e conta" e "Início e membros" seguem **Pendente** no integral (caixa local de e-mail, sessões pré-corte, campos personalizados/nome longo em navegador). Como rodar: cluster descartável novo a cada corrida (cota de cadastro), `SOLARA_RUST_DATABASE_URL`/`ACCOUNT_MEMBERS_DATABASE_URL` para a instância local, servidor na 39183, `node docs/rust/scripts/account-members-browser.cjs`.

> **Rodada 3 — revisão defensiva do draft (2026-12-11):** vazamento real encontrado e corrigido — a chave `solara.front-draft:<path>` (abf18ac) não tinha vínculo com a conta: login A → draft offline → logout → login B na **mesma aba** restaurava a nota/membros de A no editor de B (`LEAK: B editor restored A note`). Correção: chave por conta (`draft_scope` renderizado pelo servidor) + remoção oportunística de chaves de outras contas/legadas ao carregar; sem escopo, nada persiste (fail-closed). `front-gaps-browser.cjs` agora **24/24** (inclui en/es 409 em navegador, rótulo "desde" local SP e o cenário A→B com back-navigation); regressão `front-friend-browser.cjs` = **16/16** em banco fresco. Node tests (`front-draft`/`front-history-tz`) incluídos no job Rust existente (`.github/workflows/rust.yml`). Detalhe em `FRONT_FRIEND_BROWSER_EVIDENCE.md` (rodada 3).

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
- **Homologação web (2026-12-11, `solara-rust-db-qa2`):** `docs/rust/scripts/qa2-front-notes.cjs` confirmou a frente (membro e texto) e a nota após logout e novo login. As APIs administrativas de usuários e métricas responderam `401` para anônimo e `403` para conta comum. Acesso positivo de administrador e SSR administrativo ainda não comprovados nesse ambiente.
- **Concorrência observada na homologação:** 30 leituras autenticadas simultâneas de frente, notas e membros retornaram `200`; até os cabeçalhos, p50 de 2.006 ms, máximo de 8.271 ms e lote de 8.303 ms. A primeira resposta de saúde levou 213 ms no cliente; não houve identificação de instância fria.
