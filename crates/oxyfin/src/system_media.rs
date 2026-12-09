//! The media controls of Windows and macOS: media keys, headset buttons, the
//! Windows media flyout and the macOS Now Playing widget.
//!
//! They live on the Slint thread, which owns the window and, on macOS, the
//! main run loop that delivers the commands.

use std::cell::RefCell;

use oxyfin_core::SEEK_STEP;
use oxyfin_player::media_controls::{MediaControls, NowPlaying};
use raw_window_handle::HasWindowHandle;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::AppWindow;
use crate::media::{MediaSession, PlayerState, Request, Update, now_playing, republish, request};

/// The system media controls, showing the playback of the player screen.
pub struct SystemMedia {
    controls: RefCell<MediaControls>,
    state: RefCell<PlayerState>,
    shown: RefCell<Option<NowPlaying>>,
}

impl SystemMedia {
    /// Sets up the media controls of `window`, which must be shown. Returns
    /// them and the calls they make.
    pub fn start(
        window: &AppWindow,
    ) -> Result<(Self, UnboundedReceiver<Request>), Box<dyn std::error::Error>> {
        use slint::ComponentHandle;

        let (requests, received) = unbounded_channel();
        let handle = window.window().window_handle();
        let controls = MediaControls::new(handle.window_handle()?, SEEK_STEP, move |command| {
            let _ = requests.send(request(command));
        })?;
        let media = Self {
            controls: RefCell::new(controls),
            state: RefCell::default(),
            shown: RefCell::new(None),
        };
        Ok((media, received))
    }
}

/// Whether the native window of `window` exists, which the controls need.
pub fn window_ready(window: &AppWindow) -> bool {
    use slint::ComponentHandle;

    window.window().window_handle().window_handle().is_ok()
}

impl MediaSession for SystemMedia {
    fn update(&self, update: Update) {
        let mut state = self.state.borrow_mut();
        let seeked = state.apply(update);
        let next = now_playing(&state);
        let mut shown = self.shown.borrow_mut();
        if !republish(shown.as_ref(), next.as_ref(), seeked) {
            return;
        }
        if let Err(error) = self.controls.borrow_mut().publish(next.as_ref()) {
            log::warn!("cannot update the system media controls: {error}");
        }
        *shown = next;
    }
}
