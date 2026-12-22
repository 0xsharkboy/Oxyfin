//! The Requests tab: the requests of the user, what Seerr suggests, and the search.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use oxyfin_core::Catalog;
use oxyfin_seerr::{
    Account, Feed, Listing, Quota, SeerrClient, SeerrError, Title, TitleId, TitleStatus, actions,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};

use super::images::{POSTER_SIZES, Source};
use super::settings::problem_of;
use crate::app::App;
use crate::images::PageLoads;
use crate::locale::interface_language;
use crate::rows;
use crate::screens::library::{POSTER_ARTWORK, open_detail, target_of};
use crate::state::{Msg, Screen};
use crate::{BadgeTone, CardData, Seerr, SeerrList, SeerrProblem, SeerrStatus, SeerrTexts};

/// Requests asked for at once.
const PAGE_SIZE: u32 = 20;

/// Shortest text that is searched for.
const MIN_CHARS: usize = 2;

/// Pause after the last keystroke before the search starts.
const TYPING_DELAY: Duration = Duration::from_millis(300);

/// How often the requests are read again while the tab shows.
const REFRESH_DELAY: Duration = Duration::from_secs(60);

/// Pages followed on their own when none of them holds a title.
const EMPTY_PAGES: u32 = 5;

/// One of the lists of titles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Key {
    /// The latest requests of the user.
    Mine,
    /// Every request of the user.
    All,
    Trending,
    Movies,
    Shows,
    Results,
    /// What the search of the library lacks.
    Missing,
}

/// Lists of the tab itself.
const ROWS: [Key; 4] = [Key::Mine, Key::Trending, Key::Movies, Key::Shows];

/// The titles of a list and their cards.
struct List {
    key: Key,
    /// Number of the last request; an older answer is dropped.
    load: Cell<u64>,
    in_flight: Cell<bool>,
    /// Last page read, 0 before the first one, and how many there are.
    page: Cell<u32>,
    pages: Cell<u32>,
    more_failed: Cell<bool>,
    titles: RefCell<Vec<Title>>,
    cards: Rc<VecModel<CardData>>,
    loads: PageLoads,
}

impl List {
    fn new(key: Key) -> Self {
        Self {
            key,
            load: Cell::default(),
            in_flight: Cell::default(),
            page: Cell::default(),
            pages: Cell::default(),
            more_failed: Cell::default(),
            titles: RefCell::default(),
            cards: Rc::default(),
            loads: PageLoads::default(),
        }
    }

    /// Changes what the interface knows about the list.
    fn publish(&self, app: &App, change: impl FnOnce(&mut SeerrList)) {
        let Some(window) = app.window() else { return };
        let seerr = window.global::<Seerr>();
        let mut list = match self.key {
            Key::Mine => seerr.get_my_requests(),
            Key::All => seerr.get_all_requests(),
            Key::Trending => seerr.get_trending(),
            Key::Movies => seerr.get_movies(),
            Key::Shows => seerr.get_shows(),
            Key::Results => seerr.get_results(),
            Key::Missing => seerr.get_missing(),
        };
        change(&mut list);
        match self.key {
            Key::Mine => seerr.set_my_requests(list),
            Key::All => seerr.set_all_requests(list),
            Key::Trending => seerr.set_trending(list),
            Key::Movies => seerr.set_movies(list),
            Key::Shows => seerr.set_shows(list),
            Key::Results => seerr.set_results(list),
            Key::Missing => seerr.set_missing(list),
        }
    }

    /// Forgets the titles and drops the answer on its way.
    fn reset(&self, app: &App) {
        self.load.set(self.load.get() + 1);
        self.in_flight.set(false);
        self.page.set(0);
        self.pages.set(0);
        self.more_failed.set(false);
        self.loads.abort();
        self.titles.borrow_mut().clear();
        self.cards.set_vec(Vec::new());
        self.publish(app, |list| *list = SeerrList::default());
    }

