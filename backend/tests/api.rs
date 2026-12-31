//! End-to-end API tests. Each gets its own fresh database, created on the
//! Postgres server that DATABASE_URL points to.

use actix_web::{body::MessageBody, dev::ServiceResponse, http::Method, test, web, App};
use faultreport::{
    auth::cache::ApiKeyCache,
    config::Config,
    modules::{
        alert::{self, Alerter},
        projects, storage,
    },
    orchestrator,
};
use httptest::{matchers::*, responders::*, Expectation, Server};
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use rsa::pkcs8::{EncodePrivateKey, EncodePublicKey, LineEnding};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::time::Duration;
use uuid::Uuid;

macro_rules! app {
    ($pool:expr, $webhook:expr) => {
        test::init_service(
            App::new()
                .app_data(web::Data::new($pool.clone()))
                .app_data(web::Data::new(ApiKeyCache::new(Duration::from_secs(300))))
                .app_data(web::Data::new(Alerter::new($webhook)))
                .configure(orchestrator::config(&Config {
                    database_url: String::new(),
                    allowed_origins: vec!["localhost:3000".to_string()],
                    slack_webhook_url: None,
                })),
        )
        .await
    };
}

fn request(method: Method, uri: &str, token: &str) -> test::TestRequest {
    test::TestRequest::default()
        .method(method)
        .uri(uri)
        .insert_header(("Authorization", format!("Bearer {token}")))
}

fn submit(project: Uuid, key: &str, message: &str) -> actix_http::Request {
    request(
        Method::POST,
        &format!("/api/projects/{project}/errors"),
        key,
    )
    .set_json(json!({
        "message": message,
        "stack": "at app.js:1",
        "context": { "url": "https://example.com/page?q=1", "release": "1.2" }
    }))
    .to_request()
}

async fn read<B: MessageBody>(res: ServiceResponse<B>) -> (u16, Value) {
    let status = res.status().as_u16();
    (status, test::read_body_json(res).await)
}

async fn new_project(pool: &PgPool) -> (Uuid, String) {
    let user = projects::ensure_user(pool, "test-user", "a@example.com")
        .await
        .unwrap();
    projects::create_project(pool, user, "Test").await.unwrap()
}

#[sqlx::test]
async fn submit_list_and_view(pool: PgPool) {
    let app = app!(pool, None);
    let (project, key) = new_project(&pool).await;

    let (status, first) = read(test::call_service(&app, submit(project, &key, "boom")).await).await;
    assert_eq!((status, &first["count"]), (201, &json!(1)));
    assert_eq!(first["was_duplicate"], false);
    let (_, second) = read(test::call_service(&app, submit(project, &key, "boom")).await).await;
    assert_eq!(second["count"], 2);
    assert_eq!(second["was_duplicate"], true);
    assert_eq!(first["id"], second["id"]);
    test::call_service(&app, submit(project, &key, "other")).await;

    let uri = format!("/api/projects/{project}/errors");
    let res = test::call_service(&app, request(Method::GET, &uri, &key).to_request()).await;
    assert_eq!(res.headers().get("X-Frame-Options").unwrap(), "DENY");
    let (status, list) = read(res).await;
    assert_eq!(status, 200);
    assert_eq!(list["errors"].as_array().unwrap().len(), 2);
    assert_eq!(list["errors"][0]["message"], "other");

    let uri = format!("{uri}/{}", first["id"].as_str().unwrap());
    let res = test::call_service(&app, request(Method::GET, &uri, &key).to_request()).await;
    let (status, detail) = read(res).await;
    assert_eq!(status, 200);
    assert_eq!(detail["stack"], "at app.js:1");
    assert_eq!(detail["context"]["release"], "1.2");

    let ledger: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ledger")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(ledger, 3);
}

