//! A Seerr session that expired: the tab stays and signs in again in one click.

mod common;

use common::seerr::{
    account, answer, connected, feeds, my_request, requests, secret, seerr_server, stage,
};
use common::{runtime, wait_role};
use i_slint_backend_testing::AccessibleRole;
use serde_json::json;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, ResponseTemplate};

#[test]
fn an_expired_session_signs_in_again_from_the_tab() {
    let outside = runtime();
    let seerr = outside.block_on(async {
        let seerr = seerr_server("3.5.2").await;
        let me = ResponseTemplate::new(200).set_body_json(account(32));
        let new_session = Mock::given(method("GET"))
            .and(path("/api/v1/auth/me"))
            .and(header("cookie", "connect.sid=s%3Anew"))
            .respond_with(me)
            .with_priority(1);
        seerr.register(new_session).await;
        let refused = answer("GET", "auth/me", 403, json!({})).with_priority(2);
        seerr.register(refused).await;
        my_request(&seerr, 2).await;
        feeds(&seerr).await;
        seerr
    });
    let address = seerr.uri();
    let authorize = Mock::given(method("POST"))
        .and(path("/QuickConnect/Authorize"))
        .respond_with(ResponseTemplate::new(200).set_body_json(true));
    let flow = stage(
        vec![authorize],
        move |paths, vault, url| connected(paths, vault, url, &address),
        async move |stage| {
            stage.open_tab("Requests").await?;
            stage.wait("Sign in to Seerr again").await?;
            stage.press("Sign in").await?;
            stage.wait("Processing").await?;
            wait_role(&stage.window, "Trend", AccessibleRole::Button).await?;
            Ok(())
        },
    );
    assert_eq!(
        secret(&flow.vault, &flow.mock.uri()).as_deref(),
        Some("s%3Anew")
    );
    let received = outside.block_on(requests(&seerr));
    assert!(
        !received.contains(&"POST auth/logout".to_owned()),
        "{received:?}"
    );
}
