use sqlx::PgPool;

pub(crate) async fn consume(pool: &PgPool, key: &str, limit: i32) -> Result<bool, sqlx::Error> {
    let count: i32 = sqlx::query_scalar(
        "INSERT INTO rate_limits (key, count, reset_at)
         VALUES ($1, 1, now() + interval '15 minutes')
         ON CONFLICT (key) DO UPDATE SET
           count = CASE WHEN rate_limits.reset_at <= now() THEN 1 ELSE rate_limits.count + 1 END,
           reset_at = CASE WHEN rate_limits.reset_at <= now() THEN now() + interval '15 minutes'
                           ELSE rate_limits.reset_at END
         RETURNING count",
    )
    .bind(key)
    .fetch_one(pool)
    .await?;
    Ok(count <= limit)
}
