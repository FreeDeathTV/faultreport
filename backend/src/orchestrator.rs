use crate::config::Config;
use crate::error::FaultReportError;
use crate::handlers;
use actix_cors::Cors;
use actix_web::{error::JsonPayloadError, http::header, middleware::DefaultHeaders, web};

/// Largest request accepted. A report's stack is cut well below this.
const MAX_BODY_BYTES: usize = 256 * 1024;

pub fn config(config: &Config) -> impl Fn(&mut web::ServiceConfig) + Clone {
    let allowed = config.allowed_origins.clone();
    move |cfg: &mut web::ServiceConfig| {
        let mut cors = Cors::default()
            .allowed_methods(vec!["GET", "POST"])
            .allowed_headers(vec![
                header::AUTHORIZATION,
                header::ACCEPT,
                header::CONTENT_TYPE,
            ])
            .max_age(3600);

        for origin in &allowed {
            cors = cors
                .allowed_origin(&format!("http://{origin}"))
                .allowed_origin(&format!("https://{origin}"));
        }

        let security_headers = DefaultHeaders::new()
            .add(("Content-Security-Policy", "default-src 'self'"))
            .add(("X-Content-Type-Options", "nosniff"))
            .add(("X-Frame-Options", "DENY"));

        cfg.service(
            web::scope("/api")
                .app_data(
                    web::JsonConfig::default()
                        .limit(MAX_BODY_BYTES)
                        .error_handler(|e, _| match e {
                            JsonPayloadError::Overflow { .. }
                            | JsonPayloadError::OverflowKnownLength { .. } => {
                                FaultReportError::TooLarge.into()
                            }
                            e => FaultReportError::Validation(e.to_string()).into(),
                        }),
                )
                .wrap(cors)
                .wrap(security_headers)
                .route("/health", web::get().to(handlers::health))
                .route("/projects", web::post().to(handlers::create_project))
                .route(
                    "/projects/{project_id}/errors",
                    web::post().to(handlers::submit_error),
                )
                .route(
                    "/projects/{project_id}/errors",
                    web::get().to(handlers::list_errors),
                )
                .route(
                    "/projects/{project_id}/errors/{error_id}",
                    web::get().to(handlers::get_error),
                ),
        );
    }
}
