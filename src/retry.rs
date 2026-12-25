use std::time::Duration;

use crate::error::ApiError;

/// When and how the client retries a request.
///
/// * `429` is retried for every request: the API rejects it before doing any work.
/// * `5xx`, client-side timeouts and connections lost before the end of the
///   response are retried for reads, cancellations and batch operations. They
///   are **not** retried for requests that create jobs (`POST /jobs`,
///   `POST /jobs/bulk`, `POST /jobs/{id}/retry`) unless
///   [`retry_job_creation_on_server_error`](Self::retry_job_creation_on_server_error)
///   is set: the documentation warns that a `503` can follow a write whose
///   acknowledgement was lost, so resubmitting could create duplicate jobs.
/// * A job-creating request answered with a `2xx` status is never sent again,
///   whatever the options: [`Error::CreationResponseLost`](crate::Error::CreationResponseLost)
///   is returned if the end of the response is lost.
/// * Connection failures (the request never reached the server) are retried
///   for every request.
///
/// The wait before a retry is the server's `Retry-After` (header, or
/// `retry_after` in the JSON body) when present, otherwise an exponential
/// backoff: `initial_backoff`, then twice that, and so on, capped at
/// `max_backoff`. If the server asks to wait longer than `max_retry_after`,
/// the error is returned instead of waiting.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RetryPolicy {
    /// Number of retries after the first attempt. `0` disables retries.
    pub max_retries: u32,
    /// Wait before the first retry when the server gives no `Retry-After`.
    pub initial_backoff: Duration,
    /// Upper bound of the exponential backoff.
    pub max_backoff: Duration,
    /// Longest `Retry-After` the client accepts to wait for.
    pub max_retry_after: Duration,
    /// Also retry job-creating requests after a `5xx`, a timeout or a lost
    /// connection. This can create duplicate jobs.
    pub retry_job_creation_on_server_error: bool,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: 3,
            initial_backoff: Duration::from_millis(500),
            max_backoff: Duration::from_secs(30),
            max_retry_after: Duration::from_secs(60),
            retry_job_creation_on_server_error: false,
        }
    }
}

/// Whether a request can be sent again without side effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Replay {
    /// Reads and operations that the documentation says can be repeated.
    Safe,
    /// Requests that create jobs.
    JobCreation,
}

impl RetryPolicy {
    /// A policy that never retries.
    pub fn none() -> Self {
        Self {
            max_retries: 0,
            ..Self::default()
        }
    }

    /// Sets [`max_retries`](Self::max_retries).
    #[must_use]
    pub fn max_retries(mut self, value: u32) -> Self {
        self.max_retries = value;
        self
    }

    /// Sets [`initial_backoff`](Self::initial_backoff).
    #[must_use]
    pub fn initial_backoff(mut self, value: Duration) -> Self {
        self.initial_backoff = value;
        self
    }

    /// Sets [`max_backoff`](Self::max_backoff).
    #[must_use]
    pub fn max_backoff(mut self, value: Duration) -> Self {
        self.max_backoff = value;
        self
    }

    /// Sets [`max_retry_after`](Self::max_retry_after).
    #[must_use]
    pub fn max_retry_after(mut self, value: Duration) -> Self {
        self.max_retry_after = value;
        self
    }

    /// Sets [`retry_job_creation_on_server_error`](Self::retry_job_creation_on_server_error).
    #[must_use]
    pub fn retry_job_creation_on_server_error(mut self, value: bool) -> Self {
        self.retry_job_creation_on_server_error = value;
        self
    }

    /// Backoff before retry number `retry` (0-based) when no `Retry-After` is given.
    pub fn backoff(&self, retry: u32) -> Duration {
        let factor = 1u32.checked_shl(retry).unwrap_or(u32::MAX);
        self.initial_backoff
            .saturating_mul(factor)
            .min(self.max_backoff)
    }

    fn replay_allowed(&self, replay: Replay) -> bool {
        replay == Replay::Safe || self.retry_job_creation_on_server_error
    }

    pub(crate) fn delay_after_response(
        &self,
        error: &ApiError,
        retry: u32,
        replay: Replay,
    ) -> Option<Duration> {
        if retry >= self.max_retries {
            return None;
        }
        let retryable =
            error.is_rate_limited() || (error.is_server_error() && self.replay_allowed(replay));
        if !retryable {
            return None;
        }
        match error.retry_after() {
            Some(wait) if wait > self.max_retry_after => None,
            Some(wait) => Some(wait),
            None => Some(self.backoff(retry)),
        }
    }

    pub(crate) fn delay_after_transport_error(
        &self,
        error: &reqwest::Error,
        retry: u32,
        replay: Replay,
    ) -> Option<Duration> {
        if retry >= self.max_retries {
            return None;
        }
        // A request that could not be built, or redirected in a loop, fails again.
        let transient = !error.is_builder() && !error.is_redirect();
        let retryable = error.is_connect() || (transient && self.replay_allowed(replay));
        retryable.then(|| self.backoff(retry))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_and_is_capped() {
        let policy = RetryPolicy::default();
        assert_eq!(policy.backoff(0), Duration::from_millis(500));
        assert_eq!(policy.backoff(1), Duration::from_secs(1));
        assert_eq!(policy.backoff(2), Duration::from_secs(2));
        assert_eq!(policy.backoff(10), Duration::from_secs(30));
        assert_eq!(policy.backoff(40), Duration::from_secs(30));
    }

    #[test]
    fn decisions_by_status_and_replay() {
        let policy = RetryPolicy::default();
        let rate_limited = ApiError::from_parts(429, Some(Duration::from_secs(1)), b"");
        let unavailable = ApiError::from_parts(503, None, b"");
        let bad_request = ApiError::from_parts(400, None, b"");
        let too_long = ApiError::from_parts(429, Some(Duration::from_secs(600)), b"");

        assert_eq!(
            policy.delay_after_response(&rate_limited, 0, Replay::JobCreation),
            Some(Duration::from_secs(1))
        );
        assert_eq!(
            policy.delay_after_response(&unavailable, 1, Replay::Safe),
            Some(Duration::from_secs(1))
        );
        assert_eq!(
            policy.delay_after_response(&unavailable, 0, Replay::JobCreation),
            None
        );
        assert!(policy
            .clone()
            .retry_job_creation_on_server_error(true)
            .delay_after_response(&unavailable, 0, Replay::JobCreation)
            .is_some());
        assert_eq!(
            policy.delay_after_response(&bad_request, 0, Replay::Safe),
            None
        );
        assert_eq!(
            policy.delay_after_response(&too_long, 0, Replay::Safe),
            None
        );
        assert_eq!(
            policy.delay_after_response(&rate_limited, 3, Replay::Safe),
            None
        );
        assert_eq!(
            RetryPolicy::none().delay_after_response(&rate_limited, 0, Replay::Safe),
            None
        );
    }
}
