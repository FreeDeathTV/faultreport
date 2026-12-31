use crate::error::{FaultReportError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
pub struct RawError {
    pub message: String,
    pub stack: Option<String>,
    pub context: ErrorContext,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct ErrorContext {
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browser: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
    #[serde(flatten)]
    pub custom: Value,
}

#[derive(Clone)]
pub struct NormalizedError {
    pub message: String,
    pub stack: String,
    pub context: Value,
    pub hash: String,
}

/// Longer stacks are cut, so that the error itself is still recorded.
const MAX_STACK_BYTES: usize = 64 * 1024;

pub fn validate(raw: &RawError) -> Result<()> {
    if without_nul(&raw.message).trim().is_empty() || raw.message.len() > 1024 {
        return Err(FaultReportError::Validation("Invalid message".to_string()));
    }
    if raw.context.url.len() > 2048 {
        return Err(FaultReportError::Validation("URL too long".to_string()));
    }
    Ok(())
}

pub fn normalize(raw: &RawError) -> Result<NormalizedError> {
    validate(raw)?;

    let message = without_nul(raw.message.trim());
    let mut stack = without_nul(raw.stack.as_deref().unwrap_or_default());
    truncate(&mut stack, MAX_STACK_BYTES);
    let mut context = serde_json::to_value(&raw.context)
        .map_err(|e| FaultReportError::Validation(e.to_string()))?;
    remove_nul(&mut context);

    let hash = compute_hash(&message, &stack, &raw.context.url);

    Ok(NormalizedError {
        message,
        stack,
        context,
        hash,
    })
}

/// Cut text to at most this many bytes, without splitting a character.
pub fn truncate(text: &mut String, max: usize) {
    if text.len() > max {
        let end = (0..=max)
            .rev()
            .find(|&i| text.is_char_boundary(i))
            .unwrap_or(0);
        text.truncate(end);
    }
}

/// Postgres cannot store NUL characters in text or JSON.
pub fn without_nul(s: &str) -> String {
    s.replace('\0', "")
}

pub fn remove_nul(value: &mut Value) {
    match value {
        Value::String(s) if s.contains('\0') => *s = without_nul(s),
        Value::Array(items) => items.iter_mut().for_each(remove_nul),
        Value::Object(map) => {
            if map.keys().any(|k| k.contains('\0')) {
                *map = std::mem::take(map)
                    .into_iter()
                    .map(|(k, v)| (without_nul(&k), v))
                    .collect();
            }
            map.values_mut().for_each(remove_nul);
        }
        _ => {}
    }
}

/// Errors with the same message, first 10 stack lines and URL (ignoring query and
/// fragment) are grouped. Changing this splits every existing group.
pub fn compute_hash(message: &str, stack: &str, url: &str) -> String {
    let message_trim = message.trim();

    let stack_frames: Vec<&str> = stack.lines().take(10).collect();
    let stack_clean = stack_frames.join("\n");

    let url_clean = url
        .split('?')
        .next()
        .unwrap_or(url)
        .split('#')
        .next()
        .unwrap_or(url);

    hash_parts(&[message_trim, &stack_clean, url_clean])
}

pub fn hash_parts<S: AsRef<str>>(parts: &[S]) -> String {
    let parts: Vec<&str> = parts.iter().map(AsRef::as_ref).collect();
    hex::encode(Sha256::digest(parts.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_valid() {
        let raw = RawError {
            message: "Error msg".to_string(),
            stack: Some("stack".to_string()),
            context: ErrorContext {
                url: "https://test.com".to_string(),
                browser: None,
                os: None,
                user_id: None,
                custom: serde_json::json!({}),
            },
        };
        assert!(validate(&raw).is_ok());
    }

    #[test]
    fn test_hash_deterministic() {
        let msg = "Cannot read property 'x' of undefined";
        let stk = "at foo.js:42\nat bar.js:100";
        let url = "https://example.com/page?foo=bar#hash";

        let hash1 = compute_hash(msg, stk, url);
        let hash2 = compute_hash(msg, stk, url);
        assert_eq!(hash1, hash2);

        // Ignores query/fragment
        let hash3 = compute_hash(msg, stk, "https://example.com/page?baz=qux");
        assert_eq!(hash1, hash3);
    }

    #[test]
    fn test_hash_first_10_frames() {
        let long_stack =
            "f1\nf2\nf3\nf4\nf5\nf6\nf7\nf8\nf9\nf10\nf11\nf12\nf13\nf14\nf15".to_string();
        let short_stack = "f1\nf2\nf3\nf4\nf5\nf6\nf7\nf8\nf9\nf10".to_string();
        let msg = "err";
        let url = "https://test.com";
        assert_eq!(
            compute_hash(msg, &long_stack, url),
            compute_hash(msg, &short_stack, url)
        );
    }
}
