use std::fmt;
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, CONTENT_TYPE, LOCATION, RETRY_AFTER};
use reqwest::redirect::{Action, Attempt, Policy};
use reqwest::{Method, RequestBuilder, StatusCode, Url};
use serde::de::DeserializeOwned;
use serde::Serialize;
use tokio::time::Instant;

use crate::error::{parse_retry_after, ApiError, Error, Result};
use crate::models::{
    Batch, BatchRename, BulkJobsRequest, BulkJobsResponse, CancelJobResponse, CancelStatus,
    CreateJobRequest, CreateJobResponse, IsShortResponse, Job, JobList, JobStatus, ListJobsParams,
    Metadata, RenameBatchJobsResponse, RetryJobResponse, SpotifyHasVideoResponse,
    StartBatchResponse, Usage,
};
use crate::retry::{Replay, RetryPolicy};
use crate::secret::SecretString;

/// Production base URL of the API.
pub const DEFAULT_BASE_URL: &str = "https://api.tornadoapi.io";

/// `User-Agent` sent with every request. The API's edge protection rejects
/// requests without a recognisable user agent.
pub const USER_AGENT: &str = concat!("tornado-sdk-rust/", env!("CARGO_PKG_VERSION"));

const API_KEY_HEADER: &str = "x-api-key";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_REDIRECTS: usize = 10;
const MIN_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Asynchronous client for Tornado API.
///
/// Cheap to clone: clones share their connections. The API key is sent in the
/// `x-api-key` header, marked sensitive, and never appears in `Debug` output or
/// in errors.
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    /// Used for `POST`: see [`follow_same_method`].
    http_post: reqwest::Client,
    base_url: Url,
    retry: RetryPolicy,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("base_url", &self.base_url.as_str())
            .field("api_key", &"[redacted]")
            .field("retry", &self.retry)
            .finish()
    }
}

/// Configures a [`Client`].
#[derive(Debug, Clone)]
pub struct ClientBuilder {
    api_key: SecretString,
    base_url: String,
    timeout: Duration,
    connect_timeout: Duration,
    retry: RetryPolicy,
}

impl ClientBuilder {
    fn new(api_key: SecretString) -> Self {
        Self {
            api_key,
            base_url: DEFAULT_BASE_URL.to_owned(),
            timeout: DEFAULT_TIMEOUT,
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            retry: RetryPolicy::default(),
        }
    }

    /// API base URL. Default: [`DEFAULT_BASE_URL`].
    #[must_use]
    pub fn base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    /// Maximum duration of one HTTP attempt, from sending the request to
    /// reading the whole response. Default: 60 seconds. Raise it to create
    /// large batches: see [`Client::create_job`].
    #[must_use]
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Maximum duration to establish a connection. Default: 10 seconds.
    #[must_use]
    pub fn connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    /// Retry policy. Default: [`RetryPolicy::default`].
    #[must_use]
    pub fn retry_policy(mut self, policy: RetryPolicy) -> Self {
        self.retry = policy;
        self
    }

    /// Shortcut for the number of retries of the current policy.
    #[must_use]
    pub fn max_retries(mut self, max_retries: u32) -> Self {
        self.retry.max_retries = max_retries;
        self
    }

    /// Builds the client.
    pub fn build(self) -> Result<Client> {
        if self.api_key.expose().is_empty() {
            return Err(Error::Config("the API key is empty".to_owned()));
        }
        let mut key = HeaderValue::from_str(self.api_key.expose()).map_err(|_| {
            Error::Config(
                "the API key contains characters that are not allowed in an HTTP header".to_owned(),
            )
        })?;
        key.set_sensitive(true);

        let mut headers = HeaderMap::new();
        headers.insert(API_KEY_HEADER, key);
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));

        let base_url = parse_base_url(&self.base_url)?;
        let http = |redirect| {
            reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .default_headers(headers.clone())
                .timeout(self.timeout)
                .connect_timeout(self.connect_timeout)
                .redirect(redirect)
                .build()
                .map_err(|error| Error::Config(format!("could not build the HTTP client: {error}")))
        };

        Ok(Client {
            http: http(Policy::custom(follow_same_origin))?,
            http_post: http(Policy::custom(follow_same_method))?,
            base_url,
            retry: self.retry,
        })
    }
}

