//! The opt-in check for new Oxyfin releases: the question at startup, the daily check, its
//! announcement and the Settings switch.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use oxyfin_api::{Release, ReleaseFeed};
use oxyfin_core::{UpdateCheck, check_due, newer_release, worth_announcing};

use crate::app::App;
use crate::screens::settings::{self, VERSION};
use crate::state::Screen;
use crate::{Message, NoticeAction, NoticeData};

/// Opens the page of a release and tells whether it was accepted and dispatched.
type LinkOpener = dyn Fn(&str) -> bool;

/// A notice of the update check, shown when the banner is free.
enum Notice {
    Question,
    Announcement(Release),
}

/// State of the update check for one run of the application.
pub(crate) struct Updates {
    feed: RefCell<Option<Arc<ReleaseFeed>>>,
    started: Cell<bool>,
    checking: Cell<bool>,
    /// The notice waiting for the banner to be free.
    waiting: RefCell<Option<Notice>>,
    /// The release the banner announces.
    announced: RefCell<Option<Release>>,
    /// Time of a successful check whose announcement waits for the banner: saved once it
    /// shows, so a run that ends before checks again at the next launch.
    unrecorded: Cell<Option<u64>>,
    opener: RefCell<Rc<LinkOpener>>,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            feed: RefCell::default(),
            started: Cell::new(false),
            checking: Cell::new(false),
            waiting: RefCell::default(),
            announced: RefCell::default(),
            unrecorded: Cell::new(None),
            opener: RefCell::new(Rc::new(crate::links::open_release_page)),
        }
    }
}

impl Updates {
    /// Checks `feed` from the first screen on, when the user allows it.
    pub(crate) fn arm(&self, feed: ReleaseFeed) {
        *self.feed.borrow_mut() = Some(Arc::new(feed));
    }

    pub(crate) fn set_opener(&self, opener: Rc<LinkOpener>) {
        *self.opener.borrow_mut() = opener;
    }

    /// Asks the question or starts a due check, once the first screen shows.
    pub(crate) fn start(&self, app: &Rc<App>) {
        if self.started.get() || self.feed.borrow().is_none() || app.screen() == Screen::Starting {
            return;
        }
        self.started.set(true);
        match app.manager().update_check() {
            UpdateCheck::NotAsked => self.offer(app, Notice::Question),
            choice if check_due(choice, app.manager().last_update_check(), now()) => {
                self.check(app);
            }
            _ => {}
        }
    }

    /// Shows `notice` now if the banner is free and no video plays, or once it is.
    fn offer(&self, app: &App, notice: Notice) {
        if may_show(&app.screen(), app.banner_busy()) {
            self.show(app, notice);
        } else {
            *self.waiting.borrow_mut() = Some(notice);
        }
    }

    fn show(&self, app: &App, notice: Notice) {
        match notice {
            Notice::Question => app.show_notice_with(
                Message::UpdateCheckQuestion,
                "",
                NoticeAction::EnableUpdateCheck,
            ),
            Notice::Announcement(release) => {
                app.show_notice_with(
                    Message::UpdateAvailable,
                    &release.version,
                    NoticeAction::OpenUpdate,
                );
                *self.announced.borrow_mut() = Some(release);
                if let Some(at) = self.unrecorded.take() {
                    record(app, at);
                }
            }
        }
    }

    /// The banner was hidden or the player left: the notice waiting shows, if it may.
    pub(crate) fn banner_freed(&self, app: &App) {
        if !may_show(&app.screen(), app.banner_busy()) {
            return;
        }
        let waiting = self.waiting.borrow_mut().take();
        if let Some(notice) = waiting {
            self.show(app, notice);
        }
    }

    /// Another notice takes the place of `shown`: an update notice in it waits to come back.
    pub(crate) fn replaced(&self, shown: &NoticeData) {
        if !shown.visible || self.waiting.borrow().is_some() {
            return;
        }
        let notice = match shown.message {
            Message::UpdateCheckQuestion => Notice::Question,
            Message::UpdateAvailable => match self.announced.borrow_mut().take() {
                Some(release) => Notice::Announcement(release),
                None => return,
            },
            _ => return,
        };
        *self.waiting.borrow_mut() = Some(notice);
    }

