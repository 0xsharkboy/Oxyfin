//! The settings show one category at a time, picked in the sidebar with the mouse or the arrow
//! keys, or in a dropdown when the window is small, and open again on the last one shown.

mod common;

use common::playback_settings::open_settings;
use common::{click, exists, show_category, wait_role, wait_until};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use oxyfin::{AppWindow, Screen, SettingsCategory};
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, LogicalSize};

fn press(window: &AppWindow, key: Key) {
    let text = slint::SharedString::from(key);
    window
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window
        .window()
        .dispatch_event(WindowEvent::KeyReleased { text });
}

fn has(window: &AppWindow, label: &str, role: AccessibleRole) -> bool {
    ElementHandle::find_by_accessible_label(window, label)
        .any(|element| element.accessible_role() == Some(role))
}

async fn on(window: &AppWindow, category: SettingsCategory) -> Result<(), String> {
    wait_until(&format!("{category:?}"), || {
        window.get_settings_category() == category
    })
    .await
}

async fn leave(window: &AppWindow) -> Result<(), String> {
    press(window, Key::Escape);
    wait_until("the home screen", || window.get_screen() == Screen::Home).await
}

async fn reopen(window: &AppWindow) -> Result<(), String> {
    let settings = wait_role(window, "Settings", AccessibleRole::Button).await?;
    click(window, &settings);
    wait_until("the settings", || window.get_screen() == Screen::Settings).await
}

#[test]
fn categories_are_picked_and_remembered() {
    open_settings(async |window, _| {
        on(window, SettingsCategory::Account).await?;
        wait_role(window, "Sign out", AccessibleRole::Button).await?;
        if exists(window, "Buffer") || exists(window, "Clear cache") {
            return Err("another category shows beside the account".into());
        }
        let integrations = cfg!(any(feature = "discord", feature = "seerr"));
        if has(window, "Integrations", AccessibleRole::Tab) != integrations {
            return Err(format!("integrations built in: {integrations}"));
        }

        show_category(window, "Playback").await?;
        wait_role(window, "Remember per series", AccessibleRole::Button).await?;
        if exists(window, "Sign out") {
            return Err("the account stays beside the playback".into());
        }

        press(window, Key::DownArrow);
        on(window, SettingsCategory::Subtitles).await?;
        for _ in 0..5 {
            press(window, Key::DownArrow);
        }
        on(window, SettingsCategory::About).await?;
        wait_role(window, "Clear cache", AccessibleRole::Button).await?;
        press(window, Key::UpArrow);
        on(
            window,
            if integrations {
                SettingsCategory::Integrations
            } else {
                SettingsCategory::Subtitles
            },
        )
        .await?;
        show_category(window, "Playback").await?;

        leave(window).await?;
        reopen(window).await?;
        on(window, SettingsCategory::Playback).await?;
        wait_role(window, "Remember per series", AccessibleRole::Button).await?;

        // The entry holding the focus goes with the sidebar: the keys must still be heard.
        show_category(window, "Playback").await?;
        window.window().set_size(LogicalSize::new(760., 900.));
        wait_role(window, "Category: Playback", AccessibleRole::Button).await?;
        wait_until("the sidebar gone", || {
            !has(window, "Playback", AccessibleRole::Tab)
        })
        .await?;
        leave(window).await?;
        reopen(window).await?;

        let dropdown = wait_role(window, "Category: Playback", AccessibleRole::Button).await?;
        let below = wait_role(window, "Ask", AccessibleRole::Button).await?;
        if below.absolute_position().y < dropdown.absolute_position().y + dropdown.size().height {
            return Err("the pane runs under the dropdown".into());
        }
        for label in ["Remember per series", "Skip automatically", "1 GiB"] {
            let chip = wait_role(window, label, AccessibleRole::Button).await?;
            let end = chip.absolute_position().x + chip.size().width;
            if end > 760. - 48. {
                return Err(format!("{label} ends at {end}, past the pane"));
            }
        }
        click(window, &dropdown);
        let about = wait_role(window, "About", AccessibleRole::ListItem).await?;
        click(window, &about);
        on(window, SettingsCategory::About).await?;
        wait_role(window, "Clear cache", AccessibleRole::Button).await?;

        // Wide but too low for the sidebar, even without the integrations.
        window.window().set_size(LogicalSize::new(1280., 360.));
        wait_role(window, "Category: About", AccessibleRole::Button).await?;
        window.window().set_size(LogicalSize::new(1280., 900.));
        wait_role(window, "About", AccessibleRole::Tab).await?;
        leave(window).await
    });
}
