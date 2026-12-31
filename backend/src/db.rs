use anyhow::{Context, Result};
use sqlx::{
    migrate,
    postgres::{PgConnectOptions, PgPoolOptions},
    ConnectOptions, PgPool,
};
use std::time::Duration;

pub async fn create_pool(database_url: &str) -> Result<PgPool> {
    let options: PgConnectOptions = database_url.parse()?;

    // On its own connection, as a migration may outlast the statement timeout.
    let mut conn = options.connect().await?;
    migrate!("./migrations")
        .run(&mut conn)
        .await
        .context("failed to run migrations")?;

    // Fail quickly if the database is stuck, rather than piling up requests.
    Ok(PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with(options.options([("statement_timeout", "10s")]))
        .await?)
}
