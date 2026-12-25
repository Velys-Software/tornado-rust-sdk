//! Request and response types, named after the documented JSON fields.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::secret::SecretString;

/// Maximum number of items in one `POST /jobs/bulk` request.
pub const MAX_BULK_JOBS: usize = 100;

/// Declares an enum of documented string values plus an `Other` variant that
/// keeps values unknown to this SDK version verbatim.
macro_rules! string_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $( $(#[$vmeta:meta])* $variant:ident = $value:literal, )+
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        $vis enum $name {
            $( $(#[$vmeta])* $variant, )+
            /// A value this version of the SDK does not know, kept verbatim.
            Other(String),
        }

        impl $name {
            /// The value exactly as the API spells it.
            pub fn as_str(&self) -> &str {
                match self {
                    $( Self::$variant => $value, )+
                    Self::Other(value) => value.as_str(),
                }
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                match value {
                    $( $value => Self::$variant, )+
                    other => Self::Other(other.to_owned()),
                }
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self::from(value.as_str())
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl ::serde::Serialize for $name {
            fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> ::std::result::Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> ::serde::Deserialize<'de> for $name {
            fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> ::std::result::Result<Self, D::Error> {
                let value = <String as ::serde::Deserialize>::deserialize(deserializer)?;
                Ok(Self::from(value))
            }
        }
    };
}

/// Chainable setters for `Option<T>` fields that accept anything convertible into `T`.
macro_rules! into_setters {
    ($( $field:ident : $ty:ty ),* $(,)?) => {
        $(
            #[doc = concat!("Sets [`", stringify!($field), "`](Self::", stringify!($field), ").")]
            #[must_use]
            pub fn $field(mut self, value: impl Into<$ty>) -> Self {
                self.$field = Some(value.into());
                self
            }
        )*
    };
}

/// Chainable setters for `Option<T>` fields of numeric or boolean type.
macro_rules! value_setters {
    ($( $field:ident : $ty:ty ),* $(,)?) => {
        $(
            #[doc = concat!("Sets [`", stringify!($field), "`](Self::", stringify!($field), ").")]
            #[must_use]
            pub fn $field(mut self, value: $ty) -> Self {
                self.$field = Some(value);
                self
            }
        )*
    };
}

// ---------------------------------------------------------------------------
// Enumerations
// ---------------------------------------------------------------------------

string_enum! {
    /// Status of a job (`status` of `GET /jobs/{id}` and `GET /jobs`).
    pub enum JobStatus {
        /// Queued, waiting for a worker.
        Pending = "Pending",
        /// Being downloaded, processed or uploaded.
        Processing = "Processing",
        /// The file was delivered.
        Completed = "Completed",
        /// Processing failed or the worker refused the key at pickup.
        Failed = "Failed",
        /// The source refused the content, or the job hit a worker-side limit.
        Warning = "Warning",
        /// The job was deliberately not processed.
        Skipped = "Skipped",
        /// Cancelled by you with `DELETE /jobs/{id}`.
        Cancelled = "Cancelled",
        /// Cancelled by a Tornado API operator.
        CancelledByAdmin = "CancelledByAdmin",
    }
}

impl JobStatus {
    /// True for the statuses the documentation marks as final: `Completed`,
    /// `Failed`, `Warning`, `Skipped`, `Cancelled` and `CancelledByAdmin`.
    /// Unknown statuses are treated as not final.
    pub fn is_final(&self) -> bool {
        matches!(
            self,
            Self::Completed
                | Self::Failed
                | Self::Warning
                | Self::Skipped
                | Self::Cancelled
                | Self::CancelledByAdmin
        )
    }

    /// Value of the `status` query parameter of `GET /jobs`.
    pub(crate) fn filter_value(&self) -> String {
        match self {
            Self::CancelledByAdmin => "cancelled_by_admin".to_owned(),
            Self::Other(value) => value.clone(),
            known => known.as_str().to_ascii_lowercase(),
        }
    }
}

string_enum! {
    /// Classification of a job error (`error_type`).
    pub enum ErrorType {
        /// A processing failure, a destination refusal or an account refusal at pickup.
        Error = "error",
        /// A content issue: check the content, access rules, quota or reason for skipping.
        Warning = "warning",
    }
}

string_enum! {
    /// Stable, machine-readable class of a job outcome (`failure_kind`).
    pub enum FailureKind {
        /// Restricted to countries the servers do not operate in.
        GeoBlocked = "geo_blocked",
        /// The video is private.
        Private = "private",
        /// Reserved for paying channel members.
        MembersOnly = "members_only",
        /// Requires a YouTube Premium subscription.
        PremiumOnly = "premium_only",
        /// Age-restricted: retry with the `cookies` of an age-verified account.
        AgeRestricted = "age_restricted",
        /// Deleted by its uploader.
        DeletedByUploader = "deleted_by_uploader",
        /// Removed or blocked over a copyright claim.
        CopyrightTakedown = "copyright_takedown",
        /// Removed by YouTube for a policy violation.
        PolicyViolation = "policy_violation",
        /// The publishing channel was terminated.
        AccountTerminated = "account_terminated",
        /// A scheduled live stream or premiere that has not started.
        LiveUpcoming = "live_upcoming",
        /// YouTube only serves this video to signed-in viewers.
        SignInRequired = "sign_in_required",
        /// The storage service account lacks a permission.
        DestinationPermission = "destination_permission",
        /// The storage bucket does not exist or is not visible.
        DestinationNotFound = "destination_not_found",
        /// The storage provider rejected the credentials.
        DestinationCredentials = "destination_credentials",
        /// The project owning the bucket cannot accept uploads (billing).
        DestinationBilling = "destination_billing",
        /// The organization's monthly budget paused the key.
        BudgetPaused = "budget_paused",
        /// The API key was paused.
        KeyPaused = "key_paused",
        /// The subscription is suspended.
        SubscriptionSuspended = "subscription_suspended",
        /// The API key was revoked.
        ApiKeyRevoked = "api_key_revoked",
    }
}

string_enum! {
    /// Where a typed failure was established (`failure.detected_by`).
    pub enum DetectedBy {
        /// Before any download started.
        Precheck = "precheck",
        /// While extracting the video.
        Native = "native",
        /// Reported by your storage destination.
        Destination = "destination",
        /// The queued job's key was refused at pickup.
        Worker = "worker",
    }
}

string_enum! {
    /// Status of a playlist, channel or show batch (`GET /batch/{id}`).
    pub enum BatchStatus {
        /// Created with `paused: true`, waiting for `POST /batch/{id}/start`.
        Paused = "paused",
        /// Episodes are being downloaded.
        Processing = "processing",
        /// All episodes finished successfully.
        Completed = "completed",
        /// All episodes done, but some failed or were skipped.
        Finished = "finished",
    }
}

string_enum! {
    /// Outcome of `DELETE /jobs/{id}`.
    pub enum CancelStatus {
        /// The job was still queued and is gone.
        Cancelled = "cancelled",
        /// The job was in flight; poll it to see its final status.
        Cancelling = "cancelling",
    }
}

string_enum! {
    /// Classification returned by `POST /is-short`.
    pub enum VideoType {
        /// Vertical video.
        Short = "short",
        /// Regular video.
        Video = "video",
        /// Live stream.
        Live = "live",
    }
}

string_enum! {
    /// Stage of a progress webhook.
    pub enum ProgressStage {
        /// Download started.
        Downloading = "downloading",
        /// Download finished.
        DownloadComplete = "download_complete",
        /// Muxing started.
        Muxing = "muxing",
        /// Muxing finished.
        MuxComplete = "mux_complete",
        /// Upload to storage started.
        Uploading = "uploading",
    }
}

string_enum! {
    /// Provider of a saved storage destination (`storage_provider` of `POST /jobs`).
    pub enum StorageProvider {
        /// S3-compatible storage.
        S3 = "s3",
        /// Azure Blob Storage.
        Blob = "blob",
        /// Google Cloud Storage.
        Gcs = "gcs",
        /// Alibaba Cloud OSS.
        Oss = "oss",
    }
}

// ---------------------------------------------------------------------------
// Inline storage
// ---------------------------------------------------------------------------

/// Inline storage credentials for one job (`storage` of `POST /jobs`).
///
/// Serialized as a flat object tagged by `provider`. Secrets are redacted from
/// `Debug` output.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "provider", rename_all = "lowercase")]
#[non_exhaustive]
pub enum InlineStorage {
    /// S3 or S3-compatible storage (AWS S3, Cloudflare R2, MinIO...).
    S3(S3Storage),
    /// Azure Blob Storage.
    Blob(BlobStorage),
    /// Google Cloud Storage.
    Gcs(GcsStorage),
    /// Alibaba Cloud OSS.
    Oss(OssStorage),
}

impl From<S3Storage> for InlineStorage {
    fn from(value: S3Storage) -> Self {
        Self::S3(value)
    }
}

impl From<BlobStorage> for InlineStorage {
    fn from(value: BlobStorage) -> Self {
        Self::Blob(value)
    }
}

impl From<GcsStorage> for InlineStorage {
    fn from(value: GcsStorage) -> Self {
        Self::Gcs(value)
    }
}

impl From<OssStorage> for InlineStorage {
    fn from(value: OssStorage) -> Self {
        Self::Oss(value)
    }
}

/// Inline S3-compatible credentials.
#[derive(Debug, Clone, Serialize)]
#[non_exhaustive]
pub struct S3Storage {
    /// Endpoint URL, for example `https://s3.us-east-1.amazonaws.com`.
    pub endpoint: String,
    /// Bucket name.
    pub bucket: String,
    /// Region, for example `us-east-1`, or `auto` for R2.
    pub region: String,
    /// Access key ID.
    pub access_key: String,
    /// Secret access key.
    pub secret_key: SecretString,
    /// Folder prefix, for example `downloads/2024/`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder_prefix: Option<String>,
    /// Top-level folder (server default: `videos`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_folder: Option<String>,
}

impl S3Storage {
    /// Credentials with the five required fields.
    pub fn new(
        endpoint: impl Into<String>,
        bucket: impl Into<String>,
        region: impl Into<String>,
        access_key: impl Into<String>,
        secret_key: impl Into<SecretString>,
    ) -> Self {
        Self {
            endpoint: endpoint.into(),
            bucket: bucket.into(),
            region: region.into(),
            access_key: access_key.into(),
            secret_key: secret_key.into(),
            folder_prefix: None,
            base_folder: None,
        }
    }

    into_setters!(folder_prefix: String, base_folder: String);
}

/// Inline Azure Blob Storage credentials. Provide an account key or a SAS
/// token; when both are present the account key takes precedence.
#[derive(Debug, Clone, Serialize)]
#[non_exhaustive]
pub struct BlobStorage {
    /// Storage account name.
    pub account_name: String,
    /// Container name.
    pub container: String,
    /// Account key (Base64).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_key: Option<SecretString>,
    /// SAS token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sas_token: Option<SecretString>,
    /// Folder prefix.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder_prefix: Option<String>,
    /// Top-level folder (server default: `videos`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_folder: Option<String>,
}

impl BlobStorage {
    /// Credentials using an account key.
    pub fn with_account_key(
        account_name: impl Into<String>,
        container: impl Into<String>,
        account_key: impl Into<SecretString>,
    ) -> Self {
        Self {
            account_name: account_name.into(),
            container: container.into(),
            account_key: Some(account_key.into()),
            sas_token: None,
            folder_prefix: None,
            base_folder: None,
        }
    }

    /// Credentials using a SAS token.
    pub fn with_sas_token(
        account_name: impl Into<String>,
        container: impl Into<String>,
        sas_token: impl Into<SecretString>,
    ) -> Self {
        Self {
            account_name: account_name.into(),
            container: container.into(),
            account_key: None,
            sas_token: Some(sas_token.into()),
            folder_prefix: None,
            base_folder: None,
        }
    }

    into_setters!(folder_prefix: String, base_folder: String);
}

/// Inline Google Cloud Storage credentials.
#[derive(Debug, Clone, Serialize)]
#[non_exhaustive]
pub struct GcsStorage {
    /// GCP project ID.
    pub project_id: String,
    /// Bucket name.
    pub bucket: String,
    /// Full service account JSON, as a string.
    pub service_account_json: SecretString,
    /// Folder prefix.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder_prefix: Option<String>,
    /// Top-level folder (server default: `videos`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_folder: Option<String>,
}

impl GcsStorage {
    /// Credentials with the three required fields.
    pub fn new(
        project_id: impl Into<String>,
        bucket: impl Into<String>,
        service_account_json: impl Into<SecretString>,
    ) -> Self {
        Self {
            project_id: project_id.into(),
            bucket: bucket.into(),
            service_account_json: service_account_json.into(),
            folder_prefix: None,
            base_folder: None,
        }
    }

    into_setters!(folder_prefix: String, base_folder: String);
}

/// Inline Alibaba Cloud OSS credentials.
#[derive(Debug, Clone, Serialize)]
#[non_exhaustive]
pub struct OssStorage {
    /// Endpoint, for example `https://oss-cn-hangzhou.aliyuncs.com`.
    pub endpoint: String,
    /// Bucket name.
    pub bucket: String,
    /// Access key ID.
    pub access_key_id: String,
    /// Access key secret.
    pub access_key_secret: SecretString,
    /// Folder prefix.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder_prefix: Option<String>,
    /// Top-level folder (server default: `videos`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_folder: Option<String>,
}

impl OssStorage {
    /// Credentials with the four required fields.
    pub fn new(
        endpoint: impl Into<String>,
        bucket: impl Into<String>,
        access_key_id: impl Into<String>,
        access_key_secret: impl Into<SecretString>,
    ) -> Self {
        Self {
            endpoint: endpoint.into(),
            bucket: bucket.into(),
            access_key_id: access_key_id.into(),
            access_key_secret: access_key_secret.into(),
            folder_prefix: None,
            base_folder: None,
        }
    }

    into_setters!(folder_prefix: String, base_folder: String);
}

// ---------------------------------------------------------------------------
// Requests
// ---------------------------------------------------------------------------

/// One range of a multi-clip job (`clips` of `POST /jobs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipRange {
    /// Start: seconds, `MM:SS` or `HH:MM:SS`.
    pub clip_start: String,
    /// End: seconds, `MM:SS` or `HH:MM:SS`.
    pub clip_end: String,
}

impl ClipRange {
    /// A range from `start` to `end`.
    pub fn new(start: impl Into<String>, end: impl Into<String>) -> Self {
        Self {
            clip_start: start.into(),
            clip_end: end.into(),
        }
    }
}

/// Body of `POST /jobs`. Only `url` is required; unset options are omitted so
/// the server defaults apply.
///
/// ```
/// use tornado_api::CreateJobRequest;
///
/// let request = CreateJobRequest::new("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
///     .format("mp4")
///     .max_resolution("1080")
///     .folder("music-videos");
/// ```
#[derive(Debug, Clone, Default, Serialize)]
#[non_exhaustive]
pub struct CreateJobRequest {
    /// Video, playlist, channel or show URL. A genuine YouTube playlist
    /// (`list=PL…`, `UU…`, `OL…`), a channel URL or a Spotify show creates a
    /// batch with one job per item.
    pub url: String,
    /// Container: `mp4`, `mkv`, `webm`, `mov`, `m4a`, `mp3`, `ogg`, `opus`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// Video codec: `copy`, `h264`, `h265`/`hevc`, `vp9`, `vp8`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video_codec: Option<String>,
    /// Audio codec: `copy`, `aac`, `opus`, `mp3`, `vorbis`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_codec: Option<String>,
    /// Audio bitrate when transcoding: `64k`, `128k`, `192k`, `256k`, `320k`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_bitrate: Option<String>,
    /// CRF from 0 to 51 (lower is better), used when `video_codec` is not `copy`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video_quality: Option<u8>,
    /// File name without extension (255 characters at most).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// Folder prefix (200 characters at most).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// URL that receives the job webhooks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webhook_url: Option<String>,
    /// Extract the audio track only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_only: Option<bool>,
    /// Download subtitles if available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download_subtitles: Option<bool>,
    /// Download the thumbnail (currently Spotify thumbnails only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download_thumbnail: Option<bool>,
    /// `highest`, `high`, `medium`, `low` or `lowest`; overrides `video_quality`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality_preset: Option<String>,
    /// `best`, `lowest`, `2160`, `1440`, `1080`, `720`, `480`, `360`, `240` or `144`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_resolution: Option<String>,
    /// Clip start: seconds, `MM:SS` or `HH:MM:SS`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip_start: Option<String>,
    /// Clip end: seconds, `MM:SS` or `HH:MM:SS`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip_end: Option<String>,
    /// 1 to 100 ranges delivered as separate files; exclusive with `clip_start`/`clip_end`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clips: Option<Vec<ClipRange>>,
    /// Live stream recording mode.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live_recording: Option<bool>,
    /// Record a live stream from its beginning.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live_from_start: Option<bool>,
    /// Maximum recording duration in seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_duration: Option<u64>,
    /// Wait for a scheduled stream to start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait_for_video: Option<bool>,
    /// Send progress webhooks during processing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_progress_webhook: Option<bool>,
    /// Inline storage credentials; exclusive with `storage_provider`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage: Option<InlineStorage>,
    /// Saved destination to use; exclusive with `storage`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage_provider: Option<StorageProvider>,
    /// Spotify show batches only: create the batch paused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused: Option<bool>,
    /// Netscape `cookies.txt` of an age-verified YouTube account, for one
    /// age-restricted YouTube video (64 KiB at most). Redacted from `Debug`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cookies: Option<SecretString>,
}

impl CreateJobRequest {
    /// A request for `url` with every option left to the server default.
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            ..Self::default()
        }
    }

    into_setters!(
        format: String,
        video_codec: String,
        audio_codec: String,
        audio_bitrate: String,
        filename: String,
        folder: String,
        webhook_url: String,
        quality_preset: String,
        max_resolution: String,
        clip_start: String,
        clip_end: String,
        storage: InlineStorage,
        storage_provider: StorageProvider,
        cookies: SecretString,
    );

    value_setters!(
        video_quality: u8,
        audio_only: bool,
        download_subtitles: bool,
        download_thumbnail: bool,
        live_recording: bool,
        live_from_start: bool,
        max_duration: u64,
        wait_for_video: bool,
        enable_progress_webhook: bool,
        paused: bool,
    );

    /// Sets [`clips`](Self::clips).
    #[must_use]
    pub fn clips(mut self, clips: impl IntoIterator<Item = ClipRange>) -> Self {
        self.clips = Some(clips.into_iter().collect());
        self
    }
}

/// One item of `POST /jobs/bulk`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct BulkJob {
    /// Video URL.
    pub url: String,
    /// File name for this item; the video title is used otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
}

