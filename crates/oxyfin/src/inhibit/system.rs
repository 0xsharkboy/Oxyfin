//! The screen inhibition of Windows and macOS.

use oxyfin_player::keep_awake::KeepAwake;

use super::REASON;

/// The screen of the computer.
#[derive(Default)]
pub struct Screen;

impl Screen {
    /// Keeps the screen awake until the result is given to [`Screen::uninhibit`].
    pub(super) async fn inhibit(&mut self) -> Option<KeepAwake> {
        match KeepAwake::start(REASON) {
            Ok(held) => {
                log::debug!("screen kept awake");
                Some(held)
            }
            Err(error) => {
                log::warn!("cannot keep the screen awake: {error}");
                None
            }
        }
    }

    /// Lets the screen sleep again.
    pub(super) async fn uninhibit(&self, held: KeepAwake) {
        drop(held);
        log::debug!("screen no longer kept awake");
    }
}
