//! Turns what Sentry's SDKs send into our own error records.

use super::error_capture::{hash_parts, remove_nul, truncate, without_nul, NormalizedError};
use crate::error::{FaultReportError, Result};
use serde_json::{json, Map, Value};

const MAX_MESSAGE_BYTES: usize = 1024;
const MAX_STACK_BYTES: usize = 64 * 1024;
const MAX_CONTEXT_BYTES: usize = 64 * 1024;
const MAX_BREADCRUMBS: usize = 20;
const GROUPING_FRAMES: usize = 10;

/// The error events in an envelope. Other items, such as sessions and
/// performance data, are ignored.
pub fn events_in_envelope(body: &[u8]) -> Result<Vec<Value>> {
    let invalid = || FaultReportError::Validation("Malformed envelope".to_string());
    let (header, mut rest) = split_line(body);
    serde_json::from_slice::<Map<String, Value>>(header).map_err(|_| invalid())?;

    let mut events = Vec::new();
    while !rest.is_empty() {
        let (line, after) = split_line(rest);
        rest = after;
        if line.trim_ascii().is_empty() {
            continue;
        }
        let item: Value = serde_json::from_slice(line).map_err(|_| invalid())?;
        let payload = match item["length"].as_u64() {
            Some(length) => {
                let length = usize::try_from(length).map_err(|_| invalid())?;
                let payload = rest.get(..length).ok_or_else(invalid)?;
                rest = &rest[length..];
                payload
            }
            None => {
                let (payload, after) = split_line(rest);
                rest = after;
                payload
            }
        };
        if item["type"] == "event" {
            events.push(serde_json::from_slice(payload).map_err(|_| invalid())?);
        }
    }
    Ok(events)
}

fn split_line(bytes: &[u8]) -> (&[u8], &[u8]) {
    match bytes.iter().position(|&b| b == b'\n') {
        Some(end) => (&bytes[..end], &bytes[end + 1..]),
        None => (bytes, &[]),
    }
}

pub fn normalize(event: &Value) -> NormalizedError {
    // Chained exceptions run from the cause to the one that was reported.
    let exception = list(&event["exception"]).last();
    let frames = exception
        .map(|e| &e["stacktrace"])
        .filter(|s| s["frames"].is_array())
        .or_else(|| list(&event["threads"]).first().map(|t| &t["stacktrace"]))
        .and_then(|s| s["frames"].as_array())
        .map_or(&[][..], Vec::as_slice);

    let kind = exception.and_then(|e| e["type"].as_str()).unwrap_or("");
    let detail = exception
        .and_then(|e| e["value"].as_str())
        .or_else(|| event["logentry"]["formatted"].as_str())
        .or_else(|| event["logentry"]["message"].as_str())
        .or_else(|| event["message"]["formatted"].as_str())
        .or_else(|| event["message"].as_str())
        .unwrap_or("");
    let message = match (kind, detail) {
        ("", "") => "Unknown error".to_string(),
        ("", detail) => detail.to_string(),
        (kind, "") => kind.to_string(),
        (kind, detail) => format!("{kind}: {detail}"),
    };
    let mut message = without_nul(message.trim());
    truncate(&mut message, MAX_MESSAGE_BYTES);

    // Sentry lists the frame that failed last; stack traces show it first.
    let mut stack = frames
        .iter()
        .rev()
        .map(describe_frame)
        .collect::<Vec<_>>()
        .join("\n");
    stack = without_nul(&stack);
    truncate(&mut stack, MAX_STACK_BYTES);

    NormalizedError {
        hash: fingerprint(event, kind, &message, frames),
        message,
        stack,
        context: context(event),
    }
}

/// Sentry sends lists either directly or as `{"values": [...]}`.
fn list(value: &Value) -> &[Value] {
    value
        .as_array()
        .or_else(|| value["values"].as_array())
        .map_or(&[], Vec::as_slice)
}

fn describe_frame(frame: &Value) -> String {
    let function = frame["function"].as_str().unwrap_or("?");
    let file = file_of(frame);
    match (frame["lineno"].as_u64(), frame["colno"].as_u64()) {
        (Some(line), Some(column)) => format!("at {function} ({file}:{line}:{column})"),
        (Some(line), None) => format!("at {function} ({file}:{line})"),
        _ => format!("at {function} ({file})"),
    }
}

fn file_of(frame: &Value) -> &str {
    let file = frame["filename"]
        .as_str()
        .or_else(|| frame["abs_path"].as_str())
        .or_else(|| frame["module"].as_str())
        .unwrap_or("?");
    file.split(['?', '#']).next().unwrap_or(file)
}

/// Group by where the error happened, not by its message or line numbers, so
/// "User 1 not found" and "User 2 not found" are one error. Without a stack,
/// fall back to the message with its numbers blanked out.
fn fingerprint(event: &Value, kind: &str, message: &str, frames: &[Value]) -> String {
    let custom: Vec<&str> = list(&event["fingerprint"])
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let is_default = |part: &&str| part.replace(' ', "") == "{{default}}";
    let has_default = custom.iter().any(is_default);

    let mut parts = vec!["sentry".to_string()];
    parts.extend(custom.iter().map(|part| part.to_string()));
    if custom.is_empty() || has_default {
        parts.push(kind.to_string());
        let own_code: Vec<&Value> = frames.iter().filter(|f| f["in_app"] == true).collect();
        let used = if own_code.is_empty() {
            frames.iter().collect()
        } else {
            own_code
        };
        if used.is_empty() {
            parts.push(without_numbers(message));
        }
        parts.extend(used.iter().rev().take(GROUPING_FRAMES).map(|frame| {
            let function = frame["function"].as_str().unwrap_or("?");
            format!("{} {function}", file_of(frame))
        }));
    }
    hash_parts(&parts)
}

