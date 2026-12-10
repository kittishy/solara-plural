# STREAM_PROOF.md — Long-lived SSE (`GET /api/notifications/stream`) local proof (2026-12-10)

Prova comportamental do binário Rust **atual** de `GET /api/notifications/stream` rodando localmente contra PostgreSQL descartável — este é o comportamento que uma hospedagem tipo Vercel precisa preservar (stream chunked sem buffer, frames flushados na hora, conexão longa com auto-close em ~55s). Código de referência: `rust/server/src/notifications_stream_http.rs` (produtor `produce`, linhas 203–270; heartbeat/auto-close constantes linhas 65–70) e contrato TS `app/api/notifications/stream/route.ts`.

## Ambiente (medido, não herdado)

| Item | Valor |
|---|---|
| Worktree Rust | `C:\Users\isand\.codex\worktrees\rust-web\solara-plural` |
| Build | `cargo build --locked --manifest-path rust/Cargo.toml -p solara-server` (env GNU/MSYS2 abaixo) → `Finished dev profile in 0.92s`, **exit 0** (cache quente: nenhuma recompilação; binário `rust/target/debug/solara-server.exe`, 544.489.544 bytes, mtime `2026-12-09T18:00:50-03:00`) |
| PostgreSQL descartável | `127.0.0.1:55433`, banco `solara_stream_qa` (drop/create; nada de produção tocado) — `31` tabelas públicas, `rust_sessions` 0 linhas após o setup |
| Server | `SOLARA_RUST_DATABASE_URL=postgres://postgres:***@127.0.0.1:55433/solara_stream_qa`, `PORT=39184`, `SOLARA_BIND_HOST=127.0.0.1`; PID 24720; probe sem cookie `GET /api/members` → `401 {"success":false,"error":"Unauthorized"}` |
| Harness | `%TEMP%\solara-stream-qa\setup-db.mjs` (pg de `%TEMP%\solara-maintenance-qa\node_modules\pg`), `combined-schema.sql` via `cmd /c "node rust\scripts\test-schema.mjs > …"` + reaplicação de `rust/auth/sql/sessions.sql`; `stream-run.mjs` (spawna `curl.exe`, carimba cada linha recebida) + payloads `*.json`; timelines em `stream1-timeline.txt` / `stream2-timeline.txt` |
| Contas sintéticas | A `stream-a@sample.test` / B `stream-b@sample.test` (senhas sintéticas descartáveis); register `201`, login `204` + cookie `__Host-solara_session` em jar curl (`%TEMP%\solara-stream-qa\jar-a.txt` / `jar-b.txt`) |

Armadilha registrada (não é defeito do servidor): JSON inline com `curl -d "{...}"` via PowerShell 5.1 chegou mangled ao servidor (`400 Invalid JSON payload` no register; `Failed to parse the request body as JSON` no login). Corrigido usando arquivos de payload com `--data-binary @arquivo.json` — todos os resultados abaixo são dessa segunda tentativa.

## Timeline de frames — conexão principal

Comando efetivo (spawnado pelo harness, que dispara o gatilho 3s após o `ready`):

```
curl.exe -N --max-time 75 -s -D stream-main.headers.txt -b jar-a.txt http://127.0.0.1:39184/api/notifications/stream
```

`T+` = segundos desde o spawn do curl (precisão de milissegundos no harness; linhas do mesmo chunk compartilham o carimbo).

| T+ (s) | Frame / evento | Delta |
|---|---|---|
| 0.000 | START (spawn do curl) | — |
| 0.029 | `retry: 1000` + blank | preamble imediato |
| 0.029 | `event: ready` / `data: {}` + blank | +0.000s após `retry` |
| 3.037 | **TRIGGER**: `POST /api/friends` com jar B (`{"email":"stream-a@sample.test","message":"synthetic SSE trigger friend request B to A"}`) | ready +3.008s |
| 3.104 | `event: notification` / `data: {"id":"ac9f77b989594d89a8dbc1ffca2e4e3b","type":"friend_request_received","title":"New friend request","body":"Stream QA System B wants to connect: \"synthetic SSE trigger friend request B to A\"","createdAt":"2026-12-10T13:52:37.867Z"}` + blank | **trigger +0.067s** |
| 3.108 | TRIGGER done: curl exit 0, `HTTP:201`, `{"success":true,"data":{"requestId":"1dc255e73fe247daa381b177d4cb5b1b","createdAt":"2026-12-10T13:52:37.867Z","to":{"id":"7cda8b485534f649389a7c95a04a24e7","name":"Stream QA System A","accountType":"system"}}}` | frame chegou **antes** de a resposta HTTP do POST terminar de ser registrada — publish dentro da criação |
| 28.106 | `: heartbeat` + blank | notification +25.002s (ver Desvio D1) |
| 53.111 | `: heartbeat` + blank | heartbeat anterior +25.005s |
| 55.037 | **curl CLOSE exit=0** (EOF limpo do servidor, não timeout do curl) | ready +55.008s; heartbeat nº2 +1.926s |

