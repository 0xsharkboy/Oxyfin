//! The Seerr integration: presents `oxyfin-seerr` to the `Seerr` global of the interface.

mod images;
mod settings;
mod tab;
mod title;

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use oxyfin_api::Session;
use oxyfin_seerr::{Account, SeerrClient, SeerrServer};
use slint::ComponentHandle;

use crate::AppWindow;
use crate::app::App;
use crate::state::{Msg, Screen, SessionEnd};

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
    tab: tab::Tab,
    title: title::TitlePage,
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
        let this = app.clone();
        seerr.on_search_edited(move |text| {
            if let Some(app) = this.upgrade() {
                app.seerr.tab.edited(&app, &text);
            }
        });
        let this = app.clone();
        seerr.on_open_title(move |id| {
            if let Some(app) = this.upgrade() {
                app.seerr.tab.open(&app, &id);
            }
        });
        let this = app.clone();
        seerr.on_see_all(move || {
            if let Some(app) = this.upgrade() {
                app.dispatch(Msg::OpenItem(Screen::RequestList));
            }
        });
        let this = app.clone();
        seerr.on_near_end(move || {
            if let Some(app) = this.upgrade() {
                app.seerr.tab.near_end(&app);
            }
        });
        let this = app.clone();
        seerr.on_retry(move || {
            if let Some(app) = this.upgrade() {
                app.seerr.tab.retry(&app);
            }
        });
        let this = app.clone();
        seerr.on_request(move || {
            if let Some(app) = this.upgrade() {
                app.seerr.title.request(&app);
            }
        });
        let this = app.clone();
        seerr.on_toggle_season(move |number| {
            if let Some(app) = this.upgrade() {
                app.seerr.title.toggle_season(&app, number);
            }
        });
        let this = app.clone();
        seerr.on_request_seasons(move || {
            if let Some(app) = this.upgrade() {
                app.seerr.title.request_seasons(&app);
            }
        });
        let this = app.clone();
        seerr.on_cancel_request(move || {
            if let Some(app) = this.upgrade() {
                app.seerr.title.cancel(&app);
            }
        });
        let this = app.clone();
        seerr.on_delete_media(move || {
            if let Some(app) = this.upgrade() {
                app.seerr.title.delete(&app);
            }
        });
        let this = app.clone();
        seerr.on_open_library(move || {
            if let Some(app) = this.upgrade() {
                app.seerr.title.open_library(&app);
            }
        });
        let this = app.clone();
        seerr.on_title_retry(move || {
            if let Some(app) = this.upgrade() {
                app.seerr.title.read(&app);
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
        self.title.end_session();
        let link = self.clear(app);
        if let (Some(link), SessionEnd::SignOut) = (link, end) {
            app.spawn(async move { link.client.sign_out().await }, |_, ()| {});
        }
    }

    /// `screen` was shown.
    pub(crate) fn shown(&self, app: &Rc<App>, screen: &Screen) {
        self.tab.shown(app, screen);
        self.title.shown(app, screen);
    }

    /// `screen` left the stack.
    pub(crate) fn discard(&self, app: &App, screen: &Screen) {
        self.tab.discard(app, screen);
        self.title.discard(app, screen);
    }

    /// `screen` holds stale data.
    pub(crate) fn refresh(&self, app: &Rc<App>, screen: &Screen) {
        self.tab.refresh(app, screen);
    }

    /// Drops what was read in the previous language.
    pub(crate) fn forget_pages(&self, app: &Rc<App>) {
        self.tab.forget(app);
        self.title.clear(app);
        self.title.ready(app);
    }

    /// The account and the server are known.
    fn ready(&self, app: &Rc<App>) {
        self.tab.ready(app);
        self.title.ready(app);
    }

    /// The server gave no account, because of `problem`.
    fn unavailable(&self, app: &App, problem: crate::SeerrProblem) {
        self.tab.unavailable(app, problem);
        self.title.unavailable(app, problem);
    }

    /// The library is searched for `text`.
    pub(crate) fn searched(&self, app: &Rc<App>, text: &str) {
        self.tab.searched(app, text);
    }

    /// The search of the library was emptied.
    pub(crate) fn search_cleared(&self, app: &App) {
        self.tab.search_cleared(app);
    }

    fn link(&self) -> Option<Link> {
        self.link.borrow().clone()
    }

    fn client(&self) -> Option<SeerrClient> {
        self.link().map(|link| link.client)
    }

    /// The client and the account, once it is known.
    fn signed_in(&self) -> Option<(SeerrClient, Account)> {
        let link = self.link()?;
        Some((link.client, link.account?))
    }

    /// Marks the connection as changed and returns its number.
    fn next_epoch(&self) -> u64 {
        self.epoch.set(self.epoch.get() + 1);
        self.epoch.get()
    }
}
