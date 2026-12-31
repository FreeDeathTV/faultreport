use crate::error::Result;
use sqlx::PgPool;
use std::time::Duration;

const BATCH: i64 = 5_000;

/// Delete old data every hour, for as long as the server runs.
pub async fn run(pool: PgPool, days: i32) {
    let mut hourly = tokio::time::interval(Duration::from_secs(3600));
    loop {
        hourly.tick().await;
        match delete_older_than(&pool, days).await {
            Ok(0) => {}
            Ok(errors) => tracing::info!("deleted {errors} errors not seen for {days} days"),
            Err(e) => tracing::error!("clean-up failed, will retry in an hour: {e}"),
        }
    }
}

/// Delete history older than this, and errors not seen since. Works in batches,
/// so reports are not held up. Returns the number of errors deleted.
pub async fn delete_older_than(pool: &PgPool, days: i32) -> Result<u64> {
    in_batches(
        pool,
        days,
        "DELETE FROM ledger WHERE id IN (
           SELECT id FROM ledger WHERE created_at < NOW() - make_interval(days => $1) LIMIT $2)",
    )
    .await?;
    in_batches(
        pool,
        days,
        "DELETE FROM alert_dedup WHERE id IN (
           SELECT id FROM alert_dedup
           WHERE last_alert_at < NOW() - make_interval(days => $1) LIMIT $2)",
    )
    .await?;
    in_batches(
        pool,
        days,
        "DELETE FROM errors WHERE id IN (
           SELECT id FROM errors e WHERE last_seen_at < NOW() - make_interval(days => $1)
           AND NOT EXISTS (SELECT 1 FROM ledger WHERE error_id = e.id)
           LIMIT $2 FOR UPDATE SKIP LOCKED)",
    )
    .await
}

async fn in_batches(pool: &PgPool, days: i32, sql: &'static str) -> Result<u64> {
    let mut total = 0;
    loop {
        let deleted = sqlx::query(sql)
            .bind(days)
            .bind(BATCH)
            .execute(pool)
            .await?
            .rows_affected();
        total += deleted;
        if deleted < BATCH as u64 {
            return Ok(total);
        }
    }
}
