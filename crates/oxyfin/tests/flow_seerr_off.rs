//! Nothing is sent to a Seerr server before the user connects one, nor ever by a build without
//! the integration, whose settings do not name it.

mod common;

use common::seerr::{connected, requests, seerr_server, stage};
use common::{runtime, save_session, show_category};

#[test]
fn seerr_is_silent_until_connected() {
    let built_in = cfg!(feature = "seerr");
    let outside = runtime();
    let seerr = outside.block_on(seerr_server("3.5.2"));
    let address = seerr.uri();
    let _flow = stage(
        Vec::new(),
        move |paths, vault, url| {
            if built_in {
                save_session(paths, vault, url);
            } else {
                connected(paths, vault, url, &address);
            }
        },
        async move |stage| {
            stage.open_settings().await?;
            stage.wait("Sign out").await?;
            if stage.shows("Integrations") {
                show_category(&stage.window, "Integrations").await?;
            } else if cfg!(any(feature = "discord", feature = "seerr")) {
                return Err("no category for the integrations".into());
            }
            if stage.shows("Seerr") != built_in || stage.shows("Server address") != built_in {
                return Err(format!("built in: {built_in}, but the settings differ"));
            }
            Ok(())
        },
    );
    assert_eq!(outside.block_on(requests(&seerr)), Vec::<String>::new());
}
