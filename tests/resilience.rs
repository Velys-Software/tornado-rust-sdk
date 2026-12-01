//! Retries, timeouts, polling and secrecy of the API key.

mod common;

use std::time::{Duration, Instant};

use common::{client, client_with, fast_retry, request_count, KEY};
use serde_json::json;
use tornado_api::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn usage_body() -> serde_json::Value {
    json!({"client_name": "c", "usage_count": 1, "storage_usage_gb": 0.5})
}

fn job_body(status: &str) -> serde_json::Value {
    json!({"id": "j", "url": "https://youtube.com/watch?v=x", "status": status, "step": "Queued"})
}

#[tokio::test]
async fn retries_429_after_the_retry_after_header() {
    let server = MockServer::start().await;
    Mock::given(path("/usage"))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("Retry-After", "1")
                .set_body_json(json!({"error": "rate_limit_exceeded", "retry_after": 1})),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(path("/usage"))
        .respond_with(ResponseTemplate::new(200).set_body_json(usage_body()))
        .mount(&server)
        .await;

    let started = Instant::now();
    let usage = client(&server).get_usage().await.unwrap();
    assert_eq!(usage.usage_count, 1);
    assert!(
        started.elapsed() >= Duration::from_secs(1),
        "waited {:?}",
        started.elapsed()
    );
    assert_eq!(request_count(&server).await, 2);
}

#[tokio::test]
async fn retry_after_from_the_json_body_is_used_when_the_header_is_missing() {
    let server = MockServer::start().await;
    Mock::given(path("/usage"))
        .respond_with(
            ResponseTemplate::new(503)
                .set_body_json(json!({"error": "capacity", "retry_after": 1})),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(path("/usage"))
        .respond_with(ResponseTemplate::new(200).set_body_json(usage_body()))
        .mount(&server)
        .await;

    // Without the body hint the client would wait the 5-second backoff.
    let retry = RetryPolicy::default()
        .initial_backoff(Duration::from_secs(5))
        .max_backoff(Duration::from_secs(5));
    let started = Instant::now();
    client_with(&server, retry).get_usage().await.unwrap();
    let waited = started.elapsed();
    assert!(
        waited >= Duration::from_secs(1) && waited < Duration::from_secs(4),
        "waited {waited:?}"
    );
}

#[tokio::test]
async fn retries_5xx_on_reads_with_backoff() {
    let server = MockServer::start().await;
    Mock::given(path("/jobs/j"))
        .respond_with(ResponseTemplate::new(502))
        .up_to_n_times(2)
        .mount(&server)
        .await;
    Mock::given(path("/jobs/j"))
        .respond_with(ResponseTemplate::new(200).set_body_json(job_body("Completed")))
        .mount(&server)
        .await;

    let job = client(&server).get_job("j").await.unwrap();
    assert!(job.is_completed());
    assert_eq!(request_count(&server).await, 3);
}

#[tokio::test]
async fn gives_up_after_max_retries_with_the_last_error() {
    let server = MockServer::start().await;
    Mock::given(path("/usage"))
        .respond_with(ResponseTemplate::new(500).set_body_json(json!({"error": "internal_error"})))
        .mount(&server)
        .await;

    let error = client_with(&server, fast_retry().max_retries(2))
        .get_usage()
        .await
        .unwrap_err();
    assert_eq!(error.status(), Some(500));
    assert_eq!(error.api_error().unwrap().code(), Some("internal_error"));
    assert_eq!(request_count(&server).await, 3);
}

#[tokio::test]
async fn job_creation_is_not_replayed_after_5xx_by_default() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/jobs"))
        .respond_with(
            ResponseTemplate::new(503)
                .set_body_json(json!({"error": "billing_status_unavailable"})),
        )
        .mount(&server)
        .await;

    let error = client(&server)
        .create_job(&CreateJobRequest::new("https://youtube.com/watch?v=x"))
        .await
        .unwrap_err();
    assert_eq!(error.status(), Some(503));
    assert_eq!(request_count(&server).await, 1);
}

#[tokio::test]
async fn job_creation_is_replayed_after_5xx_when_enabled() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/jobs/bulk"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/jobs/bulk"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "batch_id": "b", "total_jobs": 1, "job_ids": ["j"]
        })))
        .mount(&server)
        .await;

    let retry = fast_retry().retry_job_creation_on_server_error(true);
    let response = client_with(&server, retry)
        .create_bulk_jobs(&BulkJobsRequest::new(["https://youtube.com/watch?v=x"]))
        .await
        .unwrap();
    assert_eq!(response.job_ids, ["j"]);
    assert_eq!(request_count(&server).await, 2);
}

#[tokio::test]
async fn job_creation_is_replayed_after_429() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/jobs"))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("Retry-After", "0")
                .set_body_json(json!({"error": "Server is at capacity, please retry later"})),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/jobs"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({"job_id": "j"})))
        .mount(&server)
        .await;

    let created = client(&server)
        .create_job(&CreateJobRequest::new("https://youtube.com/watch?v=x"))
        .await
        .unwrap();
    assert_eq!(created.job_id(), Some("j"));
    assert_eq!(request_count(&server).await, 2);
}

#[tokio::test]
async fn a_retry_after_longer_than_allowed_is_returned_instead_of_awaited() {
    let server = MockServer::start().await;
    Mock::given(path("/usage"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "120"))
        .mount(&server)
        .await;

    let started = Instant::now();
    let error = client(&server).get_usage().await.unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(5));
    let api = error.api_error().unwrap();
    assert!(api.is_rate_limited());
    assert_eq!(api.retry_after(), Some(Duration::from_secs(120)));
    assert_eq!(request_count(&server).await, 1);
}

