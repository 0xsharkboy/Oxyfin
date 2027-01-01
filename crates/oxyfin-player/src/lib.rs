//! Safe libmpv wrapper and OpenGL video rendering for Oxyfin.

#[cfg(any(target_os = "macos", test))]
pub mod ca_bundle;
mod error;
#[cfg(feature = "mpv")]
mod events;
#[cfg(any(target_os = "windows", target_os = "macos"))]
#[allow(unsafe_code)]
pub mod keep_awake;
pub mod media_controls;
#[cfg(feature = "mpv")]
mod mpv_log;
#[cfg(feature = "mpv")]
mod pipeline;
#[cfg(feature = "mpv")]
mod player;
#[cfg(feature = "mpv")]
#[allow(unsafe_code)]
mod render;
#[cfg(feature = "mpv")]
mod tracks;
mod types;

pub use error::PlayerError;
#[cfg(feature = "mpv")]
pub use player::{MPV_CONFIG_FILE, Player, PlayerOptions, SubtitleFont, VideoOutput, mpv_version};
#[cfg(feature = "mpv")]
pub use render::{GlPlatform, VideoRenderer, current_gl_platform, window_system};
pub use types::{
    HdrFormat, HdrInfo, MediaSource, PlaybackStats, PlayerEvent, SeekTarget, SubtitleAppearance,
    Track, TrackId, TrackKind, UnloadReason,
};
