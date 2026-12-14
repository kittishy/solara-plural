# Publicação Rust do site e da PWA

## Produção em 14 de dezembro de 2026

O domínio https://solara-plural.vercel.app passou a atender a revisão [274f2cd](https://github.com/kittishy/solara-plural/commit/274f2cd369190ff9defd1730fe77348b51d80228), deployment `dpl_HV7AVMMeWYNyhu49VV5xrHb1Qr9M`. A Vercel usa a pasta `rust/` com framework Other. A configuração em rust/vercel.json declara uma tarefa diária de manutenção às 06:00 UTC. A implementação nativa Android ficou fora da entrega.

O mesmo Supabase continua como banco oficial. Nenhuma base foi transferida. A migração `solara_rust_web_private_tables` adicionou rust_sessions, notification_sse_tokens e import_uploads. A migração `solara_web_server_private_table_policies` criou a política solara_server_access para o papel exclusivo do servidor. A primeira versão preparada retornou 503 porque a verificação original rejeitava qualquer papel sujeito a RLS. A revisão publicada exige a política específica quando o papel está sujeito a RLS. A verificação rejeita privilégios públicos. Os papéis anon e authenticated ficaram sem acesso direto às três tabelas.

## Evidências

- [GitHub Actions 49343889494](https://github.com/kittishy/solara-plural/actions/runs/49343889494) concluiu os dois jobs. Passaram 283 testes Rust e 37 testes de scripts, incluindo o ensaio com PostgreSQL descartável, acesso por papel sem propriedade das tabelas, restauração com login sintético e teste HTTP do contêiner.
- Antes da promoção, o domínio da versão preparada respondeu 200 em /health, /ready, /pt-BR/login, /manifest.json, /service-worker.js, /pwa-register.js, /offline.html e /.well-known/assetlinks.json. Depois da promoção, as oito verificações passaram novamente no domínio público. A raiz e /?source=pwa chegaram ao login sem sessão.
- O nome do pacote com.solara.plural e a assinatura conferem com a TWA distribuída. O identificador e escopo da PWA foram mantidos. O worker usa solara-rust-v13. A troca de autenticação exige novo login.
- As contagens de sistemas, membros, registros de frente, notas e amizades eram iguais antes da migração, depois das alterações e após a promoção. Essas contagens não comprovam igualdade de todos os campos.
- O backup real de produção não foi restaurado nem verificado nesta operação. O ensaio de restauração foi isolado. Não houve teste em aparelho físico, login com conta real, nem prova de entrega externa de e-mail, Web Push ou sincronização PluralKit nesta publicação.

## Próximos deploys e reversão

A branch de trabalho Rust é `main`. A `master` permanece como branch padrão do GitHub na versão anterior. Selecionar `main` explicitamente para builds Rust. A atribuição automática de domínios ficou desativada. Promover manualmente o deployment testado para receber tráfego público. Conferir o ID ativo depois da promoção.

Usar rust/ como raiz. Manter o segredo de sessão, as chaves de integrações e a assinatura da TWA. A conexão explícita SOLARA_RUST_DATABASE_URL tem precedência. A alternativa SUPABASE_DATABASE_URL é exclusiva de produção e usa o endpoint de sessão em 5432 no Supavisor. Previews precisam de banco isolado. Validar /ready e rodar `node scripts/web-release.mjs https://solara-plural.vercel.app` a partir de rust/ após cada promoção. Verificar a associação do domínio pelo ID do deployment.

Se houver falha de login, exposição de dados ou divergência de persistência, reatribuir o domínio ao deployment anterior efetivamente observado `dpl_9aSQwtSraYR9xj3VaJsCceZyM179` (022bbe6). Preservar as tabelas aditivas e manter apenas uma tarefa de manutenção. A reconstrução da versão antiga exige restaurar o framework Next.js e a raiz anterior. O histórico anterior da master permanece em 9a8af63. O rollback também exige novo login.

Os procedimentos antigos em CUTOVER.md e as referências ao QA2 descrevem a investigação anterior. Não usar o banco descartável para produção.
