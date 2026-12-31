//! Movie page: details, playback buttons and the watched and favorite toggles.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use oxyfin_api::ItemId;
use oxyfin_core::{CollectionLink, CoreError, MovieDetails, PlayMode, UserState};
use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel};

use crate::app::App;
use crate::back_cache::Parked;
use crate::images::{PageLoads, load_artwork};
use crate::present::{clock, core_error_message, image_size};
use crate::screens::cast::{cast_cards, load_photos};
use crate::screens::home::{backdrop_size, banner_artwork};
use crate::screens::library::open_detail;
use crate::screens::similar::{ParkedRow, SimilarRow};
use crate::state::{GenerationId, Msg, Screen};
use crate::{AppWindow, Messages, MovieData, PersonCardData};

// Logical size of the poster, as drawn by `DetailHeader`.
const POSTER_ARTWORK: (f32, f32) = (240.0, 360.0);

#[derive(Clone, Copy)]
enum Flag {
    Watched,
    Favorite,
}

/// A movie page kept for Back.
pub(crate) struct ParkedMovie {
    details: MovieDetails,
    people: Rc<VecModel<PersonCardData>>,
    similar: ParkedRow,
    collections: Option<Vec<CollectionLink>>,
    poster: Image,
    backdrop: Image,
    viewport_y: f32,
}

fn has_pixels(image: &Image) -> bool {
    image.size().width > 0
}

/// State of the movie page: the movie shown and the answers still expected.
#[derive(Default)]
pub(crate) struct MovieController {
    instance: Rc<Cell<u64>>,
    load: Cell<u64>,
    current: RefCell<Option<String>>,
    depth: Cell<usize>,
    details: RefCell<Option<MovieDetails>>,
    images_requested: Cell<bool>,
    people: RefCell<Rc<VecModel<PersonCardData>>>,
    similar: SimilarRow,
    // `None` until the box sets of the movie are known.
    collections: Rc<RefCell<Option<Vec<CollectionLink>>>>,
    loads: PageLoads,
}

impl MovieController {
    /// A screen was shown: a movie page loads when it is not the page already shown, or comes
    /// back as it was left when Back returns to it.
    pub(crate) fn shown(&self, app: &Rc<App>, screen: &Screen) {
        let Screen::Movie(id) = screen else { return };
        let depth = app.top_depth();
        if self.current.borrow().as_deref() == Some(id.as_str()) && self.depth.get() == depth {
            return;
        }
        self.park(app);
        self.clear(app);
        *self.current.borrow_mut() = Some(id.clone());
        self.depth.set(depth);
        match app.unpark(screen) {
            Some(Parked::Movie(page)) => self.restore(app, *page),
            _ => self.request(app),
        }
    }

    /// A screen left the stack: the movie page frees its content.
    pub(crate) fn discard(&self, app: &App, screen: &Screen) {
        let current = matches!(screen, Screen::Movie(id) if self.current.borrow().as_deref() == Some(id.as_str()));
        if current && !app.holds(self.depth.get(), screen) {
            self.clear(app);
        }
    }

    /// The page came back from the player or holds stale data: the position may have changed.
    pub(crate) fn refresh(&self, app: &Rc<App>) {
        if self.current.borrow().is_some() {
            self.similar.reload();
            self.request(app);
        }
    }

    /// Asks again after the movie failed to load.
    pub(crate) fn retry(&self, app: &Rc<App>) {
        if self.current.borrow().is_some() {
            self.request(app);
        }
    }

    /// Plays the movie, resuming it or starting over.
    pub(crate) fn play(&self, app: &Rc<App>, mode: PlayMode) {
        let id = self
            .details
            .borrow()
            .as_ref()
            .map(|details| details.summary.id.clone());
        if let Some(id) = id {
            app.play(id, mode);
        }
    }

    /// Opens the item of the card `id` in the "More like this" row.
    pub(crate) fn open_similar(&self, app: &Rc<App>, id: &str) {
        self.similar.open(app, id);
    }

    /// Opens the page of the box set `index` of the links of the movie.
    pub(crate) fn open_collection(&self, app: &Rc<App>, index: usize) {
        let link = self
            .collections
            .borrow()
            .as_ref()
            .and_then(|links| links.get(index).cloned());
        if let Some(link) = link {
            open_detail(app, Screen::Collection(link.id.as_str().to_owned()));
        }
    }