impl BulkJob {
    /// An item without a custom file name.
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            filename: None,
        }
    }

    into_setters!(filename: String);
}

impl From<&str> for BulkJob {
    fn from(url: &str) -> Self {
        Self::new(url)
    }
}

impl From<String> for BulkJob {
    fn from(url: String) -> Self {
        Self::new(url)
    }
}

/// Body of `POST /jobs/bulk`: up to [`MAX_BULK_JOBS`] URLs sharing the same options.
///
/// This route does not accept inline storage, `clips`, progress webhooks or
/// cookies.
#[derive(Debug, Clone, Default, Serialize)]
#[non_exhaustive]
pub struct BulkJobsRequest {
    /// The jobs to create.
    pub jobs: Vec<BulkJob>,
    /// Folder prefix for all jobs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Container for all jobs (server default on this route: `mp4`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// Video codec for all jobs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video_codec: Option<String>,
    /// Audio codec for all jobs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_codec: Option<String>,
    /// Audio bitrate for all jobs, from `8k` to `512k`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_bitrate: Option<String>,
    /// CRF (0-51) for all jobs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video_quality: Option<u8>,
    /// Audio only for all jobs; set `format` explicitly.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_only: Option<bool>,
    /// Download subtitles for all jobs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download_subtitles: Option<bool>,
    /// Download thumbnails for all jobs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download_thumbnail: Option<bool>,
    /// Quality preset for all jobs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality_preset: Option<String>,
    /// Resolution preference for all jobs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_resolution: Option<String>,
    /// Clip start for all jobs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip_start: Option<String>,
    /// Clip end for all jobs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip_end: Option<String>,
    /// Live recording mode for all jobs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live_recording: Option<bool>,
    /// Record live streams from their beginning.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live_from_start: Option<bool>,
    /// Maximum recording duration in seconds for all jobs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_duration: Option<u64>,
    /// Wait for scheduled streams for all jobs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait_for_video: Option<bool>,
    /// Webhook URL applied to every job; each job sends its own webhook.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webhook_url: Option<String>,
}

