# docs/rust — Pacote de planejamento da migração para Rust

Ponto único de entrada. Nada aqui é "pronto para trocar" até a matriz da
`PARITY.md` sair de Pendente com evidência — ver `AUDIT.md` (§8, veredito).

## Ordem de leitura para quem vai executar

0. `HANDOFF.md` — estado vivo: retomar sempre por aqui (nunca pela memória do chat).
0b. `EXECUTION.md` — economia de tokens, unidades de sessão, pausa/limites e handoff entre modelos.
1. `AUDIT.md` — estado real, cobertura e bloqueadores (só a seção da fatia, não inteiro).
2. `ADR-0001-rust-target.md` — arquitetura alvo (**proposta**: executar só após aprovação).
3. `MIGRATION_PLAN.md` — fases, fatias, critérios de saída e rollback por fatia.
4. `API_CONTRACT.md` — inventário das 43 rotas + template para fechar o contrato de cada fatia.
5. `DATA_COMPAT.md` — as 30 tabelas, posse do schema e regras de escrita simultânea.
6. `AUTH_PLAN.md` — decisões de sessão/autenticação consolidadas.
7. `PARITY.md` — matriz de aceitação (10 fluxos) + inventário de referência.

## Regras de execução (valem para qualquer modelo/agente executor)

- Uma fatia do `MIGRATION_PLAN.md` por vez, na ordem; não começar a próxima sem a evidência da atual.
- Banco **descartável local** para testes; nunca escrever em produção sem instrução explícita.
- Linha da `PARITY.md` só sai de `Pendente` com a coluna **Evidência** preenchida
  (commit + comando exato + saída) e aprovação da usuária no corte.
- Todo acesso a dados é escopado pelo `system_id` **da sessão**, nunca do corpo da requisição.
- Se o contrato real divergir do `API_CONTRACT.md`, parar a fatia, corrigir o contrato
  e registrar a divergência — não improvisar comportamento novo.
- Fechar cada fatia com: contrato golden dos dois lados, `cargo fmt/clippy/test`,
  atualização da matriz e commit com mensagem convencional em inglês.
- **Tokens e limites**: sessão = unidade retomável com checkpoint (ver
  `EXECUTION.md`); ao pausar — por limite de janela ou troca de modelo —
  atualizar `HANDOFF.md` e committar **antes** de encerrar. Retomada confere o
  estado com comandos baratos; divergência para tudo até reconciliar.
