//! System media controls: the system media transport controls of the window on
//! Windows, Now Playing and the remote commands on macOS.
//!
//! The app publishes a [`NowPlaying`] whenever what it shows changes, and gets
//! the [`MediaCommand`]s of media keys, headsets and system widgets through a
//! callback, which may run on any thread.

use std::sync::Arc;
use std::time::Duration;

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod now_playing;
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod smtc;

#[cfg(target_os = "macos")]
use now_playing as platform;
#[cfg(target_os = "windows")]
use smtc as platform;

/// Whether the item plays or is paused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackStatus {
    /// The item plays.
    Playing,
    /// The item is paused.
    Paused,
}

/// The commands the system may send, enabled one by one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Commands {
    /// Resume playback.
    pub play: bool,
    /// Pause playback.
    pub pause: bool,
    /// Play the next item.
    pub next: bool,
    /// Play the previous item.
    pub previous: bool,
    /// Seek, skip forward and skip backward.
    pub seek: bool,
}

/// What the system shows of the item being played.
#[derive(Clone, Debug, PartialEq)]
pub struct NowPlaying {
    /// Title of the item.
    pub title: String,
    /// Line under the title, such as the series and episode.
    pub subtitle: Option<String>,
    /// Collection of the item, such as its series.
    pub album: Option<String>,
    /// Duration of the item, when known.
    pub duration: Option<Duration>,
    /// Playback position.
    pub position: Duration,
    /// Playback speed.
    pub rate: f64,
    /// Whether the item plays or is paused.
    pub status: PlaybackStatus,
    /// The commands that are possible.
    pub commands: Commands,
    /// Encoded artwork (PNG or JPEG).
    pub artwork: Option<Arc<[u8]>>,
}

/// A command from the system.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MediaCommand {
    /// Resume playback.
    Play,
    /// Pause playback.
    Pause,
    /// Toggle pause.
    Toggle,
    /// Stop playback.
    Stop,
    /// Play the next item.
    Next,
    /// Play the previous item.
    Previous,
    /// Skip forward by this much.
    SkipForward(Duration),
    /// Skip backward by this much.
    SkipBackward(Duration),
    /// Seek to this position.
    SetPosition(Duration),
}

/// The system refused to set up or update the media controls.
#[derive(Debug, thiserror::Error)]
#[error("media controls: {0}")]
pub struct MediaControlsError(String);

#[cfg(any(target_os = "windows", target_os = "macos"))]
type Callback = Arc<dyn Fn(MediaCommand) + Send + Sync>;

/// The media controls of the app, shown while a [`NowPlaying`] is published.
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub struct MediaControls {
    controls: platform::Controls,
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
impl MediaControls {
    /// Sets up the media controls of `window`, hidden until [`MediaControls::publish`].
    ///
    /// `skip` is the step of the skip commands and `on_command` receives the
    /// commands, on any thread. On macOS this must run on the main thread,
    /// whose run loop delivers the commands.
    pub fn new(
        window: raw_window_handle::WindowHandle<'_>,
        skip: Duration,
        on_command: impl Fn(MediaCommand) + Send + Sync + 'static,
    ) -> Result<Self, MediaControlsError> {
        let controls = platform::Controls::new(window, skip, Arc::new(on_command))?;
        Ok(Self { controls })
    }

    /// Shows `now`, or hides the controls when it is `None`.
    pub fn publish(&mut self, now: Option<&NowPlaying>) -> Result<(), MediaControlsError> {
        self.controls.publish(now)
    }
}

/// Whether two artworks are the same image, compared by identity.
pub fn same_artwork(a: &Option<Arc<[u8]>>, b: &Option<Arc<[u8]>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artworks_compare_by_identity() {
        let art: Arc<[u8]> = Arc::from(vec![1u8, 2, 3]);
        let copy: Arc<[u8]> = Arc::from(vec![1u8, 2, 3]);
        assert!(same_artwork(
            &Some(Arc::clone(&art)),
            &Some(Arc::clone(&art))
        ));
        assert!(!same_artwork(&Some(art), &Some(copy)));
        assert!(same_artwork(&None, &None));
        assert!(!same_artwork(&None, &Some(Arc::from(vec![0u8]))));
    }
}
