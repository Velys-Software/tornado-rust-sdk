use std::fmt;
use std::time::Duration;

use serde_json::Value;

use crate::models::JobStatus;

/// Result type used throughout the SDK.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Every error the client can return.
///
/// No variant ever contains the API key.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The API answered with a non-2xx HTTP status.
    #[error(transparent)]
    Api(Box<ApiError>),

    /// The request could not be sent or the response could not be read
    /// (connection refused, DNS failure, timeout, TLS error...).
    #[error("HTTP transport error: {0}")]
    Transport(#[source] reqwest::Error),

    /// The API confirmed a request that creates jobs, then the connection was
    /// lost or timed out before their IDs arrived. Never retried, whatever the
    /// [`RetryPolicy`](crate::RetryPolicy): the jobs exist. Look for them with
    /// [`Client::list_jobs`](crate::Client::list_jobs).
    #[error("{endpoint} answered HTTP {status}: the job was created, but its ID was lost with the rest of the response ({source}); look for it with `list_jobs` instead of sending the request again")]
    CreationResponseLost {
        /// Method and path of the request, for example `POST /jobs`.
        endpoint: String,
        /// HTTP status of the response.
        status: u16,
        /// Why the body could not be read.
        #[source]
        source: reqwest::Error,
    },

    /// The API answered with a 2xx status but the body did not match the
    /// documented shape. After a request that creates jobs, they exist.
    #[error("could not decode the response of {endpoint} (HTTP {status}): {source}")]
    Decode {
        /// Method and path of the request, for example `GET /jobs/{id}`.
        endpoint: String,
        /// HTTP status of the response.
        status: u16,
        /// The JSON decoding error.
        #[source]
        source: serde_json::Error,
    },

    /// The request was rejected locally before anything was sent.
    #[error("invalid request: {0}")]
    InvalidRequest(String),

    /// The client could not be built (empty API key, invalid base URL...).
    #[error("invalid client configuration: {0}")]
    Config(String),

    /// [`Client::wait_for_job`](crate::Client::wait_for_job) reached its
    /// maximum waiting time before the job reached a final status.
    #[error(
        "job {job_id} did not reach a final status within {timeout:?} (last status: {last_status})"
    )]
    WaitTimeout {
        /// The job that was being waited for.
        job_id: String,
        /// The last status read before giving up.
        last_status: JobStatus,
        /// The maximum waiting time that was configured.
        timeout: Duration,
    },
}

impl Error {
    /// Returns the API error when the server answered with a non-2xx status.
    pub fn api_error(&self) -> Option<&ApiError> {
        match self {
            Self::Api(error) => Some(error),
            _ => None,
        }
    }

    /// HTTP status of the API error, if any.
    pub fn status(&self) -> Option<u16> {
        self.api_error().map(ApiError::status)
    }

    /// True when the request timed out on the client side.
    pub fn is_timeout(&self) -> bool {
        match self {
            Self::Transport(error) | Self::CreationResponseLost { source: error, .. } => {
                error.is_timeout()
            }
            _ => false,
        }
    }

    /// True when the request may have taken effect despite this error.
    pub(crate) fn may_have_been_processed(&self) -> bool {
        match self {
            Self::Api(error) => error.is_server_error(),
            Self::Transport(error) => !error.is_connect(),
            _ => false,
        }
    }
}

impl From<ApiError> for Error {
    fn from(error: ApiError) -> Self {
        Self::Api(Box::new(error))
    }
}

/// A non-2xx response from the API.
///
/// The documented JSON error body is `{"error": "...", "message": "...", ...}`:
/// `error` is either a stable code (`invalid_api_key`, `rate_limit_exceeded`,
/// `budget_paused`...) or a human-readable sentence, depending on the check
/// that refused the request. Some rejections have no JSON body at all (a `401`
/// without credentials has an empty body; `400`, `413`, `415` and `422` can carry
/// a plain-text reason). Branch on [`status`](Self::status) first, then on
/// [`code`](Self::code).
#[derive(Debug, Clone)]
pub struct ApiError {
    status: u16,
    code: Option<String>,
    message: Option<String>,
    body: Option<Value>,
    text: Option<String>,
    retry_after: Option<Duration>,
    location: Option<String>,
}

/// Plain-text bodies longer than this are truncated in [`ApiError::text`].
const MAX_TEXT_LEN: usize = 2048;

impl ApiError {
    pub(crate) fn from_parts(
        status: u16,
        retry_after_header: Option<Duration>,
        body: &[u8],
    ) -> Self {
        let mut error = Self {
            status,
            code: None,
            message: None,
            body: None,
            text: None,
            retry_after: retry_after_header,
            location: None,
        };
        if body.iter().all(u8::is_ascii_whitespace) {
            return error;
        }
        match serde_json::from_slice::<Value>(body) {
            Ok(value) => {
                if let Value::Object(map) = &value {
                    error.code = map.get("error").and_then(Value::as_str).map(str::to_owned);
                    error.message = map
                        .get("message")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    if error.retry_after.is_none() {
                        error.retry_after = map
                            .get("retry_after")
                            .and_then(Value::as_f64)
                            .and_then(duration_from_secs);
                    }
                }
                error.body = Some(value);
            }
            Err(_) => {
                let text = String::from_utf8_lossy(body);
                let text = text.trim();
                error.text = Some(match text.char_indices().nth(MAX_TEXT_LEN) {
                    Some((cut, _)) => format!("{}...", &text[..cut]),
                    None => text.to_owned(),
                });
            }
        }
        error
    }

