use crate::auth::{cache::ApiKeyCache, firebase};
use crate::error::{FaultReportError, Result};
use crate::modules::{alert, error_capture, projects, storage};
use actix_web::{web, HttpRequest, HttpResponse, Responder};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

const LIST_LIMIT: i64 = 100;

#[derive(Deserialize)]
pub struct CreateProjectRequest {
    pub name: String,
}

fn bearer(req: &HttpRequest) -> Option<&str> {
    req.headers()
        .get("Authorization")?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

/// Check the request's API key belongs to the project named in the URL.
async fn authorize(
    pool: &PgPool,
    cache: &ApiKeyCache,
    req: &HttpRequest,
    project_id: Uuid,
) -> Result<()> {
    let key = bearer(req).ok_or(FaultReportError::InvalidApiKey)?;
    if cache.validate_key(pool, key).await? != project_id {
        return Err(FaultReportError::Unauthorized);
    }
    Ok(())
}

pub async fn health(pool: web::Data<PgPool>) -> impl Responder {
    match sqlx::query("SELECT 1").execute(pool.get_ref()).await {
        Ok(_) => HttpResponse::Ok().json(json!({ "status": "healthy" })),
        Err(_) => HttpResponse::ServiceUnavailable().json(json!({ "status": "unhealthy" })),
    }
}

pub async fn create_project(
    pool: web::Data<PgPool>,
    req: HttpRequest,
    body: web::Json<CreateProjectRequest>,
) -> Result<HttpResponse> {
    let token = bearer(&req).ok_or(FaultReportError::Unauthorized)?;
    let user = firebase::verify_firebase_token(token).await?;
    let user_id = projects::ensure_user(&pool, &user.uid, &user.email).await?;
    projects::check_project_limit(&pool, user_id).await?;
    let (project_id, api_key) = projects::create_project(&pool, user_id, &body.name).await?;

    Ok(HttpResponse::Created().json(json!({ "project_id": project_id, "api_key": api_key })))
}

pub async fn submit_error(
    pool: web::Data<PgPool>,
    cache: web::Data<ApiKeyCache>,
    alerter: web::Data<alert::Alerter>,
    req: HttpRequest,
    path: web::Path<Uuid>,
    raw_error: web::Json<error_capture::RawError>,
) -> Result<HttpResponse> {
    let project_id = path.into_inner();
    authorize(&pool, &cache, &req, project_id).await?;

    if !storage::consume_rate_limit(&pool, project_id).await? {
        return Err(FaultReportError::RateLimitExceeded);
    }

    let error = error_capture::normalize(&raw_error)?;
    let (error_id, count) = storage::persist(&pool, project_id, &error).await?;

    // The error is already stored, so a failed alert must not fail the request.
    let hash = error.hash.clone();
    tokio::spawn(async move {
        if let Err(e) = alerter
            .alert_on_spike(&pool, project_id, error_id, count, &error)
            .await
        {
            tracing::error!("alerting failed: {e}");
        }
    });

    Ok(HttpResponse::Created().json(json!({
        "id": error_id,
        "hash": hash,
        "was_duplicate": count > 1,
        "count": count
    })))
}

pub async fn list_errors(
    pool: web::Data<PgPool>,
    cache: web::Data<ApiKeyCache>,
    req: HttpRequest,
    path: web::Path<Uuid>,
) -> Result<HttpResponse> {
    let project_id = path.into_inner();
    authorize(&pool, &cache, &req, project_id).await?;

    let errors = storage::list_errors(&pool, project_id, LIST_LIMIT).await?;
    Ok(HttpResponse::Ok().json(json!({ "errors": errors })))
}

pub async fn get_error(
    pool: web::Data<PgPool>,
    cache: web::Data<ApiKeyCache>,
    req: HttpRequest,
    path: web::Path<(Uuid, Uuid)>,
) -> Result<HttpResponse> {
    let (project_id, error_id) = path.into_inner();
    authorize(&pool, &cache, &req, project_id).await?;

    let error = storage::get_error(&pool, project_id, error_id)
        .await?
        .ok_or(FaultReportError::NotFound)?;
    Ok(HttpResponse::Ok().json(error))
}