#[sqlx::test]
async fn rejects_bad_requests(pool: PgPool) {
    let app = app!(pool, None);
    let (project, key) = new_project(&pool).await;
    let (other_project, _) = new_project(&pool).await;

    for (req, expected) in [
        (submit(project, "frp_wrong", "boom"), 401),
        (submit(other_project, &key, "boom"), 401),
        (submit(project, &key, "  "), 400),
        (submit(project, &key, &"x".repeat(1025)), 400),
        (submit(project, &key, "\0"), 400),
        (submit(project, &key, &"x".repeat(300_000)), 413),
    ] {
        assert_eq!(test::call_service(&app, req).await.status(), expected);
    }

    let uri = format!("/api/projects/{project}/errors/{}", Uuid::new_v4());
    let res = test::call_service(&app, request(Method::GET, &uri, &key).to_request()).await;
    assert_eq!(res.status(), 404);
}

#[sqlx::test]
async fn simultaneous_first_reports_become_one_error(pool: PgPool) {
    let (project, _) = new_project(&pool).await;
    let error = faultreport::modules::error_capture::normalize(
        &serde_json::from_value(json!({ "message": "race", "context": { "url": "u" } })).unwrap(),
    )
    .unwrap();

    let tasks: Vec<_> = (0..20)
        .map(|_| {
            let (pool, error) = (pool.clone(), error.clone());
            tokio::spawn(async move { storage::persist(&pool, project, &error).await })
        })
        .collect();
    for task in tasks {
        task.await.unwrap().unwrap();
    }

    let errors = storage::list_errors(&pool, project, 10).await.unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].count, 20);
}

#[sqlx::test]
async fn enforces_and_resets_the_hourly_limit(pool: PgPool) {
    let app = app!(pool, None);
    let (project, key) = new_project(&pool).await;
    let res = test::call_service(&app, submit(project, &key, "boom")).await;
    assert_eq!(res.status(), 201);

    sqlx::query("UPDATE rate_limit_tracker SET error_count = $1")
        .bind(storage::MAX_ERRORS_PER_HOUR - 1)
        .execute(&pool)
        .await
        .unwrap();
    for expected in [201, 429] {
        let res = test::call_service(&app, submit(project, &key, "boom")).await;
        assert_eq!(res.status(), expected);
    }

    sqlx::query("UPDATE rate_limit_tracker SET hour_window = hour_window - INTERVAL '1 hour'")
        .execute(&pool)
        .await
        .unwrap();
    let res = test::call_service(&app, submit(project, &key, "boom")).await;
    assert_eq!(res.status(), 201);
}