fn without_numbers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if !c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('#') {
            out.push('#');
        }
    }
    out
}

/// Keep what helps to find the cause. Cookies and other request headers are
/// dropped, as they can hold secrets.
fn context(event: &Value) -> Value {
    let mut context = Map::new();
    for (name, value) in [
        ("url", &event["request"]["url"]),
        ("transaction", &event["transaction"]),
        ("environment", &event["environment"]),
        ("release", &event["release"]),
        ("level", &event["level"]),
        ("platform", &event["platform"]),
        ("server_name", &event["server_name"]),
        ("user", &event["user"]),
        ("tags", &event["tags"]),
        ("extra", &event["extra"]),
    ] {
        let is_empty = value.is_null() || value.as_object().is_some_and(Map::is_empty);
        if !is_empty {
            context.insert(name.to_string(), value.clone());
        }
    }
    if let Some(headers) = event["request"]["headers"].as_object() {
        let browser = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("user-agent"));
        if let Some((_, browser)) = browser {
            context.insert("browser".to_string(), browser.clone());
        }
    }
    let breadcrumbs = list(&event["breadcrumbs"]);
    if !breadcrumbs.is_empty() {
        let recent = &breadcrumbs[breadcrumbs.len().saturating_sub(MAX_BREADCRUMBS)..];
        context.insert("breadcrumbs".to_string(), json!(recent));
    }

    let mut context = Value::Object(context);
    remove_nul(&mut context);
    for name in ["breadcrumbs", "extra", "tags", "user"] {
        if context.to_string().len() <= MAX_CONTEXT_BYTES {
            return context;
        }
        context[name] = json!("(removed: too large)");
    }
    if context.to_string().len() > MAX_CONTEXT_BYTES {
        return json!({ "note": "(context removed: too large)" });
    }
    context
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(value: &str, line: u64) -> Value {
        json!({
            "exception": { "values": [
                { "type": "Cause", "value": "ignored" },
                { "type": "TypeError", "value": value, "stacktrace": { "frames": [
                    { "function": "lib", "filename": "node_modules/x.js", "lineno": 1, "in_app": false },
                    { "function": "main", "filename": "app.js?v=1", "lineno": line, "colno": 5, "in_app": true },
                ]}}
            ]},
            "request": { "url": "https://a.com/x", "headers": { "User-Agent": "UA", "Cookie": "secret" } }
        })
    }

    #[test]
    fn describes_an_exception() {
        let error = normalize(&event("bad", 7));
        assert_eq!(error.message, "TypeError: bad");
        assert_eq!(
            error.stack,
            "at main (app.js:7:5)\nat lib (node_modules/x.js:1)"
        );
        assert_eq!(
            error.context,
            json!({ "url": "https://a.com/x", "browser": "UA" })
        );
    }

    #[test]
    fn groups_by_place_not_message() {
        let hash = |event: &Value| normalize(event).hash;
        let base = event("User 1 not found", 7);
        assert_eq!(hash(&base), hash(&event("User 2 not found", 9)));

        let mut elsewhere = base.clone();
        elsewhere["exception"]["values"][1]["stacktrace"]["frames"][1]["function"] = json!("other");
        assert_ne!(hash(&base), hash(&elsewhere));

        let mut custom = base.clone();
        custom["fingerprint"] = json!(["mine"]);
        elsewhere["fingerprint"] = json!(["mine"]);
        assert_eq!(hash(&custom), hash(&elsewhere));
        assert_ne!(hash(&custom), hash(&base));

        let message = |m: &str| hash(&json!({ "message": m }));
        assert_eq!(message("order 12 failed"), message("order 345 failed"));
        assert_ne!(message("order 12 failed"), message("order 12 lost"));
    }

    #[test]
    fn survives_unexpected_shapes() {
        for odd in [
            json!({}),
            json!(null),
            json!([1]),
            json!({ "exception": [], "message": 5, "breadcrumbs": "x", "request": [] }),
            json!({ "exception": [{ "stacktrace": { "frames": [null, 1, {}] } }] }),
        ] {
            assert!(!normalize(&odd).message.is_empty());
        }
    }

    #[test]
    fn caps_the_context_size() {
        let mut big = event("bad", 1);
        big["extra"] = json!({ "blob": "x".repeat(200_000) });
        let context = normalize(&big).context;
        assert!(context.to_string().len() < MAX_CONTEXT_BYTES);
        assert_eq!(context["url"], "https://a.com/x");
    }

    #[test]
    fn reads_envelopes() {
        let found = |body: &str| events_in_envelope(body.as_bytes()).map(|e| e.len());
        assert_eq!(found("{}\n").unwrap(), 0);
        assert_eq!(found("{}\n{\"type\":\"event\"}\n{}").unwrap(), 1);
        assert_eq!(
            found("{}\n{\"type\":\"session\",\"length\":3}\na\nb\n{\"type\":\"event\",\"length\":2}\n{}\n")
                .unwrap(),
            1
        );
        for bad in [
            "",
            "x",
            "{}\nx",
            "{}\n{\"type\":\"event\",\"length\":99}\n{}",
        ] {
            assert!(found(bad).is_err(), "{bad:?}");
        }
    }
}