impl BulkJobsRequest {
    /// A request for these jobs, accepting URLs or [`BulkJob`] items.
    pub fn new<I>(jobs: I) -> Self
    where
        I: IntoIterator,
        I::Item: Into<BulkJob>,
    {
        Self {
            jobs: jobs.into_iter().map(Into::into).collect(),
            ..Self::default()
        }
    }

    into_setters!(
        folder: String,
        format: String,
        video_codec: String,
        audio_codec: String,
        audio_bitrate: String,
        quality_preset: String,
        max_resolution: String,
        clip_start: String,
        clip_end: String,
        webhook_url: String,
    );

    value_setters!(
        video_quality: u8,
        audio_only: bool,
        download_subtitles: bool,
        download_thumbnail: bool,
        live_recording: bool,
        live_from_start: bool,
        max_duration: u64,
        wait_for_video: bool,
    );
}

/// Query of `GET /jobs`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ListJobsParams {
    /// Number of jobs to return (server default 20, capped at 100).
    pub limit: Option<u32>,
    /// Number of jobs to skip.
    pub offset: Option<u64>,
    /// Only jobs with this status.
    pub status: Option<JobStatus>,
}

impl ListJobsParams {
    value_setters!(limit: u32, offset: u64);
    into_setters!(status: JobStatus);

