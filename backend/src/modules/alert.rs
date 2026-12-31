use crate::error::Result;
use crate::modules::error_capture::NormalizedError;
use reqwest::Client;
use serde_json::json;
use sqlx::PgPool;
use std::time::Duration;
use tokio::time::sleep;
use uuid::Uuid;

/// Alert when an error is seen more than this many times in five minutes.
pub const SPIKE_THRESHOLD: i64 = 10;
/// Most alerts per project in five minutes, so an outage can't flood Slack.
pub const MAX_ALERTS: i64 = 5;
const ATTEMPTS: u32 = 4;

pub struct Alerter {
    client: Client,
    webhook: Option<String>,
}

impl Alerter {
    pub fn new(webhook: Option<String>) -> Self {
        Self {
            client: Client::builder()
                .timeout(Duration::from_secs(10))
                .build()
                .expect("HTTP client settings are valid"),
            webhook,
        }
    }

    /// Post to Slack if this error is spiking, at most once per five minutes.
    pub async fn alert_on_spike(
        &self,
        pool: &PgPool,
        project_id: Uuid,
        error_id: Uuid,
        total: i64,
        error: &NormalizedError,
    ) -> Result<()> {
        let Some(webhook) = &self.webhook else {
            return Ok(());
        };

        // Cheapest checks first: this runs for every report.
        if total <= SPIKE_THRESHOLD || is_muted(pool, project_id, &error.hash).await? {
            return Ok(());
        }
        let recent = recent_occurrences(pool, error_id).await?;
        if recent <= SPIKE_THRESHOLD {
            return Ok(());
        }
        let Some(sent) = claim_alert(pool, project_id, &error.hash).await? else {
            return Ok(());
        };

        let project: String = sqlx::query_scalar("SELECT name FROM projects WHERE id = $1")
            .bind(project_id)
            .fetch_one(pool)
            .await?;
        self.post(
            webhook,
            &format!(
                "FaultReport: \"{}\" in {project} was seen {recent} times in the last 5 minutes{}",
                error.message,
                if sent == MAX_ALERTS {
                    ". Many errors are spiking, so alerts are paused for up to 5 minutes"
                } else {
                    ""
                }
            ),
        )
        .await;
        Ok(())
    }

    async fn post(&self, webhook: &str, text: &str) {
        for attempt in 0..ATTEMPTS {
            if attempt > 0 {
                sleep(Duration::from_millis(200 << (attempt - 1))).await;
            }
            let sent = self
                .client
                .post(webhook)
                .json(&json!({ "text": text }))
                .send()
                .await;
            if sent.is_ok_and(|r| r.status().is_success()) {
                return;
            }
        }
        // The webhook URL is a secret, so it is kept out of the log.
        tracing::warn!("Slack alert not delivered after {ATTEMPTS} attempts");
    }
}

/// Occurrences come from the ledger: `errors` has only one row per error.
async fn recent_occurrences(pool: &PgPool, error_id: Uuid) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT COUNT(*) FROM ledger
         WHERE error_id = $1 AND created_at > NOW() - INTERVAL '5 minutes'",
    )
    .bind(error_id)
    .fetch_one(pool)
    .await?)
}

/// True if this error, or enough others in its project, alerted recently.
async fn is_muted(pool: &PgPool, project_id: Uuid, hash: &str) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(BOOL_OR(error_hash = $2), FALSE) OR COUNT(*) >= $3
         FROM alert_dedup
         WHERE project_id = $1 AND last_alert_at >= NOW() - INTERVAL '5 minutes'",
    )
    .bind(project_id)
    .bind(hash)
    .bind(MAX_ALERTS)
    .fetch_one(pool)
    .await?)
}

/// Claim the right to alert, returning how many alerts the project has now sent
/// in five minutes, or None if it may not send this one.
async fn claim_alert(pool: &PgPool, project_id: Uuid, hash: &str) -> Result<Option<i64>> {
    let mut tx = pool.begin().await?;
    // One claim at a time per project, so parallel requests can't pass the cap.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))")
        .bind(project_id)
        .execute(&mut *tx)
        .await?;
    let sent: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM alert_dedup
         WHERE project_id = $1 AND last_alert_at >= NOW() - INTERVAL '5 minutes'",
    )
    .bind(project_id)
    .fetch_one(&mut *tx)
    .await?;
    if sent >= MAX_ALERTS {
        return Ok(None);
    }

    let claimed = sqlx::query(
        "INSERT INTO alert_dedup AS a (project_id, error_hash) VALUES ($1, $2)
         ON CONFLICT (project_id, error_hash) DO UPDATE SET last_alert_at = NOW()
         WHERE a.last_alert_at < NOW() - INTERVAL '5 minutes'",
    )
    .bind(project_id)
    .bind(hash)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok((claimed.rows_affected() == 1).then_some(sent + 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use httptest::{matchers::*, responders::*, Expectation, Server};

    #[tokio::test]
    async fn retries_until_slack_accepts() {
        let server = Server::run();
        server.expect(
            Expectation::matching(request::method_path("POST", "/hook"))
                .times(3)
                .respond_with(cycle![status_code(500), status_code(500), status_code(200)]),
        );
        Alerter::new(None)
            .post(&server.url_str("/hook"), "hello")
            .await;
    }
}