    /// Shows `titles` after those already there, or in their place.
    fn add(&self, app: &App, titles: Vec<Title>, replace: bool) -> usize {
        let Some(window) = app.window() else { return 0 };
        let texts = window.global::<SeerrTexts>();
        if replace {
            let previous: Vec<CardData> = self.cards.iter().collect();
            let cards = titles
                .iter()
                .map(|title| {
                    let mut card = title_card(title, &texts);
                    if let Some(old) = previous.iter().find(|old| old.id == card.id) {
                        card.image = old.image.clone();
                        card.has_image = old.has_image;
                    }
                    card
                })
                .collect();
            rows::update(&self.cards, cards);
            let added = titles.len();
            *self.titles.borrow_mut() = titles;
            return added;
        }
        // A list that changes between two pages repeats titles.
        let mut known: HashSet<TitleId> = self.titles.borrow().iter().map(|t| t.id).collect();
        let new: Vec<Title> = titles.into_iter().filter(|t| known.insert(t.id)).collect();
        for title in &new {
            self.cards.push(title_card(title, &texts));
        }
        let added = new.len();
        self.titles.borrow_mut().extend(new);
        added
    }

    /// Loads the posters still missing.
    fn load_posters(&self, app: &App) {
        let missing: Vec<(SharedString, String)> = self
            .titles
            .borrow()
            .iter()
            .zip(self.cards.iter())
            .filter(|(_, card)| !card.has_image)
            .filter_map(|(title, card)| Some((card.id, title.poster.clone()?)))
            .collect();
        let Some(source) = Source::of(app) else {
            return;
        };
        for (id, path) in missing {
            let key = format!("{id} {path}");
            let cards = Rc::clone(&self.cards);
            let load = || {
                source.load(app, &path, POSTER_ARTWORK.0, &POSTER_SIZES, move |image| {
                    if let Some(index) = cards.iter().position(|card| card.id == id)
                        && let Some(mut card) = cards.row_data(index)
                    {
                        card.image = image;
                        card.has_image = true;
                        cards.set_row_data(index, card);
                    }
                })
            };
            self.loads.once(key, load);
        }
    }

    /// Shows `status` on the title `id`.
    fn patch(&self, app: &App, id: TitleId, status: TitleStatus) {
        let Some(window) = app.window() else { return };
        let mut titles = self.titles.borrow_mut();
        let Some(index) = titles.iter().position(|title| title.id == id) else {
            return;
        };
        titles[index].status = status;
        if let Some(mut card) = self.cards.row_data(index) {
            let new = title_card(&titles[index], &window.global::<SeerrTexts>());
            card.badge = new.badge;
            card.badge_tone = new.badge_tone;
            self.cards.set_row_data(index, card);
        }
    }
}

/// The status as the interface names it.
pub(super) fn shown_status(status: TitleStatus) -> SeerrStatus {
    match status {
        TitleStatus::None => SeerrStatus::None,
        TitleStatus::Pending => SeerrStatus::Pending,
        TitleStatus::Processing => SeerrStatus::Processing,
        TitleStatus::Partial => SeerrStatus::Partial,
        TitleStatus::Available => SeerrStatus::Available,
        TitleStatus::Declined => SeerrStatus::Declined,
        TitleStatus::Failed => SeerrStatus::Failed,
        TitleStatus::Blocklisted => SeerrStatus::Blocklisted,
        TitleStatus::Deleted => SeerrStatus::Deleted,
        TitleStatus::Unknown => SeerrStatus::Unknown,
    }
}

/// Color of the badge of a status.
pub(super) fn tone(status: TitleStatus) -> BadgeTone {
    match status {
        TitleStatus::Pending => BadgeTone::Waiting,
        TitleStatus::Processing => BadgeTone::Active,
        TitleStatus::Partial => BadgeTone::Partial,
        TitleStatus::Available => BadgeTone::Good,
        TitleStatus::Declined | TitleStatus::Failed => BadgeTone::Bad,
        TitleStatus::None
        | TitleStatus::Blocklisted
        | TitleStatus::Deleted
        | TitleStatus::Unknown => BadgeTone::Neutral,
    }
}

