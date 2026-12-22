//! The Seerr integration: presents `oxyfin-seerr` to the `Seerr` global of the interface.

mod settings;

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use oxyfin_api::Session;
use oxyfin_seerr::{Account, SeerrClient, SeerrServer};
use slint::ComponentHandle;

use crate::AppWindow;
use crate::app::App;
use crate::state::SessionEnd;

/// Name of the integration in the configuration and the keyring.
const NAME: &str = "seerr";

/// The connection to the server; its account and server are unknown until they answered.
#[derive(Clone)]
struct Link {
    client: SeerrClient,
    server: Option<SeerrServer>,
    account: Option<Account>,
}

/// State of the integration for the current Jellyfin session.
#[derive(Default)]
pub(crate) struct SeerrController {
    /// The Jellyfin session and the name of its user.
    jellyfin: RefCell<Option<(Session, String)>>,
    /// Grows whenever the connection changes, so that an answer for an older one is dropped.
    epoch: Cell<u64>,
    link: RefCell<Option<Link>>,
    /// The server that waits for the password.
    waiting: RefCell<Option<SeerrClient>>,
}

impl SeerrController {
    pub(crate) fn bind(&self, app: &Weak<App>, window: &AppWindow) {
        let seerr = window.global::<crate::Seerr>();
        let this = app.clone();
        seerr.on_connect(move |address| {
            if let Some(app) = this.upgrade() {
                app.seerr.connect(&app, &address);
            }
        });
        let this = app.clone();
        seerr.on_sign_in(move |password| {
            if let Some(app) = this.upgrade() {
                app.seerr.sign_in(&app, &password);
            }
        });
        let this = app.clone();
        seerr.on_reconnect(move || {
            if let Some(app) = this.upgrade() {
                app.seerr.reconnect(&app);
            }
        });
        let this = app.clone();
        seerr.on_disconnect(move || {
            if let Some(app) = this.upgrade() {
                app.seerr.disconnect(&app);
            }
        });
    }

    /// A Jellyfin session started: the connection its account made comes back.
    pub(crate) fn session_started(&self, app: &Rc<App>, session: Session, user_name: String) {
        *self.jellyfin.borrow_mut() = Some((session, user_name));
        self.restore(app);
    }

    /// The Jellyfin session ended: nothing of the connection stays, and signing out of Jellyfin
    /// also signs out of Seerr.
    pub(crate) fn session_ended(&self, app: &App, end: SessionEnd) {
        self.jellyfin.borrow_mut().take();
        let link = self.clear(app);
        if let (Some(link), SessionEnd::SignOut) = (link, end) {
            app.spawn(async move { link.client.sign_out().await }, |_, ()| {});
        }
    }

    /// Marks the connection as changed and returns its number.
    fn next_epoch(&self) -> u64 {
        self.epoch.set(self.epoch.get() + 1);
        self.epoch.get()
    }
}
