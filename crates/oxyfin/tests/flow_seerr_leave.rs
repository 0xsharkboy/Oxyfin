//! Actions whose page does not wait for them: a failure is said wherever the user is, a deletion
//! shows even when Seerr cannot be read, and is forgotten with the connection.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use common::seerr::{
    ACCOUNT, PASSWORD, account, answer, connected, doing, feeds, request, request_page, requests,
    seerr_server, stage,
};
use common::{pause, runtime, wait_role, wait_until};
use i_slint_backend_testing::AccessibleRole;
use oxyfin::{AppWindow, Seerr};
use serde_json::{Value, json};
use slint::ComponentHandle;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

fn available(id: u64, name: &str, media: u64) -> Value {
    json!({
        "id": id, "title": name,
        "mediaInfo": {
            "id": media, "tmdbId": id, "status": 5, "serviceId": 1,
            "requests": [request(12, ACCOUNT, 5, &json!(null))]
        }
    })
}

fn my_requests_load(window: &AppWindow) -> bool {
    window.global::<Seerr>().get_my_requests().loading
}

#[test]
fn what_was_asked_is_followed_after_leaving() {
    let outside = runtime();
    let seerr = outside.block_on(async {
        // This version answers 404 whatever went wrong.
        let seerr = seerr_server("3.3.0").await;
        feeds(&seerr).await;
        let ignored = Arc::new(AtomicBool::new(false));
        let readings = Arc::new(AtomicU32::new(0));
        let hit = Mock::given(method("GET"))
            .and(path("/api/v1/movie/11"))
            .respond_with(move |_: &wiremock::Request| {
                // Only the reading after the deletion fails.
                if readings.fetch_add(1, Ordering::SeqCst) == 1 {
                    ResponseTemplate::new(500)
                } else {
                    ResponseTemplate::new(200).set_body_json(available(11, "Hit", 6))
                }
            });
        let mine = Mock::given(method("GET"))
            .and(path("/api/v1/request"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(request_page(&[]))
                    .set_delay(Duration::from_millis(300)),
            );
        for route in [
            answer("GET", "auth/me", 200, account(48)),
            answer("GET", "movie/10", 200, available(10, "Trend", 5)),
            hit,
            mine,
            doing("DELETE", "media/5/file", 404, &ignored),
            answer("DELETE", "media/6/file", 204, json!(null)),
            answer("GET", &format!("user/{ACCOUNT}/quota"), 200, json!({})),
        ] {
            seerr.register(route).await;
        }
        seerr
    });
    let address = seerr.uri();
    let again = address.clone();
    stage(
        Vec::new(),
        move |paths, vault, url| connected(paths, vault, url, &address),
        async move |stage| {
            let window = &stage.window;
            let failed = "The Seerr server ran into an error. Please try again later.";
            let named = format!("Trend: {failed}");
            let delete = async || -> Result<(), String> {
                stage.press("Delete media").await?;
                stage.wait("This cannot be undone.").await?;
                stage.confirm("Delete media").await
            };
            stage.open_tab("Requests").await?;
            wait_role(window, "Trend", AccessibleRole::Button).await?;
            wait_until("the requests read", || !my_requests_load(window)).await?;

            stage.press("Trend").await?;
            delete().await?;
            stage.press("Back").await?;
            for _ in 0..10 {
                pause(Duration::from_millis(100)).await;
                if my_requests_load(window) {
                    return Err("an empty list blinks when it is read again".into());
                }
            }
            stage.wait(&named).await?;

            stage.press("Trend").await?;
            delete().await?;
            stage.press("Back").await?;
            stage.press("Trend").await?;
            wait_role(window, "Delete media", AccessibleRole::Button).await?;
            stage.press("Delete media").await?;
            if stage.shows("This cannot be undone.") {
                return Err("a second deletion can start during the first one".into());
            }
            stage.wait(failed).await?;
            stage.wait("Available").await?;

            stage.press("Back").await?;
            stage.press("Hit").await?;
            delete().await?;
            stage.wait("Deleted").await?;
            stage.wait(failed).await?;
            if stage.shows("Delete media") || stage.shows("Available") {
                return Err("the media shows as if it were still there".into());
            }

            stage.open_integrations().await?;
            stage.press("Disconnect").await?;
            stage.write("Server address", &again).await?;
            stage.press("Connect").await?;
            stage
                .write("Jellyfin password for oxyfin", PASSWORD)
                .await?;
            stage.press("Sign in").await?;
            stage.wait("Disconnect").await?;
            stage.open_tab("Requests").await?;
            stage.press("Hit").await?;
            stage.wait("Available").await?;
            Ok(())
        },
    );
    let sent = outside.block_on(requests(&seerr));
    let deleted = sent.iter().filter(|l| l.starts_with("DELETE")).count();
    assert_eq!(deleted, 3, "{sent:?}");
}
