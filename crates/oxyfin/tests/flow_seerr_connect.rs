//! Settings: a recent Seerr server connects in one click with Quick Connect, and disconnects.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::seerr::{CODE, requests, secret, seerr_server, stage};
use common::{runtime, save_session, show_category, wait_until};
use oxyfin::logs::{LOG_FILE, log_dir};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, ResponseTemplate};

#[test]
fn quick_connect_connects_and_disconnects() {
    let outside = runtime();
    let seerr = Rc::new(outside.block_on(seerr_server("3.5.2")));
    // Another name than the Jellyfin server, to tell them apart in the copied logs.
    let address = seerr.uri().replace("127.0.0.1", "localhost");
    let authorize = Mock::given(method("POST"))
        .and(path("/QuickConnect/Authorize"))
        .and(query_param("code", CODE))
        .respond_with(ResponseTemplate::new(200).set_body_json(true))
        .expect(1);
    let server = Rc::clone(&seerr);
    let flow = stage(
        vec![authorize],
        |paths, vault, url| {
            save_session(paths, vault, url);
            let dir = log_dir(paths);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(LOG_FILE), "cannot reach localhost today\n").unwrap();
        },
        async move |stage| {
            if stage.shows("Requests") {
                return Err("the tab shows before connecting".into());
            }
            stage.open_integrations().await?;
            stage.write("Server address", &address).await?;
            stage.press("Connect").await?;
            stage.wait("Disconnect").await?;
            stage.wait("Requests").await?;
            if stage.shows("Connect") {
                return Err("a connected server still offers to connect".into());
            }
            let saved = stage.saved().ok_or("the connection is not saved")?;
            if saved.address != format!("{address}/") {
                return Err(format!("saved {}", saved.address));
            }

            let copied: Rc<RefCell<String>> = Rc::default();
            let clipboard = Rc::clone(&copied);
            stage.app.set_clipboard(move |_, text| {
                *clipboard.borrow_mut() = text.to_owned();
                true
            });
            show_category(&stage.window, "About").await?;
            stage.press("Copy logs").await?;
            wait_until("the copied logs", || !copied.borrow().is_empty()).await?;
            if !copied.borrow().contains("cannot reach <server> today") {
                return Err(format!("copied {}", copied.borrow()));
            }

            show_category(&stage.window, "Integrations").await?;
            stage.press("Disconnect").await?;
            stage.wait("Connect").await?;
            wait_until("the connection forgotten", || stage.saved().is_none()).await?;
            for _ in 0..200 {
                if requests(&server).await.contains(&"POST auth/logout".into()) {
                    return Ok(());
                }
                common::pause(std::time::Duration::from_millis(10)).await;
            }
            Err("Seerr was not told to sign out".into())
        },
    );
    assert_eq!(secret(&flow.vault, &flow.mock.uri()), None);
    flow.runtime.block_on(flow.mock.verify());
}
