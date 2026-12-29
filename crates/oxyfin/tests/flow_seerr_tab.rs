//! The Requests tab: shown once connected, its rows with their badges, its search and what a
//! title opens.

mod common;

use std::time::Duration;

use common::seerr::{
    MOVIE, answer, connected, feeds, my_request, requests, seerr_server, stage, type_text,
};
use common::{click, fixture, json, pause, runtime, wait_role, wait_until};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use oxyfin::Screen;
use serde_json::json;
use slint::platform::WindowEvent;
use slint::{ComponentHandle, LogicalPosition};
use wiremock::Mock;
use wiremock::matchers::{method, path};

#[test]
fn the_tab_shows_searches_and_opens() {
    let outside = runtime();
    let seerr = outside.block_on(async {
        let seerr = seerr_server("3.5.2").await;
        my_request(&seerr, 1).await;
        feeds(&seerr).await;
        let found = json!({
            "page": 1, "totalPages": 1, "totalResults": 2,
            "results": [
                { "id": 603, "mediaType": "movie", "title": "The Matrix",
                  "releaseDate": "1999-03-31",
                  "mediaInfo": { "id": 1, "status": 5, "jellyfinMediaId": MOVIE } },
                { "id": 604, "mediaType": "movie", "title": "The Matrix Reloaded",
                  "releaseDate": "2003-05-15" }
            ]
        });
        seerr.register(answer("GET", "search", 200, found)).await;
        seerr
    });
    let address = seerr.uri();
    let item = Mock::given(method("GET"))
        .and(path(format!("/Items/{MOVIE}")))
        .respond_with(json(fixture("item_movie")));
    let flow = stage(
        vec![item],
        move |paths, vault, url| connected(paths, vault, url, &address),
        async move |stage| {
            let window = &stage.window;
            stage.open_tab("Requests").await?;
            for text in ["My requests", "Trending", "Popular movies", "Popular shows"] {
                stage.wait(text).await?;
            }
            for title in ["Waiting", "Trend", "Hit", "Series"] {
                wait_role(window, title, AccessibleRole::Button).await?;
            }
            stage.wait("Pending").await?;
            stage.wait("3 movie requests left").await?;

            let card = wait_role(window, "Trend", AccessibleRole::Button).await?;
            let at = card.absolute_position();
            window.window().dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(at.x + 20., at.y + 20.),
            });
            pause(Duration::from_millis(1200)).await;

            stage.write("Find something to request", "matrix").await?;
            let found = wait_role(window, "The Matrix", AccessibleRole::Button).await?;
            wait_role(window, "The Matrix Reloaded", AccessibleRole::Button).await?;
            stage.wait("Available").await?;
            if stage.shows("Trending") {
                return Err("the rows stay beside the results".into());
            }
            click(window, &found);
            wait_until("the library page", || window.get_screen() == Screen::Movie).await?;
            stage.press("Back").await?;
            wait_until("the results again", || {
                window.get_screen() == Screen::Requests && stage.shows("The Matrix")
            })
            .await?;

            stage.open_integrations().await?;
            stage.press("Disconnect").await?;
            stage.wait("Connect").await?;
            let tab = ElementHandle::find_by_accessible_label(window, "Requests").count();
            if tab != 0 {
                return Err("the tab stays once disconnected".into());
            }
            type_text(window, "\u{1b}");
            stage.wait("Seerr is not connected").await?;
            if stage.shows("The Matrix") {
                return Err("titles stay once disconnected".into());
            }
            Ok(())
        },
    );
    let asked = flow.runtime.block_on(requests(&flow.mock));
    let items: Vec<&String> = asked
        .iter()
        .filter(|line| line.starts_with("GET /Items/") && !line.contains(MOVIE))
        .filter(|line| !line.starts_with("GET /Items/Latest"))
        .collect();
    assert!(items.is_empty(), "asked Jellyfin for {items:?}");
}
