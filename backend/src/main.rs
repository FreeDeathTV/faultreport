use actix_web::{web, App, HttpServer};
use anyhow::{bail, Context, Result};
use faultreport::{
    auth::cache::ApiKeyCache, config::Config, db, modules::alert::Alerter, modules::projects,
    orchestrator,
};
use std::time::Duration;
use uuid::Uuid;

const USAGE: &str = "Usage:
  faultreport                          start the server
  faultreport create-project <name>    create a project and print its API key
  faultreport rotate-key <project-id>  replace a project's API key";

#[actix_web::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if !matches!(args[..], [] | ["create-project", _] | ["rotate-key", _]) {
        bail!("{USAGE}");
    }

    let config = Config::load()?;
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,sqlx=warn".into()),
        )
        .init();

    // Exit if the database is unreachable: nothing works without it, and a
    // supervisor such as Docker can then restart us.
    let pool = db::create_pool(&config.database_url)
        .await
        .context("could not connect to the database")?;

    match args[..] {
        ["create-project", name] => {
            let user_id = projects::ensure_user(&pool, "local-cli", "").await?;
            let (project_id, api_key) = projects::create_project(&pool, user_id, name).await?;
            println!("Project ID: {project_id}\nAPI key:    {api_key}\n\nThe key is not stored and cannot be shown again.");
            return Ok(());
        }
        ["rotate-key", id] => {
            let id = Uuid::parse_str(id).context("project id must be a UUID")?;
            let api_key = projects::rotate_api_key(&pool, id).await?;
            println!("New API key: {api_key}\n\nA running server may accept the old key for up to 5 minutes.");
            return Ok(());
        }
        _ => {}
    }

    let pool = web::Data::new(pool);
    let cache = web::Data::new(ApiKeyCache::new(Duration::from_secs(300)));
    let alerter = web::Data::new(Alerter::new(config.slack_webhook_url.clone()));

    tracing::info!("FaultReport listening on http://0.0.0.0:8000");
    HttpServer::new(move || {
        App::new()
            .app_data(pool.clone())
            .app_data(cache.clone())
            .app_data(alerter.clone())
            .configure(orchestrator::config(&config))
    })
    .bind("0.0.0.0:8000")?
    .run()
    .await?;

    Ok(())
}
