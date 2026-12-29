//! Settings: a Seerr server without Quick Connect asks for the Jellyfin password, once.

mod common;

use std::sync::Mutex;

use common::seerr::{PASSWORD, requests, secret, seerr_server, stage};
use common::{runtime, save_session};

static LINES: Mutex<String> = Mutex::new(String::new());

struct Recorder;

impl log::Log for Recorder {
    fn enabled(&self, _: &log::Metadata<'_>) -> bool {
        true
    }

    fn log(&self, record: &log::Record<'_>) {
        if let Ok(mut lines) = LINES.lock() {
            lines.push_str(&format!("{}\n", record.args()));
        }
    }

    fn flush(&self) {}
}

#[test]
fn an_older_server_takes_the_password() {
    log::set_logger(&Recorder).unwrap();
    log::set_max_level(log::LevelFilter::Debug);
    let outside = runtime();
    let seerr = outside.block_on(seerr_server("3.3.0"));
    let address = seerr.uri();
    let flow = stage(Vec::new(), save_session, async move |stage| {
        stage.open_integrations().await?;
        stage.write("Server address", &address).await?;
        stage.press("Connect").await?;
        let field = "Jellyfin password for oxyfin";
        stage.wait(field).await?;
        stage
            .wait("This address is not encrypted: your password will be sent in clear text.")
            .await?;
        stage.write(field, "wrong one").await?;
        stage.press("Sign in").await?;
        stage.wait("Wrong password.").await?;
        stage.write(field, PASSWORD).await?;
        stage.press("Sign in").await?;
        stage.wait("Disconnect").await?;
        let config = std::fs::read_to_string(stage.paths.config_dir.join("config.json"))
            .map_err(|error| error.to_string())?;
        if config.contains(PASSWORD) {
            return Err("the password is in the configuration".into());
        }
        Ok(())
    });
    assert_eq!(
        secret(&flow.vault, &flow.mock.uri()).as_deref(),
        Some("s%3Anew")
    );
    let received = outside.block_on(requests(&seerr));
    assert!(
        !received.iter().any(|line| line.contains("quickconnect")),
        "{received:?}"
    );
    let lines = LINES.lock().unwrap();
    assert!(!lines.contains(PASSWORD) && !lines.contains("s%3Anew"));
}
