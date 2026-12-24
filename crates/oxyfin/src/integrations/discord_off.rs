//! Stands for the Discord integration in a build without it.

use std::rc::Weak;

use oxyfin_api::Session;
use oxyfin_core::PlaybackEvent;

use crate::AppWindow;
use crate::app::App;
use crate::state::Screen;

/// Does nothing.
#[derive(Default)]
pub(crate) struct DiscordController;

impl DiscordController {
    pub(crate) fn bind(&self, _app: &Weak<App>, _window: &AppWindow) {}

    pub(crate) fn start(&self, _app: &App) {}

    pub(crate) fn shutdown(&self) {}

    pub(crate) fn session_started(&self, _session: Session) {}

    pub(crate) fn session_ended(&self) {}

    pub(crate) fn shown(&self, _app: &App, _screen: &Screen) {}

    // Only a build with mpv plays something to show.
    #[cfg_attr(not(feature = "mpv"), allow(dead_code))]
    pub(crate) fn playback(&self, _app: &App, _event: &PlaybackEvent) {}
}
