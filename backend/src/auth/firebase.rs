use crate::error::{FaultReportError, Result};
use jsonwebtoken::{decode, decode_header, Algorithm, DecodingKey, Validation};
use parking_lot::Mutex;
use serde::Deserialize;
use std::collections::HashMap;
use std::env;
use std::time::{Duration, Instant};

const GOOGLE_CERTS_URL: &str =
    "https://www.googleapis.com/robot/v1/metadata/x509/securetoken@system.gserviceaccount.com";
const CERTS_TTL: Duration = Duration::from_secs(60);

type Certs = HashMap<String, String>;
static CERT_CACHE: Mutex<Option<(Certs, Instant)>> = Mutex::new(None);

#[derive(Deserialize)]
struct Claims {
    sub: String,
    #[serde(default)]
    email: String,
}

pub struct FirebaseUser {
    pub uid: String,
    pub email: String,
}

async fn fetch_certs() -> Result<Certs> {
    if let Some((certs, expires_at)) = CERT_CACHE.lock().as_ref() {
        if Instant::now() < *expires_at {
            return Ok(certs.clone());
        }
    }

    // Overridable so tests can use their own signing key.
    let url = env::var("FIREBASE_CERTS_URL").unwrap_or_else(|_| GOOGLE_CERTS_URL.to_string());
    let certs: Certs = async { reqwest::get(&url).await?.error_for_status()?.json().await }
        .await
        .map_err(|e: reqwest::Error| {
            tracing::error!("could not fetch Firebase certificates: {e}");
            FaultReportError::Unauthorized
        })?;

    *CERT_CACHE.lock() = Some((certs.clone(), Instant::now() + CERTS_TTL));
    Ok(certs)
}

/// Verify a Firebase ID token's signature, audience, issuer and expiry.
pub async fn verify_firebase_token(token: &str) -> Result<FirebaseUser> {
    let unauthorized = |_| FaultReportError::Unauthorized;

    let project_id = env::var("FIREBASE_PROJECT_ID").map_err(|_| {
        tracing::error!("FIREBASE_PROJECT_ID is not set, so logins are refused");
        FaultReportError::Unauthorized
    })?;
    let kid = decode_header(token)
        .map_err(unauthorized)?
        .kid
        .ok_or(FaultReportError::Unauthorized)?;
    let certs = fetch_certs().await?;
    let pem = certs.get(&kid).ok_or(FaultReportError::Unauthorized)?;
    let key = DecodingKey::from_rsa_pem(pem.as_bytes()).map_err(unauthorized)?;

    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_audience(&[&project_id]);
    validation.set_issuer(&[format!("https://securetoken.google.com/{project_id}")]);
    validation.set_required_spec_claims(&["exp", "aud", "iss", "sub"]);

    let claims = decode::<Claims>(token, &key, &validation)
        .map_err(unauthorized)?
        .claims;
    Ok(FirebaseUser {
        uid: claims.sub,
        email: claims.email,
    })
}
