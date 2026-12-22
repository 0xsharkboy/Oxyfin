//! The seasons of a show: those taken cannot be picked, and the quota limits the others.

mod common;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use common::seerr::{
    ACCOUNT, answer, connected, doing, feeds, request_page, seerr_server, stage, turning,
};
use common::{click, runtime, wait_role, wait_until};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use oxyfin::{AppWindow, Screen};
use serde_json::{Value, json};
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, SharedString};

fn enabled(window: &AppWindow, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(window, label)
        .any(|element| element.accessible_enabled() == Some(true))
}

#[test]
fn seasons_are_picked_within_the_quota() {
    let outside = runtime();
    let seerr = outside.block_on(async {
        let seerr = seerr_server("3.5.2").await;
        feeds(&seerr).await;
        let asked = Arc::new(AtomicBool::new(false));
        let show = |third: u32| {
            json!({
                "id": 12, "name": "Series", "firstAirDate": "2020-01-01",
                "seasons": [
                    { "seasonNumber": 1, "name": "", "episodeCount": 8 },
                    { "seasonNumber": 2, "name": "", "episodeCount": 8 },
                    { "seasonNumber": 3, "name": "", "episodeCount": 10 },
                    { "seasonNumber": 4, "name": "", "episodeCount": 6 }
                ],
                "mediaInfo": {
                    "id": 5, "tmdbId": 12, "status": 4,
                    "seasons": [
                        { "seasonNumber": 1, "status": 5 },
                        { "seasonNumber": 2, "status": 3 },
                        { "seasonNumber": 3, "status": third }
                    ]
                }
            })
        };
        let quota = json!({ "movie": { "limit": 0 }, "tv": { "limit": 3, "used": 2, "days": 7 } });
        for route in [
            turning("GET", "tv/12", &asked, show(1), show(2)),
            answer("GET", "request", 200, request_page(&[])),
            doing("POST", "request", 201, &asked),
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
            stage.press("Series").await?;
            stage.wait("Partially available").await?;

            stage.press("Request more seasons").await?;
            stage.wait("Request Series").await?;
            let escape = SharedString::from(char::from(Key::Escape));
            window
                .window()
                .dispatch_event(WindowEvent::KeyPressed { text: escape });
            wait_until("the dialog closed", || !stage.shows("Request Series")).await?;
            if window.get_screen() != Screen::RequestTitle {
                return Err("Escape left the page".into());
            }

            stage.press("Request more seasons").await?;
            for label in ["Season 1", "Season 2"] {
                let line = wait_role(window, label, AccessibleRole::Checkbox).await?;
                click(window, &line);
                if enabled(window, label) {
                    return Err(format!("{label} can be picked"));
                }
            }
            if enabled(window, "Request 0 seasons") || !stage.shows("Request 0 seasons") {
                return Err("nothing is picked, yet the request can be sent".into());
            }
            for label in ["Season 3", "Season 4"] {
                let line = wait_role(window, label, AccessibleRole::Checkbox).await?;
                click(window, &line);
            }
            stage.wait("Only 1 more season with your quota").await?;
            if enabled(window, "Request 2 seasons") {
                return Err("more than the quota can be requested".into());
            }
            let fourth = wait_role(window, "Season 4", AccessibleRole::Checkbox).await?;
            click(window, &fourth);
            stage.press("Request 1 season").await?;
            wait_until("the dialog closed", || !stage.shows("Request Series")).await?;
            wait_until("the title read again", || {
                enabled(window, "Request more seasons")
            })
            .await?;
            stage.press("Request more seasons").await?;
            wait_role(window, "Season 3", AccessibleRole::Checkbox).await?;
            if enabled(window, "Season 3") {
                return Err("the season requested can be picked again".into());
            }
            Ok(())
        },
    );
    let received = outside
        .block_on(seerr.received_requests())
        .unwrap_or_default();
    let bodies: Vec<Value> = received
        .iter()
        .filter(|request| request.method.as_str() == "POST")
        .filter_map(|request| request.body_json().ok())
        .collect();
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[0]["mediaId"], 12);
    assert_eq!(bodies[0]["mediaType"], "tv");
    assert_eq!(bodies[0]["seasons"], json!([3]));
}
