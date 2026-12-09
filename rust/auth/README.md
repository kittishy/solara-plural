# Autenticação web Rust

O adaptador Axum recebe JSON em POST /api/auth/login e POST /api/auth/logout. A resposta de sucesso é 204 com Set-Cookie. Requisições de logout enviam um objeto JSON vazio. Os consumidores dos endpoints autenticados chamam identity e usam exclusivamente o system_id retornado para delimitar leituras e escritas.

## Persistência e compatibilidade

O login consulta sistemas e hashes bcrypt existentes. A limitação usa as mesmas chaves persistentes do cliente atual, com 30 tentativas por IP e 10 por e-mail a cada 15 minutos. O endereço vem do peer autenticado pelo servidor local. Um adaptador serverless precisará de uma fonte confiável de IP da plataforma para preservar limites individuais atrás de proxies. Cookies e senhas devem ser omitidos dos logs.

A sessão contém 32 bytes aleatórios e o banco guarda seu hash SHA-256. Login e consulta verificam suspensão. Logout revoga aquela sessão. A conta excluída remove suas sessões por chave estrangeira. O cookie é host-only, HttpOnly, Secure e SameSite=Lax. A expiração fixa é de 30 dias. As rotas mutáveis devem exigir JSON ou implementar proteção equivalente contra CSRF quando aceitarem formulários. O login depende de uma origem HTTPS ou localhost e o aplicativo não deve permitir CORS com credenciais para origens arbitrárias.

A proposta para o corte requer um novo login, preserva as senhas e usa um cookie distinto do Auth.js para que a aplicação anterior possa ser reativada. A aprovação do corte deve incluir essa decisão. A versão atual de Auth.js utiliza JWT e pode renovar a sessão com o uso.

## Banco isolado

Aplique sql/sessions.sql somente no banco PostgreSQL previsto para o ambiente. O papel do servidor precisa de acesso ao armazenamento de sessões. RLS permanece habilitada e os papéis públicos não devem receber acesso aos hashes de sessão. Insira eventual migração de produção no fluxo de aprovação do corte.

A indisponibilidade de armazenamento no login é reportada como HTTP 503. O adaptador requer PostgreSQL também para validar e revogar sessões. Para manutenção, a rotina já existente pode excluir as sessões com expires_at anterior a now() utilizando o índice de expiração. O job ainda precisa incorporar essa operação. Recuperação de senha, cadastro e permissões administrativas continuam descritos separadamente na matriz de paridade.

## Validação

Rode cargo test --manifest-path rust/auth/Cargo.toml e cargo clippy --manifest-path rust/auth/Cargo.toml --all-targets -- -D warnings. Os testes unitários cobrem o formato e a expiração do cookie. O ensaio de corte requer duas contas, tentativas concorrentes, bloqueio de conta e confirmação de logout no banco isolado.