    pub(crate) fn to_query(&self) -> Vec<(&'static str, String)> {
        let mut query = Vec::new();
        if let Some(limit) = self.limit {
            query.push(("limit", limit.to_string()));
        }
        if let Some(offset) = self.offset {
            query.push(("offset", offset.to_string()));
        }
        if let Some(status) = &self.status {
            query.push(("status", status.filter_value()));
        }
        query
    }
}

/// One rename of `PATCH /batch/{id}/jobs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BatchRename {
    /// Job of the batch to rename.
    pub job_id: String,
    /// New file name, without extension.
    pub filename: String,
}

impl BatchRename {
    /// Renames `job_id` to `filename`.
    pub fn new(job_id: impl Into<String>, filename: impl Into<String>) -> Self {
        Self {
            job_id: job_id.into(),
            filename: filename.into(),
        }
    }
}

// ---------------------------------------------------------------------------
// Responses
// ---------------------------------------------------------------------------

/// Response of `POST /jobs`: one job, or a batch when the URL is a Spotify
/// show, a genuine YouTube playlist or a channel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
#[non_exhaustive]
pub enum CreateJobResponse {
    /// A single job was created.
    Job(JobCreated),
    /// A batch was created, one job per item.
    Batch(BatchCreated),
}

impl CreateJobResponse {
    /// ID of the single job, if a single job was created.
    pub fn job_id(&self) -> Option<&str> {
        match self {
            Self::Job(job) => Some(&job.job_id),
            Self::Batch(_) => None,
        }
    }

