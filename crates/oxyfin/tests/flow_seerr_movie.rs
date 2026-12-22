//! The page of a movie: what it shows, one request however often the button is clicked, and
//! what happens when someone else was faster.

mod common;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use common::seerr::{
    ACCOUNT, answer, connected, doing, feeds, request, request_page, requests, seerr_server, stage,
    turning, type_text,
};
use common::{click, runtime, wait_role, wait_until};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use oxyfin::Screen;
use serde_json::json;

#[test]
fn a_movie_is_requested_once() {
    let outside = runtime();
    let seerr = outside.block_on(async {
        let seerr = seerr_server("3.5.2").await;
        feeds(&seerr).await;
        let (asked, late) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
        );
        let trend = json!({
            "id": 10, "title": "Trend", "releaseDate": "1999-03-31", "runtime": 136,
            "voteAverage": 8.2, "overview": "A hacker wakes up.",
            "genres": [{ "id": 1, "name": "Action" }],
            "credits": {
                "cast": [{ "name": "Maren Holt", "character": "The Hacker" }],
                "crew": [{ "name": "Ida Moss", "job": "Director" }]
            }
        });
        let media = json!({ "id": 5, "tmdbId": 10, "status": 2 });
        let mine = request(12, ACCOUNT, 1, &media);
        let mut requested = trend.clone();
        requested["mediaInfo"] = media;
        requested["mediaInfo"]["requests"] = json!([mine]);
        let hit = json!({ "id": 11, "title": "Hit", "releaseDate": "2001-01-01" });
        let mut taken = hit.clone();
        taken["mediaInfo"] = json!({ "id": 6, "tmdbId": 11, "status": 3 });
        taken["mediaInfo"]["requests"] = json!([request(13, 99, 2, &json!(null))]);
        let quota = json!({ "movie": { "limit": 5, "used": 2, "days": 7 }, "tv": { "limit": 0 } });
        for route in [
            turning("GET", "movie/10", &asked, trend, requested),
            turning("GET", "movie/11", &late, hit, taken),
            turning(
                "GET",
                "request",
                &asked,
                request_page(&[]),
                request_page(&[mine]),
            ),
            doing("POST", "request", 201, &asked).up_to_n_times(1),
            doing("POST", "request", 409, &late).with_priority(6),
            answer("GET", &format!("user/{ACCOUNT}/quota"), 200, quota),
        ] {
            seerr.register(route).await;
        }
        seerr
    });
    let address = seerr.uri();
    stage(
        Vec::new(),
        move |paths, vault, url| connected(paths, vault, url, &address),
        async move |stage| {
            let window = &stage.window;
            stage.open_tab("Requests").await?;
            stage.press("Trend").await?;
            let button = wait_role(window, "Request", AccessibleRole::Button).await?;
            for text in [
                "1999",
                "2 h 16 min",
                "8.2",
                "Action",
                "A hacker wakes up.",
                "Maren Holt",
                "Ida Moss",
                "3 movie requests left",
            ] {
                stage.wait(text).await?;
            }
            for label in ["Mark as watched", "Add to favorites"] {
                if stage.shows(label) {
                    return Err(format!("{label} shows on a title outside the library"));
                }
            }

            click(window, &button);
            click(window, &button);
            if !stage.shows("Request") || stage.shows("Pending") {
                return Err("the page did not wait for the answer".into());
            }
            stage.wait("Pending").await?;
            wait_until("no button left", || !stage.shows("Request")).await?;
            type_text(window, "\u{1b}");
            wait_until("the movie among the requests", || {
                window.get_screen() == Screen::Requests
                    && ElementHandle::find_by_accessible_label(window, "Trend")
                        .filter(|card| card.accessible_role() == Some(AccessibleRole::Button))
                        .count()
                        == 2
            })
            .await?;

            stage.press("Hit").await?;
            stage.press("Request").await?;
            stage.wait("This title was already requested.").await?;
            stage.wait("Processing").await?;
            if stage.shows("Request") {
                return Err("a title requested by someone else can be requested".into());
            }
            Ok(())
        },
    );
    let asked = outside.block_on(requests(&seerr));
    let posts = asked.iter().filter(|line| *line == "POST request").count();
    assert_eq!(posts, 2, "one request for each movie");
}
