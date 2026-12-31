//! Load test. Sends errors to a running server and reports speed and failures.
//!
//!   cargo run --release --example load -- <url> <requests> <concurrency> <distinct-errors> <project-id>:<key>...
//!
//! Requests are spread across the given projects. Each is limited to 10,000
//! reports an hour, after which the server answers 429.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 5 {
        eprintln!(
            "usage: load <url> <requests> <concurrency> <distinct-errors> <project-id>:<key>..."
        );
        std::process::exit(2);
    }
    let number = |i: usize| args[i].parse::<usize>().expect("expected a number").max(1);
    let (total, concurrency, distinct) = (number(1), number(2), number(3));
    let targets: Arc<Vec<(String, String)>> = Arc::new(
        args[4..]
            .iter()
            .map(|arg| {
                let (id, key) = arg.split_once(':').expect("expected <project-id>:<key>");
                let url = format!("{}/api/projects/{id}/errors", args[0].trim_end_matches('/'));
                (url, key.to_string())
            })
            .collect(),
    );

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()
        .unwrap();
    let next = Arc::new(AtomicUsize::new(0));
    let started = Instant::now();
    let workers: Vec<_> = (0..concurrency)
        .map(|_| {
            let (client, targets, next) = (client.clone(), targets.clone(), next.clone());
            tokio::spawn(async move {
                let mut results = Vec::new();
                loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    if n >= total {
                        return results;
                    }
                    let (url, key) = &targets[n % targets.len()];
                    let body = serde_json::json!({
                        "message": format!("Load test error {}", n / targets.len() % distinct),
                        "stack": "at load (load.js:1)\nat main (main.js:2)",
                        "context": { "url": "https://example.com/load" }
                    });
                    let sent = Instant::now();
                    let outcome = match client.post(url).bearer_auth(key).json(&body).send().await {
                        Ok(res) => res.status().as_u16().to_string(),
                        Err(_) => "no response".to_string(),
                    };
                    results.push((outcome, sent.elapsed()));
                }
            })
        })
        .collect();

    let mut outcomes: BTreeMap<String, usize> = BTreeMap::new();
    let mut times = Vec::with_capacity(total);
    for worker in workers {
        for (outcome, time) in worker.await.unwrap() {
            *outcomes.entry(outcome).or_default() += 1;
            times.push(time);
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    times.sort();
    let percentile = |p: usize| times[(times.len() - 1) * p / 100].as_millis();
    println!(
        "{total} requests in {elapsed:.1}s = {:.0}/s | median {} ms, 95% {} ms, 99% {} ms, max {} ms | {outcomes:?}",
        total as f64 / elapsed,
        percentile(50),
        percentile(95),
        percentile(99),
        percentile(100),
    );
}
