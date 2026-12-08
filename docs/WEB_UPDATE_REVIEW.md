# Revisão de infraestrutura do plano de atualização

Revisão local em 8 de dezembro de 2026, no checkout web da revisão `022bbe6`. O plano cita um histórico Turso arquivado e um aplicativo Expo ausente deste checkout. A evidência abaixo cobre os arquivos e o gerador PostgreSQL. O estado do banco implantado ficou fora da verificação.

## P0 · Migrações

O `drizzle.config.ts` seleciona o dialeto PostgreSQL, o schema `lib/db/schema.ts` e a saída `drizzle/migrations`. As cinco entradas do journal ativo, de `0000_shiny_thunderbolt_ross` a `0004_home_note_pin`, possuem SQL e snapshot com o índice correspondente. As referências antigas a `0007` pertencem ao arquivo Turso e à pasta de quarentena. O escopo de reparo descrito no item 0.1 deve ser retirado da fila de bloqueadores do gerador PostgreSQL.

A verificação usou a versão local de Drizzle Kit, uma cópia temporária da árvore de migrações, uma cópia de `schema.ts` e o módulo Drizzle já instalado no checkout. Na pasta temporária, o comando equivalente foi:

```powershell
node $drizzleCli generate --dialect postgresql --schema ./schema.ts --out ./migrations
```

O gerador reconheceu 30 tabelas e respondeu `No schema changes, nothing to migrate`, com código de saída 0. A comparação por caminho e SHA-256 encontrou 13 arquivos antes, 13 depois e zero diferenças.

Existe uma ressalva operacional independente. O script manual `0003_solara_db_hardening.sql` está fora do journal e contém a promoção da chave primária do chat, índices e o marcador `20260913_03`. O comentário em `0004_home_note_pin.sql` reconhece esse histórico manual. Um banco vazio que reaplique somente as entradas do journal precisa de um teste próprio de bootstrap para comprovar esses objetos. O gate `scripts/assert-production-schema.mjs` consulta o marcador e verifica a existência de `systems.pinned_note_id`. A geração offline comprova a coerência entre o último snapshot e o schema TypeScript. A sequência aplicada em cada ambiente depende do histórico daquele banco. Preservar o SQL histórico até testar a criação de um banco descartável e comparar os objetos.

## P0 · Android e avatares

| Item | Evidência no checkout | Decisão para a entrega web |
| --- | --- | --- |
| 0.2 · Autenticação Expo | A árvore rastreada não contém `mobile-app/`. O cliente web usa credenciais Auth.js em `lib/auth/config.ts` e `lib/swr.ts` documenta o APK como TWA. A pendência histórica em `docs/KNOWN_ISSUES.md` descreve outro cliente. | Adiar o contrato de token Expo até confirmar o checkout nativo e testar uma versão específica em aparelho. Validar as sessões do navegador no produto web. |
| 0.3 · Avatares em storage privado | `app/api/members/route.ts` seleciona `avatarUrl`. `lib/api/validate.ts` aceita HTTPS e data URLs de imagem com até 600.000 caracteres. O issue 017 reconhece a implementação atual e classifica a mudança como média. Volume real e consumo da franquia não foram medidos. | Manter a leitura dos formatos existentes. Antes de migrar, medir payloads e uso com dados agregados, verificar a franquia e validar um bucket privado com dados sintéticos. Testar autorização por conta, expiração, exclusão e reversão antes de qualquer backfill. |

## P3 · Acesso à conta

A configuração Auth.js em `lib/auth/config.ts` usa credenciais. O schema e as dependências diretas do projeto web não apresentam cadastro de credenciais WebAuthn ou de fatores TOTP. A decisão sobre passkeys aparece como futura em `docs/DECISIONS.md`. Os dois itens seguem opcionais.

- **Passkeys.** Antes de implementar, definir qual servidor controla as sessões na versão web e qual domínio será usado durante cadastro e autenticação. Validar cadastro, autenticação, revogação e recuperação de dispositivo com uma conta de teste. A recuperação por senha mantém o risco próprio desse mecanismo.
- **TOTP.** Planejar confirmação do primeiro código, proteção da chave, consumo atômico de códigos de recuperação e desativação autenticada. Testar o fluxo completo e comprovar que redefinição de senha ou uma rota alternativa de login respeita o fator habilitado.

Esta revisão alterou apenas este documento no checkout. A execução offline não aplicou SQL, não consultou contas reais e não provisionou serviços.
