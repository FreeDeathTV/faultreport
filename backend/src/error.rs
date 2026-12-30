use actix_web::{http::StatusCode, HttpResponse, ResponseError};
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
    #[error("Unauthorized")]
    Unauthorized,
    #[error("Not found")]
    NotFound,
}

impl ResponseError for FaultReportError {
    fn status_code(&self) -> StatusCode {
        match self {
            Self::Validation(_) => StatusCode::BAD_REQUEST,
            Self::RateLimitExceeded => StatusCode::TOO_MANY_REQUESTS,
            Self::InvalidApiKey | Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Database(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn error_response(&self) -> HttpResponse {
        // Log database details server-side; never send them to the client.
        let message = if let Self::Database(e) = self {
            tracing::error!("database error: {e}");
            "Internal server error".to_string()
        } else {
            self.to_string()
        };
        HttpResponse::build(self.status_code()).json(serde_json::json!({ "error": message }))
    }
}