/// Whether the API key given for `from` may be sent to `to`: only to the same
/// origin, or to the same host once upgraded to HTTPS.
fn may_receive_key(from: &Url, to: &Url) -> bool {
    let upgraded =
        from.scheme() == "http" && to.scheme() == "https" && to.host_str() == from.host_str();
    upgraded || to.origin() == from.origin()
}

/// Every followed redirect carries the API key. A refused redirect is returned
/// as an [`ApiError`].
fn follow_same_origin(attempt: Attempt<'_>) -> Action {
    if !may_receive_key(&attempt.previous()[0], attempt.url()) {
        attempt.stop()
    } else if attempt.previous().len() > MAX_REDIRECTS {
        attempt.error("too many redirects")
    } else {
        attempt.follow()
    }
}

/// A `POST` answered with `301`, `302` or `303` would be sent again as a `GET`
/// without its body, whose answer says nothing about the request.
fn follow_same_method(attempt: Attempt<'_>) -> Action {
    if matches!(attempt.status().as_u16(), 301..=303) {
        attempt.stop()
    } else {
        follow_same_origin(attempt)
    }
}

fn parse_base_url(raw: &str) -> Result<Url> {
    let mut url =
        Url::parse(raw).map_err(|error| Error::Config(format!("invalid base URL: {error}")))?;
    if !matches!(url.scheme(), "http" | "https") || url.cannot_be_a_base() {
        return Err(Error::Config(
            "the base URL must be an http or https URL".to_owned(),
        ));
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

/// How [`Client::wait_for_job`] polls.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct WaitOptions {
    /// Pause between two status reads. Default: 3 seconds; values below
    /// 100 ms are raised to 100 ms.
    pub poll_interval: Duration,
    /// Maximum total waiting time. Default: 10 minutes.
    pub timeout: Duration,
}

impl Default for WaitOptions {
    fn default() -> Self {
        Self {
            poll_interval: Duration::from_secs(3),
            timeout: Duration::from_secs(600),
        }
    }
}

impl WaitOptions {
    /// Sets [`poll_interval`](Self::poll_interval).
    #[must_use]
    pub fn poll_interval(mut self, value: Duration) -> Self {
        self.poll_interval = value;
        self
    }

    /// Sets [`timeout`](Self::timeout).
    #[must_use]
    pub fn timeout(mut self, value: Duration) -> Self {
        self.timeout = value;
        self
    }
}

#[derive(Serialize)]
struct UrlBody<'a> {
    url: &'a str,
}

#[derive(Serialize)]
struct RenameBody<'a> {
    renames: &'a [BatchRename],
}

impl Client {
    /// A client for the production API with default settings.
    pub fn new(api_key: impl Into<String>) -> Result<Self> {
        Self::builder(api_key).build()
    }

    /// A builder to change the base URL, timeouts or retry policy.
    pub fn builder(api_key: impl Into<String>) -> ClientBuilder {
        ClientBuilder::new(SecretString::new(api_key))
    }

    /// The base URL requests are sent to.
    pub fn base_url(&self) -> &str {
        self.base_url.as_str()
    }

    // -- Jobs ---------------------------------------------------------------

    /// `POST /jobs`: creates a job, or a batch when the URL is a Spotify show,
    /// a genuine YouTube playlist or a channel.
    ///
    /// Listing a large playlist, channel or show can take minutes, and the API
    /// answers only once it is done: raise [`ClientBuilder::timeout`]. Beyond
    /// about 2 minutes a gateway can answer `5xx` while the batch is still
    /// created.
    ///
    /// After a `5xx`, a timeout or a lost connection, look for the job or the
    /// batch with [`list_jobs`](Self::list_jobs) before submitting again.
    /// [`RetryPolicy`] says when the client itself sends a request again.
    pub async fn create_job(&self, request: &CreateJobRequest) -> Result<CreateJobResponse> {
        let body = json_body(request)?;
        self.send(
            Method::POST,
            &["jobs"],
            &[],
            Some(body),
            Replay::JobCreation,
        )
        .await
    }

    /// `GET /jobs/{id}`: current status of a job.
    pub async fn get_job(&self, job_id: &str) -> Result<Job> {
        check_id("job_id", job_id)?;
        self.send(Method::GET, &["jobs", job_id], &[], None, Replay::Safe)
            .await
    }

