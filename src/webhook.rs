//! Receiving webhooks.
//!
//! Tornado API sends two families of webhooks, each with its own payload and
//! verification:
//!
//! * **Organization endpoints**, configured in the dashboard. With *Simple
//!   key* verification, each request carries the endpoint key in the
//!   [`WEBHOOK_KEY_HEADER`] header: check it with [`verify_webhook_key`], then
//!   parse the body with [`OrganizationEvent::from_slice`].
//! * **Per-job webhooks**, sent to the `webhook_url` of a job. Parse the body
//!   with [`WebhookEvent::from_slice`]. When signing is enabled for your key,
//!   requests carry [`SIGNATURE_HEADER`] in the form
//!   `t=<unix-seconds>,v1=<hex-hmac>`: [`SignatureHeader`] parses it and checks
//!   the replay window. This release does not compute the HMAC digest itself.
//!
//! Deliveries can be repeated in both families: deduplicate before acting.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::models::{BatchStatus, ClipFile, ContentNotice, Failure, FailureKind, ProgressStage};

/// Header carrying the key of an organization endpoint (Simple key mode).
pub const WEBHOOK_KEY_HEADER: &str = "X-Tornado-Webhook-Key";

/// Header carrying the signature of a per-job webhook, when signing is enabled.
pub const SIGNATURE_HEADER: &str = "X-Tornado-Signature";

/// Why a webhook was rejected. Messages never contain key values.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum WebhookError {
    /// No key is configured on the receiving side.
    #[error("no webhook key is configured on the receiving side")]
    KeyNotConfigured,
    /// The request has no `X-Tornado-Webhook-Key` header.
    #[error("the X-Tornado-Webhook-Key header is missing")]
    MissingKey,
    /// The header does not match the configured key.
    #[error("the X-Tornado-Webhook-Key header does not match the configured key")]
    KeyMismatch,
    /// The `X-Tornado-Signature` header cannot be parsed.
    #[error("the X-Tornado-Signature header is malformed: {0}")]
    MalformedSignature(&'static str),
    /// The signature timestamp is outside the accepted window.
    #[error("the signature timestamp is outside the accepted window")]
    TimestampOutsideTolerance,
    /// The payload has no `type` field (per-job family).
    #[error("the webhook payload has no `type` field")]
    MissingEventType,
    /// The body is not valid JSON or does not match the documented payload.
    #[error("invalid webhook payload: {0}")]
    InvalidPayload(#[source] serde_json::Error),
}

/// Checks the `X-Tornado-Webhook-Key` header of an organization endpoint.
///
/// `expected` is the key shown once when the endpoint was created; `received`
/// is the header value, `None` when absent. The comparison runs in constant
/// time for keys of equal length. An empty `expected` key rejects everything.
///
/// ```
/// use tornado_api::webhook::{verify_webhook_key, WebhookError};
///
/// assert!(verify_webhook_key("whk_saved", Some("whk_saved")).is_ok());
/// assert!(matches!(verify_webhook_key("whk_saved", None), Err(WebhookError::MissingKey)));
/// ```
pub fn verify_webhook_key(expected: &str, received: Option<&str>) -> Result<(), WebhookError> {
    if expected.is_empty() {
        return Err(WebhookError::KeyNotConfigured);
    }
    let received = received.ok_or(WebhookError::MissingKey)?;
    if constant_time_eq(expected.as_bytes(), received.as_bytes()) {
        Ok(())
    } else {
        Err(WebhookError::KeyMismatch)
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let diff = a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y));
    std::hint::black_box(diff) == 0
}

/// Parsed `X-Tornado-Signature` header: `t=<unix-seconds>,v1=<hex-hmac>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignatureHeader {
    timestamp: i64,
    v1: String,
}

