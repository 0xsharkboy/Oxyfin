//! A search typed before Seerr gave the account: it waits, says what is wrong, and goes on.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use common::seerr::{account, answer, connected, feeds, my_request, seerr_server, stage};
use common::{pause, runtime, wait_role};
use i_slint_backend_testing::AccessibleRole;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

#[test]
fn a_search_waits_for_the_account() {
    let outside = runtime();
    let up = Arc::new(AtomicBool::new(false));
    let works = Arc::clone(&up);
    let seerr = outside.block_on(async {
        let seerr = seerr_server("3.5.2").await;
        let me = Mock::given(method("GET"))
            .and(path("/api/v1/auth/me"))
            .respond_with(move |_: &wiremock::Request| {
                if works.load(Ordering::SeqCst) {
                    ResponseTemplate::new(200)
                        .set_body_json(account(32))
                        .set_delay(Duration::from_secs(1))
                } else {
                    ResponseTemplate::new(500)
                }
            });
        seerr.register(me).await;
        my_request(&seerr, 1).await;
        feeds(&seerr).await;
        let found = json!({
            "page": 1, "totalPages": 1, "totalResults": 1,
            "results": [{ "id": 603, "mediaType": "movie", "title": "The Matrix" }]
        });
        seerr.register(answer("GET", "search", 200, found)).await;
        seerr
    });
    let address = seerr.uri();
    stage(
        Vec::new(),
        move |paths, vault, url| connected(paths, vault, url, &address),
        async move |stage| {
            let none = "No results for “matrix”";
            stage.open_tab("Requests").await?;
            stage.write("Find something to request", "matrix").await?;
            wait_role(&stage.window, "Retry", AccessibleRole::Button).await?;
            stage
                .wait("The Seerr server ran into an error. Please try again later.")
                .await?;
            if stage.shows(none) {
                return Err("a search that was not sent found nothing".into());
            }

            up.store(true, Ordering::SeqCst);
            stage.press("Retry").await?;
            for _ in 0..5 {
                pause(Duration::from_millis(100)).await;
                if stage.shows(none) {
                    return Err("nothing was found before the account answered".into());
                }
            }
            wait_role(&stage.window, "The Matrix", AccessibleRole::Button).await?;
            Ok(())
        },
    );
}