    /// Polls `GET /jobs/{id}` until the job reaches a final status
    /// ([`JobStatus::is_final`](crate::JobStatus::is_final)) and returns it,
    /// whatever that status is.
    ///
    /// Returns [`Error::WaitTimeout`] when `options.timeout` elapses first. The
    /// deadline is checked between polls.
    pub async fn wait_for_job(&self, job_id: &str, options: WaitOptions) -> Result<Job> {
        check_id("job_id", job_id)?;
        let interval = options.poll_interval.max(MIN_POLL_INTERVAL);
        // `None`: too far away to be represented, so there is no deadline.
        let deadline = Instant::now().checked_add(options.timeout);
        loop {
            let job = self.get_job(job_id).await?;
            if job.is_final() {
                return Ok(job);
            }
            let remaining = deadline.map_or(interval, |deadline| {
                deadline.saturating_duration_since(Instant::now())
            });
            if remaining.is_zero() {
                return Err(Error::WaitTimeout {
                    job_id: job_id.to_owned(),
                    last_status: job.status,
                    timeout: options.timeout,
                });
            }
            tokio::time::sleep(interval.min(remaining)).await;
        }
    }

    /// `GET /jobs`: jobs of the authenticated owner, newest first.
    pub async fn list_jobs(&self, params: &ListJobsParams) -> Result<JobList> {
        let query = params.to_query();
        self.send(Method::GET, &["jobs"], &query, None, Replay::Safe)
            .await
    }

    /// `DELETE /jobs/{id}`: cancels a queued or in-flight job.
    ///
    /// The response status is `cancelling` for an in-flight job: poll it to
    /// read its final status.
    ///
    /// When the answer to a first attempt was lost and the API refuses the next
    /// one, the job is read once: if it is `Cancelled`, the cancellation
    /// succeeded and is returned without a `message`.
    pub async fn cancel_job(&self, job_id: &str) -> Result<CancelJobResponse> {
        check_id("job_id", job_id)?;
        let failure = match self
            .send_with_retries(Method::DELETE, &["jobs", job_id], &[], None, Replay::Safe)
            .await
        {
            Ok(cancelled) => return Ok(cancelled),
            Err(failure) => failure,
        };
        // The API refuses to cancel a job twice.
        if failure.maybe_processed && failure.error.status() == Some(400) {
            if let Ok(job) = self.get_job(job_id).await {
                if job.status == JobStatus::Cancelled {
                    return Ok(CancelJobResponse {
                        message: None,
                        job_id: job.id,
                        status: CancelStatus::Cancelled,
                    });
                }
            }
        }
        Err(failure.error)
    }

    /// `POST /jobs/{id}/retry`: creates a new job from a `Failed`, `Warning` or
    /// client-`Cancelled` job. Cookies sent with the original job are not reused.
    pub async fn retry_job(&self, job_id: &str) -> Result<RetryJobResponse> {
        check_id("job_id", job_id)?;
        self.send(
            Method::POST,
            &["jobs", job_id, "retry"],
            &[],
            None,
            Replay::JobCreation,
        )
        .await
    }

    /// `POST /jobs/bulk`: creates up to [`MAX_BULK_JOBS`](crate::MAX_BULK_JOBS)
    /// jobs sharing the same options, in one HTTP request.
    pub async fn create_bulk_jobs(&self, request: &BulkJobsRequest) -> Result<BulkJobsResponse> {
        let body = json_body(request)?;
        self.send(
            Method::POST,
            &["jobs", "bulk"],
            &[],
            Some(body),
            Replay::JobCreation,
        )
        .await
    }

    // -- Batches ------------------------------------------------------------

    /// `GET /batch/{id}`: progress of a playlist, channel or show batch.
    pub async fn get_batch(&self, batch_id: &str) -> Result<Batch> {
        check_id("batch_id", batch_id)?;
        self.send(Method::GET, &["batch", batch_id], &[], None, Replay::Safe)
            .await
    }

    /// `PATCH /batch/{id}/jobs`: renames episodes of a paused batch.
    pub async fn rename_batch_jobs(
        &self,
        batch_id: &str,
        renames: &[BatchRename],
    ) -> Result<RenameBatchJobsResponse> {
        check_id("batch_id", batch_id)?;
        let body = json_body(&RenameBody { renames })?;
        self.send(
            Method::PATCH,
            &["batch", batch_id, "jobs"],
            &[],
            Some(body),
            Replay::Safe,
        )
        .await
    }