Nenhum outro frame entre 3.104s e o close — em particular, **sem duplicata** da notificação no tick de poll de ~30s (o poll relê a linha pelo cursor de conexão em `list_since` e `send_notification` deduplica por `seenIds`, `notifications_stream_http.rs:275-293`).

### Broker instantâneo vs. poll de 30s

A notificação chegou **67ms após o início do POST** que a criou e ~3.1s após a conexão — portanto pelo **broker in-processo** (`solara_store::notification_stream::publish_notification` no site de criação do pedido de amizade, `rust/store/src/friends.rs:953`), não pelo poll de 30s (primeiro tick só ~30s após a subscrição). O `createdAt` do frame (`2026-12-10T13:52:37.867Z`) é byte-idêntico ao `createdAt` do `201` do POST. Payload com exatamente as 5 chaves do contrato TS: `id, type, title, body, createdAt`.

## Headers recebidos (conexão principal, `-D stream-main.headers.txt`)

```
HTTP/1.1 200 OK
content-type: text/event-stream
cache-control: no-cache, no-transform
connection: keep-alive
x-accel-buffering: no
transfer-encoding: chunked
date: Thu, 10 Dec 2026 13:52:34 GMT
```

Aditivos do middleware global (todas as respostas do server, não específicos do SSE): `x-content-type-options: nosniff`, `content-security-policy: default-src 'self'; …`, `strict-transport-security`, `x-frame-options: DENY`, `referrer-policy: same-origin`, `permissions-policy`, `cross-origin-opener-policy: same-origin`. Os 4 headers do contrato TS (`route.ts:139-144`) estão presentes byte a byte.

Probe sem autenticação (controle): `curl -s -i --max-time 5 …/api/notifications/stream` → `401 Unauthorized`, corpo texto puro `Unauthorized` — igual ao TS (`route.ts:35-37`).

## Reconnect após o auto-close

Segunda conexão com o mesmo jar A, cortada pelo próprio curl (prova só do `ready` fresco, sem esperar mais 55s):

```
curl.exe -N --max-time 8 -s -D stream-reconnect.headers.txt -b jar-a.txt http://127.0.0.1:39184/api/notifications/stream
```

| T+ (s) | Frame / evento |
|---|---|
| 0.033 | `retry: 1000`, `event: ready`, `data: {}` |
| 8.039 | curl CLOSE **exit=28** (= `--max-time` do cliente, esperado — o servidor **não** fechou; contraste com exit=0 aos 55.037s da conexão principal) |

Headers da reconexão idênticos aos da primeira (incl. `date: Thu, 10 Dec 2026 13:53:36 GMT`).

## Veredito vs. contrato TS

| Item do contrato | TS (`route.ts`) | Medido (Rust local) | Status |
|---|---|---|---|
| `retry: 1000` inicial | linha 128 | `retry: 1000` em T+0.029s | ✅ |
| `ready` com `{}` | linha 129 | `event: ready` + `data: {}` em T+0.029s (e T+0.033s na reconexão) | ✅ |
| `: heartbeat` a cada 25s | `setInterval` absoluto, linha 112 | intervalos heartbeat→heartbeat de 25.005s; **primeiro** heartbeat aos 28.106s porque a notificação de 3.104s resetou o timer idle do axum `KeepAlive` (ver D1) | ⚠️ desvio menor |
| Auto-close em 55s | `setTimeout 55_000`, linha 114 | EOF limpo (curl exit 0) em ready+55.008s | ✅ |
| `notification` com `{id,type,title,body,createdAt}` | linha 67 | payload idêntico em forma e valores; entrega por broker em 67ms | ✅ |
| Headers SSE (content-type/cache-control/connection/x-accel-buffering) | linhas 139-144 | presentes byte a byte + `transfer-encoding: chunked` | ✅ (aditivos globais à parte) |
| 401 sem sessão | linhas 35-37 | `401` texto puro `Unauthorized` | ✅ |
| Poll DB 30s como rede de segurança cross-instance | linhas 75-111 | não exercitado cross-instance (processo único); dedupe broker↔poll evidenciado pela ausência de duplicata no tick de ~30s | ⚠️ parcial (por desenho do ensaio) |