fn title_card(title: &Title, texts: &SeerrTexts<'_>) -> CardData {
    CardData {
        id: title.id.to_string().into(),
        title: if title.name.is_empty() {
            texts.invoke_unnamed()
        } else {
            title.name.as_str().into()
        },
        subtitle: title.year.as_str().into(),
        badge: texts.invoke_status(shown_status(title.status)),
        badge_tone: tone(title.status),
        no_menu: true,
        plain: true,
        ..CardData::default()
    }
}

/// The text to search for, or nothing when it is too short.
fn searchable(text: &str) -> Option<String> {
    let text = text.trim();
    (text.chars().count() >= MIN_CHARS).then(|| text.to_owned())
}

/// Reads `take` requests or one page of a list, from page `page`.
async fn fetch(
    key: Key,
    client: SeerrClient,
    account: Account,
    text: String,
    page: u32,
    take: u32,
) -> Result<Listing, SeerrError> {
    let language = interface_language();
    match key {
        Key::Mine | Key::All => {
            let skip = page.saturating_sub(1) * PAGE_SIZE;
            client.my_requests(&account, skip, take, &language).await
        }
        Key::Trending => client.feed(Feed::Trending, &language).await,
        Key::Movies => client.feed(Feed::Movies, &language).await,
        Key::Shows => client.feed(Feed::Shows, &language).await,
        Key::Results | Key::Missing => client.search(&text, page, &language).await,
    }
}

/// The page of the item `id` of the library, if it has one.
pub(super) async fn library_screen(
    catalog: &Catalog,
    id: &str,
) -> oxyfin_core::Result<Option<Screen>> {
    let summary = catalog.item_brief(&id.into()).await?.summary;
    Ok(target_of(
        std::slice::from_ref(&summary),
        summary.id.as_str(),
    ))
}

/// State of the tab, kept while it is in the stack.
pub(super) struct Tab {
    /// Whether the tab is in the stack.
    active: Cell<bool>,
    /// Whether the page of every request is in the stack.
    listed: Cell<bool>,
    lists: [List; 7],
    /// The text the results belong to.
    query: RefCell<String>,
    /// The text searched for in the library.
    library_query: RefCell<String>,
    /// Number of the last title opened; a newer click replaces an older one.
    opening: Cell<u64>,
    typing: Timer,
    refreshing: Timer,
}

impl Default for Tab {
    fn default() -> Self {
        Self {
            active: Cell::default(),
            listed: Cell::default(),
            lists: [
                Key::Mine,
                Key::All,
                Key::Trending,
                Key::Movies,
                Key::Shows,
                Key::Results,
                Key::Missing,
            ]
            .map(List::new),
            query: RefCell::default(),
            library_query: RefCell::default(),
            opening: Cell::default(),
            typing: Timer::default(),
            refreshing: Timer::default(),
        }
    }
}

impl Tab {
    fn list(&self, key: Key) -> &List {
        match key {
            Key::Mine => &self.lists[0],
            Key::All => &self.lists[1],
            Key::Trending => &self.lists[2],
            Key::Movies => &self.lists[3],
            Key::Shows => &self.lists[4],
            Key::Results => &self.lists[5],
            Key::Missing => &self.lists[6],
        }
    }

    /// A screen was shown: the tab loads the first time, then keeps the requests up to date.
    pub(super) fn shown(&self, app: &Rc<App>, screen: &Screen) {
        self.opening.set(self.opening.get() + 1);
        match screen {
            Screen::Requests => {
                let weak = Rc::downgrade(app);
                self.refreshing
                    .start(TimerMode::Repeated, REFRESH_DELAY, move || {
                        if let Some(app) = weak.upgrade() {
                            app.seerr.tab.request(&app, Key::Mine, 1, PAGE_SIZE);
                        }
                    });
                if !self.active.replace(true) {
                    self.expect(app);
                    app.seerr.check(app);
                }
            }
            Screen::RequestList => {
                self.listed.set(true);
                self.refreshing.stop();
                if self.list(Key::All).page.get() == 0 {
                    self.request(app, Key::All, 1, PAGE_SIZE);
                }
            }
            _ => self.refreshing.stop(),
        }
    }

