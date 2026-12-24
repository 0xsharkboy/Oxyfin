//! Error type.

/// Why TMDB gave no answer about a poster.
#[derive(Debug, thiserror::Error)]
pub enum TmdbError {
    /// The address of the API could not be parsed.
    #[error("invalid TMDB address: {0}")]
    InvalidAddress(String),
    /// The request could not be sent or the response could not be read.
    #[error("request to {route} failed: {source}")]
    Transport {
        /// Route of the failed request.
        route: String,
        /// Underlying HTTP client error.
        source: reqwest::Error,
    },
    /// TMDB answered with a non-success HTTP status.
    #[error("{route} answered with HTTP {status}")]
    Status {
        /// Route of the failed request.
        route: String,
        /// HTTP status code.
        status: u16,
    },
    /// The response body was not the expected JSON.
    #[error("could not decode the response of {route}: {source}")]
    Decode {
        /// Route of the request.
        route: String,
        /// Underlying JSON error.
        source: serde_json::Error,
    },
}

/// Result type of the TMDB client.
pub type Result<T> = std::result::Result<T, TmdbError>;