    /// ID of the batch, if a batch was created.
    pub fn batch_id(&self) -> Option<&str> {
        match self {
            Self::Job(_) => None,
            Self::Batch(batch) => Some(&batch.batch_id),
        }
    }

    /// IDs of every job created by this request.
    pub fn job_ids(&self) -> Vec<&str> {
        match self {
            Self::Job(job) => vec![job.job_id.as_str()],
            Self::Batch(batch) => batch.job_ids().iter().map(String::as_str).collect(),
        }
    }
}

/// A single created job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct JobCreated {
    /// UUID of the job.
    pub job_id: String,
    /// Set when a requested conversion will not be applied; not an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reencoding_notice: Option<String>,
}

/// A batch created from a Spotify show, a YouTube playlist or a channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BatchCreated {
    /// UUID of the batch.
    pub batch_id: String,
    /// Spotify show: number of episodes.
    pub total_episodes: Option<u64>,
    /// Spotify show: whether the batch was created paused.
    pub paused: Option<bool>,
    /// Spotify show: episode details.
    #[serde(default)]
    pub episodes: Vec<BatchEpisode>,
    /// Spotify show: job IDs (legacy field).
    #[serde(default)]
    pub episode_jobs: Vec<String>,
    /// YouTube playlist or channel: number of videos.
    pub total_videos: Option<u64>,
    /// YouTube playlist or channel: job IDs.
    #[serde(default)]
    pub video_jobs: Vec<String>,
    /// YouTube channel: channel ID.
    pub channel_id: Option<String>,
    /// YouTube channel: uploads playlist ID.
    pub playlist_id: Option<String>,
    /// Set when a requested conversion will not be applied; not an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reencoding_notice: Option<String>,
}

impl BatchCreated {
    /// Job IDs, whichever field the API used (`episode_jobs` or `video_jobs`).
    pub fn job_ids(&self) -> &[String] {
        if self.episode_jobs.is_empty() {
            &self.video_jobs
        } else {
            &self.episode_jobs
        }
    }
}

/// One episode of a Spotify show batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BatchEpisode {
    /// Job created for this episode.
    pub job_id: String,
    /// Episode URL.
    pub url: Option<String>,
    /// Episode title.
    pub title: Option<String>,
    /// Episode description.
    pub description: Option<String>,
    /// Release date.
    pub release_date: Option<String>,
}

/// Details of a typed failure (`failure`), present when `failure_kind` is set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Failure {
    /// Same value as `failure_kind`.
    pub kind: Option<FailureKind>,
    /// Same text as the job's `error`.
    pub message: Option<String>,
    /// Where the failure was established.
    pub detected_by: Option<DetectedBy>,
    /// `geo_blocked` only: ISO codes of countries where the video is available.
    #[serde(default)]
    pub allowed_countries: Vec<String>,
    /// `geo_blocked` only: ISO codes of countries where the video is blocked.
    #[serde(default)]
    pub blocked_countries: Vec<String>,
    /// `live_upcoming` only: scheduled start, Unix seconds UTC.
    pub scheduled_start_unix: Option<i64>,
}

