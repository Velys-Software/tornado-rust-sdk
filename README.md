# Tornado API Rust SDK

Every method, option and default: [REFERENCE.md](https://github.com/Velys-Software/tornado-rust-sdk/blob/main/REFERENCE.md).

Official Rust client for [Tornado API](https://tornadoapi.io). Send a YouTube or
Spotify URL; Tornado API downloads the video or audio and delivers the file to
your own storage (S3-compatible, Azure Blob, Google Cloud Storage, Alibaba OSS).

- Asynchronous, built on `reqwest` with `rustls`.
- Typed requests and responses, typed errors (HTTP status, code, message).
- Retries with increasing waits on `429` and `5xx`, honouring `Retry-After`.
- Polling helper with a maximum waiting time.
- Webhook helpers: organization key check, signature header parsing, typed events.
- The API key is never written to `Debug` output or error messages.

Product page: <https://tornadoapi.io/youtube-downloader-api> ·
API documentation: <https://docs.tornadoapi.io>

## Installation

Add the crate as a Git dependency in `Cargo.toml`:

```toml
[dependencies]
tornado-api = { git = "https://github.com/Velys-Software/tornado-rust-sdk", tag = "v0.1.0" }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

Or with Cargo: `cargo add tornado-api --git https://github.com/Velys-Software/tornado-rust-sdk --tag v0.1.0`.

Registry package coming soon.

## Quick start

```rust,no_run
use tornado_api::{Client, CreateJobRequest, WaitOptions};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = Client::new(std::env::var("TORNADO_API_KEY")?)?;
    let request = CreateJobRequest::new("https://www.youtube.com/watch?v=VIDEO_ID").max_resolution("1080");
    let created = client.create_job(&request).await?;
    let job_id = created.job_id().ok_or("this URL created a batch of jobs")?;
    let job = client.wait_for_job(job_id, WaitOptions::default()).await?;
    println!("{}: {:?}", job.status, job.s3_url);
    Ok(())
}
```

## Waiting for a job

`wait_for_job` polls `GET /jobs/{id}` until the job reaches a final status
(`Completed`, `Failed`, `Warning`, `Skipped`, `Cancelled`, `CancelledByAdmin`)
and returns the job whatever that status is. It returns `Error::WaitTimeout`
when the maximum waiting time elapses first.

```rust,no_run
use std::time::Duration;
use tornado_api::{Client, CreateJobRequest, FailureKind, JobStatus, WaitOptions};

async fn download(client: &Client, url: &str) -> Result<(), tornado_api::Error> {
    let created = client.create_job(&CreateJobRequest::new(url).format("mp4")).await?;
    let Some(job_id) = created.job_id() else {
        // Playlists, channels and Spotify shows create one job per item.
        println!("batch with {} jobs", created.job_ids().len());
        return Ok(());
    };

    let options = WaitOptions::default()
        .poll_interval(Duration::from_secs(3))
        .timeout(Duration::from_secs(30 * 60));
    let job = client.wait_for_job(job_id, options).await?;

    match job.status {
        JobStatus::Completed => println!("delivered: {:?}", job.s3_url),
        JobStatus::Warning if job.failure_kind == Some(FailureKind::AgeRestricted) => {
            println!("age-restricted: outcome recorded, not retried")
        }
        _ => println!("{}: {:?} ({:?})", job.status, job.error, job.failure_kind),
    }
    Ok(())
}
```

## Other operations

```rust,no_run
use tornado_api::{BatchRename, BulkJobsRequest, Client, JobStatus, ListJobsParams};

async fn tour(client: &Client) -> Result<(), tornado_api::Error> {
    // Up to 100 URLs sharing the same options, in one HTTP request.
    let bulk = client
        .create_bulk_jobs(&BulkJobsRequest::new(["https://youtu.be/a", "https://youtu.be/b"]).folder("imports"))
        .await?;

    let failed = client.list_jobs(&ListJobsParams::default().status(JobStatus::Failed).limit(50)).await?;
    for job in &failed.jobs {
        client.retry_job(&job.id).await?;
    }
    client.cancel_job(&bulk.job_ids[0]).await?;

    // Batches created from a Spotify show, a playlist or a channel.
    let batch = client.get_batch("batch-uuid").await?;
    println!("{}/{} done", batch.processed_episodes(), batch.total_episodes);
    client.rename_batch_jobs("batch-uuid", &[BatchRename::new("job-uuid", "01 - Introduction")]).await?;
    client.start_batch("batch-uuid").await?;

    // Information without downloading.
    let metadata = client.get_metadata("https://www.youtube.com/watch?v=VIDEO_ID").await?;
    let short = client.is_short("https://www.youtube.com/shorts/SHORT_ID").await?;
    let show = client.spotify_show_has_video("11VjrLJfoiNvgjjqov4RWh").await?;
    let usage = client.get_usage().await?;
    println!("{:?} {:?} {} {}", metadata.title, short.video_type, show.has_video, usage.usage_count);
    Ok(())
}
```

Inline storage, saved destinations, clips, live recording and age-restricted
cookies are options of `CreateJobRequest`; see the
[job creation reference](https://docs.tornadoapi.io).

## Errors and retries

Every method returns `Result<T, tornado_api::Error>`. A non-2xx response is
`Error::Api`, which exposes the HTTP status, the `error` code, the `message`
and the whole JSON body:

```rust,no_run
use tornado_api::{Client, Error};

async fn status(client: &Client, job_id: &str) {
    match client.get_job(job_id).await {
        Ok(job) => println!("{}", job.status),
        Err(Error::Api(error)) if error.is_not_found() => println!("unknown job"),
        Err(Error::Api(error)) => println!("HTTP {} {:?}: {:?}", error.status(), error.code(), error.message()),
        Err(other) => println!("{other}"),
    }
}
```

The default `RetryPolicy` retries up to 3 times:

- `429` is retried for every request, after the `Retry-After` delay when the
  server gives one, otherwise after 0.5 s, 1 s, 2 s… (capped at 30 s).
- `5xx` and client-side timeouts are retried for reads, cancellations and
  batch operations. Requests that create jobs (`create_job`,
  `create_bulk_jobs`, `retry_job`) are not retried after a `5xx` or a timeout,
  because the job may already exist; enable
  `RetryPolicy::retry_job_creation_on_server_error` to change this.
- If the server asks to wait longer than `max_retry_after` (60 s), the error is
  returned instead.

```rust,no_run
use std::time::Duration;
use tornado_api::{Client, RetryPolicy};

fn build() -> Result<Client, tornado_api::Error> {
    Client::builder("sk_your_api_key")
        .timeout(Duration::from_secs(120))
        .connect_timeout(Duration::from_secs(5))
        .retry_policy(RetryPolicy::default().max_retries(5))
        .build()
}
```

## Webhooks

### Organization endpoints (Simple key)

Endpoints created in the dashboard send the key shown at creation in the
`X-Tornado-Webhook-Key` header. Call this from your HTTP framework with the
header value and the raw body:

```rust,no_run
use tornado_api::webhook::{verify_webhook_key, OrganizationEvent};

fn handle_org_webhook(key_header: Option<&str>, raw_body: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let expected = std::env::var("TORNADO_WEBHOOK_KEY")?;
    verify_webhook_key(&expected, key_header)?; // answer 401 on error
    let event = OrganizationEvent::from_slice(raw_body)?;
    // Deduplicate on event.delivery_id before acting.
    println!("{} for job {:?}", event.event, event.job_id());
    Ok(())
}
```

### Per-job webhooks (`webhook_url`)

```rust,no_run
use std::time::Duration;
use tornado_api::webhook::{SignatureHeader, WebhookEvent};

fn handle_job_webhook(signature: Option<&str>, raw_body: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    // When signing is enabled for your key: `X-Tornado-Signature: t=<unix-seconds>,v1=<hex-hmac>`.
    let signature = SignatureHeader::parse(signature.ok_or("missing X-Tornado-Signature")?)?;
    signature.verify_timestamp(Duration::from_secs(300))?;

    match WebhookEvent::from_slice(raw_body)? {
        WebhookEvent::JobCompleted(event) => println!("{} delivered: {:?}", event.job_id, event.s3_url),
        WebhookEvent::JobFailed(event) | WebhookEvent::JobWarning(event) => {
            println!("{} ended: {:?} {:?}", event.job_id, event.failure_kind, event.error)
        }
        other => println!("{} for {:?}", other.event_type(), other.job_id()),
    }
    Ok(())
}
```

This release parses the signature header and checks the replay window; it does
not compute the HMAC digest. Deliveries can be repeated: deduplicate on the
event type and job ID (or batch ID).

## Development

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Tests run against a local mock HTTP server; they never call the real API.

## Content and rights

Only submit content you own, have licensed, or are otherwise authorized to use. A public URL does not grant the right to copy or reuse its content. Use of the API is subject to the [Terms of Service](https://tornadoapi.io/terms) and the [Acceptable Use Policy](https://tornadoapi.io/acceptable-use). Rights holders can report content at [tornadoapi.io/notice-and-takedown](https://tornadoapi.io/notice-and-takedown).

## License

MIT
