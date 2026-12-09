# Testes da versão web em Rust

Execute os comandos a partir de `rust/`. O arquivo `rust-toolchain.toml` fixa o Rust em 1.94.1, com Clippy e rustfmt. O Cargo usa o lockfile da workspace.

## Compilador

No Linux, instale rustup e o compilador C da distribuição. No Windows com o toolchain GNU e o MinGW64 do MSYS2, execute em PowerShell:

```powershell
rustup toolchain install 1.94.1-x86_64-pc-windows-gnu --profile minimal --component clippy --component rustfmt
$env:RUSTUP_TOOLCHAIN = '1.94.1-x86_64-pc-windows-gnu'
$env:Path = 'C:\msys64\mingw64\bin;' + $env:Path
rustc -Vv
gcc --version
```

O campo `host` deve ser `x86_64-pc-windows-gnu` nessa configuração. O PATH deve incluir o GCC também durante a execução dos testes.

## Verificações da workspace

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

## Integração com PostgreSQL

O CI inicia um serviço PostgreSQL 16 descartável e roda os testes marcados com `#[ignore]` em uma etapa própria. As suítes de autenticação e notas criam tabelas temporárias na conexão de teste. Use um banco local exclusivo para os testes.

O arquivo `compose.test.yml` inicia PostgreSQL em memória. As suítes de integração inserem seus próprios sistemas, membros e registros sintéticos. Para iniciar o banco com Docker Compose:

```sh
docker compose -f compose.test.yml up --wait -d
```

O CI reaplica o journal PostgreSQL do produto, o hardening histórico e a tabela de sessões Rust em um banco vazio. Para reproduzir essa etapa uma vez por instância local, execute:

```sh
node scripts/test-schema.mjs | docker compose -f compose.test.yml exec -T postgres psql -X --single-transaction -v ON_ERROR_STOP=1 -U postgres -d solara_rust_test
```

Quando a instância aceitar conexões, configure as variáveis no shell em que executará o Cargo. No PowerShell:

```powershell
$env:SOLARA_TEST_DATABASE_URL = 'postgres://postgres:local_test@127.0.0.1:55438/solara_rust_test'
$env:SOLARA_AUTH_TEST_DB = $env:SOLARA_TEST_DATABASE_URL
```

Em um shell POSIX:

```sh
export SOLARA_TEST_DATABASE_URL='postgres://postgres:local_test@127.0.0.1:55438/solara_rust_test'
export SOLARA_AUTH_TEST_DB="$SOLARA_TEST_DATABASE_URL"
```

Com outro PostgreSQL descartável, substitua o endereço e as credenciais pelos da instância local.

```sh
cargo test --locked --workspace -- --ignored
```

Ao terminar, execute `docker compose -f compose.test.yml down`. Os dados em memória desaparecem ao parar o contêiner.

## Notas SSR com Chromium

A partir de `rust/`, aplique o esquema no PostgreSQL descartável descrito acima. Aponte `SOLARA_RUST_DATABASE_URL` para a mesma instância local de `SOLARA_TEST_DATABASE_URL` e inicie o servidor em um terminal:

```sh
cargo run --locked -p solara-server
```

Em outro terminal, também em `rust/`, instale o navegador e execute o cenário:

```sh
npm install --prefix target/browser-qa --no-save --package-lock=false playwright@1.58.0
node target/browser-qa/node_modules/playwright/cli.js install chromium
node ../docs/rust/scripts/notes-browser.cjs
```

O teste usa `http://127.0.0.1:39180`. Cada execução cadastra duas contas com endereços sintéticos e senhas aleatórias no banco de teste. Ele abre o formulário real de login nas duas sessões, cria notas privadas, verifica a busca com acentos, troca a nota fixada e salva uma edição antiga. Também verifica a preservação de rascunho inválido, a recusa de escrita entre origens e o isolamento das contas na lista, no detalhe e na edição. Ao atingir o limite de cadastros, inicie outra instância descartável com o esquema de teste.
