//! The system Back key closes what is open, then goes back one screen, and leaves the app from
//! the first one.

mod common;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use common::menu::{is_open, right_click, wait_menu};
use common::{
    click, fixture, json, mount_browse_basics, pause, run, save_session, start_with, wait_role,
    wait_until,
};
use i_slint_backend_testing::AccessibleRole;
use oxyfin::state::Msg;
use oxyfin::{AppWindow, Screen};
use slint::ComponentHandle;
use slint::platform::{Key, WindowEvent};
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer};

const EMPTY: &str = r#"{"Items":[],"TotalRecordCount":0,"StartIndex":0}"#;

async fn mount(mock: MockServer) -> MockServer {
    mount_browse_basics(&mock, EMPTY).await;
    Mock::given(method("GET"))
        .and(path("/Items"))
        .respond_with(json(fixture("items_movies")))
        .mount(&mock)
        .await;
    Mock::given(method("GET"))
        .and(path_regex(r"^/Items/[0-9a-f]{32}$"))
        .respond_with(json(fixture("item_movie")))
        .mount(&mock)
        .await;
    mock
}

/// Presses Back and lets the app answer it.
async fn back(window: &AppWindow) {
    let text: slint::SharedString = Key::Back.into();
    for event in [
        WindowEvent::KeyPressed { text: text.clone() },
        WindowEvent::KeyReleased { text },
    ] {
        window.window().dispatch_event(event);
    }
    pause(Duration::from_millis(50)).await;
}

fn expect(what: &str, holds: bool) -> Result<(), String> {
    holds.then_some(()).ok_or_else(|| what.to_owned())
}

#[test]
fn back_closes_what_is_open_then_goes_back_then_leaves() {
    let flow = start_with(mount, save_session);
    let window = flow.window.as_weak();
    let app = Rc::clone(&flow.app);
    let left = Rc::new(Cell::new(0));
    let count = Rc::clone(&left);
    app.set_leave_handler(move || count.set(count.get() + 1));

    run(&flow, async move {
        let window = window.upgrade().ok_or("window dropped")?;
        wait_until("the home screen", || window.get_screen() == Screen::Home).await?;
        back(&window).await;
        expect("Back does not leave from the home screen", left.take() == 1)?;

        let tab = wait_role(&window, "Movies", AccessibleRole::Tab).await?;
        click(&window, &tab);
        let card = wait_role(&window, "Test Movie (2020)", AccessibleRole::Button).await?;
        right_click(&window, &card);
        wait_menu(&window, "Test Movie (2020)").await?;
        back(&window).await;
        expect("Back leaves the menu open", !is_open(&window))?;
        expect("the menu closed with the screen", left.get() == 0)?;

        click(&window, &card);
        wait_until("the movie page", || window.get_screen() == Screen::Movie).await?;
        back(&window).await;
        expect(
            "Back does not leave the movie page",
            window.get_screen() == Screen::Library,
        )?;
        expect("Back left the app from the movie page", left.get() == 0)?;

        app.dispatch(Msg::OpenPlayer);
        wait_until("the player", || window.get_screen() == Screen::Player).await?;
        back(&window).await;
        wait_until("the player to close", || {
            window.get_screen() != Screen::Player
        })
        .await?;
        expect("Back left the app from the player", left.get() == 0)
    });
}
