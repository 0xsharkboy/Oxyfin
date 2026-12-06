//! The context menu of a search result, which no kept list holds, reuses the details its hover
//! card fetched instead of asking the server again.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::menu::{right_click, wait_menu};
use common::{
    click, fixture, json, mount_browse_basics, run, save_session, start_with, wait_role,
    wait_until, wait_visible,
};
use i_slint_backend_testing::AccessibleRole;
use oxyfin::Screen;
use slint::platform::WindowEvent;
use slint::{ComponentHandle, LogicalPosition};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

const EMPTY: &str = r#"{"Items":[],"TotalRecordCount":0,"StartIndex":0}"#;
const TESSERACT: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90";

struct Search;

impl Respond for Search {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        if request.url.query().unwrap_or("").contains("searchTerm=tes") {
            json(fixture("items_search"))
        } else {
            json(EMPTY)
        }
    }
}

/// The details of the movie found, counted.
struct Details(Arc<AtomicUsize>);

impl Respond for Details {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        self.0.fetch_add(1, Ordering::SeqCst);
        let body = serde_json::json!({
            "Id": TESSERACT, "Name": "Tesseract", "Type": "Movie", "ProductionYear": 2019,
            "Genres": ["Science Fiction"], "Overview": "A cube.",
            "UserData": {"PlaybackPositionTicks": 0, "PlayCount": 0, "IsFavorite": true,
                "Played": false}
        });
        json(body.to_string())
    }
}

#[test]
fn the_menu_of_a_hovered_search_result_asks_nothing_more() {
    let asked = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&asked);
    let flow = start_with(
        move |mock: MockServer| async move {
            mount_browse_basics(&mock, EMPTY).await;
            Mock::given(method("GET"))
                .and(path("/Items"))
                .respond_with(Search)
                .mount(&mock)
                .await;
            Mock::given(method("GET"))
                .and(path(format!("/Items/{TESSERACT}")))
                .respond_with(Details(counted))
                .mount(&mock)
                .await;
            mock
        },
        save_session,
    );
    let window = flow.window.as_weak();

    run(&flow, async move {
        let window = window.upgrade().ok_or("window dropped")?;
        wait_until("the home screen", || window.get_screen() == Screen::Home).await?;
        let magnifier = wait_role(&window, "Search", AccessibleRole::Button).await?;
        click(&window, &magnifier);
        wait_role(&window, "Search titles", AccessibleRole::TextInput).await?;
        for character in ["t", "e", "s"] {
            for event in [
                WindowEvent::KeyPressed {
                    text: character.into(),
                },
                WindowEvent::KeyReleased {
                    text: character.into(),
                },
            ] {
                window.window().dispatch_event(event);
            }
        }
        wait_visible(&window, "Tesseract").await?;

        let card = wait_role(&window, "Tesseract", AccessibleRole::Button).await?;
        let at = card.absolute_position();
        window.window().dispatch_event(WindowEvent::PointerMoved {
            position: LogicalPosition::new(at.x + 20., at.y + 20.),
        });
        wait_until("the details of the hover card", || {
            asked.load(Ordering::SeqCst) == 1
        })
        .await?;
        wait_visible(&window, "A cube.").await?;

        right_click(&window, &card);
        let rows = wait_menu(&window, "Tesseract").await?;
        if !rows.iter().any(|row| row == "Remove from favorites") {
            return Err(format!(
                "the menu does not tell the details fetched: {rows:?}"
            ));
        }
        if asked.load(Ordering::SeqCst) != 1 {
            return Err("the menu asked for the details again".into());
        }
        Ok(())
    });
}
