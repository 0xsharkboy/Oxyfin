//! Stands for the Seerr integration in a build without it.

use std::rc::{Rc, Weak};

use oxyfin_api::Session;

use crate::AppWindow;
use crate::app::App;
use crate::state::{Screen, SessionEnd};

/// Does nothing.
#[derive(Default)]
pub(crate) struct SeerrController;

impl SeerrController {
    pub(crate) fn bind(&self, _app: &Weak<App>, _window: &AppWindow) {}

    pub(crate) fn session_started(&self, _app: &Rc<App>, _session: Session, _name: String) {}

    pub(crate) fn session_ended(&self, _app: &App, _end: SessionEnd) {}

    pub(crate) fn shown(&self, _app: &Rc<App>, _screen: &Screen) {}

    pub(crate) fn discard(&self, _app: &App, _screen: &Screen) {}

    pub(crate) fn refresh(&self, _app: &Rc<App>, _screen: &Screen) {}

    pub(crate) fn forget_pages(&self, _app: &Rc<App>) {}

    pub(crate) fn searched(&self, _app: &Rc<App>, _text: &str) {}

    pub(crate) fn search_cleared(&self, _app: &App) {}
}