/// Why the file of a `Completed` job does not start at the beginning of the
/// video (`content_notice`): the start of a live replay could not be retrieved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ContentNotice {
    /// `beginning_unavailable`.
    pub code: Option<String>,
    /// English sentence for humans; read the other fields instead of parsing it.
    pub message: Option<String>,
    /// Estimated position in the video, in seconds, at which the file starts.
    pub estimated_start_seconds: Option<f64>,
    /// Sequence number of the first segment served by the source (`0` would be
    /// the beginning of the video).
    pub first_served_segment: Option<u64>,
    /// Measured duration of the delivered file, in seconds. Set only when the
    /// source serves just the end of the live replay.
    pub delivered_seconds: Option<f64>,
    /// Duration of the video announced by the source, in seconds. Set with
    /// `delivered_seconds` only.
    pub source_duration_seconds: Option<u64>,
}

/// One delivered file of a multi-clip job (`clip_files`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ClipFile {
    /// Start of the range.
    pub clip_start: Option<String>,
    /// End of the range.
    pub clip_end: Option<String>,
    /// Storage key of the file.
    pub s3_key: Option<String>,
    /// Signed download URL of the file.
    pub s3_url: Option<String>,
    /// Size in bytes.
    pub file_size: Option<u64>,
}

/// A job, as returned by `GET /jobs/{id}` and in the `jobs` of `GET /jobs`.
///
/// Fields with no value are omitted by the API and are `None` here. Fields
/// this SDK version does not model are kept in [`extra`](Self::extra).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Job {
    /// Job UUID.
    pub id: String,
    /// Original source URL.
    #[serde(default)]
    pub url: String,
    /// Current status.
    pub status: JobStatus,
    /// Signed download URL (when `Completed`). Use it unchanged, query string included.
    pub s3_url: Option<String>,
    /// Storage key of the file (`GET /jobs`).
    pub s3_key: Option<String>,
    /// Signed URL of the subtitles.
    pub subtitle_url: Option<String>,
    /// Set when the file does not start at the beginning of the video; not an error.
    pub content_notice: Option<ContentNotice>,
    /// Signed URL of the thumbnail.
    pub thumbnail_url: Option<String>,
    /// Error message (`Failed`, `Warning`, `Skipped`).
    pub error: Option<String>,
    /// Error classification.
    pub error_type: Option<ErrorType>,
    /// Stable class of the outcome, set only when the cause is certain.
    pub failure_kind: Option<FailureKind>,
    /// Details of the typed failure.
    pub failure: Option<Failure>,
    /// Progress label for display; use `status` to decide what to do.
    pub step: Option<String>,
    /// Video or episode title.
    pub title: Option<String>,
    /// Video or episode description.
    pub description: Option<String>,
    /// Release or upload date, ISO 8601.
    pub release_date: Option<String>,
    /// Folder prefix given at creation.
    pub folder: Option<String>,
    /// Requested resolution preference.
    pub requested_quality: Option<String>,
    /// Delivered resolution, for example `1080p`.
    pub actual_quality: Option<String>,
    /// Batch this job belongs to.
    pub batch_id: Option<String>,
    /// Files of a multi-clip job, in request order.
    pub clip_files: Option<Vec<ClipFile>>,
    /// Set when a requested conversion was not applied; not an error.
    pub reencoding_notice: Option<String>,
    /// Download speed in MB/s.
    pub download_speed_mbps: Option<f64>,
    /// Upload speed in MB/s.
    pub upload_speed_mbps: Option<f64>,
    /// Metadata extraction duration in milliseconds.
    pub extract_duration_ms: Option<u64>,
    /// Download stage duration in milliseconds.
    pub download_duration_ms: Option<u64>,
    /// Mux stage duration in milliseconds.
    pub mux_duration_ms: Option<u64>,
    /// Upload stage duration in milliseconds.
    pub upload_duration_ms: Option<u64>,
    /// Total pipeline duration in milliseconds.
    pub total_duration_ms: Option<u64>,
    /// Pre-check duration in milliseconds.
    pub precheck_duration_ms: Option<u64>,
    /// Time waiting for the IO semaphore in milliseconds.
    pub io_wait_ms: Option<u64>,
    /// Time waiting for the CPU semaphore in milliseconds.
    pub cpu_wait_ms: Option<u64>,
    /// Time waiting for the upload semaphore in milliseconds.
    pub upload_wait_ms: Option<u64>,
    /// Subtitle download duration in milliseconds.
    pub subtitle_duration_ms: Option<u64>,
    /// File move duration in milliseconds.
    pub file_move_ms: Option<u64>,
    /// Time spent in the queue in milliseconds.
    #[serde(default, deserialize_with = "non_negative")]
    pub queue_wait_ms: Option<u64>,
    /// File size in bytes (sum of all files for a multi-clip job).
    pub file_size: Option<u64>,
    /// Video codec of the source stream, for example `avc1`.
    pub native_video_codec: Option<String>,
    /// Audio codec of the source stream, for example `mp4a`.
    pub native_audio_codec: Option<String>,
    /// Download path that delivered the file: `primary`, `primary_alt`,
    /// `fallback_1`, `fallback_2`, `fallback_3` or `other`.
    pub download_strategy: Option<String>,
    /// Total download attempts across strategies.
    pub cascade_total_attempts: Option<u32>,
    /// Number of download retries.
    pub download_retries: Option<u32>,
    /// Number of upload retries.
    pub upload_retries: Option<u32>,
    /// Webhook delivery status.
    pub webhook_status: Option<String>,
    /// Creation time, milliseconds since the Unix epoch.
    pub created_at: Option<i64>,
    /// Completion time, milliseconds since the Unix epoch.
    pub finished_at: Option<i64>,
    /// Echoed request option.
    pub format: Option<String>,
    /// Echoed request option.
    pub video_codec: Option<String>,
    /// Echoed request option.
    pub audio_codec: Option<String>,
    /// Echoed request option.
    pub audio_bitrate: Option<String>,
    /// Echoed request option.
    pub video_quality: Option<u8>,
    /// Echoed request option.
    pub filename: Option<String>,
    /// Echoed request option.
    pub audio_only: Option<bool>,
    /// Echoed request option.
    pub download_subtitles: Option<bool>,
    /// Echoed request option.
    pub download_thumbnail: Option<bool>,
    /// Echoed request option.
    pub quality_preset: Option<String>,
    /// Echoed request option.
    pub max_resolution: Option<String>,
    /// Echoed request option.
    pub clip_start: Option<String>,
    /// Echoed request option.
    pub clip_end: Option<String>,
    /// Echoed request option.
    pub live_recording: Option<bool>,
    /// Echoed request option.
    pub live_from_start: Option<bool>,
    /// Echoed request option.
    pub max_duration: Option<u64>,
    /// Echoed request option.
    pub wait_for_video: Option<bool>,
    /// Echoed request option.
    pub enable_progress_webhook: Option<bool>,
    /// Fields not modelled by this SDK version (for example `webhook_attempts`).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The queue wait is a difference between the clocks of two servers: the API can
