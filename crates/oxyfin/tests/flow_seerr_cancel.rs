//! Cancelling: asked first, only while the request waits, and refused politely.

mod common;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use common::seerr::{
    ACCOUNT, answer, connected, doing, feeds, request, request_page, requests, seerr_server, stage,
    turning, type_text,
};
use common::{click, runtime, wait_role, wait_until};
use i_slint_backend_testing::AccessibleRole;
use serde_json::{Value, json};

fn with_request(mut title: Value, media: u32, request_status: u32) -> Value {
    title["mediaInfo"] = json!({
        "id": 5, "tmdbId": title["id"], "status": media, "serviceId": 1,
        "requests": [request(12, ACCOUNT, request_status, &json!(null))]
    });
    title
}

#[test]
fn a_waiting_request_is_cancelled_once_confirmed() {
    let outside = runtime();
    let seerr = outside.block_on(async {
        let seerr = seerr_server("3.5.2").await;
        feeds(&seerr).await;
        let (done, refused) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
        );
        let trend = json!({ "id": 10, "title": "Trend", "releaseDate": "2026-01-01" });
        let hit = json!({ "id": 11, "title": "Hit", "releaseDate": "2026-01-01" });
        let mut show = with_request(json!({ "id": 12, "name": "Series" }), 2, 1);
        show["mediaInfo"]["requests"][0]["id"] = json!(14);
        show["mediaInfo"]["requests"][0]["seasons"] =
            json!([{ "seasonNumber": 2 }, { "seasonNumber": 3 }]);
        for route in [
            turning(
                "GET",
                "movie/10",
                &done,
                with_request(trend.clone(), 2, 1),
                trend,
            ),
            answer("GET", "movie/11", 200, with_request(hit, 3, 2)),
            answer("GET", "tv/12", 200, show),
            answer("GET", "request", 200, request_page(&[])),
            doing("DELETE", "request/12", 204, &done),
            doing("DELETE", "request/14", 401, &refused),
            answer("GET", &format!("user/{ACCOUNT}/quota"), 200, json!({})),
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
            let cancel = wait_role(window, "Cancel request", AccessibleRole::Button).await?;
            if stage.shows("Delete media") {
                return Err("a regular account can delete".into());
            }

            click(window, &cancel);
            stage.wait("Cancel your request for Trend?").await?;
            if stage.shows("A download already started is not stopped.") {
                return Err("a request that waits has no download".into());
            }
            type_text(window, "\n");
            wait_until("the dialog closed", || {
                !stage.shows("Cancel your request for Trend?")
            })
            .await?;

            click(window, &cancel);
            stage.wait("Keep it").await?;
            stage.confirm("Cancel request").await?;
            wait_role(window, "Request", AccessibleRole::Button).await?;
            if stage.shows("Pending") {
                return Err("the cancelled request still shows".into());
            }

            stage.press("Back").await?;
            stage.press("Hit").await?;
            stage.wait("Processing").await?;
            for label in ["Cancel request", "Delete media"] {
                if stage.shows(label) {
                    return Err(format!("{label} shows on an approved request"));
                }
            }

            stage.press("Back").await?;
            stage.press("Series").await?;
            stage.press("Cancel request").await?;
            stage.wait("Seasons 2, 3").await?;
            stage.wait("Keep it").await?;
            stage.confirm("Cancel request").await?;
            stage
                .wait("Seerr does not allow this for your account.")
                .await?;
            wait_role(window, "Cancel request", AccessibleRole::Button).await?;
            Ok(())
        },
    );
    let sent = outside.block_on(requests(&seerr));
    let deleted: Vec<&String> = sent.iter().filter(|l| l.starts_with("DELETE")).collect();
    assert_eq!(deleted, ["DELETE request/12", "DELETE request/14"]);
}
