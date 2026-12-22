//! Deleting media: the harmless answer has the focus, one deletion however often it is confirmed,
//! and what shows until Seerr knows about it itself.

mod common;

use std::io::{Error, ErrorKind};

use common::seerr::{
    ACCOUNT, account, answer, connected, feeds, request, request_page, requests, seerr_server,
    stage, type_text,
};
use common::{click, runtime, wait_role, wait_until};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use serde_json::{Value, json};
use wiremock::Mock;
use wiremock::matchers::{method, path};

fn available(mut title: Value, media: u64, user: u64) -> Value {
    title["mediaInfo"] = json!({
        "id": media, "tmdbId": title["id"], "status": 5, "serviceId": 1,
        "requests": [request(12, user, 5, &json!(null))]
    });
    title
}

#[test]
fn media_is_deleted_once_confirmed() {
    let outside = runtime();
    let seerr = outside.block_on(async {
        let seerr = seerr_server("3.5.2").await;
        feeds(&seerr).await;
        let trend = json!({ "id": 10, "title": "Trend" });
        let hit = json!({ "id": 11, "title": "Hit" });
        let show = json!({ "id": 12, "name": "Series" });
        let silent = Mock::given(method("DELETE"))
            .and(path("/api/v1/media/6/file"))
            .respond_with_err(|_: &wiremock::Request| Error::from(ErrorKind::ConnectionReset));
        for route in [
            answer("GET", "auth/me", 200, account(48)),
            answer("GET", "movie/10", 200, available(trend, 5, ACCOUNT)),
            answer("GET", "movie/11", 200, available(hit, 7, 99)),
            answer("GET", "tv/12", 200, available(show, 6, ACCOUNT)),
            answer("GET", "request", 200, request_page(&[])),
            answer("DELETE", "media/5/file", 204, json!(null)),
            answer("GET", &format!("user/{ACCOUNT}/quota"), 200, json!({})),
            silent,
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
            let delete = wait_role(window, "Delete media", AccessibleRole::Button).await?;
            click(window, &delete);
            let question = "Delete Trend and its files?";
            stage.wait(question).await?;
            stage.wait("This cannot be undone.").await?;
            type_text(window, "\n");
            wait_until("the dialog closed", || !stage.shows(question)).await?;
            stage.wait("Available").await?;

            click(window, &delete);
            stage.wait(question).await?;
            let confirm = ElementHandle::find_by_accessible_label(window, "Delete media")
                .last()
                .ok_or("no button to confirm")?;
            click(window, &confirm);
            click(window, &confirm);
            stage.wait("Deleted").await?;
            if stage.shows("Delete media") || stage.shows("Available") {
                return Err("the media shows as if it were still there".into());
            }

            stage.press("Back").await?;
            stage.press("Hit").await?;
            stage.wait("Available").await?;
            if stage.shows("Delete media") {
                return Err("the request of someone else can be deleted".into());
            }

            stage.press("Back").await?;
            stage.press("Series").await?;
            stage.press("Delete media").await?;
            stage.wait("Delete all of Series and its files?").await?;
            stage.confirm("Delete media").await?;
            stage
                .wait("Seerr did not answer: the deletion could not be confirmed.")
                .await?;
            stage.wait("Available").await?;
            wait_role(window, "Delete media", AccessibleRole::Button).await?;
            Ok(())
        },
    );
    let sent = outside.block_on(requests(&seerr));
    let deleted: Vec<&String> = sent.iter().filter(|l| l.starts_with("DELETE")).collect();
    assert_eq!(
        deleted,
        [
            "DELETE media/5/file?is4k=false",
            "DELETE media/6/file?is4k=false"
        ]
    );
}
