use crate::error::Result;
use crate::modules::projects::{self, KeyAccess};
use parking_lot::RwLock;
use sqlx::PgPool;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const MAX_ENTRIES: usize = 1000;

/// Remembers what a key gives access to, to avoid a database lookup on every
/// report.
pub struct KeyCache {
    data: RwLock<HashMap<String, (KeyAccess, Instant)>>,
    ttl: Duration,
}

impl KeyCache {
    pub fn new(ttl: Duration) -> Self {
        Self {
            data: RwLock::new(HashMap::new()),
            ttl,
        }
    }

    pub async fn check(&self, pool: &PgPool, key: &str) -> Result<KeyAccess> {
        if let Some((access, expires_at)) = self.data.read().get(key) {
            if Instant::now() < *expires_at {
                return Ok(*access);
            }
        }

        let access = projects::check_key(pool, key).await?;

        let now = Instant::now();
        let mut data = self.data.write();
        if data.len() >= MAX_ENTRIES {
            data.retain(|_, (_, expires_at)| now < *expires_at);
            if data.len() >= MAX_ENTRIES {
                data.clear();
            }
        }
        data.insert(key.to_string(), (access, now + self.ttl));
        Ok(access)
    }
}
