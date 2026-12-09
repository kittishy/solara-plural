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

O arquivo `compose.test.yml` inicia PostgreSQL em memória. Os casos em `auth/tests/` e `store/tests/` inserem seus próprios sistemas, membros e registros sintéticos. Para iniciar o banco com Docker Compose:

```sh
docker compose -f compose.test.yml up --wait -d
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