**Veredito: o comportamento long-lived do binário atual casa com o contrato TS** (`retry: 1000`, `ready`, heartbeat decaindo em cadência de 25s, auto-close em 55s com EOF limpo), com um desvio menor e funcionalmente benigno no instante do primeiro heartbeat (D1). O que a hospedagem precisa preservar, medido aqui: conexão mantida aberta e **flush por frame** (ready em 29ms, notificação em 67ms do publish, heartbeat pontual), `cache-control: no-cache, no-transform` + `x-accel-buffering: no` + `transfer-encoding: chunked` efetivamente não-bufferizados, e duração contínua de ~55s por conexão (desenhada para caber sob o cap de 60s do Vercel, `route.ts:21-23`). Qualquer camada (proxy/compressão/plataforma) que bufferize a resposta atrasaria ou coalesceria esses frames — esse é exatamente o modo de falha a vigiar no deploy.

## Desvios e observações

- **D1 (menor): primeiro heartbeat deslocado.** TS usa `setInterval(25s)` absoluto; Rust usa axum `KeepAlive::interval(25s)` (`notifications_stream_http.rs:184-188`), que é um timer de **idle**: qualquer frame (`notification` aos 3.104s) o reinicia. Resultado medido: primeiro `: heartbeat` em 28.106s (= notification +25.002s), segundo em 53.111s (+25.005s). O silêncio máximo na conexão nunca passa de ~25s — a finalidade do heartbeat (não deixar proxy matar a conexão ociosa) está preservada; só muda a fase.
- Nenhum outro desvio: nenhum frame duplicado, nenhum frame fora de ordem, nenhum erro nos logs do servidor (`rust.err.log`/`rust.out.log` vazios ao fim), nenhum truncamento (`transfer-encoding: chunked` completo até o EOF dos 55s).
- Não exercitado neste ensaio: entrega cross-instance pelo poll de 30s (exige 2 processos/instâncias — aqui o caminho provado é o broker; o poll só aparece como ausência de duplicata), comportamento sob o runtime real do Vercel (a prova é local por desenho — é a linha de base que o deploy deve reproduzir), nem reconnect automático de `EventSource` em browser (a reconexão foi provada com um segundo curl).

## Higiene pós-ensaio

Server encerrado pelo PID (24720); porta 39184 confirmada down (`curl` exit 7, connect refused). Banco descartável `solara_stream_qa` permanece apenas local em `127.0.0.1:55433`. Nenhum arquivo-fonte tocado; artefatos do ensaio só em `%TEMP%\solara-stream-qa\` (`setup-db.mjs`, `stream-run.mjs`, payloads/jars sintéticos, `stream1-timeline.txt`, `stream2-timeline.txt`, headers).

## Homologação Vercel com banco · 10 de dezembro de 2026

Em `solara-rust-db-qa2.vercel.app`, a mesma sessão sintética abriu dois GETs consecutivos a `/api/notifications/stream`. Após cada `ready`, um remetente sintético diferente publicou um convite. A sonda recebeu um frame `notification` e dois heartbeats em cada conexão; ambas terminaram por EOF, após 55.803 ms e 55.752 ms respectivamente. O segundo GET foi aberto explicitamente pela sonda; não testa reconexão automática do `EventSource` nem replay de eventos publicados durante a desconexão.

## Comandos centrais

```powershell
$env:Path='C:/msys64/mingw64/bin;'+$env:Path; $env:RUSTUP_TOOLCHAIN='1.94.1-x86_64-pc-windows-gnu'
cargo build --locked --manifest-path rust/Cargo.toml -p solara-server   # Finished in 0.92s, exit 0
cmd /c "node rust\scripts\test-schema.mjs > %TEMP%\solara-stream-qa\combined-schema.sql"
node $env:TEMP\solara-stream-qa\setup-db.mjs                             # created db solara_stream_qa; 31 tabelas
# server: PORT=39184 SOLARA_BIND_HOST=127.0.0.1 SOLARA_RUST_DATABASE_URL=postgres://postgres:***@127.0.0.1:55433/solara_stream_qa
curl.exe -s -X POST http://127.0.0.1:39184/api/register     -H "Content-Type: application/json" --data-binary "@register-a.json"  # 201
curl.exe -s -c jar-a.txt -X POST http://127.0.0.1:39184/api/auth/login -H "Content-Type: application/json" --data-binary "@login-a.json"  # 204
node $env:TEMP\solara-stream-qa\stream-run.mjs main        # curl -N --max-time 75 (spawn + carimbo por frame + trigger B→A em ready+3s)
node $env:TEMP\solara-stream-qa\stream-run.mjs reconnect   # curl -N --max-time 8
```
