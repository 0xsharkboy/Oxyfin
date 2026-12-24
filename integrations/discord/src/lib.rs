//! Discord integration: shows what plays on the Discord profile of the user, when they opt in.
//!
//! The local Discord app listens on an IPC socket (a Unix socket, or a named
//! pipe on Windows). A thread of its own talks to it, so a slow or missing
//! Discord never holds the UI back: the app forwards the setting, the player
//! screen state and the playback changes with [`Discord::update`], and the
//! thread connects only while something plays with the setting on, retries
//! quietly every [`RETRY`] when Discord is not running, and clears the
//! activity when playback stops, the player closes or the setting goes off.
//!
//! The activity is built by [`presence_for`]: titles, times, a public TMDB
//! poster and an optional button to the Oxyfin page, never the server
//! address, item ids or user names.

mod error;
#[cfg(test)]
mod fixtures;
mod ipc;
mod posters;
mod presence;
mod tmdb;
mod watching;
mod worker;

pub use error::{Result, TmdbError};
pub use ipc::{DISCORD_APP_ID, Stream};
pub use posters::Posters;
pub use presence::{
    OXYFIN_PAGE, OXYFIN_PAGE_LABEL, PRESENCE_ASSET, PRESENCE_TEXT_LIMIT, Presence, TMDB_IMAGES,
    Title, presence_for,
};
pub use tmdb::{TMDB_POSTERS, Tmdb, TmdbKind};
pub use watching::{DRIFT, Update};
pub use worker::{Connector, Discord, RETRY, SETTLE};
