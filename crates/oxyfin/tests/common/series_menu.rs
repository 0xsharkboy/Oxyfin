//! A series in the Shows library whose context menu waits for its next episode, and what reads
//! that menu while it waits.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use oxyfin::AppWindow;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::menu::right_click;
use super::{fixture, json, mount_browse_basics, wait_role, wait_until};

pub const SERIES: &str = "9ea196e7ccc3ae17d2c3f75c3ab34406";
pub const TITLE: &str = "Test Show";
/// Rows of the menu of the series that the card decides.
pub const KNOWN: [&str; 3] = ["Mark as watched", "Add to favorites", "Details"];

/// Holds the answers about the next episode of the series while closed: they come long after
/// any flow ends, without keeping the server from answering other requests meanwhile.
#[derive(Clone, Default)]
pub struct Gate {
    closed: Arc<AtomicBool>,
    asked: Arc<AtomicUsize>,
}

impl Gate {
    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
    }

    pub fn open(&self) {
        self.closed.store(false, Ordering::SeqCst);
    }

    /// Requests for the next episode so far.
    pub fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

struct NextEpisode {
    gate: Gate,
    answer: ResponseTemplate,
}

impl Respond for NextEpisode {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        self.gate.asked.fetch_add(1, Ordering::SeqCst);
        if self.gate.closed.load(Ordering::SeqCst) {
            return self.answer.clone().set_delay(Duration::from_secs(600));
        }
        self.answer.clone()
    }
}

struct AddFavorite(Arc<AtomicUsize>);

impl Respond for AddFavorite {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        self.0.fetch_add(1, Ordering::SeqCst);
        json(r#"{"PlaybackPositionTicks":0,"PlayCount":0,"IsFavorite":true,"Played":false}"#)
    }
}

/// Mounts the library, the series, its next episode answered with `answer` through `gate`,
/// and the favorite request, counted in `favorites`.
pub async fn mount(
    mock: MockServer,
    gate: Gate,
    answer: ResponseTemplate,
    favorites: Arc<AtomicUsize>,
) -> MockServer {
    mount_browse_basics(&mock, &fixture("next_up_series")).await;
    Mock::given(method("GET"))
        .and(path("/Shows/NextUp"))
        .and(query_param("seriesId", SERIES))
        .respond_with(NextEpisode { gate, answer })
        .with_priority(1)
        .mount(&mock)
        .await;
    Mock::given(method("GET"))
        .and(path("/Items"))
        .respond_with(json(fixture("items_shows")))
        .mount(&mock)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/Items/{SERIES}")))
        .respond_with(json(fixture("item_series")))
        .mount(&mock)
        .await;
    Mock::given(method("POST"))
        .and(path(format!("/UserFavoriteItems/{SERIES}")))
        .respond_with(AddFavorite(favorites))
        .mount(&mock)
        .await;
    mock
}

pub fn panel(window: &AppWindow) -> Option<ElementHandle> {
    ElementHandle::find_by_accessible_label(window, TITLE).find(|element| {
        element.accessible_role() == Some(AccessibleRole::List) && element.size().height > 0.
    })
}

/// Labels of the rows of the open menu that can be chosen, top to bottom.
pub fn rows(window: &AppWindow) -> Vec<String> {
    let Some(panel) = panel(window) else {
        return Vec::new();
    };
    let mut rows: Vec<ElementHandle> = panel
        .query_descendants()
        .match_accessible_role(AccessibleRole::Button)
        .find_all()
        .into_iter()
        .filter(|row| row.size().height > 0.)
        .collect();
    rows.sort_by(|a, b| a.absolute_position().y.total_cmp(&b.absolute_position().y));
    rows.iter()
        .filter_map(|row| row.accessible_label().map(|label| label.to_string()))
        .collect()
}

/// Whether the open menu shows bones.
pub fn bones_shown(window: &AppWindow) -> bool {
    let Some(panel) = panel(window) else {
        return false;
    };
    panel
        .query_descendants()
        .match_type_name("Bone")
        .find_all()
        .iter()
        .any(|bone| bone.computed_opacity() > 0. && bone.size().width > 0.)
}

/// Right-clicks the card of the series and waits for the rows the card decides.
pub async fn open_series_menu(window: &AppWindow) -> Result<(), String> {
    let card = wait_role(window, TITLE, AccessibleRole::Button).await?;
    right_click(window, &card);
    wait_until("the rows the card decides", || rows(window) == KNOWN).await
}