#[sqlx::test]
async fn spike_sends_exactly_one_slack_alert(pool: PgPool) {
    let slack = Server::run();
    slack.expect(
        Expectation::matching(all_of![
            request::method_path("POST", "/hook"),
            request::body(matches("boom.*Test"))
        ])
        .times(1)
        .respond_with(status_code(200)),
    );
    let app = app!(pool, Some(slack.url_str("/hook")));
    let (project, key) = new_project(&pool).await;

    for _ in 0..10 {
        test::call_service(&app, submit(project, &key, "boom")).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let alerts =
        || sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM alert_dedup").fetch_one(&pool);
    assert_eq!(alerts().await.unwrap(), 0, "alerted below the threshold");

    for _ in 0..10 {
        test::call_service(&app, submit(project, &key, "boom")).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(alerts().await.unwrap(), 1);
    // `slack` checks it received exactly one request when it is dropped.
}

#[sqlx::test]
async fn many_spikes_send_a_limited_number_of_alerts(pool: PgPool) {
    let slack = Server::run();
    slack.expect(
        Expectation::matching(request::body(not(matches("paused"))))
            .times(alert::MAX_ALERTS as usize - 1)
            .respond_with(status_code(200)),
    );
    slack.expect(
        Expectation::matching(request::body(matches("paused")))
            .times(1)
            .respond_with(status_code(200)),
    );
    let app = app!(pool, Some(slack.url_str("/hook")));
    let (project, key) = new_project(&pool).await;

    for _ in 0..12 {
        for n in 0..20 {
            test::call_service(&app, submit(project, &key, &format!("error {n}"))).await;
        }
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
}

#[sqlx::test]
async fn rotating_a_key_replaces_it(pool: PgPool) {
    let app = app!(pool, None);
    let (project, old) = new_project(&pool).await;
    let new = projects::rotate_api_key(&pool, project).await.unwrap();

    let res = test::call_service(&app, submit(project, &old, "boom")).await;
    assert_eq!(res.status(), 401);
    let res = test::call_service(&app, submit(project, &new, "boom")).await;
    assert_eq!(res.status(), 201);
}

#[sqlx::test]
async fn stores_awkward_reports(pool: PgPool) {
    let app = app!(pool, None);
    let (project, key) = new_project(&pool).await;
    let uri = format!("/api/projects/{project}/errors");
    let report = request(Method::POST, &uri, &key).set_json(json!({
        "message": "bad\0 byte",
        "stack": "é".repeat(50_000),
        "context": { "url": "u\0", "a\0": [{ "b": "c\0" }] }
    }));
    let (status, body) = read(test::call_service(&app, report.to_request()).await).await;
    assert_eq!(status, 201);

    let uri = format!("{uri}/{}", body["id"].as_str().unwrap());
    let res = test::call_service(&app, request(Method::GET, &uri, &key).to_request()).await;
    let (_, detail) = read(res).await;
    assert_eq!(detail["message"], "bad byte");
    assert_eq!(detail["stack"].as_str().unwrap().len(), 64 * 1024);
    assert_eq!(
        detail["context"],
        json!({ "url": "u", "a": [{ "b": "c" }] })
    );
}

#[sqlx::test]
async fn accepts_salted_keys_from_older_versions(pool: PgPool) {
    let app = app!(pool, None);
    let (project, _) = new_project(&pool).await;
    sqlx::query("UPDATE projects SET api_key_hash = $1, api_key_salt = 'salt'")
        .bind(faultreport::api_key::hash_api_key("frp_old", "salt"))
        .execute(&pool)
        .await
        .unwrap();

    let res = test::call_service(&app, submit(project, "frp_old", "boom")).await;
    assert_eq!(res.status(), 201);
    let res = test::call_service(&app, submit(project, "frp_other", "boom")).await;
    assert_eq!(res.status(), 401);
}

// The only test that uses the process-wide Firebase settings.
#[sqlx::test]
async fn creates_projects_for_firebase_users(pool: PgPool) {
    let private = rsa::RsaPrivateKey::new(&mut rand::rngs::OsRng, 2048).unwrap();
    let public_pem = private
        .to_public_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    let certs = Server::run();
    certs.expect(
        Expectation::matching(request::path("/certs"))
            .times(..)
            .respond_with(json_encoded(json!({ "kid1": public_pem }))),
    );
    std::env::set_var("FIREBASE_CERTS_URL", certs.url_str("/certs"));
    std::env::set_var("FIREBASE_PROJECT_ID", "test-project");

    let signing_key =
        EncodingKey::from_rsa_pem(private.to_pkcs8_pem(LineEnding::LF).unwrap().as_bytes())
            .unwrap();
    let token = |audience: &str, expires_in: i64| {
        let mut header = Header::new(Algorithm::RS256);
        header.kid = Some("kid1".to_string());
        let claims = json!({
            "aud": audience,
            "iss": "https://securetoken.google.com/test-project",
            "sub": "firebase-user",
            "email": "dan@example.com",
            "exp": chrono::Utc::now().timestamp() + expires_in,
        });
        encode(&header, &claims, &signing_key).unwrap()
    };

    let app = app!(pool, None);
    let create = |token: String, name: &str| {
        request(Method::POST, "/api/projects", &token)
            .set_json(json!({ "name": name }))
            .to_request()
    };

    for bad in [
        "nonsense".to_string(),
        token("someone-else", 3600),
        token("test-project", -3600),
    ] {
        let res = test::call_service(&app, create(bad, "x")).await;
        assert_eq!(res.status(), 401);
    }

    let good = token("test-project", 3600);
    let res = test::call_service(&app, create(good.clone(), " ")).await;
    assert_eq!(res.status(), 400);
    for _ in 0..10 {
        let (status, body) = read(test::call_service(&app, create(good.clone(), "x")).await).await;
        assert_eq!(status, 201);
        let project = body["project_id"].as_str().unwrap().parse().unwrap();
        let key = body["api_key"].as_str().unwrap();
        let res = test::call_service(&app, submit(project, key, "boom")).await;
        assert_eq!(res.status(), 201);
    }
    let res = test::call_service(&app, create(good, "one too many")).await;
    assert_eq!(res.status(), 400);
}
