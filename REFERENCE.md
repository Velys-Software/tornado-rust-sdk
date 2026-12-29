# Tornado Rust SDK reference

Describes version 0.1.1 of the SDK.

This page lists the main types and methods of the SDK. For a guided introduction, read the [README](README.md). For the meaning of every API field, read the [API documentation](https://docs.tornadoapi.io).

## Contents

- [Installation](#installation)
- [Client and options](#client-and-options)
- [Methods](#methods)
- [Job options](#job-options)
- [Job fields](#job-fields)
- [Waiting for completion](#waiting-for-completion)
- [Bulk requests and batches](#bulk-requests-and-batches)
- [Errors](#errors)
- [Retries and timeouts](#retries-and-timeouts)
- [Webhooks](#webhooks)
- [Examples](#examples)
- [Development and tests](#development-and-tests)
- [Publishing](#publishing)

## Installation

```toml
[dependencies]
tornado-api = { git = "https://github.com/Velys-Software/tornado-rust-sdk", tag = "v0.1.1" }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

- Crate `tornado-api`, imported as `tornado_api`, version 0.1.1, edition 2021.
- Asynchronous, based on `reqwest` with rustls, and on `tokio`.

## Client and options

```rust
use std::time::Duration;
use tornado_api::{Client, RetryPolicy};

let client = Client::new(std::env::var("TORNADO_API_KEY")?)?;

let custom = Client::builder(std::env::var("TORNADO_API_KEY")?)
    .timeout(Duration::from_secs(30))
    .retry_policy(RetryPolicy::default().max_retries(5))
    .build()?;
```

| `ClientBuilder` method | Default | Meaning |
|---|---|---|
| `base_url` | `https://api.tornadoapi.io` (`DEFAULT_BASE_URL`) | API base URL |
| `timeout` | 60 seconds | Timeout of one HTTP attempt |
| `connect_timeout` | 10 seconds | Timeout of the connection |
| `retry_policy` | `RetryPolicy::default()` | See [Retries and timeouts](#retries-and-timeouts) |
| `max_retries` | 3 | Shortcut that changes only the number of retries |

`Client` is cheap to clone. The key goes in the `x-api-key` header. Secrets are stored in `SecretString`, whose debug output is hidden.

## Methods

Every method is `async` and returns `tornado_api::Result<T>`.

| Method | Route | `T` |
|---|---|---|
| `create_job(&CreateJobRequest)` | `POST /jobs` | `CreateJobResponse` |
| `get_job(&str)` | `GET /jobs/{id}` | `Job` |
| `wait_for_job(&str, WaitOptions)` | polls `GET /jobs/{id}` | `Job` |
| `list_jobs(&ListJobsParams)` | `GET /jobs` | `JobList` |
| `cancel_job(&str)` | `DELETE /jobs/{id}` | `CancelJobResponse` |
| `retry_job(&str)` | `POST /jobs/{id}/retry` | `RetryJobResponse` |
| `create_bulk_jobs(&BulkJobsRequest)` | `POST /jobs/bulk` | `BulkJobsResponse` |
| `get_batch(&str)` | `GET /batch/{id}` | `Batch` |
| `rename_batch_jobs(&str, &[BatchRename])` | `PATCH /batch/{id}/jobs` | `RenameBatchJobsResponse` |
| `start_batch(&str)` | `POST /batch/{id}/start` | `StartBatchResponse` |
| `get_metadata(&str)` | `POST /metadata` | `Metadata` |
| `is_short(&str)` | `POST /is-short` | `IsShortResponse` |
| `spotify_show_has_video(&str)` | `GET /spotify/show/{id}/hasVideo` | `SpotifyHasVideoResponse` |
| `get_usage()` | `GET /usage` | `Usage` |

`CreateJobResponse` is an enum: `Job(JobCreated)` or `Batch(BatchCreated)`. `job_id()`, `batch_id()` and `job_ids()` read it without a match. `ListJobsParams::default()` has the setters `limit`, `offset` and `status`.

### Not covered

This version has no method for `DELETE /jobs/{id}/file`, no wait helper for batches, and no account settings (saved destinations, notifications).

## Job options

Build the request with `CreateJobRequest::new(url)`, then chain one setter per option.

| Option | API field | Bulk | Meaning |
|---|---|---|---|
| `format` | `format` | yes | Output container: `mp4`, `mkv`, `webm`, `mov`, `m4a`, `mp3`, `ogg`, `opus` |
| `video_codec` | `video_codec` | yes | `copy`, `h264`, `h265`, `hevc`, `vp9`, `vp8` |
| `audio_codec` | `audio_codec` | yes | `copy`, `aac`, `opus`, `mp3`, `vorbis` |
| `audio_bitrate` | `audio_bitrate` | yes | Audio bitrate, for example `192k` |
| `video_quality` | `video_quality` | yes | CRF value, 0 to 51 (lower is better); used only when the video codec is not `copy` |
| `quality_preset` | `quality_preset` | yes | `highest`, `high`, `medium`, `low`, `lowest` |
| `max_resolution` | `max_resolution` | yes | `best`, `2160`, `1440`, `1080`, `720`, `480`, `360`, `240`, `144`, `lowest` |
| `filename` | `filename` | per item | Output file name; for bulk, set it on each item |
| `folder` | `folder` | yes | Folder prefix of the delivered file |
| `audio_only` | `audio_only` | yes | Deliver audio only; set the format explicitly |
| `download_subtitles` | `download_subtitles` | yes | Also deliver subtitles |
| `download_thumbnail` | `download_thumbnail` | yes | Also deliver the thumbnail. Do not rely on it for YouTube: the job can complete without one |
| `clip_start` | `clip_start` | yes | Start of a single clip, for example `00:01:30` |
| `clip_end` | `clip_end` | yes | End of a single clip |
| `clips` | `clips` | no | Several clips (1 to 100) from one source; cannot be combined with the single clip fields |
| `live_recording` | `live_recording` | yes | Record a live stream |
| `live_from_start` | `live_from_start` | yes | Record the live stream from its beginning |
| `max_duration` | `max_duration` | yes | Maximum recording time of a live stream, in seconds. On-demand videos are delivered, and billed, in full |
| `wait_for_video` | `wait_for_video` | yes | Wait for a scheduled stream |
| `webhook_url` | `webhook_url` | yes | URL that receives the job notifications |
| `enable_progress_webhook` | `enable_progress_webhook` | no | Also send `progress` notifications |
| `storage` | `storage` | no | Destination credentials for this job only |
| `storage_provider` | `storage_provider` | no | Use a destination saved on your account; exclusive with inline storage |
| `paused` | `paused` | no | Create a Spotify show batch without starting it |
| `cookies` | `cookies` | no | Cookies used for this job, treated as a secret |

`clips` takes an iterator of `ClipRange::new(start, end)`. `storage_provider` takes a `StorageProvider`. `storage` takes one of these values:

- `S3Storage::new(endpoint, bucket, region, access_key, secret_key)`
- `BlobStorage::with_account_key(account_name, container, account_key)` or `BlobStorage::with_sas_token(account_name, container, sas_token)`
- `GcsStorage::new(project_id, bucket, service_account_json)`
- `OssStorage::new(endpoint, bucket, access_key_id, access_key_secret)`

Each has the setters `folder_prefix` and `base_folder`.

## Job fields

The main fields of `Job` are:

| Field | Meaning |
|---|---|
| `id` | Job ID |
| `status` | Current status, see [Waiting for completion](#waiting-for-completion) |
| `step` | Processing step while the job runs |
| `s3_url` | Delivery URL of the main file; use it unchanged, query string included. Filled by `get_job` and `wait_for_job`, empty in `list_jobs` |
| `s3_key` | Storage key of the main file. Filled by `list_jobs` only, empty after `get_job` and `wait_for_job` |
| `subtitle_url` | Delivery URL of the subtitles |
| `thumbnail_url` | Delivery URL of the thumbnail |
| `clip_files` | One entry per clip, in request order |
| `content_notice` | Set on a full-video job whose file starts later than the video, because the first part of a live replay could not be retrieved |
| `reencoding_notice` | Set when the file was delivered without the conversion asked for |
| `file_size` | Size of the delivered file, in bytes |
| `error` | Human-readable reason; the text can change |
| `error_type` | `error` or `warning` |
| `failure_kind` | Stable reason code, for example `private` or `geo_blocked` |
| `failure` | Details of the typed failure |
| `title` | Title of the source |
| `batch_id` | Parent batch, if any |
| `requested_quality` | Quality requested |
| `actual_quality` | Quality delivered |
| `created_at` | Creation time (Unix milliseconds) |
| `finished_at` | End time (Unix milliseconds) |
| `webhook_status` | State of the notification delivery |

`Job` also carries timing measurements and the options sent at creation. Fields unknown to this version are kept in `extra`. `is_final()` and `is_completed()` test the status. Enums such as `JobStatus` and `FailureKind` have an `Other(String)` variant for values added later.

## Waiting for completion

`wait_for_job` polls until `job.is_final()` is true. A failed job is returned as `Ok(job)`: check `status`.

| Status | Final | Meaning |
|---|---|---|
| `Pending` | no | Queued |
| `Processing` | no | In progress |
| `Completed` | yes | The file was delivered |
| `Failed` | yes | Technical failure, destination refusal or account refusal |
| `Warning` | yes | The content cannot be delivered (private, geo-blocked, and so on) |
| `Skipped` | yes | The job was skipped |
| `Cancelled` | yes | Cancelled through the API |
| `CancelledByAdmin` | yes | Cancelled by Tornado |

| `WaitOptions` field and setter | Default |
|---|---|
| `poll_interval` | 3 seconds; values under 100 ms are raised to 100 ms |
| `timeout` | 10 minutes |

The limit is checked between two reads: a read in progress, with its retries, is not cut. When the time is over, the error is `Error::WaitTimeout`, with `job_id`, `last_status` and `timeout`. The job continues on the server.

## Bulk requests and batches

A bulk request and a batch are different things:

- A **bulk request** submits 1 to 100 URLs that share the same options. Its `batch_id` groups the jobs, but it cannot be read with `GET /batch/{id}`: follow each returned job ID. The API can accept only part of the list: compare the returned total with the number of URLs you sent. `rejected_jobs` then gives the positions, from 0, of the items to submit again. It is empty when every item was accepted.
- A **batch** is created by the API when the URL of a job is a playlist, a channel or a Spotify show. It has its own status and counters. A video link that also names a playlist (`watch?v=…&list=PL…`) counts as a playlist: every video is downloaded, and each one is billed.

| Batch status | Meaning |
|---|---|
| `paused` | Created with the paused option, not started |
| `processing` | Children are running |
| `completed` | Every child succeeded |
| `finished` | Every child is done, some failed or were skipped |

Build a bulk request with `BulkJobsRequest::new(iter)`, from URLs or from `BulkJob::new(url).filename(name)`. `MAX_BULK_JOBS` is 100; the client does not check it, the API does.

There is no batch wait helper. Poll `get_batch` and test `Batch::is_done()`, which is true when the status is `completed` or `finished`, or when `processed_episodes()` reaches the total. See the example below. `rename_batch_jobs` takes `BatchRename::new(job_id, filename)` values and works on a paused batch only.

## Errors

| `Error` variant | Meaning |
|---|---|
| `Api` | HTTP error; holds a boxed `ApiError` |
| `Transport` | No usable HTTP response |
| `CreationResponseLost` | The API confirmed a creation, but the answer was cut before the ID arrived |
| `Decode` | A success response could not be decoded |
| `InvalidRequest` | An argument was refused before sending |
| `Config` | Invalid client configuration |
| `WaitTimeout` | A wait reached its limit |

`Error::api_error()`, `status()` and `is_timeout()` avoid a match. `ApiError` offers `status()`, `code()`, `message()`, `body()`, `text()`, `retry_after()`, `location()` (address of a redirect that was not followed), `is_unauthorized()`, `is_forbidden()`, `is_not_found()`, `is_rate_limited()` and `is_server_error()`.

Branch on the status and on the failure kind, not on the text of the error.

## Retries and timeouts

| `RetryPolicy` setter | Default |
|---|---|
| `max_retries` | 3 |
| `initial_backoff` | 500 ms |
| `max_backoff` | 30 seconds |
| `max_retry_after` | 60 seconds |
| `retry_job_creation_on_server_error` | `false` |

| Situation | Reads and repeatable calls | `create_job`, `create_bulk_jobs`, `retry_job` |
|---|---|---|
| 429 | retried | retried |
| 5xx | retried | not retried, unless the option is on |
| Timeout, or connection lost after the request was sent | retried | not retried, unless the option is on |
| Connection not opened | retried | retried |

The option is `retry_job_creation_on_server_error`. Turning it on can create a job twice.

The wait doubles at each attempt, without random jitter. A `Retry-After` in seconds is respected; the date form is ignored. A delay above `max_retry_after` returns the error at once. `RetryPolicy::none()` disables retries.

Once a success status has arrived for a creation, nothing is sent again, whatever the policy and even if the rest of the answer is cut. The error is `Error::CreationResponseLost`: find the job with `list_jobs`. The same holds for `Error::Decode` after a creation call.

When the answer to `cancel_job` is lost, the next attempt can get a 400 because the first one worked. The job is then read once, and the call succeeds if it is `Cancelled`; `message` is `None` in that case.

Redirects are followed, up to 10, only within the same origin (scheme, host and port), or from HTTP to HTTPS on the same host. A `POST` answered with 301, 302 or 303 is not followed, because it would become a `GET`. A redirect that is not followed is returned as `Error::Api`, and `location()` gives its address. Nothing is sent to its target.

**Before you submit again after an error:** an error without a response does not prove that nothing was created. The API can keep creating jobs, for example for a long channel, after the client gave up. Look at `list_jobs` first, because a second submission is downloaded and billed too. The jobs of a batch carry its batch ID.

**Large playlists, channels and shows** can take minutes to list, and the API answers only once the list is complete. Use a client built with `.timeout(Duration::from_secs(120))` for that call. Beyond about 2 minutes, a gateway can answer 5xx while the batch is still being created.

The end of a wait does not stop the job: it continues on the server. [Cancelling a job](https://docs.tornadoapi.io/api-reference/jobs/cancel) while it downloads is billed for the data already downloaded.

## Webhooks

Tornado has two families of notifications. Endpoints created for an organization in the dashboard use one of two modes, chosen there: a shared key in the `X-Tornado-Webhook-Key` header, or an HMAC signature in `X-Tornado-Signature`. In signature mode the shared key is not sent, so check the mode of your endpoint first. Notifications sent to the `webhook_url` of a job can carry an `X-Tornado-Signature` header of the form `t=<unix-seconds>,v1=<hex-hmac>` when signing is enabled for your key.

| Family | Event | Sent when |
|---|---|---|
| Job (`type`) | `job_processing` | The job started |
| Job | `job_completed` | The file was delivered |
| Job | `job_failed` | The job ended as `Failed` |
| Job | `job_warning` | The job ended as `Warning` |
| Job | `job_skipped` | The job ended as `Skipped` |
| Job | `progress` | The stage changed, only with the progress option |
| Job | `batch_completed` | Every child of a batch is done |
| Organization (`event`) | `job.completed` | A job completed |
| Organization | `job.failed` | A job failed or ended with a warning |

The helpers are in `tornado_api::webhook`:

| Item | Role |
|---|---|
| `verify_webhook_key(expected, received)` | Compares the shared key in constant time. The expected key comes first; `received` is an `Option<&str>` |
| `SignatureHeader::parse(value)` | Parses the signature header; read it with `timestamp()` and `v1()` |
| `SignatureHeader::verify_timestamp(tolerance)` | Checks the age of the timestamp |
| `WebhookEvent::from_slice(body)` | Decodes a job event into an enum |
| `OrganizationEvent::from_slice(body)` | Decodes an organization event; `job_id()` reads the job |
| `WEBHOOK_KEY_HEADER`, `SIGNATURE_HEADER` | Header names |
| `WebhookError` | Error of these helpers |

The SDK parses the signature header but does not compute the HMAC. Compute it on the raw body as described by the signing contract of your key.

Deliveries can be repeated. Deduplicate job events by event type and job ID (batch ID for `batch_completed`), and organization events by `delivery_id`. Answer with a 2xx status quickly and do long work in the background.

## Examples

Create a job and wait for it:

```rust
use std::time::Duration;
use tornado_api::{Client, CreateJobRequest, JobStatus, WaitOptions};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = Client::new(std::env::var("TORNADO_API_KEY")?)?;
    let request = CreateJobRequest::new("https://www.youtube.com/watch?v=VIDEO_ID")
        .format("mp4")
        .max_resolution("1080");
    let created = client.create_job(&request).await?;

    if let Some(job_id) = created.job_id() {
        let options = WaitOptions::default().timeout(Duration::from_secs(900));
        let job = client.wait_for_job(job_id, options).await?;
        match job.status {
            JobStatus::Completed => println!("{}", job.s3_url.unwrap_or_default()),
            status => println!("{status}: {}", job.error.unwrap_or_default()),
        }
    }
    Ok(())
}
```

Submit several URLs:

```rust
use tornado_api::{BulkJob, BulkJobsRequest};

let request = BulkJobsRequest::new([
    BulkJob::new("https://www.youtube.com/watch?v=VIDEO_ID"),
    BulkJob::new("https://www.youtube.com/watch?v=VIDEO_ID_2").filename("second"),
])
.folder("my-folder");
let bulk = client.create_bulk_jobs(&request).await?;
println!("{:?}", bulk.job_ids);
for position in bulk.rejected_jobs {
    eprintln!("submit again: {}", request.jobs[position].url);
}
```

Wait for a batch:

```rust
use std::time::Duration;

let batch = tokio::time::timeout(Duration::from_secs(3600), async {
    loop {
        let batch = client.get_batch(batch_id).await?;
        if batch.is_done() {
            return Ok::<_, tornado_api::Error>(batch);
        }
        tokio::time::sleep(Duration::from_secs(10)).await;
    }
})
.await??;
```

Keep the time limit: a batch created with the paused option stays `paused` until you start it, and `is_done()` is then never true.

A complete program is in [`examples/wait_for_job.rs`](examples/wait_for_job.rs).

## Development and tests

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
```

Tests use `wiremock`, a local mock server, and never call the real API. `tests/documented_fields.rs` compares the types with the fields of the API documentation, and `tests/readme.rs` checks the README. GitHub Actions runs these checks on Rust 1.88 and on the latest stable version.

| File | Content |
|---|---|
| `src/client.rs` | `Client`, `ClientBuilder`, `WaitOptions` |
| `src/models.rs` | Requests, responses, enums |
| `src/error.rs` | `Error`, `ApiError` |
| `src/retry.rs` | `RetryPolicy` |
| `src/secret.rs` | `SecretString` |
| `src/webhook.rs` | Webhook helpers |
| `tests/documented_fields.rs`, `tests/readme.rs`, `tests/endpoints.rs`, `tests/resilience.rs`, `tests/webhooks.rs` | Integration tests |

## Publishing

The SDK is distributed by Git tags, such as `v0.1.1`; the README announces a registry package for later. Change the version in `Cargo.toml`, run the commands above, then create the tag. The repository contains no release automation.