    /// Shows the rows as loading until the account is known.
    fn expect(&self, app: &App) {
        if app.seerr.client().is_none() {
            return;
        }
        for key in ROWS {
            self.list(key).publish(app, |list| {
                list.loading = true;
                list.error = SeerrProblem::None;
            });
        }
    }

    /// The account is known: what the tab shows can be read.
    pub(super) fn ready(&self, app: &Rc<App>) {
        if !self.active.get() {
            return;
        }
        for key in ROWS {
            self.request(app, key, 1, PAGE_SIZE);
        }
        for key in self.grids() {
            if self.list(key).page.get() == 0 {
                self.request(app, key, 1, PAGE_SIZE);
            }
        }
        self.read_quota(app);
    }

    /// The grids that show beside or over the rows.
    fn grids(&self) -> impl Iterator<Item = Key> + use<> {
        let results = self.is_searching().then_some(Key::Results);
        let all = self.listed.get().then_some(Key::All);
        results.into_iter().chain(all)
    }

    fn is_searching(&self) -> bool {
        !self.query.borrow().is_empty()
    }

    /// The server gave no account, because of `problem`.
    pub(super) fn unavailable(&self, app: &App, problem: SeerrProblem) {
        for key in ROWS.into_iter().chain(self.grids()) {
            self.list(key).publish(app, |list| {
                list.loading = false;
                list.error = problem;
            });
        }
    }

    fn read_quota(&self, app: &Rc<App>) {
        let Some((client, account)) = app.seerr.signed_in() else {
            return;
        };
        let epoch = app.seerr.epoch.get();
        app.spawn(
            async move { client.quota(&account).await },
            move |app, quota| match quota {
                Ok(quota) if app.seerr.epoch.get() == epoch => {
                    show_quota(app, quota);
                }
                Ok(_) => {}
                Err(error) => log::warn!("cannot read the Seerr quota: {error}"),
            },
        );
    }

    /// Something changed on Seerr, or the window comes back to `screen`: it is read again.
    pub(super) fn refresh(&self, app: &Rc<App>, screen: &Screen) {
        match screen {
            Screen::Requests => {
                self.request(app, Key::Mine, 1, PAGE_SIZE);
                self.read_quota(app);
            }
            Screen::RequestList => {
                let pages = self.list(Key::All).page.get().max(1);
                self.request(app, Key::All, 1, pages * PAGE_SIZE);
            }
            _ => {}
        }
    }

    /// Shows `status` on the title `id` wherever it is listed.
    pub(super) fn patch(&self, app: &App, id: TitleId, status: TitleStatus) {
        for list in &self.lists {
            list.patch(app, id, status);
        }
    }

    /// The user requested, cancelled or deleted something: their requests are read again.
    pub(super) fn changed(&self, app: &Rc<App>) {
        if self.active.get() {
            self.refresh(app, &Screen::Requests);
        }
        if self.list(Key::All).page.get() > 0 {
            self.refresh(app, &Screen::RequestList);
        }
    }

    /// A screen left the stack.
    pub(super) fn discard(&self, app: &App, screen: &Screen) {
        match screen {
            Screen::Requests => {
                self.active.set(false);
                self.refreshing.stop();
                self.reset(app);
            }
            Screen::RequestList => {
                self.listed.set(false);
                self.list(Key::All).reset(app);
                if let Some(window) = app.window() {
                    window.global::<Seerr>().set_list_viewport_y(0.0);
                }
            }
            _ => {}
        }
    }

    /// Forgets everything read, also what is on its way.
    pub(super) fn reset(&self, app: &App) {
        self.typing.stop();
        self.opening.set(self.opening.get() + 1);
        self.query.borrow_mut().clear();
        show_quota(app, Quota::default());
        for list in &self.lists {
            list.reset(app);
        }
        if let Some(window) = app.window() {
            let seerr = window.global::<Seerr>();
            seerr.set_search_text(SharedString::default());
            seerr.set_query(SharedString::default());
            seerr.set_tab_viewport_y(0.0);
            seerr.set_results_viewport_y(0.0);
            seerr.set_list_viewport_y(0.0);
        }
    }

