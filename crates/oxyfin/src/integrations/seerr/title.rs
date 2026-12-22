//! The page of a title on Seerr, and what the user may do with it.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::collections::HashSet;
use std::rc::Rc;

use oxyfin_seerr::{
    Actions, Credit, CreditJob, MediaKind, Quota, RequestOffer, Seasons, SeerrClient, SeerrError,
    TitleDetails, TitleId, TitleStatus, actions,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::Link;
use super::images::{BACKDROP_SIZES, PERSON_SIZES, POSTER_SIZES, Source};
use super::settings::problem_of;
use super::tab::{library_screen, show_quota, shown_status, tone};
use crate::app::App;
use crate::images::PageLoads;
use crate::locale::interface_language;
use crate::present::initials;
use crate::screens::library::open_detail;
use crate::state::{Msg, Screen};
use crate::{
    Message, NoticeAction, PersonCardData, PersonJob, Seerr, SeerrDialog, SeerrOffer, SeerrProblem,
    SeerrSeasonRow, SeerrTexts, SeerrTitleData,
};

/// People shown at most.
const PEOPLE: usize = 20;

/// Widths the images show at, in logical pixels.
const POSTER_WIDTH: f32 = 240.0;
const BACKDROP_WIDTH: f32 = 1280.0;
const PERSON_WIDTH: f32 = 112.0;

/// Something the user asks Seerr to do.
#[derive(Clone)]
enum Act {
    Movie,
    Show(Seasons),
    Cancel(u64),
    Delete(u64),
}

async fn act(client: SeerrClient, id: TitleId, act: Act) -> Result<(), SeerrError> {
    match act {
        Act::Movie => client.request_movie(id.tmdb).await,
        Act::Show(seasons) => client.request_show(id.tmdb, seasons).await,
        Act::Cancel(request) => client.cancel_request(request).await,
        Act::Delete(media) => client.delete_media(media).await,
    }
}

/// State of the page.
#[derive(Default)]
pub(super) struct TitlePage {
    id: Cell<Option<TitleId>>,
    /// Number of the last reading; an older answer is dropped.
    load: Cell<u64>,
    /// Whether an action, or the reading that follows it, is on its way.
    busy: Cell<bool>,
    details: RefCell<Option<TitleDetails>>,
    actions: Cell<Actions>,
    /// Whether something was done since the title was read, so that `actions` no longer hold.
    outdated: Cell<bool>,
    picked: RefCell<BTreeSet<u32>>,
    /// Titles with an action on its way, whatever page is on screen.
    acting: RefCell<HashSet<TitleId>>,
    /// Titles whose deletion Seerr confirmed, until it says so itself.
    deleted: RefCell<HashSet<TitleId>>,
    loads: PageLoads,
}

impl TitlePage {
    /// A screen was shown: another title is read, the same one stays as it was.
    pub(super) fn shown(&self, app: &Rc<App>, screen: &Screen) {
        let Screen::RequestTitle(id) = screen else {
            return;
        };
        let id = id.parse::<TitleId>().ok();
        if id == self.id.get() {
            return;
        }
        self.clear(app);
        self.id.set(id);
        self.read(app);
    }

    pub(super) fn discard(&self, app: &App, screen: &Screen) {
        if matches!(screen, Screen::RequestTitle(_)) {
            self.clear(app);
            self.id.set(None);
        }
    }

    /// Forgets the title read, not which one it is: another connection reads it again.
    pub(super) fn clear(&self, app: &App) {
        self.load.set(self.load.get() + 1);
        self.busy.set(false);
        self.details.borrow_mut().take();
        self.actions.set(Actions::default());
        self.outdated.set(false);
        self.picked.borrow_mut().clear();
        self.loads.abort();
        let Some(window) = app.window() else { return };
        let seerr = window.global::<Seerr>();
        seerr.set_title_loaded(false);
        seerr.set_title_busy(false);
        seerr.set_title_error(SeerrProblem::None);
        seerr.set_title_notice(SeerrProblem::None);
        seerr.set_title(SeerrTitleData::default());
        seerr.set_people(ModelRc::default());
        seerr.set_poster(slint::Image::default());
        seerr.set_backdrop(slint::Image::default());
        seerr.set_title_viewport_y(0.0);
        seerr.set_dialog(SeerrDialog::None);
        self.show_actions(app);
    }

    /// The connection is gone: another one may lead to another server.
    pub(super) fn disconnected(&self) {
        self.deleted.borrow_mut().clear();
    }

    /// The account is known: a title that waited for it is read.
    pub(super) fn ready(&self, app: &Rc<App>) {
        if self.id.get().is_none() || self.details.borrow().is_some() {
            return;
        }
        if app.seerr.link().is_some_and(|link| link.server.is_some()) {
            self.read(app);
        } else {
            // Without the settings of the server, nothing says what can be requested.
            self.unavailable(app, SeerrProblem::Server);
        }
    }

    /// The server gave no account, because of `problem`.
    pub(super) fn unavailable(&self, app: &App, problem: SeerrProblem) {
        if self.id.get().is_some()
            && self.details.borrow().is_none()
            && let Some(window) = app.window()
        {
            window.global::<Seerr>().set_title_error(problem);
        }
    }

    /// Reads the title and the quota.
    pub(super) fn read(&self, app: &Rc<App>) {
        let Some(id) = self.id.get() else { return };
        if let Some(window) = app.window() {
            window.global::<Seerr>().set_title_error(SeerrProblem::None);
        }
        // The page was left and opened again during an action.
        if self.acting.borrow().contains(&id) {
            self.set_busy(app, true);
        }
        let Some(Link {
            client,
            server: Some(_),
            account: Some(account),
        }) = app.seerr.link()
        else {
            // Its answer comes back to `ready` or `unavailable`.
            return app.seerr.check(app);
        };
        self.load.set(self.load.get() + 1);
        let load = self.load.get();
        app.spawn(
            async move {
                let language = interface_language();
                tokio::join!(client.details(&id, &language), client.quota(&account))
            },
            move |app, (details, quota)| {
                let page = &app.seerr.title;
                if page.load.get() != load {
                    return;
                }
                let acting = page.acting.borrow().contains(&id);
                page.set_busy(app, acting);
                match details {
                    Ok(details) => {
                        // Without its quota, Seerr itself refuses what goes over it.
                        let quota = quota.unwrap_or_else(|error| {
                            log::warn!("cannot read the Seerr quota: {error}");
                            Quota::default()
                        });
                        page.show(app, details, quota);
                    }
                    Err(SeerrError::Expired) => app.seerr.expired(app),
                    Err(error) => {
                        log::warn!("cannot read a title on Seerr: {error}");
                        if page.outdated.get() {
                            page.actions.set(Actions::default());
                            page.show_actions(app);
                        }
                        if let Some(window) = app.window() {
                            let seerr = window.global::<Seerr>();
                            if page.details.borrow().is_some() {
                                seerr.set_title_notice(problem_of(&error));
                            } else {
                                seerr.set_title_error(problem_of(&error));
                            }
                        }
                    }
                }
            },
        );
    }

    fn set_busy(&self, app: &App, busy: bool) {
        self.busy.set(busy);
        if let Some(window) = app.window() {
            window.global::<Seerr>().set_title_busy(busy);
        }
    }

    fn show(&self, app: &Rc<App>, details: TitleDetails, quota: Quota) {
        let (Some(link), Some(window)) = (app.seerr.link(), app.window()) else {
            return;
        };
        let (Some(account), Some(server)) = (&link.account, &link.server) else {
            return;
        };
        let seerr = window.global::<Seerr>();
        let id = details.title.id;
        let mut details = details;
        let gone = {
            use TitleStatus::{Available, Partial, Processing};
            let mut deleted = self.deleted.borrow_mut();
            if !matches!(details.title.status, Available | Partial | Processing) {
                deleted.remove(&id);
            }
            deleted.contains(&id)
        };
        if gone {
            details.title.status = TitleStatus::Deleted;
        }
        let allowed = actions(&details, account, server, &quota);
        let allowed = if gone { Actions::default() } else { allowed };
        self.actions.set(allowed);
        self.outdated.set(false);
        show_quota(app, quota);
        let texts = window.global::<SeerrTexts>();
        let status = shown_status(details.title.status);
        let seasons = details.listed_seasons(server).count();
        let genres: Vec<SharedString> = details.genres.iter().map(SharedString::from).collect();
        seerr.set_title(SeerrTitleData {
            title: details.title.name.as_str().into(),
            year: details.title.year.as_str().into(),
            minutes: i32::try_from(details.minutes).unwrap_or(0),
            season_count: i32::try_from(seasons).unwrap_or(0),
            rating: details.rating.as_str().into(),
            official_rating: details.certification.as_str().into(),
            genres: ModelRc::new(VecModel::from(genres)),
            overview: details.overview.as_str().into(),
            show: id.kind == MediaKind::Show,
            approved: details.title.status != TitleStatus::Pending,
            status,
            status_text: texts.invoke_status(status),
            tone: tone(details.title.status),
        });
        seerr.set_seasons(ModelRc::new(VecModel::from(
            details
                .listed_seasons(server)
                .map(|season| SeerrSeasonRow {
                    number: i32::try_from(season.number).unwrap_or(0),
                    name: season.name.as_str().into(),
                    episodes: i32::try_from(season.episodes).unwrap_or(0),
                    taken: !season.is_free(),
                    status_text: texts.invoke_status(shown_status(season.status)),
                    tone: tone(season.status),
                    picked: false,
                })
                .collect::<Vec<_>>(),
        )));
        self.unpick(app);
        app.seerr.tab.patch(app, id, details.title.status);
        let first = self.details.replace(Some(details)).is_none();
        self.show_actions(app);
        if first {
            self.show_pictures(app);
        }
        seerr.set_title_loaded(true);
    }

    fn show_actions(&self, app: &App) {
        let Some(window) = app.window() else { return };
        let seerr = window.global::<Seerr>();
        let actions = self.actions.get();
        seerr.set_offer(match actions.request {
            RequestOffer::Hidden => SeerrOffer::None,
            RequestOffer::Movie | RequestOffer::AllSeasons => SeerrOffer::Whole,
            RequestOffer::PickSeasons => SeerrOffer::Seasons,
            RequestOffer::QuotaReached => SeerrOffer::QuotaReached,
        });
        seerr.set_can_open(actions.open_library);
        seerr.set_can_cancel(actions.cancel.is_some());
        seerr.set_can_delete(actions.delete.is_some());
        let seasons = actions.cancel.map(|id| self.seasons_of(id));
        let seasons = seasons.unwrap_or_default();
        seerr.set_cancel_season_count(i32::try_from(seasons.len()).unwrap_or(i32::MAX));
        let seasons: Vec<String> = seasons.iter().map(u32::to_string).collect();
        seerr.set_cancel_seasons(seasons.join(", ").into());
    }

    /// Seasons the request `id` asks for, in order.
    fn seasons_of(&self, id: u64) -> Vec<u32> {
        let details = self.details.borrow();
        let media = details.as_ref().and_then(|details| details.media.as_ref());
        let request = media.and_then(|media| media.requests.iter().find(|r| r.id == id));
        let mut seasons = request.map_or_else(Vec::new, |request| request.seasons.clone());
        seasons.sort_unstable();
        seasons
    }

    /// Shows the people, then loads every image of the page.
    fn show_pictures(&self, app: &App) {
        let (Some(window), Some(source)) = (app.window(), Source::of(app)) else {
            return;
        };
        let details = self.details.borrow();
        let Some(details) = details.as_ref() else {
            return;
        };
        let load = |path: &str, width, sizes, apply: Box<dyn FnOnce(slint::Image)>| {
            self.loads
                .track(source.load(app, path, width, sizes, apply));
        };
        if let Some(path) = &details.title.poster {
            let weak = window.as_weak();
            let apply = move |image| {
                if let Some(window) = weak.upgrade() {
                    window.global::<Seerr>().set_poster(image);
                }
            };
            load(path, POSTER_WIDTH, &POSTER_SIZES[..], Box::new(apply));
        }
        if let Some(path) = &details.backdrop {
            let weak = window.as_weak();
            let apply = move |image| {
                if let Some(window) = weak.upgrade() {
                    window.global::<Seerr>().set_backdrop(image);
                }
            };
            load(path, BACKDROP_WIDTH, &BACKDROP_SIZES[..], Box::new(apply));
        }
        let people: Vec<&Credit> = details.people.iter().take(PEOPLE).collect();
        let cards: Vec<PersonCardData> = people.iter().map(|person| person_card(person)).collect();
        let cards = Rc::new(VecModel::from(cards));
        for (index, person) in people.iter().enumerate() {
            let Some(path) = &person.photo else { continue };
            let cards = Rc::clone(&cards);
            let apply = move |image| {
                if let Some(mut card) = cards.row_data(index) {
                    card.image = image;
                    card.has_image = true;
                    cards.set_row_data(index, card);
                }
            };
            load(path, PERSON_WIDTH, &PERSON_SIZES[..], Box::new(apply));
        }
        window.global::<Seerr>().set_people(ModelRc::from(cards));
    }

    /// The Request button: a show opens the choice of its seasons first.
    pub(super) fn request(&self, app: &Rc<App>) {
        match self.actions.get().request {
            RequestOffer::Movie => self.run(app, Act::Movie),
            RequestOffer::AllSeasons => self.run(app, Act::Show(Seasons::All)),
            RequestOffer::PickSeasons if !self.busy.get() => {
                self.unpick(app);
                if let Some(window) = app.window() {
                    window.global::<Seerr>().set_dialog(SeerrDialog::Seasons);
                }
            }
            _ => {}
        }
    }

    fn unpick(&self, app: &App) {
        self.picked.borrow_mut().clear();
        self.show_picked(app);
    }

    /// The line of season `number` was clicked.
    pub(super) fn toggle_season(&self, app: &App, number: i32) {
        let Ok(number) = u32::try_from(number) else {
            return;
        };
        let free = self.details.borrow().as_ref().is_some_and(|details| {
            let mut seasons = details.seasons.iter();
            seasons.any(|season| season.number == number && season.is_free())
        });
        if !free {
            return;
        }
        {
            let mut picked = self.picked.borrow_mut();
            if !picked.remove(&number) {
                picked.insert(number);
            }
        }
        self.show_picked(app);
    }

    fn show_picked(&self, app: &App) {
        let Some(window) = app.window() else { return };
        let seerr = window.global::<Seerr>();
        let picked = self.picked.borrow();
        seerr.set_picked(i32::try_from(picked.len()).unwrap_or(i32::MAX));
        let rows = seerr.get_seasons();
        for index in 0..rows.row_count() {
            if let Some(mut row) = rows.row_data(index) {
                let now = u32::try_from(row.number).is_ok_and(|number| picked.contains(&number));
                if row.picked != now {
                    row.picked = now;
                    rows.set_row_data(index, row);
                }
            }
        }
    }

    /// Requests the seasons picked.
    pub(super) fn request_seasons(&self, app: &Rc<App>) {
        let picked: Vec<u32> = self.picked.borrow().iter().copied().collect();
        if !picked.is_empty() && self.actions.get().request == RequestOffer::PickSeasons {
            self.run(app, Act::Show(Seasons::Only(picked)));
        }
    }

    /// Cancels the request of the user, who confirmed.
    pub(super) fn cancel(&self, app: &Rc<App>) {
        if let Some(request) = self.actions.get().cancel {
            self.run(app, Act::Cancel(request));
        }
    }

    /// Deletes the media, which the user confirmed.
    pub(super) fn delete(&self, app: &Rc<App>) {
        if let Some(media) = self.actions.get().delete {
            self.run(app, Act::Delete(media));
        }
    }

    /// Does `asked` unless something else is on its way, then reads the title again.
    fn run(&self, app: &Rc<App>, asked: Act) {
        let (Some(id), Some((client, _)), Some(window)) =
            (self.id.get(), app.seerr.signed_in(), app.window())
        else {
            return;
        };
        if self.busy.get() || !self.acting.borrow_mut().insert(id) {
            return;
        }
        self.set_busy(app, true);
        let seerr = window.global::<Seerr>();
        seerr.set_dialog(SeerrDialog::None);
        seerr.set_title_notice(SeerrProblem::None);
        // A reading on its way would show the title as it was.
        self.load.set(self.load.get() + 1);
        let name = seerr.get_title().title;
        let epoch = app.seerr.epoch.get();
        app.spawn(act(client, id, asked.clone()), move |app, result| {
            let page = &app.seerr.title;
            page.acting.borrow_mut().remove(&id);
            let here = page.id.get() == Some(id);
            if app.seerr.epoch.get() != epoch {
                if here {
                    page.set_busy(app, false);
                }
                return;
            }
            if result.is_ok() && matches!(asked, Act::Delete(_)) {
                page.deleted.borrow_mut().insert(id);
            }
            // The tab may show the title, whatever page is on screen by now.
            app.seerr.tab.changed(app);
            match result {
                Ok(()) if here => {
                    page.outdated.set(true);
                    if matches!(asked, Act::Delete(_)) {
                        page.show_deleted(app, id);
                    }
                }
                Ok(()) => {}
                Err(SeerrError::Expired) => return app.seerr.expired(app),
                Err(error) => {
                    log::warn!("Seerr refused an action: {error}");
                    let Some(window) = app.window() else { return };
                    let problem = problem_of(&error);
                    if !here {
                        let text = window.global::<SeerrTexts>().invoke_problem(problem);
                        let text = format!("{name}: {text}");
                        return app.show_notice_with(
                            Message::IntegrationFailed,
                            &text,
                            NoticeAction::None,
                        );
                    }
                    window.global::<Seerr>().set_title_notice(problem);
                    if error == SeerrError::Unconfirmed {
                        return page.set_busy(app, false);
                    }
                }
            }
            if here {
                page.read(app);
            }
        });
    }

    /// Shows the title as deleted, before Seerr is read again.
    fn show_deleted(&self, app: &App, id: TitleId) {
        let status = TitleStatus::Deleted;
        self.actions.set(Actions::default());
        self.show_actions(app);
        app.seerr.tab.patch(app, id, status);
        if let Some(window) = app.window() {
            let seerr = window.global::<Seerr>();
            let texts = window.global::<SeerrTexts>();
            let mut title = seerr.get_title();
            title.status = shown_status(status);
            title.status_text = texts.invoke_status(title.status);
            title.tone = tone(status);
            seerr.set_title(title);
        }
    }

    /// Opens the item of the library this title is.
    pub(super) fn open_library(&self, app: &Rc<App>) {
        let item = self
            .details
            .borrow()
            .as_ref()
            .and_then(|details| details.title.jellyfin_id.clone());
        let (Some(item), Some((generation, catalog, _))) = (item, app.services()) else {
            return;
        };
        let load = self.load.get();
        app.spawn(
            async move { library_screen(&catalog, &item).await },
            move |app, screen| {
                let here = matches!(app.screen(), Screen::RequestTitle(_));
                if app.seerr.title.load.get() != load || !here {
                    return;
                }
                match screen {
                    Ok(Some(screen)) => open_detail(app, screen),
                    Err(oxyfin_core::CoreError::SessionExpired) => {
                        app.dispatch(Msg::Expired(generation));
                    }
                    other => {
                        log::warn!("cannot open a title of the library: {:?}", other.err());
                        if let Some(window) = app.window() {
                            let seerr = window.global::<Seerr>();
                            seerr.set_title_notice(SeerrProblem::NotInLibrary);
                        }
                    }
                }
            },
        );
    }
}

fn person_card(person: &Credit) -> PersonCardData {
    PersonCardData {
        // The page of a person lists the library: the card opens nothing.
        id: SharedString::default(),
        name: person.name.as_str().into(),
        initials: initials(&person.name).into(),
        role: person.role.as_str().into(),
        job: match person.job {
            CreditJob::Actor => PersonJob::Actor,
            CreditJob::Director => PersonJob::Director,
            CreditJob::Writer => PersonJob::Writer,
            CreditJob::Composer => PersonJob::Composer,
            CreditJob::Producer => PersonJob::Producer,
        },
        also: PersonJob::Other,
        ..PersonCardData::default()
    }
}