/// report it slightly negative, which must not make the whole job unreadable.
fn non_negative<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u64>, D::Error> {
    let value = Option::<i64>::deserialize(deserializer)?;
    Ok(value.map(|value| u64::try_from(value).unwrap_or(0)))
}

impl Job {
    /// True when the job reached a final status (see [`JobStatus::is_final`]).
    pub fn is_final(&self) -> bool {
        self.status.is_final()
    }

    /// True when the file was delivered.
    pub fn is_completed(&self) -> bool {
        self.status == JobStatus::Completed
    }
}

/// Response of `GET /jobs`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct JobList {
    /// Jobs, newest first.
    pub jobs: Vec<Job>,
    /// Matching jobs before pagination.
    #[serde(default)]
    pub total: u64,
    /// Number of jobs requested.
    #[serde(default)]
    pub limit: u32,
    /// Number of jobs skipped.
    #[serde(default)]
    pub offset: u64,
}

/// Response of `DELETE /jobs/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CancelJobResponse {
    /// Human-readable outcome.
    pub message: Option<String>,
    /// The job ID.
    pub job_id: String,
    /// `cancelled` (was queued) or `cancelling` (in flight).
    pub status: CancelStatus,
}

/// Response of `POST /jobs/{id}/retry`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RetryJobResponse {
    /// UUID of the new job.
    pub job_id: String,
    /// UUID of the original job.
    pub original_job_id: Option<String>,
    /// Success message.
    pub message: Option<String>,
    /// Set when a requested conversion will not be applied; not an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reencoding_notice: Option<String>,
}

/// Response of `POST /jobs/bulk`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BulkJobsResponse {
    /// Grouping ID, for reference only (no `/batch/{id}` resource is created).
    pub batch_id: String,
    /// Jobs accepted; compare with the number submitted.
    pub total_jobs: u64,
    /// IDs of the created jobs.
    pub job_ids: Vec<String>,
    /// Positions in the submitted `jobs` (from 0) of the items that could not be
    /// queued; submit them again. Empty when every item was accepted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rejected_jobs: Vec<usize>,
    /// Set when a requested conversion will not be applied; not an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reencoding_notice: Option<String>,
}

/// Response of `GET /batch/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Batch {
    /// Batch UUID.
    pub id: String,
    /// Original playlist or show URL.
    pub show_url: Option<String>,
    /// Batch status.
    pub status: BatchStatus,
    /// Folder prefix of the batch.
    pub folder: Option<String>,
    /// Number of items in the batch.
    #[serde(default)]
    pub total_episodes: u64,
    /// Items completed successfully.
    #[serde(default)]
    pub completed_episodes: u64,
    /// Items that failed, including content warnings.
    #[serde(default)]
    pub failed_episodes: u64,
    /// Items skipped.
    #[serde(default)]
    pub skipped_episodes: u64,
    /// Job IDs of the items.
    #[serde(default)]
    pub episode_jobs: Vec<String>,
}

impl Batch {
    /// Items that reached an end: completed, failed or skipped.
    pub fn processed_episodes(&self) -> u64 {
        self.completed_episodes + self.failed_episodes + self.skipped_episodes
    }

    /// True when the status is `completed` or `finished`, or when every item
    /// has been processed.
    pub fn is_done(&self) -> bool {
        matches!(self.status, BatchStatus::Completed | BatchStatus::Finished)
            || (self.total_episodes > 0 && self.processed_episodes() >= self.total_episodes)
    }
}

/// Response of `PATCH /batch/{id}/jobs`. A `200` can contain partial errors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RenameBatchJobsResponse {
    /// Number of jobs renamed.
    pub updated: u64,
    /// Errors of the renames that failed.
    #[serde(default)]
    pub errors: Vec<String>,
}

/// Response of `POST /batch/{id}/start`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct StartBatchResponse {
    /// The batch UUID.
    pub batch_id: String,
    /// Jobs resumed or parked by this call; can be zero on a repeated start.
    pub started_jobs: u64,
    /// New batch status.
    pub status: BatchStatus,
}

