//! The context menu shows at once, headed with the card, while the row it leaves to the server
//! is still asked for; a click outside closes it then, and the late answer opens nothing.

mod common;

use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use common::menu::{is_open, right_click, wait_menu};
use common::series_menu::{Gate, KNOWN, TITLE, mount, panel, rows};
use common::{
    click, click_at, fixture, json, pause, run, save_session, start_with, wait_role, wait_until,
};
use i_slint_backend_testing::AccessibleRole;
use oxyfin::Screen;
use slint::{ComponentHandle, LogicalPosition};

const ANSWER: Duration = Duration::from_millis(800);

#[test]
fn the_menu_shows_at_once_and_closes_before_its_rows_come() {
    let flow = start_with(
        move |mock| {
            mount(
                mock,
                Gate::default(),
                json(fixture("next_up_series")).set_delay(ANSWER),
                Arc::new(AtomicUsize::new(0)),
            )
        },
        save_session,
    );
    let window = flow.window.as_weak();

    run(&flow, async move {
        let window = window.upgrade().ok_or("window dropped")?;
        wait_until("the home screen", || window.get_screen() == Screen::Home).await?;
        let tab = wait_role(&window, "Shows", AccessibleRole::Tab).await?;
        click(&window, &tab);
        let card = wait_role(&window, TITLE, AccessibleRole::Button).await?;

        right_click(&window, &card);
        pause(Duration::from_millis(50)).await;
        if panel(&window).is_none() {
            return Err("nothing shows while the play row is asked for".into());
        }
        if rows(&window) != KNOWN {
            return Err(format!("rows before the answer: {:?}", rows(&window)));
        }

        click_at(&window, LogicalPosition::new(1200., 700.));
        if is_open(&window) || panel(&window).is_some() {
            return Err("a click outside leaves the waiting menu open".into());
        }
        if window.get_screen() != Screen::Library {
            return Err("the click closing the menu reached the page".into());
        }
        pause(ANSWER + Duration::from_millis(300)).await;
        if is_open(&window) || panel(&window).is_some() {
            return Err("the late answer opened the menu again".into());
        }

        right_click(&window, &card);
        let rows = wait_menu(&window, TITLE).await?;
        if rows.first().map(String::as_str) != Some("Resume S02E05") {
            return Err(format!("rows once answered: {rows:?}"));
        }
        Ok(())
    });
}
