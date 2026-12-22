//! What Seerr answers never reaches the Jellyfin session: refusals and an unreachable server only
//! show in the tab.

mod common;

use common::seerr::{answer, connected, requests, seerr_server, stage};
use common::{runtime, wait_role, wait_until};
use i_slint_backend_testing::AccessibleRole;
use oxyfin::Screen;
use serde_json::json;
use wiremock::Mock;
use wiremock::matchers::path_regex;

#[test]
fn seerr_failures_stay_in_the_tab() {
    let outside = runtime();
    let seerr = outside.block_on(async {
        let seerr = seerr_server("3.5.2").await;
        let trending = json!({
            "page": 1, "totalPages": 1, "totalResults": 1,
            "results": [{ "id": 10, "mediaType": "movie", "title": "Trend", "posterPath": "/t.jpg" }]
        });
        seerr.register(answer("GET", "discover/trending", 200, trending)).await;
        // Everything else, images included, refuses without ending the session.
        let refused = Mock::given(path_regex("^/(api/v1/(request|discover|user)|imageproxy)"))
            .respond_with(wiremock::ResponseTemplate::new(401).set_body_json(json!({})))
            .with_priority(9);
        seerr.register(refused).await;
        seerr
    });
    let address = seerr.uri();
    let flow = stage(
        Vec::new(),
        move |paths, vault, url| connected(paths, vault, url, &address),
        async move |stage| {
            let window = &stage.window;
            stage.open_tab("Requests").await?;
            wait_role(window, "Trend", AccessibleRole::Button).await?;
            for _ in 0..200 {
                if requests(&seerr)
                    .await
                    .iter()
                    .any(|line| line.contains("imageproxy"))
                {
                    break;
                }
                common::pause(std::time::Duration::from_millis(10)).await;
            }
            stage.open_tab("Home").await?;
            wait_until("the home screen", || window.get_screen() == Screen::Home).await?;

            drop(seerr);
            stage.open_tab("Requests").await?;
            stage
                .wait("Cannot reach the Seerr server. Check the address and your connection.")
                .await?;
            wait_role(window, "Retry", AccessibleRole::Button).await?;
            stage.open_tab("Home").await?;
            wait_until("the home screen", || window.get_screen() == Screen::Home).await
        },
    );
    let (token, _) = flow
        .vault
        .load(&oxyfin_core::account_key(
            &format!("{}/", flow.mock.uri()),
            common::USER_ID,
        ))
        .unwrap()
        .expect("the Jellyfin token is gone");
    assert!(!token.is_empty());
}
