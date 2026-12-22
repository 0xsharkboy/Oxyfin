//! Seerr integration: search titles, request them and follow one's requests.
//!
//! Made for the person who watches: nothing here administers the server, and the Seerr API key
//! is never used. A [`SeerrClient`] acts as the user it signed in.

mod client;
mod error;
mod models;
mod requests;
mod rules;
mod sign_in;
mod titles;

pub use client::{SeerrClient, SeerrServer};
pub use error::{Result, SeerrError};
pub use requests::Seasons;
pub use rules::{
    Actions, MediaState, Quota, QuotaLeft, RequestOffer, RequestState, TitleStatus, actions,
};
pub use sign_in::{Account, MediaKind};
pub use titles::{
    Credit, CreditJob, Feed, InvalidTitleId, Listing, SeasonState, Title, TitleDetails, TitleId,
};