    /// Yes to the question: checking is allowed from now on, starting now.
    pub(crate) fn accept(&self, app: &Rc<App>) {
        self.choose(app, true);
    }

    /// No to the question: checking is refused.
    pub(crate) fn decline(&self, app: &Rc<App>) {
        self.choose(app, false);
    }

    /// Saves whether checking is allowed, from the question or the Settings switch, and checks
    /// when allowed and due. The question no longer applies, and an announcement goes once
    /// checking is refused.
    pub(crate) fn choose(&self, app: &Rc<App>, on: bool) {
        let choice = if on {
            UpdateCheck::On
        } else {
            UpdateCheck::Off
        };
        if let Err(error) = app.manager().set_update_check(choice) {
            log::error!("cannot save the update check choice: {error}");
            app.notify(Message::StorageError);
        }
        let refused = !on;
        let drop_waiting = match &*self.waiting.borrow() {
            Some(Notice::Question) => true,
            Some(Notice::Announcement(_)) => refused,
            None => false,
        };
        if drop_waiting {
            self.waiting.borrow_mut().take();
        }
        app.withdraw_notice(Message::UpdateCheckQuestion);
        if refused {
            self.unrecorded.set(None);
            self.announced.borrow_mut().take();
            app.withdraw_notice(Message::UpdateAvailable);
        }
        let saved = app.manager().update_check();
        if let Some(window) = app.window() {
            window.set_settings_update_check(saved == UpdateCheck::On);
        }
        if check_due(saved, app.manager().last_update_check(), now()) {
            self.check(app);
        }
    }

    /// Download: opens the page of the release announced.
    pub(crate) fn download(&self) {
        let release = self.announced.borrow_mut().take();
        if let Some(release) = release {
            let opener = Rc::clone(&*self.opener.borrow());
            opener(&release.url);
        }
    }

    /// The announcement of `version` was closed: it is not announced again.
    pub(crate) fn dismiss(&self, app: &App, version: &str) {
        self.announced.borrow_mut().take();
        if let Err(error) = app.manager().set_dismissed_update(version) {
            log::warn!("cannot remember the closed announcement: {error}");
        }
    }

    fn check(&self, app: &Rc<App>) {
        let Some(feed) = self.feed.borrow().clone() else {
            return;
        };
        if self.checking.replace(true) {
            return;
        }
        app.spawn(
            async move { newer_release(&feed, VERSION).await },
            |app, result| app.updates.checked(app, result),
        );
    }

    fn checked(&self, app: &Rc<App>, result: oxyfin_core::Result<Option<Release>>) {
        self.checking.set(false);
        if app.manager().update_check() != UpdateCheck::On {
            log::info!("the update check was turned off before it answered");
            return;
        }
        let newer = match result {
            Ok(newer) => newer,
            Err(error) => {
                log::warn!("cannot check for updates: {error}");
                return;
            }
        };
        if let Some(window) = app.window() {
            settings::show_update_answer(&window, newer.as_ref());
        }
        log::info!(
            "update check: {}",
            newer
                .as_ref()
                .map_or("up to date", |release| release.version.as_str())
        );
        if let Some(release) = newer
            && worth_announcing(
                &release,
                VERSION,
                app.manager().dismissed_update().as_deref(),
            )
        {
            self.unrecorded.set(Some(now()));
            self.offer(app, Notice::Announcement(release));
        } else {
            record(app, now());
        }
    }
}

/// Whether an update notice may show now: never over another notice or over the player.
fn may_show(screen: &Screen, banner_busy: bool) -> bool {
    !banner_busy && *screen != Screen::Player
}

/// Saves `at` as the time of the last successful check.
fn record(app: &App, at: u64) {
    if let Err(error) = app.manager().set_last_update_check(at) {
        log::warn!("cannot record the update check: {error}");
    }
}

/// Unix seconds now.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_notices_wait_for_a_free_banner_away_from_the_player() {
        assert!(may_show(&Screen::Home, false));
        assert!(may_show(&Screen::Settings, false));
        assert!(!may_show(&Screen::Home, true));
        assert!(!may_show(&Screen::Player, false));
    }
}
