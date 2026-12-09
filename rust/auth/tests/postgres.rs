use solara_auth::{authenticate, login, logout};
use sqlx::postgres::PgPoolOptions;
use std::net::Ipv4Addr;

#[test]
#[ignore = "requires a disposable local PostgreSQL database in SOLARA_AUTH_TEST_DB"]
fn bcrypt_session_lifecycle_and_durable_limits() {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let url = std::env::var("SOLARA_AUTH_TEST_DB").expect("set disposable database URL");
        let pool = PgPoolOptions::new().max_connections(1).connect(&url).await.unwrap();
        // Every query below uses this connection's private temporary tables.
        sqlx::raw_sql("CREATE TEMP TABLE systems(id text PRIMARY KEY,email text,password_hash text,account_type text,suspended_at timestamptz);
            CREATE TEMP TABLE rate_limits(key text PRIMARY KEY,count int,reset_at timestamptz);
            CREATE TEMP TABLE rust_sessions(token_digest bytea PRIMARY KEY,system_id text,expires_at timestamptz)").execute(&pool).await.unwrap();
        let hash = bcrypt::hash("sample password",4).unwrap();
        sqlx::query("insert into systems values('one','system@example.test',$1,'system',null)").bind(hash).execute(&pool).await.unwrap();
        let ip=Ipv4Addr::LOCALHOST.into();
        let cookie=login(&pool,ip," SYSTEM@example.test ","sample password").await.ok().flatten().unwrap().set_cookie();
        let (_,token)=cookie.split(';').next().unwrap().split_once('=').unwrap();
        assert_eq!(authenticate(&pool,token).await.ok().flatten().unwrap().system_id,"one");
        sqlx::query("update systems set suspended_at=now()").execute(&pool).await.unwrap();
        assert!(matches!(authenticate(&pool,token).await,Ok(None)));
        sqlx::query("update systems set suspended_at=null").execute(&pool).await.unwrap();
        assert!(logout(&pool,token).await.is_ok());
        assert!(matches!(authenticate(&pool,token).await,Ok(None)));
        for _ in 0..9 {
            assert!(matches!(login(&pool,ip,"system@example.test","wrong").await,Ok(None)));
        }
        assert!(matches!(login(&pool,ip,"system@example.test","sample password").await,Ok(None)));
    });
}