    pub(crate) fn with_location(mut self, location: Option<String>) -> Self {
        self.location = location;
        self
    }

    /// HTTP status code, for example `429`.
    pub fn status(&self) -> u16 {
        self.status
    }

    /// The `error` field of the JSON body: a stable code or a sentence.
    pub fn code(&self) -> Option<&str> {
        self.code.as_deref()
    }

    /// The `message` field of the JSON body, when present.
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// The whole JSON body, including extra fields such as `billing_url`,
    /// `hint`, `details` or `limit_requests_per_second`.
    pub fn body(&self) -> Option<&Value> {
        self.body.as_ref()
    }

    /// The body when it was not JSON (plain-text rejections), possibly truncated.
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// Waiting time requested by the server, from the `Retry-After` header or,
    /// failing that, from the `retry_after` field of the JSON body.
    pub fn retry_after(&self) -> Option<Duration> {
        self.retry_after
    }

    /// Address of a redirect that the client refused to follow: another origin
    /// would receive the API key, or a `POST` would become a `GET`.
    pub fn location(&self) -> Option<&str> {
        self.location.as_deref()
    }

    /// `401`: the API key is missing, unknown or revoked.
    pub fn is_unauthorized(&self) -> bool {
        self.status == 401
    }

    /// `403`: quota, budget, paused key, suspended subscription, IP or plan restriction.
    pub fn is_forbidden(&self) -> bool {
        self.status == 403
    }

    /// `404`: the job, batch or show does not exist for this key.
    pub fn is_not_found(&self) -> bool {
        self.status == 404
    }

    /// `429`: request rate, server capacity or an account quota reached.
    pub fn is_rate_limited(&self) -> bool {
        self.status == 429
    }

    /// `5xx`.
    pub fn is_server_error(&self) -> bool {
        (500..600).contains(&self.status)
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Tornado API returned HTTP {}", self.status)?;
        if let Some(location) = &self.location {
            write!(
                f,
                ": redirect to {location} not followed, check the client's `base_url`"
            )?;
        }
        if let Some(code) = &self.code {
            write!(f, ": {code}")?;
        }
        if let Some(message) = &self.message {
            write!(f, " ({message})")?;
        }
        if let Some(text) = &self.text {
            write!(f, ": {text}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ApiError {}

/// Parses a `Retry-After` header given in seconds.
pub(crate) fn parse_retry_after(value: &str) -> Option<Duration> {
    let value = value.trim();
    match value.parse::<u64>() {
        Ok(seconds) => Some(Duration::from_secs(seconds)),
        Err(_) => value.parse::<f64>().ok().and_then(duration_from_secs),
    }
}

fn duration_from_secs(seconds: f64) -> Option<Duration> {
    Duration::try_from_secs_f64(seconds).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_error_body_is_split_into_code_and_message() {
        let body = br#"{"error":"rate_limit_exceeded","message":"Too many requests","retry_after":1,"limit_requests_per_second":1000}"#;
        let error = ApiError::from_parts(429, None, body);
        assert_eq!(error.code(), Some("rate_limit_exceeded"));
        assert_eq!(error.message(), Some("Too many requests"));
        assert_eq!(error.retry_after(), Some(Duration::from_secs(1)));
        assert_eq!(error.body().unwrap()["limit_requests_per_second"], 1000);
        assert!(error.is_rate_limited());
        assert_eq!(
            error.to_string(),
            "Tornado API returned HTTP 429: rate_limit_exceeded (Too many requests)"
        );
    }

    #[test]
    fn header_retry_after_wins_over_body() {
        let error = ApiError::from_parts(
            503,
            Some(Duration::from_secs(5)),
            br#"{"error":"x","retry_after":30}"#,
        );
        assert_eq!(error.retry_after(), Some(Duration::from_secs(5)));
    }

    #[test]
    fn empty_and_plain_text_bodies() {
        let empty = ApiError::from_parts(401, None, b"");
        assert_eq!(empty.code(), None);
        assert!(empty.body().is_none());
        assert_eq!(empty.to_string(), "Tornado API returned HTTP 401");

        let text = ApiError::from_parts(422, None, b"missing field `url`");
        assert_eq!(text.text(), Some("missing field `url`"));
        assert_eq!(text.code(), None);

        let null = ApiError::from_parts(404, None, b"null");
        assert_eq!(null.body(), Some(&Value::Null));
        assert!(null.is_not_found());
    }

    #[test]
    fn long_text_is_truncated() {
        let long = "a".repeat(5000);
        let error = ApiError::from_parts(400, None, long.as_bytes());
        assert_eq!(error.text().unwrap().len(), MAX_TEXT_LEN + 3);
    }

    #[test]
    fn retry_after_parsing() {
        assert_eq!(parse_retry_after("1"), Some(Duration::from_secs(1)));
        assert_eq!(parse_retry_after(" 30 "), Some(Duration::from_secs(30)));
        assert_eq!(parse_retry_after("0.5"), Some(Duration::from_millis(500)));
        assert_eq!(parse_retry_after("-1"), None);
        assert_eq!(parse_retry_after("Wed, 21 Oct 2015 07:28:00 GMT"), None);
    }
}