    /// `POST /batch/{id}/start`: starts a paused batch. The documentation
    /// allows repeating this request after a partial start.
    pub async fn start_batch(&self, batch_id: &str) -> Result<StartBatchResponse> {
        check_id("batch_id", batch_id)?;
        self.send(
            Method::POST,
            &["batch", batch_id, "start"],
            &[],
            None,
            Replay::Safe,
        )
        .await
    }

    // -- Metadata -----------------------------------------------------------

    /// `POST /metadata`: title, duration, dimensions… without downloading.
    pub async fn get_metadata(&self, url: &str) -> Result<Metadata> {
        let body = json_body(&UrlBody { url })?;
        self.send(Method::POST, &["metadata"], &[], Some(body), Replay::Safe)
            .await
    }

    /// `POST /is-short`: whether a YouTube URL is a Short, a video or a live stream.
    pub async fn is_short(&self, url: &str) -> Result<IsShortResponse> {
        let body = json_body(&UrlBody { url })?;
        self.send(Method::POST, &["is-short"], &[], Some(body), Replay::Safe)
            .await
    }

    /// `GET /spotify/show/{id}/hasVideo`: whether a Spotify show has video episodes.
    pub async fn spotify_show_has_video(&self, show_id: &str) -> Result<SpotifyHasVideoResponse> {
        check_id("show_id", show_id)?;
        self.send(
            Method::GET,
            &["spotify", "show", show_id, "hasVideo"],
            &[],
            None,
            Replay::Safe,
        )
        .await
    }

    // -- Account ------------------------------------------------------------

    /// `GET /usage`: job count, transferred volume, limits and billing period.
    pub async fn get_usage(&self) -> Result<Usage> {
        self.send(Method::GET, &["usage"], &[], None, Replay::Safe)
            .await
    }

    // -- Transport ----------------------------------------------------------

    fn endpoint(&self, segments: &[&str]) -> Url {
        let mut url = self.base_url.clone();
        if let Ok(mut path) = url.path_segments_mut() {
            path.pop_if_empty().extend(segments);
        }
        url
    }

    async fn send<T: DeserializeOwned>(
        &self,
        method: Method,
        segments: &[&str],
        query: &[(&str, String)],
        body: Option<Vec<u8>>,
        replay: Replay,
    ) -> Result<T> {
        self.send_with_retries(method, segments, query, body, replay)
            .await
            .map_err(|failure| failure.error)
    }

    async fn send_with_retries<T: DeserializeOwned>(
        &self,
        method: Method,
        segments: &[&str],
        query: &[(&str, String)],
        body: Option<Vec<u8>>,
        replay: Replay,
    ) -> Result<T, Failure> {
        let url = self.endpoint(segments);
        let endpoint = || format!("{method} {}", url.path());
        let http = if method == Method::POST {
            &self.http_post
        } else {
            &self.http
        };
        let mut maybe_processed = false;
        let mut retry = 0;
        loop {
            let mut request = http.request(method.clone(), url.clone());
            if !query.is_empty() {
                request = request.query(query);
            }
            if let Some(body) = &body {
                request = request
                    .header(CONTENT_TYPE, "application/json")
                    .body(body.clone());
            }

            let (error, wait) = match exchange(request).await {
                Answer::Success(status, Ok(body)) => {
                    return serde_json::from_slice(&body).map_err(|source| Failure {
                        error: Error::Decode {
                            endpoint: endpoint(),
                            status: status.as_u16(),
                            source,
                        },
                        maybe_processed,
                    });
                }
                Answer::Success(status, Err(source)) if replay == Replay::JobCreation => {
                    let error = Error::CreationResponseLost {
                        endpoint: endpoint(),
                        status: status.as_u16(),
                        source,
                    };
                    (error, None)
                }
                Answer::Success(_, Err(error)) | Answer::Lost(error) => {
                    let wait = self
                        .retry
                        .delay_after_transport_error(&error, retry, replay);
                    (Error::Transport(error), wait)
                }
                Answer::Refused(error) => {
                    let wait = self.retry.delay_after_response(&error, retry, replay);
                    (error.into(), wait)
                }
            };
            let Some(wait) = wait else {
                return Err(Failure {
                    error,
                    maybe_processed,
                });
            };
            maybe_processed |= error.may_have_been_processed();
            tokio::time::sleep(wait).await;
            retry += 1;
        }
    }
}

