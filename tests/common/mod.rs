#![allow(dead_code)]

use std::time::Duration;

use tornado_api::{Client, RetryPolicy};
use wiremock::MockServer;

/// Fake key used only against the local mock server.
pub const KEY: &str = "sk_test_never_printed_7f3a";

/// Retries with very short waits so the tests stay fast.
pub fn fast_retry() -> RetryPolicy {
    RetryPolicy::default()
        .initial_backoff(Duration::from_millis(10))
        .max_backoff(Duration::from_millis(40))
}

pub fn client(server: &MockServer) -> Client {
    client_with(server, fast_retry())
}

pub fn client_with(server: &MockServer, retry: RetryPolicy) -> Client {
    Client::builder(KEY)
        .base_url(server.uri())
        .retry_policy(retry)
        .build()
        .expect("client")
}

pub async fn request_count(server: &MockServer) -> usize {
    server
        .received_requests()
        .await
        .expect("recording enabled")
        .len()
}
