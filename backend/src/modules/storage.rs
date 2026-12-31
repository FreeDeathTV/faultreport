use crate::error::Result;
use crate::modules::error_capture::NormalizedError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

pub const MAX_ERRORS_PER_HOUR: i64 = 10_000;

/// Store an occurrence, returning the error's id and its total count.
pub async fn persist(
    pool: &PgPool,
    project_id: Uuid,
    error: &NormalizedError,
) -> Result<(Uuid, i64)> {
    // Rolled back automatically if anything below fails.
    let mut tx = pool.begin().await?;

    // A single upsert, so simultaneous first reports of an error can't clash.
    let (id, count): (Uuid, i64) = sqlx::query_as(
        "INSERT INTO errors (project_id, hash, message, stack, context)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (project_id, hash)
         DO UPDATE SET count = errors.count + 1, last_seen_at = NOW(), status = 'active'
         RETURNING id, count",
    )
    .bind(project_id)
    .bind(&error.hash)
    .bind(&error.message)
    .bind(&error.stack)
    .bind(&error.context)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query("INSERT INTO ledger (project_id, error_id, event_type) VALUES ($1, $2, $3)")
        .bind(project_id)
        .bind(id)
        .bind(if count == 1 { "new_error" } else { "duplicate" })
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok((id, count))
}

/// Count this submission; false once the project is over its hourly limit.
pub async fn consume_rate_limit(pool: &PgPool, project_id: Uuid) -> Result<bool> {
    let count: i64 = sqlx::query_scalar(
        "INSERT INTO rate_limit_tracker AS t (project_id, hour_window, error_count)
         VALUES ($1, date_trunc('hour', NOW()), 1)
         ON CONFLICT (project_id) DO UPDATE SET
           error_count = CASE WHEN t.hour_window = EXCLUDED.hour_window
                              THEN t.error_count + 1 ELSE 1 END,
           hour_window = EXCLUDED.hour_window,
           updated_at = NOW()
         RETURNING error_count",
    )
    .bind(project_id)
    .fetch_one(pool)
    .await?;

    Ok(count <= MAX_ERRORS_PER_HOUR)
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "varchar", rename_all = "lowercase")]
pub enum Status {
    #[default]
    Active,
    /// Dealt with. Becomes active again if the error comes back.
    Resolved,
}

/// An error as listed: without its stack and context, which can be large.
#[derive(Serialize, FromRow)]
pub struct ErrorSummary {
    pub id: Uuid,
    pub hash: String,
    pub message: String,
    pub count: i64,
    pub status: Status,
    pub first_seen_at: DateTime<Utc>,
    pub last_seen_at: DateTime<Utc>,
}

#[derive(Serialize, FromRow)]
pub struct ErrorRecord {
    pub id: Uuid,
    pub hash: String,
    pub message: String,
    pub stack: Option<String>,
    pub context: Option<serde_json::Value>,
    pub count: i64,
    pub status: Status,
    pub first_seen_at: DateTime<Utc>,
    pub last_seen_at: DateTime<Utc>,
}

pub async fn list_errors(
    pool: &PgPool,
    project_id: Uuid,
    status: Status,
    limit: i64,
) -> Result<Vec<ErrorSummary>> {
    Ok(sqlx::query_as(
        "SELECT id, hash, message, count, status, first_seen_at, last_seen_at
         FROM errors WHERE project_id = $1 AND status = $2
         ORDER BY last_seen_at DESC LIMIT $3",
    )
    .bind(project_id)
    .bind(status)
    .bind(limit)
    .fetch_all(pool)
    .await?)
}

pub async fn get_error(
    pool: &PgPool,
    project_id: Uuid,
    error_id: Uuid,
) -> Result<Option<ErrorRecord>> {
    Ok(
        sqlx::query_as("SELECT * FROM errors WHERE project_id = $1 AND id = $2")
            .bind(project_id)
            .bind(error_id)
            .fetch_optional(pool)
            .await?,
    )
}

/// Returns false if there is no such error.
pub async fn set_status(
    pool: &PgPool,
    project_id: Uuid,
    error_id: Uuid,
    status: Status,
) -> Result<bool> {
    let updated = sqlx::query("UPDATE errors SET status = $1 WHERE project_id = $2 AND id = $3")
        .bind(status)
        .bind(project_id)
        .bind(error_id)
        .execute(pool)
        .await?;
    Ok(updated.rows_affected() == 1)
}
