use crate::error::Result;
use crate::modules::projects;
use parking_lot::RwLock;
use sqlx::PgPool;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use uuid::Uuid;

const MAX_ENTRIES: usize = 1000;

/// Remembers which project an API key belongs to, to avoid a database lookup
/// on every submission.
pub struct ApiKeyCache {
    data: RwLock<HashMap<String, (Uuid, Instant)>>,
    ttl: Duration,
}

impl ApiKeyCache {
    pub fn new(ttl: Duration) -> Self {
        Self {
            data: RwLock::new(HashMap::new()),
            ttl,
        }
    }

    /// Return the id of the project the key belongs to.
    pub async fn validate_key(&self, pool: &PgPool, key: &str) -> Result<Uuid> {
        if let Some((project_id, expires_at)) = self.data.read().get(key) {
            if Instant::now() < *expires_at {
                return Ok(*project_id);
            }
        }

        let project_id = projects::verify_api_key(pool, key).await?;

        let now = Instant::now();
        let mut data = self.data.write();
        if data.len() >= MAX_ENTRIES {
            data.retain(|_, (_, expires_at)| now < *expires_at);
            if data.len() >= MAX_ENTRIES {
                data.clear();
            }
        }
        data.insert(key.to_string(), (project_id, now + self.ttl));
        Ok(project_id)
    }
}
