use anyhow::{Context, Result};
use std::env;

pub struct Config {
    pub database_url: String,
    /// Where apps reach this server, used in the address given to SDKs.
    pub public_url: String,
    pub slack_webhook_url: Option<String>,
    /// Errors not seen for this many days are deleted. None keeps everything.
    pub retention_days: Option<i32>,
}

impl Config {
    pub fn load() -> Result<Self> {
        dotenv::dotenv().ok();

        let days = setting("RETENTION_DAYS").unwrap_or_else(|| "90".to_string());
        let days: i32 = days
            .parse()
            .ok()
            .filter(|days| (0..=36_500).contains(days))
            .context("RETENTION_DAYS must be a number of days, or 0 to keep everything")?;

        Ok(Self {
            database_url: setting("DATABASE_URL").context("DATABASE_URL must be set")?,
            public_url: setting("PUBLIC_URL")
                .unwrap_or_else(|| "http://localhost:8000".to_string())
                .trim_end_matches('/')
                .to_string(),
            slack_webhook_url: setting("SLACK_WEBHOOK_URL"),
            retention_days: (days > 0).then_some(days),
        })
    }
}

fn setting(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}
