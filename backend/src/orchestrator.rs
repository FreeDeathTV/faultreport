use crate::error::FaultReportError;
use crate::handlers;
use actix_cors::Cors;
use actix_web::{error::JsonPayloadError, http::header, middleware::DefaultHeaders, web};

/// Largest report accepted by our own API. Its stack is cut well below this.
const MAX_BODY_BYTES: usize = 256 * 1024;
/// Largest report accepted from Sentry's SDKs, after decompression. They send
/// more, most of which is not kept.
const MAX_SENTRY_BYTES: usize = 1024 * 1024;

pub fn config(cfg: &mut web::ServiceConfig) {
    // Any website may call the API, as it has to in order to report errors.
    // Access depends on the key in each request, never on cookies.
    let cors = Cors::default()
        .allow_any_origin()
        .send_wildcard()
        .allowed_methods(vec!["GET", "POST"])
        .allow_any_header()
        .expose_headers([header::RETRY_AFTER])
        .max_age(3600);

    let security_headers = DefaultHeaders::new()
        .add(("Content-Security-Policy", "default-src 'none'"))
        .add(("X-Content-Type-Options", "nosniff"))
        .add(("X-Frame-Options", "DENY"));

    cfg.service(
        web::scope("/api")
            .app_data(web::PayloadConfig::new(MAX_SENTRY_BYTES))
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
            .route("/projects/{id}", web::get().to(handlers::get_project))
            .route(
                "/projects/{id}/errors",
                web::post().to(handlers::submit_error),
            )
            .route(
                "/projects/{id}/errors",
                web::get().to(handlers::list_errors),
            )
            .route(
                "/projects/{id}/errors/{error_id}",
                web::get().to(handlers::get_error),
            )
            .route(
                "/projects/{id}/errors/{error_id}/status",
                web::post().to(handlers::set_status),
            )
            // The addresses Sentry's SDKs use.
            .route(
                "/{number}/envelope/",
                web::post().to(handlers::sentry_envelope),
            )
            .route("/{number}/store/", web::post().to(handlers::sentry_store)),
    );
}
