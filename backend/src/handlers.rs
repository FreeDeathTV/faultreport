use crate::auth::{cache::KeyCache, firebase};
use crate::config::Config;
use crate::error::{FaultReportError, Result};
use crate::modules::error_capture::{self, NormalizedError};
use crate::modules::projects::KeyAccess;
use crate::modules::storage::{self, Status};
use crate::modules::{alert, projects, sentry};
use actix_web::{web, HttpRequest, HttpResponse, Responder};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

const LIST_LIMIT: i64 = 100;

#[derive(Deserialize)]
pub struct CreateProjectRequest {
    pub name: String,
}

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    pub status: Status,
}

#[derive(Deserialize)]
pub struct StatusRequest {
    pub status: Status,
}

fn bearer(req: &HttpRequest) -> Option<&str> {
    req.headers()
        .get("Authorization")?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

/// Check that the request's key belongs to the project named in the URL.
async fn authorize(
    pool: &PgPool,
    cache: &KeyCache,
    req: &HttpRequest,
    project_id: Uuid,
) -> Result<KeyAccess> {
    let key = bearer(req).ok_or(FaultReportError::InvalidApiKey)?;
    let access = cache.check(pool, key).await?;
    if access.project_id != project_id {
        return Err(FaultReportError::Unauthorized);
    }
    Ok(access)
}

/// As `authorize`, but refuse report keys, which are public.
async fn authorize_full(
    pool: &PgPool,
    cache: &KeyCache,
    req: &HttpRequest,
    project_id: Uuid,
) -> Result<()> {
    if !authorize(pool, cache, req, project_id).await?.full {
        return Err(FaultReportError::ReportOnly);
    }
    Ok(())
}

/// Count, store and alert on one report. Returns the error's id and count.
async fn record(
    pool: &web::Data<PgPool>,
    alerter: web::Data<alert::Alerter>,
    project_id: Uuid,
    error: NormalizedError,
) -> Result<(Uuid, i64)> {
    if !storage::consume_rate_limit(pool, project_id).await? {
        return Err(FaultReportError::RateLimitExceeded);
    }
    let (error_id, count) = storage::persist(pool, project_id, &error).await?;

    // The error is already stored, so a failed alert must not fail the request.
    let pool = pool.clone();
    tokio::spawn(async move {
        if let Err(e) = alerter
            .alert_on_spike(&pool, project_id, error_id, count, &error)
            .await
        {
            tracing::error!("alerting failed: {e}");
        }
    });
    Ok((error_id, count))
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

pub async fn get_project(
    pool: web::Data<PgPool>,
    cache: web::Data<KeyCache>,
    config: web::Data<Config>,
    req: HttpRequest,
    path: web::Path<Uuid>,
) -> Result<HttpResponse> {
    let project_id = path.into_inner();
    authorize_full(&pool, &cache, &req, project_id).await?;

    let project = projects::get_project(&pool, project_id).await?;
    Ok(HttpResponse::Ok().json(json!({
        "name": project.name,
        "dsn": project.dsn(&config.public_url)
    })))
}

pub async fn submit_error(
    pool: web::Data<PgPool>,
    cache: web::Data<KeyCache>,
    alerter: web::Data<alert::Alerter>,
    req: HttpRequest,
    path: web::Path<Uuid>,
    raw_error: web::Json<error_capture::RawError>,
) -> Result<HttpResponse> {
    let project_id = path.into_inner();
    authorize(&pool, &cache, &req, project_id).await?;

    let error = error_capture::normalize(&raw_error)?;
    let hash = error.hash.clone();
    let (error_id, count) = record(&pool, alerter, project_id, error).await?;

    Ok(HttpResponse::Created().json(json!({
        "id": error_id,
        "hash": hash,
        "was_duplicate": count > 1,
        "count": count
    })))
}

/// Sentry's SDKs send their key in a header, or from browsers in the URL.
fn sentry_key(req: &HttpRequest) -> Option<String> {
    let from_header = req
        .headers()
        .get("X-Sentry-Auth")
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Sentry "))
        .and_then(|h| {
            h.split(',')
                .find_map(|part| part.trim().strip_prefix("sentry_key="))
        });
    from_header.map(str::to_string).or_else(|| {
        req.query_string()
            .split('&')
            .find_map(|part| part.strip_prefix("sentry_key="))
            .map(str::to_string)
    })
}

async fn record_sentry(
    pool: web::Data<PgPool>,
    cache: web::Data<KeyCache>,
    alerter: web::Data<alert::Alerter>,
    req: HttpRequest,
    number: i64,
    body: web::Bytes,
    parse: fn(&[u8]) -> Result<Vec<Value>>,
) -> Result<HttpResponse> {
    let key = sentry_key(&req).ok_or(FaultReportError::InvalidApiKey)?;
    let access = cache.check(&pool, &key).await?;
    if access.number != number {
        return Err(FaultReportError::Unauthorized);
    }

    let events = parse(&body)?;
    for event in &events {
        let error = sentry::normalize(event);
        record(&pool, alerter.clone(), access.project_id, error).await?;
    }
    let id = events.first().map(|event| &event["event_id"]);
    Ok(HttpResponse::Ok().json(json!({ "id": id })))
}

pub async fn sentry_envelope(
    pool: web::Data<PgPool>,
    cache: web::Data<KeyCache>,
    alerter: web::Data<alert::Alerter>,
    req: HttpRequest,
    path: web::Path<i64>,
    body: web::Bytes,
) -> Result<HttpResponse> {
    let number = path.into_inner();
    let parse = sentry::events_in_envelope;
    record_sentry(pool, cache, alerter, req, number, body, parse).await
}

/// Used by older SDKs: a single event as JSON.
pub async fn sentry_store(
    pool: web::Data<PgPool>,
    cache: web::Data<KeyCache>,
    alerter: web::Data<alert::Alerter>,
    req: HttpRequest,
    path: web::Path<i64>,
    body: web::Bytes,
) -> Result<HttpResponse> {
    let number = path.into_inner();
    record_sentry(pool, cache, alerter, req, number, body, |body| {
        serde_json::from_slice(body)
            .map(|event| vec![event])
            .map_err(|e| FaultReportError::Validation(e.to_string()))
    })
    .await
}

pub async fn list_errors(
    pool: web::Data<PgPool>,
    cache: web::Data<KeyCache>,
    req: HttpRequest,
    path: web::Path<Uuid>,
    query: web::Query<ListQuery>,
) -> Result<HttpResponse> {
    let project_id = path.into_inner();
    authorize_full(&pool, &cache, &req, project_id).await?;

    let errors = storage::list_errors(&pool, project_id, query.status, LIST_LIMIT).await?;
    Ok(HttpResponse::Ok().json(json!({ "errors": errors })))
}

pub async fn get_error(
    pool: web::Data<PgPool>,
    cache: web::Data<KeyCache>,
    req: HttpRequest,
    path: web::Path<(Uuid, Uuid)>,
) -> Result<HttpResponse> {
    let (project_id, error_id) = path.into_inner();
    authorize_full(&pool, &cache, &req, project_id).await?;

    let error = storage::get_error(&pool, project_id, error_id)
        .await?
        .ok_or(FaultReportError::NotFound)?;
    Ok(HttpResponse::Ok().json(error))
}

pub async fn set_status(
    pool: web::Data<PgPool>,
    cache: web::Data<KeyCache>,
    req: HttpRequest,
    path: web::Path<(Uuid, Uuid)>,
    body: web::Json<StatusRequest>,
) -> Result<HttpResponse> {
    let (project_id, error_id) = path.into_inner();
    authorize_full(&pool, &cache, &req, project_id).await?;

    if !storage::set_status(&pool, project_id, error_id, body.status).await? {
        return Err(FaultReportError::NotFound);
    }
    Ok(HttpResponse::Ok().json(json!({ "status": body.status })))
}
