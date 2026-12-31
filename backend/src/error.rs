use actix_web::{
    http::{header, StatusCode},
    HttpResponse, ResponseError,
};
use thiserror::Error;

pub type Result<T> = std::result::Result<T, FaultReportError>;

#[derive(Error, Debug)]
pub enum FaultReportError {
    #[error("{0}")]
    Validation(String),
    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("Rate limit exceeded")]
    RateLimitExceeded,
    #[error("Invalid API key")]
    InvalidApiKey,
    #[error("This key can only report errors")]
    ReportOnly,
    #[error("Unauthorized")]
    Unauthorized,
    #[error("Request is larger than 256 KB")]
    TooLarge,
    #[error("Not found")]
    NotFound,
}

/// True when the database can't be reached, so retrying later may work.
fn is_unavailable(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::PoolTimedOut | sqlx::Error::Io(_))
}

impl ResponseError for FaultReportError {
    fn status_code(&self) -> StatusCode {
        match self {
            Self::Validation(_) => StatusCode::BAD_REQUEST,
            Self::RateLimitExceeded => StatusCode::TOO_MANY_REQUESTS,
            Self::InvalidApiKey | Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::ReportOnly => StatusCode::FORBIDDEN,
            Self::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Database(e) if is_unavailable(e) => StatusCode::SERVICE_UNAVAILABLE,
            Self::Database(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn error_response(&self) -> HttpResponse {
        // Log database details server-side; never send them to the client.
        let message = if let Self::Database(e) = self {
            tracing::error!("database error: {e}");
            if is_unavailable(e) {
                "Database unavailable, try again shortly".to_string()
            } else {
                "Internal server error".to_string()
            }
        } else {
            self.to_string()
        };
        let mut response = HttpResponse::build(self.status_code());
        if matches!(self, Self::RateLimitExceeded) {
            // The limit resets on the hour. Sentry's SDKs pause until then.
            let seconds = 3600 - chrono::Utc::now().timestamp().rem_euclid(3600);
            response.insert_header((header::RETRY_AFTER, seconds));
        }
        response.json(serde_json::json!({ "error": message }))
    }
}