impl SignatureHeader {
    /// Parses the header value. Pairs can come in any order; unknown keys are
    /// ignored; if `v1` is repeated, the first one is kept.
    pub fn parse(value: &str) -> Result<Self, WebhookError> {
        let mut timestamp = None;
        let mut v1 = None;
        for part in value.split(',') {
            let Some((key, val)) = part.trim().split_once('=') else {
                return Err(WebhookError::MalformedSignature(
                    "expected comma-separated key=value pairs",
                ));
            };
            match key.trim() {
                "t" => {
                    let parsed = val.trim().parse::<i64>().map_err(|_| {
                        WebhookError::MalformedSignature("t is not a Unix timestamp in seconds")
                    })?;
                    timestamp = Some(parsed);
                }
                "v1" if v1.is_none() => v1 = Some(val.trim().to_owned()),
                _ => {}
            }
        }
        let timestamp = timestamp.ok_or(WebhookError::MalformedSignature("missing t="))?;
        let v1 = v1.ok_or(WebhookError::MalformedSignature("missing v1="))?;
        if v1.is_empty() || v1.len() % 2 != 0 || !v1.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(WebhookError::MalformedSignature(
                "v1 is not a hexadecimal digest",
            ));
        }
        Ok(Self { timestamp, v1 })
    }

    /// The `t` value, Unix seconds.
    pub fn timestamp(&self) -> i64 {
        self.timestamp
    }

    /// The `v1` value, a hexadecimal HMAC digest.
    pub fn v1(&self) -> &str {
        &self.v1
    }

    /// Rejects the signature when `t` is further than `tolerance` from the
    /// current system time, in either direction (replay window).
    pub fn verify_timestamp(&self, tolerance: Duration) -> Result<(), WebhookError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX))
            .unwrap_or(0);
        self.verify_timestamp_at(now, tolerance)
    }

    /// Same as [`verify_timestamp`](Self::verify_timestamp) with an explicit
    /// current time, in Unix seconds.
    pub fn verify_timestamp_at(
        &self,
        now_unix: i64,
        tolerance: Duration,
    ) -> Result<(), WebhookError> {
        if now_unix.abs_diff(self.timestamp) > tolerance.as_secs() {
            return Err(WebhookError::TimestampOutsideTolerance);
        }
        Ok(())
    }
}

/// A delivery to an organization endpoint:
/// `{"event": "job.completed", "delivery_id": "…", "at": "…", "data": {"job_id": "…"}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct OrganizationEvent {
    /// Event name, for example `job.completed` or `job.failed`.
    pub event: String,
    /// Unique ID of this delivery: deduplicate on it.
    pub delivery_id: String,
    /// Time of the event, as sent by the API.
    pub at: Option<String>,
    /// Job fields.
    #[serde(default)]
    pub data: Map<String, Value>,
}

impl OrganizationEvent {
    /// Parses the raw request body.
    pub fn from_slice(body: &[u8]) -> Result<Self, WebhookError> {
        serde_json::from_slice(body).map_err(WebhookError::InvalidPayload)
    }

    /// `data.job_id`, when present.
    pub fn job_id(&self) -> Option<&str> {
        self.data.get("job_id").and_then(Value::as_str)
    }
}

/// A per-job webhook, sent to the `webhook_url` of a job, selected by its `type`.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum WebhookEvent {
    /// `job_processing`: a worker picked up the job.
    JobProcessing(JobProcessingEvent),
    /// `job_completed`: the file was delivered.
    JobCompleted(JobCompletedEvent),
    /// `job_failed`: technical failure.
    JobFailed(JobFailedEvent),
    /// `job_warning`: content warning (same fields as `job_failed`).
    JobWarning(JobFailedEvent),
    /// `job_skipped`: the job was deliberately not processed.
    JobSkipped(JobSkippedEvent),
    /// `batch_completed`: every item of a batch is done.
    BatchCompleted(BatchCompletedEvent),
    /// `progress`: a processing stage started or ended.
    Progress(ProgressEvent),
    /// A `type` this SDK version does not know, with the whole payload.
    Unknown {
        /// The `type` field.
        event_type: String,
        /// The whole payload.
        payload: Value,
    },
}

impl WebhookEvent {
    /// Parses the raw request body.
    pub fn from_slice(body: &[u8]) -> Result<Self, WebhookError> {
        let value: Value = serde_json::from_slice(body).map_err(WebhookError::InvalidPayload)?;
        Self::from_value(value)
    }

    /// Parses an already decoded JSON payload.
    pub fn from_value(mut value: Value) -> Result<Self, WebhookError> {
        let event_type = value
            .get("type")
            .and_then(Value::as_str)
            .ok_or(WebhookError::MissingEventType)?
            .to_owned();
        let known = matches!(
            event_type.as_str(),
            "job_processing"
                | "job_completed"
                | "job_failed"
                | "job_warning"
                | "job_skipped"
                | "batch_completed"
                | "progress"
        );
        if !known {
            return Ok(Self::Unknown {
                event_type,
                payload: value,
            });
        }
        if let Value::Object(map) = &mut value {
            map.remove("type");
        }
        let event = match event_type.as_str() {
            "job_processing" => Self::JobProcessing(decode(value)?),
            "job_completed" => Self::JobCompleted(decode(value)?),
            "job_failed" => Self::JobFailed(decode(value)?),
            "job_warning" => Self::JobWarning(decode(value)?),
            "job_skipped" => Self::JobSkipped(decode(value)?),
            "batch_completed" => Self::BatchCompleted(decode(value)?),
            _ => Self::Progress(decode(value)?),
        };
        Ok(event)
    }