    /// The language changed: what was read in the old one goes.
    pub(super) fn forget(&self, app: &Rc<App>) {
        self.reset(app);
        if self.active.get() {
            self.ready(app);
        }
    }

    /// The text of the search field changed.
    pub(super) fn edited(&self, app: &Rc<App>, text: &str) {
        self.typing.stop();
        let Some(text) = searchable(text) else {
            self.query.borrow_mut().clear();
            self.list(Key::Results).reset(app);
            if let Some(window) = app.window() {
                window.global::<Seerr>().set_query(SharedString::default());
            }
            return;
        };
        let weak = Rc::downgrade(app);
        self.typing
            .start(TimerMode::SingleShot, TYPING_DELAY, move || {
                if let Some(app) = weak.upgrade() {
                    app.seerr.tab.search(&app, &text);
                }
            });
    }

    fn search(&self, app: &Rc<App>, text: &str) {
        let results = self.list(Key::Results);
        if *self.query.borrow() == text && (results.page.get() > 0 || results.in_flight.get()) {
            return;
        }
        *self.query.borrow_mut() = text.to_owned();
        results.reset(app);
        if let Some(window) = app.window() {
            let seerr = window.global::<Seerr>();
            seerr.set_results_viewport_y(0.0);
            seerr.set_query(text.into());
        }
        self.request(app, Key::Results, 1, PAGE_SIZE);
    }

    /// The library is searched for `text`: Seerr is asked for what it lacks.
    pub(super) fn searched(&self, app: &Rc<App>, text: &str) {
        self.list(Key::Missing).reset(app);
        *self.library_query.borrow_mut() = text.to_owned();
        self.request(app, Key::Missing, 1, PAGE_SIZE);
    }

    /// Nothing is searched for in the library any more.
    pub(super) fn search_cleared(&self, app: &App) {
        self.list(Key::Missing).reset(app);
    }

    /// The grid on screen, if any.
    fn grid(&self, app: &App) -> Option<&List> {
        match app.screen() {
            Screen::RequestList => Some(self.list(Key::All)),
            Screen::Requests if self.is_searching() => Some(self.list(Key::Results)),
            _ => None,
        }
    }

    /// The end of the grid on screen is near.
    pub(super) fn near_end(&self, app: &Rc<App>) {
        let Some(list) = self.grid(app) else { return };
        let page = list.page.get();
        if page > 0 && page < list.pages.get() && !list.in_flight.get() && !list.more_failed.get() {
            self.request(app, list.key, page + 1, PAGE_SIZE);
        }
    }

    /// Asks again for what failed on the screen shown.
    pub(super) fn retry(&self, app: &Rc<App>) {
        match self.grid(app) {
            Some(list) => self.request(app, list.key, list.page.get() + 1, PAGE_SIZE),
            None => {
                self.expect(app);
                app.seerr.check(app);
            }
        }
    }

    /// Asks for `page` of the list `key`; the first one replaces what it shows.
    fn request(&self, app: &Rc<App>, key: Key, page: u32, take: u32) {
        let list = self.list(key);
        let Some((client, account)) = app.seerr.signed_in() else {
            // The answer about the account comes back to `ready` or `unavailable`.
            if key != Key::Missing && app.seerr.client().is_some() {
                list.publish(app, |shown| {
                    shown.loading = list.cards.row_count() == 0;
                    shown.error = SeerrProblem::None;
                });
                app.seerr.check(app);
            }
            return;
        };
        list.load.set(list.load.get() + 1);
        list.in_flight.set(true);
        list.more_failed.set(false);
        let load = list.load.get();
        let cards = ModelRc::from(Rc::clone(&list.cards));
        list.publish(app, |shown| {
            shown.cards = cards;
            // Reading an empty list again shows nothing until it has a title.
            shown.loading = list.page.get() == 0 && list.cards.row_count() == 0;
            shown.loading_more = page > 1;
            shown.more_failed = false;
            shown.error = SeerrProblem::None;
        });
        let text = match key {
            Key::Missing => &self.library_query,
            _ => &self.query,
        };
        let text = text.borrow().clone();
        app.spawn(
            fetch(key, client, account, text, page, take),
            move |app, result| app.seerr.tab.answered(app, key, load, page, take, result),
        );
    }