    /// Marks the movie watched or unwatched.
    pub(crate) fn toggle_watched(&self, app: &Rc<App>) {
        self.toggle(app, Flag::Watched);
    }

    /// Adds the movie to the favorites or removes it.
    pub(crate) fn toggle_favorite(&self, app: &Rc<App>) {
        self.toggle(app, Flag::Favorite);
    }

    /// Keeps the loaded page shown for Back, before another movie replaces it.
    fn park(&self, app: &App) {
        let Some(movie) = self.current.borrow().clone() else {
            return;
        };
        let (Some(details), Some(window)) = (self.details.borrow().clone(), app.window()) else {
            return;
        };
        let page = ParkedMovie {
            details,
            people: Rc::clone(&self.people.borrow()),
            similar: self.similar.park(),
            collections: self.collections.borrow().clone(),
            poster: window.get_movie_poster(),
            backdrop: window.get_movie_backdrop(),
            viewport_y: window.get_movie_viewport_y(),
        };
        app.park(
            self.depth.get(),
            Screen::Movie(movie),
            Parked::Movie(Box::new(page)),
        );
    }

    /// Shows a kept page again without asking the server, loading only what it still misses.
    fn restore(&self, app: &Rc<App>, page: ParkedMovie) {
        let (Some((id, ..)), Some(window)) = (app.services(), app.window()) else {
            return;
        };
        let movie = page.details.summary.id.as_str().to_owned();
        *self.details.borrow_mut() = Some(page.details);
        *self.people.borrow_mut() = Rc::clone(&page.people);
        window.set_movie_people(ModelRc::from(page.people));
        window.set_movie_poster(page.poster.clone());
        window.set_movie_backdrop(page.backdrop.clone());
        self.images_requested.set(true);
        self.publish(app, id, &window);
        if let Some(details) = self.details.borrow().as_ref() {
            let people = Rc::clone(&self.people.borrow());
            load_photos(app, id, &window, &people, &details.cast, &self.loads);
        }
        self.load_images(
            app,
            id,
            &window,
            !has_pixels(&page.poster),
            !has_pixels(&page.backdrop),
        );
        match page.collections {
            Some(links) => self.show_collections(&window, links),
            None => self.request_collection(app, id, &ItemId::from(movie.as_str())),
        }
        self.similar
            .restore(app, id, &window, page.similar, AppWindow::set_movie_similar);
        self.similar
            .request(app, &movie, AppWindow::set_movie_similar);
        window.set_movie_viewport_y(page.viewport_y);
    }

    /// The interface language changed: the page drops its text, and loads again once shown.
    pub(crate) fn forget(&self, app: &App) {
        self.clear(app);
    }

    fn clear(&self, app: &App) {
        self.loads.abort();
        self.instance.set(self.instance.get() + 1);
        self.load.set(self.load.get() + 1);
        self.current.borrow_mut().take();
        self.details.borrow_mut().take();
        self.images_requested.set(false);
        *self.people.borrow_mut() = Rc::default();
        self.similar.clear(app, AppWindow::set_movie_similar);
        self.collections.borrow_mut().take();
        if let Some(window) = app.window() {
            window.set_movie_people(ModelRc::default());
            window.set_movie_collections(ModelRc::default());
            window.set_movie_loaded(false);
            window.set_movie_loading(false);
            window.set_movie_error(SharedString::default());
            window.set_movie_busy(false);
            window.set_movie_data(MovieData::default());
            window.set_movie_poster(Default::default());
            window.set_movie_backdrop(Default::default());
            window.set_movie_viewport_y(0.0);
        }
    }

    fn request(&self, app: &Rc<App>) {
        let (Some(movie), Some((id, catalog, _))) = (self.current.borrow().clone(), app.services())
        else {
            return;
        };
        self.load.set(self.load.get() + 1);
        let load = self.load.get();
        let last = match &*self.details.borrow() {
            Some(_) => None,
            None => catalog.last_movie(&ItemId::from(movie.as_str())),
        };
        let behind = last.is_some();
        if let Some(window) = app.window() {
            window.set_movie_error(SharedString::default());
            if let Some(details) = last {
                self.show(app, id, &window, details);
            }
            window.set_movie_loading(self.details.borrow().is_none());
        }
        app.spawn(
            async move { catalog.movie(&ItemId::from(movie.as_str())).await },
            move |app, result| app.movie.answered(app, load, id, behind, result),
        );
    }

