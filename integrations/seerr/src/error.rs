//! Error type.

/// Why something asked of Seerr did not work.
///
/// Kept apart from the errors of the Jellyfin session: nothing here ever ends that session.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SeerrError {
    /// The address is not an HTTP(S) one.
    #[error("the Seerr address is not valid")]
    InvalidAddress,
    /// The server did not answer.
    #[error("the Seerr server did not answer")]
    Unreachable,
    /// The address answers, but not as Seerr does.
    #[error("this address is not a Seerr server")]
    NotSeerr,
    /// The Seerr server does not use Jellyfin.
    #[error("this Seerr server does not use Jellyfin")]
    NotJellyfin,
    /// The Seerr server has not been set up yet.
    #[error("this Seerr server is not set up")]
    NotSetUp,
    /// Quick Connect did not work; a password may.
    #[error("Quick Connect did not sign in to Seerr")]
    QuickConnectFailed,
    /// The name or the password is wrong.
    #[error("Seerr refused the password")]
    WrongPassword,
    /// The account may not use this Seerr server.
    #[error("this account has no access to Seerr")]
    AccessDenied,
    /// Seerr signed in another Jellyfin account than the current one.
    #[error("Seerr signed in another Jellyfin account")]
    OtherAccount,
    /// The Seerr session has ended.
    #[error("the Seerr session has expired")]
    Expired,
    /// The account may not do this.
    #[error("Seerr does not allow this")]
    NotAllowed,
    /// No request is left in the quota of the account.
    #[error("the request quota is reached")]
    QuotaReached,
    /// The title cannot be requested.
    #[error("this title is blocklisted")]
    Blocklisted,
    /// Someone requested the title already.
    #[error("this title is already requested")]
    AlreadyRequested,
    /// Every season asked for is available or requested already.
    #[error("there is no season left to request")]
    NothingToRequest,
    /// The server did not say whether it deleted the media.
    #[error("Seerr did not confirm the deletion")]
    Unconfirmed,
    /// Any other HTTP status.
    #[error("Seerr answered with HTTP {0}")]
    Server(u16),
    /// The answer could not be read.
    #[error("unexpected Seerr answer: {0}")]
    Decode(String),
}

/// Result type of the Seerr client.
pub type Result<T> = std::result::Result<T, SeerrError>;
