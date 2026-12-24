//! Typed HTTP client for the Jellyfin API, with no UI code.
//!
//! A [`Server`] makes unauthenticated calls and signs in. A [`Session`] carries the
//! access token and makes the calls that need one. Supported servers start at
//! Jellyfin 10.10 ([`MINIMUM_SERVER_VERSION`]).
//!
//! ```no_run
//! use oxyfin_api::{ClientInfo, Server};
//!
//! async fn example() -> oxyfin_api::Result<()> {
//!     let info = ClientInfo::new("Oxyfin desktop", "persisted-device-id");
//!     let server = Server::new("https://jellyfin.example.com", info)?;
//!     server.check_version().await?;
//!
//!     let session = server.authenticate_by_name("alice", "secret").await?;
//!     let resume = session.resume(12).await?;
//!     Ok(())
//! }
//! ```

mod authorities;
mod client_info;
mod discovery;
mod error;
mod http;
mod ids;
mod images;
mod items;
mod json;
mod models;
mod playback;
mod quick_connect;
mod releases;
mod segments;
mod server;
mod session;
mod subtitles;
mod ticks;
mod tmdb;
mod trickplay;
mod user_data;
mod version;

pub use authorities::{Trusted, set_trusted_authorities};
pub use client_info::ClientInfo;
pub use discovery::{
    DISCOVERY_MESSAGE, DISCOVERY_PORT, DiscoveredServer, MAX_DISCOVERED_SERVERS, default_targets,
    discover, discovered_version,
};
pub use error::{Error, Result};
pub use http::client_builder;
pub use ids::{ItemId, MediaSourceId, PlaySessionId, UserId};
pub use images::ImageRequest;
pub use models::{
    BaseItemDto, BaseItemKind, BaseItemPerson, ChapterInfo, ImageType, ItemFields, ItemSortBy,
    ItemsQuery, MediaSegmentDto, MediaSegmentType, MediaSourceInfo, MediaStream, MediaStreamType,
    PlaybackInfoResponse, PublicSystemInfo, QueryResult, SortOrder, SubtitleDeliveryMethod,
    TrickplayInfoDto, UserDto, UserItemDataDto, UserPolicy,
};
pub use playback::{PlayMethod, PlaybackOptions, PlaybackReport, StreamSource};
pub use quick_connect::{QuickConnectSecret, QuickConnectState};
pub use releases::{Release, ReleaseFeed};
pub use server::Server;
pub use session::Session;
pub use subtitles::RemoteSubtitleInfo;
pub use ticks::{TICKS_PER_SECOND, Ticks};
pub use tmdb::{TMDB_POSTERS, Tmdb, TmdbKind};
pub use version::{MINIMUM_SERVER_VERSION, ServerVersion};

/// Client name sent in the `Client=` field of the Jellyfin `Authorization` header.
pub const CLIENT_NAME: &str = "Oxyfin";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_name_matches_jellyfin_authorization_header() {
        assert_eq!(CLIENT_NAME, "Oxyfin");
    }
}