/// Response of `POST /metadata`. Every field can be `None`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Metadata {
    /// Title.
    pub title: Option<String>,
    /// Duration in seconds.
    pub duration: Option<f64>,
    /// Width in pixels.
    pub width: Option<u32>,
    /// Height in pixels.
    pub height: Option<u32>,
    /// Platform name, for example `YouTube`.
    pub extractor: Option<String>,
    /// Channel or uploader name.
    pub uploader: Option<String>,
    /// Thumbnail URL.
    pub thumbnail: Option<String>,
    /// Description.
    pub description: Option<String>,
    /// Number of views.
    pub view_count: Option<u64>,
    /// Number of likes.
    pub like_count: Option<u64>,
    /// Upload date, `YYYYMMDD`.
    pub upload_date: Option<String>,
    /// Approximate source size in bytes; not a bound on the output size.
    pub filesize_approx: Option<u64>,
}

/// Response of `POST /is-short`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct IsShortResponse {
    /// True when the video is vertical.
    pub is_short: bool,
    /// `short`, `video` or `live`.
    pub video_type: VideoType,
    /// Width of the best format, in pixels.
    pub width: Option<u32>,
    /// Height of the best format, in pixels.
    pub height: Option<u32>,
    /// `height / width`.
    pub aspect_ratio: Option<f64>,
    /// Duration in seconds, informational only.
    pub duration_seconds: Option<u64>,
}

/// Response of `GET /spotify/show/{id}/hasVideo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SpotifyHasVideoResponse {
    /// The show ID queried.
    pub show_id: String,
    /// True when at least one episode has a video variant.
    pub has_video: bool,
    /// Episodes inspected.
    #[serde(default)]
    pub episodes_scanned: u64,
    /// Episodes listed by the show.
    #[serde(default)]
    pub total_episodes: u64,
    /// True when the answer is authoritative.
    #[serde(default)]
    pub determinate: bool,
    /// True when served from the server-side cache.
    #[serde(default)]
    pub cached: bool,
}

/// Response of `GET /usage`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Usage {
    /// Account or client name.
    #[serde(default)]
    pub client_name: String,
    /// Total number of jobs created.
    #[serde(default)]
    pub usage_count: u64,
    /// Cumulative transferred volume in decimal GB.
    #[serde(default)]
    pub storage_usage_gb: f64,
    /// Volume reserved by in-progress jobs, decimal GB.
    pub storage_reserved_gb: Option<f64>,
    /// `storage_usage_gb + storage_reserved_gb`, used for quota enforcement.
    pub storage_effective_usage_gb: Option<f64>,
    /// Start of the billing period, Unix seconds.
    pub billing_period_start: Option<i64>,
    /// End of the billing period, Unix seconds.
    pub billing_period_end: Option<i64>,
    /// Whole GB recorded for the current billing period.
    pub current_period_usage_gb: Option<f64>,
    /// Storage limit in GB (limited keys only).
    pub storage_limit_gb: Option<f64>,
    /// Storage limit in bytes (limited keys only).
    pub storage_limit_bytes: Option<u64>,
    /// Remaining storage in GB (limited keys only).
    pub storage_remaining_gb: Option<f64>,
    /// Set when the billing lookup failed.
    pub billing_error: Option<String>,
    /// Maximum resolution allowed for this key, for example `1080`.
    pub max_resolution_limit: Option<String>,
    /// Maximum video duration allowed for this key, in seconds.
    pub max_duration_limit_seconds: Option<u64>,
    /// Maximum file size per video, in bytes.
    pub max_filesize_limit_bytes: Option<u64>,
    /// Maximum file size per video, in MiB.
    pub max_filesize_limit_mb: Option<f64>,
    /// Marketplace callers: why detailed counters are absent.
    pub note: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn job_status_round_trip_and_final_set() {
        let all = [
            ("Pending", false),
            ("Processing", false),
            ("Completed", true),
            ("Failed", true),
            ("Warning", true),
            ("Skipped", true),
            ("Cancelled", true),
            ("CancelledByAdmin", true),
        ];
        for (value, is_final) in all {
            let status: JobStatus = serde_json::from_value(json!(value)).unwrap();
            assert!(
                !matches!(status, JobStatus::Other(_)),
                "{value} should be known"
            );
            assert_eq!(status.is_final(), is_final, "{value}");
            assert_eq!(serde_json::to_value(&status).unwrap(), json!(value));
        }
        let unknown = JobStatus::from("Archived");
        assert_eq!(unknown, JobStatus::Other("Archived".into()));
        assert!(!unknown.is_final());
    }

    #[test]
    fn list_filter_values_match_the_documentation() {
        assert_eq!(JobStatus::Pending.filter_value(), "pending");
        assert_eq!(JobStatus::Completed.filter_value(), "completed");
        assert_eq!(
            JobStatus::CancelledByAdmin.filter_value(),
            "cancelled_by_admin"
        );
    }

    #[test]
    fn inline_storage_is_flat_and_tagged() {
        let storage: InlineStorage =
            OssStorage::new("https://oss.example", "b", "id", "very-secret").into();
        assert_eq!(
            serde_json::to_value(&storage).unwrap(),
            json!({
                "provider": "oss",
                "endpoint": "https://oss.example",
                "bucket": "b",
                "access_key_id": "id",
                "access_key_secret": "very-secret"
            })
        );
        assert!(!format!("{storage:?}").contains("very-secret"));
    }

    #[test]
    fn batch_progress() {
        let batch: Batch = serde_json::from_value(json!({
            "id": "b", "show_url": "u", "status": "processing", "folder": null,
            "total_episodes": 3, "completed_episodes": 1, "failed_episodes": 1, "episode_jobs": []
        }))
        .unwrap();
        assert_eq!(batch.skipped_episodes, 0);
        assert!(!batch.is_done());
    }
}