/// The error of the last attempt.
struct Failure {
    error: Error,
    /// An earlier attempt may have taken effect.
    maybe_processed: bool,
}

/// What came back from one attempt.
enum Answer {
    /// A 2xx status, whose body can still be lost.
    Success(StatusCode, reqwest::Result<Vec<u8>>),
    Refused(ApiError),
    /// No status arrived.
    Lost(reqwest::Error),
}

/// Sends one request and reads its whole response.
async fn exchange(request: RequestBuilder) -> Answer {
    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => return Answer::Lost(error),
    };
    let status = response.status();
    let header = |name| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
    };
    let retry_after = header(RETRY_AFTER).and_then(parse_retry_after);
    let location = header(LOCATION)
        .filter(|_| status.is_redirection())
        .map(|location| match response.url().join(location) {
            Ok(url) => url.into(),
            Err(_) => location.to_owned(),
        });
    let body = response.bytes().await.map(Vec::from);
    if status.is_success() {
        return Answer::Success(status, body);
    }
    // The status of an error is enough to report it.
    let body = body.unwrap_or_default();
    let error = ApiError::from_parts(status.as_u16(), retry_after, &body);
    Answer::Refused(error.with_location(location))
}

fn json_body<T: Serialize + ?Sized>(value: &T) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|error| {
        Error::InvalidRequest(format!("could not encode the request body: {error}"))
    })
}

/// Rejects identifiers that would change the meaning of the URL path.
fn check_id(name: &str, value: &str) -> Result<()> {
    // URLs drop tabs and line breaks: ".\n." would end up as "..".
    let sent = value.replace(['\t', '\n', '\r'], "");
    if sent.trim().is_empty() || sent == "." || sent == ".." {
        return Err(Error::InvalidRequest(format!(
            "{name} must be a non-empty identifier"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_agent_names_the_sdk() {
        assert_eq!(
            USER_AGENT,
            format!("tornado-sdk-rust/{}", env!("CARGO_PKG_VERSION"))
        );
    }

    #[test]
    fn the_api_key_stays_on_its_origin() {
        for (from, to, allowed) in [
            ("https://api.test/a", "https://api.test/b", true),
            ("https://api.test", "https://api.test:443", true),
            ("http://api.test", "http://api.test/b", true),
            ("http://api.test", "https://api.test", true),
            ("http://api.test:8080", "https://api.test", true),
            ("https://api.test", "http://api.test", false),
            ("https://api.test", "http://api.test:443", false),
            ("https://api.test", "https://api.test:8443", false),
            ("http://api.test", "http://api.test:8080", false),
            ("https://api.test", "https://other.test", false),
            ("https://api.test", "https://api.test.other.test", false),
            ("https://api.test", "https://sub.api.test", false),
            ("http://api.test", "https://other.test", false),
            ("https://api.test", "https://api.test@other.test", false),
        ] {
            let url = |text| Url::parse(text).unwrap();
            assert_eq!(
                may_receive_key(&url(from), &url(to)),
                allowed,
                "{from} to {to}"
            );
        }
    }

    #[test]
    fn endpoints_are_joined_and_encoded() {
        let client = Client::builder("k")
            .base_url("https://example.test/")
            .build()
            .unwrap();
        assert_eq!(
            client.endpoint(&["jobs", "a/b?c"]).as_str(),
            "https://example.test/jobs/a%2Fb%3Fc"
        );
        let prefixed = Client::builder("k")
            .base_url("https://example.test/api")
            .build()
            .unwrap();
        assert_eq!(
            prefixed.endpoint(&["usage"]).as_str(),
            "https://example.test/api/usage"
        );
    }

    #[test]
    fn ids_that_change_the_path_are_rejected() {
        assert!(check_id("job_id", "").is_err());
        assert!(check_id("job_id", " ").is_err());
        assert!(check_id("job_id", "..").is_err());
        assert!(check_id("job_id", "550e8400-e29b-41d4-a716-446655440000").is_ok());
    }
}
