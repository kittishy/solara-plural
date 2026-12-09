# EXECUTION.md — Tokens, limites de sessão e handoff entre modelos

Vale para qualquer executor (Codex, Astra ou outro). Objetivo: gastar poucos
tokens, sobreviver ao limite de janela (ex.: 5h do Codex) e trocar de
modelo/sessão **sem perda de contexto nem bugs de pausa**. O estado mora no
repo (`HANDOFF.md` + commits), nunca só no chat.

## 1. Economia de tokens

1. **Ler o mínimo**: `HANDOFF.md` → brief da fatia no `MIGRATION_PLAN.md` →
   só os arquivos nomeados na fatia. Não reler `AUDIT.md`/`PARITY.md` inteiros;
   são referência, não leitura de sessão.
2. **Não re-explorar o repo**: inventários já estão gerados (`API_CONTRACT.md`,
   `DATA_COMPAT.md`). Precisou regenerar, rode os scripts em `scripts/`
   em vez de ler dezenas de arquivos HTTP/schema.
3. **Verificação barata primeiro**: teste do crate da fatia
   (`cargo test -p <crate>`), nunca o workspace inteiro por reflexo.
4. **Saída curta**: relatório de sessão em 3–5 linhas (feito, comando, resultado).
   Decisão nova vai para o `HANDOFF.md` na mesma sessão — não narrar no chat.
5. **Brief pronto para modelo caro**: quem prepara a fatia (brief de escopo,
   contrato, comando de verificação) pode ser um modelo barato; o modelo de
   alta janela/consumo só recebe o brief e executa. Exploração aberta é o que mais queima tokens.

## 2. Unidade de sessão e checkpoints

- **Unidade** = menor passo verificável: uma sub-entrega de fatia com teste ao fim.
  Alvo prático: ≤1 fatia pequena, ou metade de uma fatia grande, por sessão —
  sempre cabendo com folga na janela disponível (não planejar unidade que só
  fecha "se der tempo").
- **Checkpoint** = commit na branch (pode ser `wip:`) com o estado verde
  **ou** quebrado-declarado no `HANDOFF.md` (comando que falha + saída colada).
  Pausa no meio de uma unidade sem checkpoint é proibida: ou termina a
  sub-unidade, ou volta ao checkpoint anterior.
- Fatia marcada como feita só com: testes verdes + evidência na `PARITY.md`.

## 3. Protocolo de pausa (limite próximo ou sessão acabando)

1. Parar no próximo ponto de checkpoint — não no meio de uma edição.
2. Atualizar o `HANDOFF.md`: estado, último comando+resultado, **próximo passo exato**.
3. Commitar o checkpoint (incluindo o `HANDOFF.md` atualizado).
4. Linha de log de uma frase no `HANDOFF.md` (data, modelo, unidade, resultado).

## 4. Protocolo de retomada (qualquer modelo, inclusive outro)

1. Ler **só** `HANDOFF.md` + a fatia atual do `MIGRATION_PLAN.md`.
2. Conferir o estado com comandos baratos: `git status --short`, `git log -3 --oneline`
   e o teste-checagem nomeado no handoff. Divergiu do handoff? Investigar antes de codar.
3. Executar o "próximo passo exato" do handoff. Não replanejar a migração.

## 5. Alocação por janela e dificuldade

- Janela curta/escassa (restante das 5h do Codex, ou modelo de alto consumo):
  unidades mecânicas e bem-briefadas (CRUD seguindo padrão de `notes`, contrato,
  docs, scripts).
- Janela cheia: fatias difíceis (F3 frente/concorrência, F1 auth, F10 corte).
- Troca de modelo só acontece em checkpoint. Se o limite cair no meio, vale o
  §3 retroativamente na retomada: primeiro reconciliar estado (§4.2), nunca assumir.

## 6. Template do relatório de sessão (colar no fim da sessão)

```markdown
Sessão <data> (<modelo>): unidade <F#/subpasso>
Feito: <o quê> | Verificação: <comando> -> <resultado curto>
Checkpoint: <hash> | Próximo: <passo exato do HANDOFF>
```
