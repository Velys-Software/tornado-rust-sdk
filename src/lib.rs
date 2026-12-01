#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod client;
mod error;
mod models;
mod retry;
mod secret;
pub mod webhook;

pub use client::{Client, ClientBuilder, WaitOptions, DEFAULT_BASE_URL, USER_AGENT};
pub use error::{ApiError, Error, Result};
pub use models::*;
pub use retry::RetryPolicy;
pub use secret::SecretString;
