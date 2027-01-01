//! Theme of the interface: the settings switch it at once and save it, the player is dark whatever
//! it is, and a theme that cannot be saved is undone.

mod common;

use std::rc::Rc;
use std::sync::{Arc, Mutex};

use common::{
    click, mount_browse_basics, run, save_session, show_category, start_with, wait_role,
    wait_until, wait_visible,
};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use oxyfin::state::Msg;
use oxyfin::{AppWindow, Appearance, Screen};
use oxyfin_core::{Config, Paths, ThemeChoice};
use slint::{ComponentHandle, LogicalSize};
use wiremock::MockServer;

const EMPTY: &str = r#"{"Items":[],"TotalRecordCount":0,"StartIndex":0}"#;

type Shared = Arc<Mutex<Option<Paths>>>;

fn saved(paths: &Shared) -> Option<ThemeChoice> {
    let paths = paths.lock().ok()?.clone()?;
    Config::load_or_create(&paths)
        .ok()
        .map(|config| config.theme)
}

fn theme(window: &AppWindow) -> i32 {
    window.global::<Appearance>().get_theme()
}

fn checked(window: &AppWindow, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(window, label)
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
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
    let chip = wait_role(window, label, AccessibleRole::Button).await?;
    click(window, &chip);
    Ok(())
}

#[test]
fn the_theme_switches_at_once_is_saved_and_spares_the_player() {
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
    let app = Rc::clone(&flow.app);

    run(&flow, async move {
        let window = window.upgrade().ok_or("window dropped")?;
        let player_shown = || window.global::<Appearance>().get_player_shown();
        open_interface_settings(&window).await?;
        if theme(&window) != 0 || !checked(&window, "Dark") {
            return Err("the dark theme is not the default".into());
        }
        pick(&window, "Light").await?;
        wait_until("the light theme", || {
            theme(&window) == 1 && checked(&window, "Light")
        })
        .await?;
        wait_until("light saved", || saved(&paths) == Some(ThemeChoice::Light)).await?;

        window.invoke_close_settings();
        wait_until("the home screen again", || {
            window.get_screen() == Screen::Home
        })
        .await?;
        if player_shown() {
            return Err("the player is said shown on Home".into());
        }
        app.dispatch(Msg::OpenPlayer);
        wait_until("the player", || window.get_screen() == Screen::Player).await?;
        if !player_shown() {
            return Err("the player does not turn dark".into());
        }
        app.dispatch(Msg::ClosePlayer);
        wait_until("the home screen after the player", || {
            window.get_screen() == Screen::Home
        })
        .await?;
        if player_shown() || theme(&window) != 1 {
            return Err("the page is not light again after the player".into());
        }

        open_interface_settings(&window).await?;
        pick(&window, "Dark").await?;
        wait_until("the dark theme", || {
            theme(&window) == 0 && checked(&window, "Dark")
        })
        .await?;
        wait_until("dark saved", || saved(&paths) == Some(ThemeChoice::Dark)).await?;

        let folder = paths
            .lock()
            .ok()
            .and_then(|paths| Some(paths.as_ref()?.config_dir.clone()))
            .ok_or("no config folder")?;
        std::fs::remove_dir_all(&folder).map_err(|err| err.to_string())?;
        std::fs::write(&folder, "").map_err(|err| err.to_string())?;
        pick(&window, "Light").await?;
        wait_visible(&window, "Oxyfin could not read or save its settings.").await?;
        if theme(&window) != 0 || !checked(&window, "Dark") {
            return Err("the theme that was not saved still shows".into());
        }
        Ok(())
    });
}
