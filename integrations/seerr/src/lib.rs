//! Seerr integration: search titles, request them and follow one's requests.
//!
//! Made for the person who watches: nothing here administers the server, and the Seerr API key
//! is never used. A [`SeerrClient`] acts as the user it signed in.

#[allow(dead_code)]
mod client;
mod error;
mod models;
mod sign_in;

pub use client::{SeerrClient, SeerrServer};
pub use error::{Result, SeerrError};
pub use sign_in::{Account, MediaKind};
