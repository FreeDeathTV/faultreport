use crate::api_key::{generate_api_key, hash_api_key};
use crate::error::{FaultReportError, Result};
use sqlx::{FromRow, PgPool};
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

/// What a key gives access to.
#[derive(Clone, Copy, FromRow)]
pub struct KeyAccess {
    pub project_id: Uuid,
    pub number: i64,
    /// False for report keys, which can only send errors.
    pub full: bool,
}

pub async fn check_key(pool: &PgPool, key: &str) -> Result<KeyAccess> {
    let found = sqlx::query_as(
        "SELECT id AS project_id, number, TRUE AS full FROM projects
         WHERE api_key_hash = $1 AND api_key_salt = '' AND revoked_at IS NULL
         UNION ALL
         SELECT id, number, FALSE FROM projects WHERE report_key = $2 AND revoked_at IS NULL",
    )
    .bind(hash_api_key(key, ""))
    .bind(key)
    .fetch_optional(pool)
    .await?;
    if let Some(access) = found {
        return Ok(access);
    }

    // Keys made by older versions can only be checked against each salt.
    let rows: Vec<(Uuid, i64, String, String)> = sqlx::query_as(
        "SELECT id, number, api_key_hash, api_key_salt FROM projects
         WHERE api_key_salt <> '' AND revoked_at IS NULL",
    )
    .fetch_all(pool)
    .await?;

    rows.into_iter()
        .find(|(_, _, hash, salt)| hash_api_key(key, salt) == *hash)
        .map(|(project_id, number, _, _)| KeyAccess {
            project_id,
            number,
            full: true,
        })
        .ok_or(FaultReportError::InvalidApiKey)
}

#[derive(FromRow)]
pub struct Project {
    pub name: String,
    pub number: i64,
    pub report_key: String,
}

impl Project {
    /// The address, including the report key, that Sentry's SDKs are set up with.
    pub fn dsn(&self, public_url: &str) -> String {
        let (scheme, host) = public_url
            .split_once("://")
            .unwrap_or(("https", public_url));
        format!("{scheme}://{}@{host}/{}", self.report_key, self.number)
    }
}

pub async fn get_project(pool: &PgPool, project_id: Uuid) -> Result<Project> {
    sqlx::query_as("SELECT name, number, report_key FROM projects WHERE id = $1")
        .bind(project_id)
        .fetch_optional(pool)
        .await?
        .ok_or(FaultReportError::NotFound)
}

/// Replace a project's report key, for example if it is being abused.
pub async fn rotate_report_key(pool: &PgPool, project_id: Uuid) -> Result<Project> {
    sqlx::query_as(
        "UPDATE projects SET report_key = DEFAULT WHERE id = $1
         RETURNING name, number, report_key",
    )
    .bind(project_id)
    .fetch_optional(pool)
    .await?
    .ok_or(FaultReportError::NotFound)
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
