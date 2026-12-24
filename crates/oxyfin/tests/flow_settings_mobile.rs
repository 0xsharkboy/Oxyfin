//! Off the desktop, the settings leave out what only a desktop has.

mod common;

use common::playback_settings::{chips, open_settings};
use common::wait_until;
use i_slint_backend_testing::ElementHandle;
use oxyfin::{AppWindow, Platform};
use slint::ComponentHandle;

const DESKTOP_ONLY: [&str; 4] = [
    "Start in fullscreen",
    "Integrations",
    "Discord",
    "Open folder",
];

fn shows(window: &AppWindow, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(window, label).any(|element| element.size().height > 0.)
}

#[test]
fn the_desktop_settings_show_only_on_a_desktop() {
    open_settings(async |window, _| {
        wait_until("the desktop settings", || {
            DESKTOP_ONLY.iter().all(|label| shows(window, label))
        })
        .await?;

        window.global::<Platform>().set_desktop(false);
        wait_until("the desktop settings to leave", || {
            !DESKTOP_ONLY.iter().any(|label| shows(window, label))
        })
        .await?;
        if chips(window, "Copy logs").is_empty() {
            return Err("the logs cannot be copied any more".into());
        }
        Ok(())
    });
}