#[tokio::test]
async fn client_errors_are_not_retried() {
    let server = MockServer::start().await;
    Mock::given(path("/jobs/j"))
        .respond_with(
            ResponseTemplate::new(400).set_body_json(json!({"error": "Invalid video URL"})),
        )
        .mount(&server)
        .await;

    let error = client(&server).get_job("j").await.unwrap_err();
    assert_eq!(error.status(), Some(400));
    assert_eq!(request_count(&server).await, 1);
}

#[tokio::test]
async fn request_timeout_is_configurable() {
    let server = MockServer::start().await;
    Mock::given(path("/usage"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(usage_body())
                .set_delay(Duration::from_secs(3)),
        )
        .mount(&server)
        .await;

    let client = Client::builder(KEY)
        .base_url(server.uri())
        .timeout(Duration::from_millis(200))
        .retry_policy(RetryPolicy::none())
        .build()
        .unwrap();
    let started = Instant::now();
    let error = client.get_usage().await.unwrap_err();
    assert!(error.is_timeout(), "{error:?}");
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[tokio::test]
async fn reads_are_retried_after_a_timeout() {
    let server = MockServer::start().await;
    Mock::given(path("/usage"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(usage_body())
                .set_delay(Duration::from_secs(2)),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(path("/usage"))
        .respond_with(ResponseTemplate::new(200).set_body_json(usage_body()))
        .mount(&server)
        .await;

    let client = Client::builder(KEY)
        .base_url(server.uri())
        .timeout(Duration::from_millis(300))
        .retry_policy(fast_retry())
        .build()
        .unwrap();
    client.get_usage().await.unwrap();
    assert_eq!(request_count(&server).await, 2);
}

#[tokio::test]
async fn wait_for_job_polls_until_a_final_status() {
    let server = MockServer::start().await;
    Mock::given(path("/jobs/j"))
        .respond_with(ResponseTemplate::new(200).set_body_json(job_body("Pending")))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(path("/jobs/j"))
        .respond_with(ResponseTemplate::new(200).set_body_json(job_body("Processing")))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(path("/jobs/j"))
        .respond_with(ResponseTemplate::new(200).set_body_json(job_body("Failed")))
        .mount(&server)
        .await;

    let options = WaitOptions::default()
        .poll_interval(Duration::from_millis(100))
        .timeout(Duration::from_secs(10));
    let job = client(&server).wait_for_job("j", options).await.unwrap();
    assert_eq!(job.status, JobStatus::Failed);
    assert_eq!(request_count(&server).await, 3);
}

#[tokio::test]
async fn wait_for_job_stops_at_its_maximum_waiting_time() {
    let server = MockServer::start().await;
    Mock::given(path("/jobs/j"))
        .respond_with(ResponseTemplate::new(200).set_body_json(job_body("Processing")))
        .mount(&server)
        .await;

    let options = WaitOptions::default()
        .poll_interval(Duration::from_millis(100))
        .timeout(Duration::from_millis(350));
    let started = Instant::now();
    let error = client(&server)
        .wait_for_job("j", options)
        .await
        .unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(2));
    match error {
        Error::WaitTimeout {
            job_id,
            last_status,
            timeout,
        } => {
            assert_eq!(job_id, "j");
            assert_eq!(last_status, JobStatus::Processing);
            assert_eq!(timeout, Duration::from_millis(350));
        }
        other => panic!("expected WaitTimeout, got {other:?}"),
    }
    assert!(request_count(&server).await >= 3);
}

#[tokio::test]
async fn the_api_key_never_appears_in_debug_output_or_errors() {
    let server = MockServer::start().await;
    Mock::given(path("/jobs/j"))
        .respond_with(ResponseTemplate::new(401).set_body_json(json!({"error": "invalid_api_key"})))
        .mount(&server)
        .await;
    Mock::given(path("/usage"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(usage_body())
                .set_delay(Duration::from_secs(3)),
        )
        .mount(&server)
        .await;

    let builder = Client::builder(KEY)
        .base_url(server.uri())
        .timeout(Duration::from_millis(100))
        .retry_policy(RetryPolicy::none());
    let client = builder.clone().build().unwrap();
    let api_error = client.get_job("j").await.unwrap_err();
    let transport_error = client.get_usage().await.unwrap_err();

    let printed = [
        format!("{builder:?}"),
        format!("{client:?}"),
        format!("{api_error}"),
        format!("{api_error:?}"),
        format!("{transport_error}"),
        format!("{transport_error:?}"),
    ];
    for text in printed {
        assert!(!text.contains(KEY), "API key leaked in: {text}");
    }
}

#[test]
fn invalid_configuration_is_rejected_without_echoing_the_key() {
    assert!(matches!(Client::new(""), Err(Error::Config(_))));

    let bad_key = "sk_line\nbreak";
    let error = Client::new(bad_key).unwrap_err();
    assert!(matches!(error, Error::Config(_)));
    assert!(!error.to_string().contains("sk_line"));

    let error = Client::builder(KEY)
        .base_url("ftp://example.test")
        .build()
        .unwrap_err();
    assert!(matches!(error, Error::Config(_)));
    assert!(Client::builder(KEY).base_url("not a url").build().is_err());
}