    fn answered(
        &self,
        app: &Rc<App>,
        key: Key,
        load: u64,
        page: u32,
        take: u32,
        result: Result<Listing, SeerrError>,
    ) {
        let list = self.list(key);
        if list.load.get() != load {
            return;
        }
        list.in_flight.set(false);
        let mut listing = match result {
            Ok(listing) => listing,
            // The search of the library goes on without Seerr.
            Err(error) if key == Key::Missing => {
                return log::warn!("cannot search Seerr: {error}");
            }
            Err(SeerrError::Expired) => return app.seerr.expired(app),
            Err(error) => {
                log::warn!("cannot read a Seerr list ({key:?}): {error}");
                list.more_failed.set(page > 1);
                return list.publish(app, |shown| {
                    shown.loading = false;
                    shown.loading_more = false;
                    shown.more_failed = page > 1;
                    if page == 1 {
                        shown.error = problem_of(&error);
                    }
                });
            }
        };
        // Several pages of requests may have been read again at once.
        let read = page + take / PAGE_SIZE - 1;
        list.page.set(read);
        list.pages.set(match key {
            Key::Mine | Key::All => listing.total.div_ceil(PAGE_SIZE),
            _ => listing.pages,
        });
        if key == Key::Missing {
            listing.titles.retain(|title| {
                !matches!(title.status, TitleStatus::Available | TitleStatus::Partial)
            });
        }
        let added = list.add(app, listing.titles, page == 1);
        list.publish(app, |shown| {
            shown.loading = false;
            shown.loading_more = false;
        });
        list.load_posters(app);
        // Nothing grew, so the grid will not ask for the rest.
        let grid = matches!(key, Key::All | Key::Results);
        if grid && added == 0 && read < list.pages.get() && read < EMPTY_PAGES {
            self.request(app, key, read + 1, PAGE_SIZE);
        }
    }

    /// The title `id` was clicked: one of the library opens its usual page, any other its own.
    pub(super) fn open(&self, app: &Rc<App>, id: &str) {
        let Ok(id) = id.parse::<TitleId>() else {
            return;
        };
        let title = self
            .lists
            .iter()
            .find_map(|list| list.titles.borrow().iter().find(|t| t.id == id).cloned());
        let page = Screen::RequestTitle(id.to_string());
        let library = title
            .filter(|title| title.status == TitleStatus::Available)
            .and_then(|title| title.jellyfin_id);
        let (Some(item), Some((generation, catalog, _)), Some(link)) =
            (library, app.services(), app.seerr.link())
        else {
            return open_detail(app, page);
        };
        self.opening.set(self.opening.get() + 1);
        let opening = self.opening.get();
        app.spawn(
            async move {
                // Only its own page can delete a title: whoever may do it goes there.
                if let (Some(account), Some(server)) = (&link.account, &link.server)
                    && account.manages_requests()
                    && let Ok(details) = link.client.details(&id, &interface_language()).await
                    && actions(&details, account, server, &Quota::default())
                        .delete
                        .is_some()
                {
                    return Ok(None);
                }
                library_screen(&catalog, &item).await
            },
            move |app, screen| {
                if app.seerr.tab.opening.get() != opening {
                    return;
                }
                let target = match screen {
                    Ok(screen) => screen,
                    Err(oxyfin_core::CoreError::SessionExpired) => {
                        return app.dispatch(Msg::Expired(generation));
                    }
                    Err(error) => {
                        log::warn!("cannot open a title of the library: {error}");
                        None
                    }
                };
                open_detail(app, target.unwrap_or(page));
            },
        );
    }
}

pub(super) fn show_quota(app: &App, quota: Quota) {
    let Some(window) = app.window() else { return };
    let seerr = window.global::<Seerr>();
    let left = |left: Option<oxyfin_seerr::QuotaLeft>| {
        left.map_or(-1, |quota| i32::try_from(quota.left).unwrap_or(i32::MAX))
    };
    seerr.set_movies_left(left(quota.movies));
    seerr.set_seasons_left(left(quota.shows));
}