    fn answered(
        &self,
        app: &Rc<App>,
        load: u64,
        id: GenerationId,
        behind: bool,
        result: Result<MovieDetails, CoreError>,
    ) {
        if self.load.get() != load || app.services().is_none_or(|(current, ..)| current != id) {
            return;
        }
        let Some(window) = app.window() else { return };
        window.set_movie_loading(false);
        match result {
            Ok(details) => {
                self.show(app, id, &window, details);
                app.prefetch.idle(app);
            }
            Err(CoreError::SessionExpired) => app.dispatch(Msg::Expired(id)),
            Err(error) => {
                log::warn!("cannot load the movie: {error}");
                if self.details.borrow().is_none() {
                    let (message, detail) = core_error_message(&error);
                    let text = window
                        .global::<Messages>()
                        .invoke_message_text(message, detail);
                    window.set_movie_error(text);
                } else if behind {
                    app.notify(core_error_message(&error).0);
                }
            }
        }
    }

    /// Shows `details` unless the page shows them already, and asks for similar titles.
    fn show(&self, app: &Rc<App>, id: GenerationId, window: &AppWindow, details: MovieDetails) {
        if self.details.borrow().as_ref() != Some(&details) {
            *self.details.borrow_mut() = Some(details);
            self.publish(app, id, window);
        }
        if let Some(movie) = self.current.borrow().clone() {
            self.similar
                .request(app, &movie, AppWindow::set_movie_similar);
        }
    }

    /// Shows the details; the first time, also starts loading the cast, the box sets and the
    /// artwork.
    fn publish(&self, app: &Rc<App>, id: GenerationId, window: &AppWindow) {
        let details = self.details.borrow();
        let Some(details) = details.as_ref() else {
            return;
        };
        window.set_movie_data(movie_data(details));
        window.set_movie_loaded(true);
        if self.images_requested.replace(true) {
            return;
        }
        let people = cast_cards(&details.cast);
        *self.people.borrow_mut() = Rc::clone(&people);
        window.set_movie_people(ModelRc::from(Rc::clone(&people)));
        load_photos(app, id, window, &people, &details.cast, &self.loads);
        if self.collections.borrow().is_none() {
            self.request_collection(app, id, &details.summary.id);
        }
        self.load_images(app, id, window, true, true);
    }

    /// Loads the poster and the backdrop of the movie, as asked.
    fn load_images(
        &self,
        app: &Rc<App>,
        id: GenerationId,
        window: &AppWindow,
        poster: bool,
        backdrop: bool,
    ) {
        let details = self.details.borrow();
        let (Some(details), Some((_, _, images))) = (details.as_ref(), app.services()) else {
            return;
        };
        let scale = window.window().scale_factor();
        let instance = self.instance.get();
        if let Some(image) = details.summary.poster.clone().filter(|_| poster) {
            let size = image_size(POSTER_ARTWORK.0, POSTER_ARTWORK.1, scale);
            let (target, current) = (window.as_weak(), Rc::clone(&self.instance));
            self.loads
                .track(load_artwork(app, id, &images, image, size, move |image| {
                    if let (Some(window), true) = (target.upgrade(), current.get() == instance) {
                        window.set_movie_poster(image);
                    }
                }));
        }
        if let Some(image) = banner_artwork(&details.summary).filter(|_| backdrop) {
            let size = backdrop_size(window.window().size().width as f32 / scale, scale);
            let (target, current) = (window.as_weak(), Rc::clone(&self.instance));
            self.loads
                .track(load_artwork(app, id, &images, image, size, move |image| {
                    if let (Some(window), true) = (target.upgrade(), current.get() == instance) {
                        window.set_movie_backdrop(image);
                    }
                }));
        }
    }

    fn show_collections(&self, window: &AppWindow, links: Vec<CollectionLink>) {
        let names: Vec<SharedString> = links.iter().map(|link| link.name.as_str().into()).collect();
        window.set_movie_collections(ModelRc::new(VecModel::from(names)));
        *self.collections.borrow_mut() = Some(links);
    }

