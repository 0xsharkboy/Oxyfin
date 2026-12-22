//! Every request of the user: what failed is asked again, the keyboard still goes back, and
//! signing in again brings the list back.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use common::seerr::{
    ACCOUNT, account, answer, connected, feeds, request_page, seerr_server, stage, type_text,
};
use common::{runtime, wait_role, wait_until};
use i_slint_backend_testing::AccessibleRole;
use oxyfin::Screen;
use serde_json::json;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, ResponseTemplate};

const WORKS: u32 = 0;
const FAILS: u32 = 1;
const EXPIRED: u32 = 2;

#[test]
fn the_list_comes_back() {
    let outside = runtime();
    let state = Arc::new(AtomicU32::new(WORKS));
    let (listed, checked) = (Arc::clone(&state), Arc::clone(&state));
    let seerr = outside.block_on(async {
        let seerr = seerr_server("3.5.2").await;
        let request = common::seerr::request(
            12,
            ACCOUNT,
            1,
            &json!({ "id": 5, "tmdbId": 100, "status": 2 }),
        );
        let list = Mock::given(method("GET"))
            .and(path("/api/v1/request"))
            .respond_with(move |request_sent: &wiremock::Request| {
                let renewed = request_sent
                    .headers
                    .get("cookie")
                    .is_some_and(|cookie| cookie.as_bytes().ends_with(b"new"));
                match listed.load(Ordering::SeqCst) {
                    FAILS => ResponseTemplate::new(500),
                    EXPIRED if !renewed => ResponseTemplate::new(403),
                    _ => ResponseTemplate::new(200)
                        .set_body_json(request_page(std::slice::from_ref(&request))),
                }
            });
        let old = Mock::given(method("GET"))
            .and(path("/api/v1/auth/me"))
            .and(header("cookie", "connect.sid=s%3Aold"))
            .respond_with(move |_: &wiremock::Request| {
                if checked.load(Ordering::SeqCst) == EXPIRED {
                    ResponseTemplate::new(403)
                } else {
                    ResponseTemplate::new(200).set_body_json(account(32))
                }
            });
        let waiting = json!({ "id": 100, "title": "Waiting", "releaseDate": "2026-01-01" });
        for route in [
            list,
            old,
            answer("GET", "movie/100", 200, waiting),
            answer("GET", &format!("user/{ACCOUNT}/quota"), 200, json!({})),
        ] {
            seerr.register(route).await;
        }
        feeds(&seerr).await;
        seerr
    });
    let address = seerr.uri();
    let authorize = Mock::given(method("POST"))
        .and(path("/QuickConnect/Authorize"))
        .respond_with(ResponseTemplate::new(200).set_body_json(true));
    stage(
        vec![authorize],
        move |paths, vault, url| connected(paths, vault, url, &address),
        async move |stage| {
            let window = &stage.window;
            stage.open_tab("Requests").await?;
            wait_role(window, "Waiting", AccessibleRole::Button).await?;
            state.store(FAILS, Ordering::SeqCst);
            stage.press("See all").await?;
            stage
                .wait("The Seerr server ran into an error. Please try again later.")
                .await?;

            state.store(WORKS, Ordering::SeqCst);
            stage.press("Retry").await?;
            wait_role(window, "Waiting", AccessibleRole::Button).await?;
            type_text(window, "\u{1b}");
            wait_until("the tab after Escape", || {
                window.get_screen() == Screen::Requests
            })
            .await?;

            state.store(EXPIRED, Ordering::SeqCst);
            stage.press("See all").await?;
            stage.wait("Sign in to Seerr again").await?;
            stage.press("Sign in").await?;
            wait_role(window, "Waiting", AccessibleRole::Button).await?;
            if window.get_screen() != Screen::RequestList || stage.shows("No requests yet") {
                return Err("the list did not come back".into());
            }
            Ok(())
        },
    );
}
