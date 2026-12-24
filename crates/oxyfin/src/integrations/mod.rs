//! Optional integrations with other services, each behind a cargo feature.
//!
//! An integration left out of the build is replaced by a twin with the same interface that does
//! nothing, so that the rest of the application does not tell the two apart.

#[cfg(feature = "discord")]
mod discord;
#[cfg(not(feature = "discord"))]
#[path = "discord_off.rs"]
mod discord;
#[cfg(feature = "seerr")]
mod seerr;
#[cfg(not(feature = "seerr"))]
#[path = "seerr_off.rs"]
mod seerr;

pub(crate) use discord::DiscordController;
pub(crate) use seerr::SeerrController;
