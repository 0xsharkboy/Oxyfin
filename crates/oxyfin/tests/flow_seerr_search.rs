//! The search of the library: what it lacks follows, late and without moving anything.

mod common;

use std::time::Duration;

use common::seerr::{MOVIE, connected, seerr_server, stage};
use common::{click, fixture, has_param, json, pause, runtime, wait_role, wait_until};
use i_slint_backend_testing::AccessibleRole;
use oxyfin::Screen;
use serde_json::json as body;
use slint::ComponentHandle;
use slint::platform::{Key, WindowEvent};
use wiremock::matchers::{method, path};
use wiremock::{Mock, Request, ResponseTemplate};

const LATE: Duration = Duration::from_millis(900);

/// Seerr answers late: with an available title and a missing one for "tes", a missing one for
/// "tess", and an error for anything else.
fn search(request: &Request) -> ResponseTemplate {
    let query = request.url.query().unwrap_or("");
    let missing = |id: u32, title: &str| body!({ "id": id, "mediaType": "movie", "title": title });
    let results = if has_param(query, "query", "tes") {
        let mut owned = missing(1, "Owned");
        owned["mediaInfo"] = body!({ "id": 1, "status": 5, "jellyfinMediaId": MOVIE });
        body!([owned, missing(2, "First Missing")])
    } else if has_param(query, "query", "tess") {
        body!([missing(3, "Second Missing")])
    } else {
        return ResponseTemplate::new(500);
    };
    ResponseTemplate::new(200)
        .set_body_json(body!({
            "page": 1, "totalPages": 1, "totalResults": 2, "results": results
        }))
        .set_delay(LATE)
}

#[test]
fn missing_titles_follow_the_matches_of_the_library() {
    let outside = runtime();
    let seerr = outside.block_on(async {
        let seerr = seerr_server("3.5.2").await;
        let mock = Mock::given(method("GET")).and(path("/api/v1/search"));
        seerr.register(mock.respond_with(search)).await;
        seerr
    });
    let address = seerr.uri();
    let library =
        Mock::given(method("GET"))
            .and(path("/Items"))
            .respond_with(|request: &Request| {
                let query = request.url.query().unwrap_or("");
                if has_param(query, "searchTerm", "tes") || has_param(query, "searchTerm", "tess") {
                    json(fixture("items_search"))
                } else {
                    json(r#"{"Items":[],"TotalRecordCount":0,"StartIndex":0}"#)
                }
            });
    stage(
        vec![library],
        move |paths, vault, url| connected(paths, vault, url, &address),
        async move |stage| {
            let window = &stage.window;
            let row = "Not in your library";
            stage.press("Search").await?;
            wait_until("the search screen", || {
                window.get_screen() == Screen::Search
            })
            .await?;

            stage.write("Search titles", "tes").await?;
            let first = wait_role(window, "Tesseract", AccessibleRole::Button).await?;
            let before = first.absolute_position();
            if stage.shows(row) {
                return Err("the row did not wait for Seerr".into());
            }
            stage.wait(row).await?;
            let missing = wait_role(window, "First Missing", AccessibleRole::Button).await?;
            if stage.shows("Owned") {
                return Err("a title of the library is said to be missing".into());
            }
            let after = first.absolute_position();
            if (before.x, before.y) != (after.x, after.y) {
                return Err(format!("the first card moved from {before:?} to {after:?}"));
            }
            if missing.absolute_position().y <= after.y + first.size().height {
                return Err("the row does not follow the matches".into());
            }
            click(window, &missing);
            wait_until("the page of the title", || {
                window.get_screen() == Screen::RequestTitle
            })
            .await?;
            stage.press("Back").await?;
            stage.wait(row).await?;

            stage.write("Search titles", "s").await?;
            wait_until("the row cleared", || !stage.shows(row)).await?;
            stage.wait("Second Missing").await?;
            if stage.shows("First Missing") {
                return Err("the titles of the previous text stay".into());
            }

            // The answer for "tes" is still on its way when the text changes.
            let backspace = slint::SharedString::from(char::from(Key::Backspace));
            window
                .window()
                .dispatch_event(WindowEvent::KeyPressed { text: backspace });
            pause(Duration::from_millis(500)).await;
            stage.write("Search titles", "zz").await?;
            stage.wait("No results for “teszz”").await?;
            pause(LATE).await;
            for text in [row, "First Missing", "Retry"] {
                if stage.shows(text) {
                    return Err(format!("{text} shows after Seerr failed"));
                }
            }
            Ok(())
        },
    );
}
