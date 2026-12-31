use crate::api_key::{generate_api_key, hash_api_key};
use crate::error::{FaultReportError, Result};
use sqlx::PgPool;
use uuid::Uuid;

const MAX_PROJECTS_PER_USER: i64 = 10;

/// Return the id for a login, creating the user on first sight.
pub async fn ensure_user(pool: &PgPool, uid: &str, email: &str) -> Result<Uuid> {
    Ok(sqlx::query_scalar(
        "INSERT INTO users (firebase_uid, email) VALUES ($1, $2)
         ON CONFLICT (firebase_uid) DO UPDATE SET email = EXCLUDED.email
         RETURNING id",
    )
    .bind(uid)
    .bind(email)
    .fetch_one(pool)
    .await?)
}

/// Fail if the user already has as many projects as one login may create.
pub async fn check_project_limit(pool: &PgPool, user_id: Uuid) -> Result<()> {
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM projects WHERE created_by_user_id = $1")
            .bind(user_id)
            .fetch_one(pool)
            .await?;
    if count >= MAX_PROJECTS_PER_USER {
        return Err(FaultReportError::Validation(
            "Maximum project limit reached".to_string(),
        ));
    }
    Ok(())
}

/// Create a project, returning its id and its API key. Only a hash of the key
/// is stored.
pub async fn create_project(pool: &PgPool, user_id: Uuid, name: &str) -> Result<(Uuid, String)> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 255 {
        return Err(FaultReportError::Validation(
            "Project name must be 1 to 255 characters".to_string(),
        ));
    }

    let (key, hash) = new_key();
    let project_id = sqlx::query_scalar(
        "INSERT INTO projects (created_by_user_id, name, api_key_hash, api_key_salt)
         VALUES ($1, $2, $3, '') RETURNING id",
    )
    .bind(user_id)
    .bind(name)
    .bind(hash)
    .fetch_one(pool)
    .await?;

    Ok((project_id, key))
}

/// Return the id of the project the key belongs to.
pub async fn verify_api_key(pool: &PgPool, key: &str) -> Result<Uuid> {
    let found = sqlx::query_scalar(
        "SELECT id FROM projects WHERE api_key_hash = $1 AND api_key_salt = '' AND revoked_at IS NULL",
    )
    .bind(hash_api_key(key, ""))
    .fetch_optional(pool)
    .await?;
    if let Some(id) = found {
        return Ok(id);
    }

    // Keys made by older versions can only be checked against each salt.
    let rows: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT id, api_key_hash, api_key_salt FROM projects
         WHERE api_key_salt <> '' AND revoked_at IS NULL",
    )
    .fetch_all(pool)
    .await?;

    rows.into_iter()
        .find(|(_, hash, salt)| hash_api_key(key, salt) == *hash)
        .map(|(id, _, _)| id)
        .ok_or(FaultReportError::InvalidApiKey)
}

/// Replace a project's API key, returning the new one.
pub async fn rotate_api_key(pool: &PgPool, project_id: Uuid) -> Result<String> {
    let (key, hash) = new_key();
    let updated =
        sqlx::query("UPDATE projects SET api_key_hash = $1, api_key_salt = '' WHERE id = $2")
            .bind(hash)
            .bind(project_id)
            .execute(pool)
            .await?;

    if updated.rows_affected() == 0 {
        return Err(FaultReportError::NotFound);
    }
    Ok(key)
}

fn new_key() -> (String, String) {
    let key = generate_api_key();
    let hash = hash_api_key(&key, "");
    (key, hash)
}