    /// The `type` of the event.
    pub fn event_type(&self) -> &str {
        match self {
            Self::JobProcessing(_) => "job_processing",
            Self::JobCompleted(_) => "job_completed",
            Self::JobFailed(_) => "job_failed",
            Self::JobWarning(_) => "job_warning",
            Self::JobSkipped(_) => "job_skipped",
            Self::BatchCompleted(_) => "batch_completed",
            Self::Progress(_) => "progress",
            Self::Unknown { event_type, .. } => event_type,
        }
    }

    /// The job ID, for job events.
    pub fn job_id(&self) -> Option<&str> {
        match self {
            Self::JobProcessing(event) => Some(&event.job_id),
            Self::JobCompleted(event) => Some(&event.job_id),
            Self::JobFailed(event) | Self::JobWarning(event) => Some(&event.job_id),
            Self::JobSkipped(event) => Some(&event.job_id),
            Self::Progress(event) => Some(&event.job_id),
            Self::BatchCompleted(_) => None,
            Self::Unknown { payload, .. } => payload.get("job_id").and_then(Value::as_str),
        }
    }
}

fn decode<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, WebhookError> {
    serde_json::from_value(value).map_err(WebhookError::InvalidPayload)
}

/// Payload of `job_processing`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct JobProcessingEvent {
    /// Job UUID.
    pub job_id: String,
    /// Always `processing`.
    pub status: Option<String>,
    /// Original source URL.
    pub url: Option<String>,
    /// Human-readable status message.
    pub message: Option<String>,
    /// Fields not modelled by this SDK version.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Payload of `job_completed`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct JobCompletedEvent {
    /// Job UUID.
    pub job_id: String,
    /// `completed`.
    pub status: Option<String>,
    /// Original source URL.
    pub url: Option<String>,
    /// Storage key of the file; not a download URL.
    pub key: Option<String>,
    /// Delivery URL, possibly `None`.
    pub s3_url: Option<String>,
    /// Folder prefix given at creation.
    pub folder: Option<String>,
    /// Title.
    pub title: Option<String>,
    /// Description.
    pub description: Option<String>,
    /// Release or upload date, ISO 8601.
    pub release_date: Option<String>,
    /// Name of the source channel.
    pub channel: Option<String>,
    /// Set when the file does not start at the beginning of the video; not an error.
    /// Boxed to keep the other [`WebhookEvent`]s small.
    pub content_notice: Option<Box<ContentNotice>>,
    /// Storage key of the subtitles.
    pub subtitle_key: Option<String>,
    /// Delivery URL of the subtitles.
    pub subtitle_url: Option<String>,
    /// Storage key of the thumbnail.
    pub thumbnail_key: Option<String>,
    /// Delivery URL of the thumbnail.
    pub thumbnail_url: Option<String>,
    /// Files of a multi-clip job, in request order.
    pub clip_files: Option<Vec<ClipFile>>,
    /// Set when a requested conversion was not applied.
    pub reencoding_notice: Option<String>,
    /// Fields not modelled by this SDK version.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Payload of `job_failed` and `job_warning`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct JobFailedEvent {
    /// Job UUID.
    pub job_id: String,
    /// `failed` or `warning`.
    pub status: Option<String>,
    /// Original source URL.
    pub url: Option<String>,
    /// Same text as the job's `error`.
    pub error: Option<String>,
    /// Stable class of the outcome, when established.
    pub failure_kind: Option<FailureKind>,
    /// Details of the typed failure.
    pub failure: Option<Failure>,
    /// Fields not modelled by this SDK version.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Payload of `job_skipped`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct JobSkippedEvent {
    /// Job UUID.
    pub job_id: String,
    /// Always `skipped`.
    pub status: Option<String>,
    /// Original source URL.
    pub url: Option<String>,
    /// Why the job was skipped.
    pub reason: Option<String>,
    /// Fields not modelled by this SDK version.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Payload of `batch_completed`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BatchCompletedEvent {
    /// Batch UUID.
    pub batch_id: String,
    /// `completed` (all succeeded) or `finished` (some failed or were skipped).
    pub status: Option<BatchStatus>,
    /// Original show or playlist URL.
    pub show_url: Option<String>,
    /// Folder prefix.
    pub folder: Option<String>,
    /// Items in the batch.
    #[serde(default)]
    pub total_episodes: u64,
    /// Items completed.
    #[serde(default)]
    pub completed_episodes: u64,
    /// Items failed, including content warnings.
    #[serde(default)]
    pub failed_episodes: u64,
    /// Items skipped.
    #[serde(default)]
    pub skipped_episodes: u64,
    /// Fields not modelled by this SDK version.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Payload of `progress` (sent when `enable_progress_webhook` is set).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ProgressEvent {
    /// Job UUID.
    pub job_id: String,
    /// Original source URL.
    pub url: Option<String>,
    /// Stage that started or ended.
    pub stage: Option<ProgressStage>,
    /// Progress percentage of the stage.
    pub progress_percent: Option<f64>,
    /// Fields not modelled by this SDK version.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