    /// Shows the box sets of `movie` as last listed, each linked, and asks for them anew; a
    /// failure keeps what is shown.
    fn request_collection(&self, app: &Rc<App>, id: GenerationId, movie: &ItemId) {
        let Some((_, catalog, _)) = app.services() else {
            return;
        };
        if let (Some(links), Some(window)) = (catalog.last_collections_of(movie), app.window()) {
            self.show_collections(&window, links);
        }
        let (movie, instance) = (movie.clone(), self.instance.get());
        let current = Rc::clone(&self.instance);
        app.spawn(
            async move { catalog.collections_of(&movie).await },
            move |app, result| {
                if current.get() != instance || app.services().is_none_or(|(now, ..)| now != id) {
                    return;
                }
                match result {
                    Ok(links) => {
                        if let Some(window) = app.window() {
                            app.movie.show_collections(&window, links);
                        }
                    }
                    Err(CoreError::SessionExpired) => app.dispatch(Msg::Expired(id)),
                    Err(error) => log::warn!("cannot load the collections of the movie: {error}"),
                }
            },
        );
    }

    fn toggle(&self, app: &Rc<App>, flag: Flag) {
        let Some(window) = app.window() else { return };
        let Some((id, catalog, _)) = app.services() else {
            return;
        };
        if window.get_movie_busy() {
            return;
        }
        let (item, target) = {
            let details = self.details.borrow();
            let Some(details) = details.as_ref() else {
                return;
            };
            let user = &details.summary.user;
            let target = match flag {
                Flag::Watched => !user.played,
                Flag::Favorite => !user.favorite,
            };
            (details.summary.id.clone(), target)
        };
        window.set_movie_busy(true);
        let instance = self.instance.get();
        app.spawn(
            async move {
                match flag {
                    Flag::Watched => catalog.set_played(&item, target).await,
                    Flag::Favorite => catalog.set_favorite(&item, target).await,
                }
            },
            move |app, result| app.movie.toggled(app, instance, id, result),
        );
    }

    fn toggled(
        &self,
        app: &Rc<App>,
        instance: u64,
        id: GenerationId,
        result: Result<UserState, CoreError>,
    ) {
        if self.instance.get() != instance
            || app.services().is_none_or(|(current, ..)| current != id)
        {
            return;
        }
        let Some(window) = app.window() else { return };
        window.set_movie_busy(false);
        match result {
            Ok(state) => {
                if let Some(details) = self.details.borrow_mut().as_mut() {
                    details.can_resume = state.can_resume();
                    details.summary.user = state;
                }
                // A reload that started before the change would bring the old state back.
                self.load.set(self.load.get() + 1);
                self.publish(app, id, &window);
                if let Some(movie) = self.current.borrow().clone() {
                    app.dispatch(Msg::ItemChanged(Screen::Movie(movie)));
                }
            }
            Err(CoreError::SessionExpired) => app.dispatch(Msg::Expired(id)),
            Err(error) => {
                log::warn!("cannot change the movie: {error}");
                app.notify(core_error_message(&error).0);
            }
        }
    }
}

/// What the movie page shows for `details`.
fn movie_data(details: &MovieDetails) -> MovieData {
    let summary = &details.summary;
    let genres: Vec<SharedString> = details
        .genres
        .iter()
        .map(|genre| genre.as_str().into())
        .collect();
    MovieData {
        title: summary.title.as_str().into(),
        year: summary
            .year
            .map(|year| year.to_string())
            .unwrap_or_default()
            .into(),
        minutes: summary.duration.map_or(0, |duration| {
            i32::try_from(duration.as_secs() / 60).unwrap_or(0)
        }),
        rating: details
            .community_rating
            .map(|rating| format!("{rating:.1}"))
            .unwrap_or_default()
            .into(),
        official_rating: details.official_rating.clone().unwrap_or_default().into(),
        genres: ModelRc::new(VecModel::from(genres)),
        overview: details.overview.clone().unwrap_or_default().into(),
        watched: summary.user.played,
        favorite: summary.user.favorite,
        can_resume: details.can_resume,
        resume_from: clock(summary.user.position),
    }
}
