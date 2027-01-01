//! Accent color of the interface: the settings switch it at once and save it, and a color that
//! cannot be saved is undone.

mod common;

use std::sync::{Arc, Mutex};

use common::{
    click, mount_browse_basics, run, save_session, show_category, start_with, wait_role,
    wait_until, wait_visible,
};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use oxyfin::{AppWindow, Appearance, Screen};
use oxyfin_core::{AccentColor, Config, Paths};
use slint::{ComponentHandle, LogicalSize};
use wiremock::MockServer;

const EMPTY: &str = r#"{"Items":[],"TotalRecordCount":0,"StartIndex":0}"#;

type Shared = Arc<Mutex<Option<Paths>>>;

fn saved(paths: &Shared) -> Option<AccentColor> {
    let paths = paths.lock().ok()?.clone()?;
    Config::load_or_create(&paths)
        .ok()
        .map(|config| config.accent)
}

fn accent(window: &AppWindow) -> i32 {
    window.global::<Appearance>().get_accent()
}

fn checked(window: &AppWindow, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(window, label)
        .find(|element| element.accessible_role() == Some(AccessibleRole::RadioButton))
        .and_then(|element| element.accessible_checked())
        .unwrap_or(false)
}

async fn open_interface_settings(window: &AppWindow) -> Result<(), String> {
    wait_until("the home screen", || window.get_screen() == Screen::Home).await?;
    let settings = wait_role(window, "Settings", AccessibleRole::Button).await?;
    click(window, &settings);
    wait_until("the settings", || window.get_screen() == Screen::Settings).await?;
    show_category(window, "Interface").await
}

async fn pick(window: &AppWindow, label: &str) -> Result<(), String> {
    let swatch = wait_role(window, label, AccessibleRole::RadioButton).await?;
    click(window, &swatch);
    Ok(())
}

#[test]
fn the_accent_changes_at_once_and_is_saved_or_undone() {
    let paths: Shared = Arc::new(Mutex::new(None));
    let keep = Arc::clone(&paths);
    let flow = start_with(
        |mock: MockServer| async move {
            mount_browse_basics(&mock, EMPTY).await;
            mock
        },
        move |paths, vault, url| {
            save_session(paths, vault, url);
            if let Ok(mut slot) = keep.lock() {
                *slot = Some(paths.clone());
            }
        },
    );
    flow.window
        .window()
        .set_size(LogicalSize::new(1280., 1400.));
    let window = flow.window.as_weak();

    run(&flow, async move {
        let window = window.upgrade().ok_or("window dropped")?;
        open_interface_settings(&window).await?;
        if accent(&window) != 0 || !checked(&window, "Cyan") {
            return Err("cyan is not the default accent".into());
        }
        pick(&window, "Peach").await?;
        wait_until("the peach accent", || {
            accent(&window) == 4 && checked(&window, "Peach")
        })
        .await?;
        wait_until("peach saved", || saved(&paths) == Some(AccentColor::Peach)).await?;

        let folder = paths
            .lock()
            .ok()
            .and_then(|paths| Some(paths.as_ref()?.config_dir.clone()))
            .ok_or("no config folder")?;
        std::fs::remove_dir_all(&folder).map_err(|err| err.to_string())?;
        std::fs::write(&folder, "").map_err(|err| err.to_string())?;
        pick(&window, "Blue").await?;
        wait_visible(&window, "Oxyfin could not read or save its settings.").await?;
        if accent(&window) != 4 || !checked(&window, "Peach") {
            return Err("the accent that was not saved still shows".into());
        }
        Ok(())
    });
}
