//! Oxyfin desktop client: Slint user interface wired to `oxyfin-core`.

#[allow(missing_docs, clippy::unwrap_used, clippy::expect_used)]
mod generated {
    slint::include_modules!();
}

pub mod app;
mod back_cache;
pub mod fonts;
pub mod generation;
mod hover;
pub mod icons;
pub mod images;
#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
pub mod inhibit;
mod integrations;
pub mod launch;
#[cfg(feature = "update-check")]
mod links;
pub mod locale;
pub mod logs;
pub mod media;
mod menu;
#[cfg(target_os = "linux")]
pub mod mpris;
pub mod prefetch;
pub mod present;
mod rows;
pub mod screens;
pub mod state;
#[cfg(all(feature = "mpv", any(target_os = "windows", target_os = "macos")))]
pub mod system_media;
#[cfg(feature = "update-check")]
mod updates;
#[cfg(feature = "mpv")]
pub mod video;

/// Application ID: the Wayland app ID and X11 class of the window, and the name of the
/// desktop entry, icon and AppStream metainfo under `data/`.
pub const APP_ID: &str = "io.github._0xsharkboy.Oxyfin";

pub use app::App;
pub use generated::*;
