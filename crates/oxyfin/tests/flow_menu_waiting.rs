//! The context menu of a series opens with the rows the card already decides while its next
//! episode is still asked for: they can be chosen before the server answers, and the play row
//! comes with the answer.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::menu::{choose, wait_menu};
use common::series_menu::{Gate, TITLE, bones_shown, mount, open_series_menu, rows};
use common::{
    click, click_at, fixture, json, run, save_session, start_with, wait_role, wait_until,
};
use i_slint_backend_testing::AccessibleRole;
use oxyfin::Screen;
use slint::{ComponentHandle, LogicalPosition};

#[test]
fn rows_known_from_the_card_work_before_the_server_answers() {
    let gate = Gate::default();
    gate.close();
    let favorites = Arc::new(AtomicUsize::new(0));
    let (held, posted) = (gate.clone(), Arc::clone(&favorites));
    let flow = start_with(
        move |mock| mount(mock, held, json(fixture("next_up_series")), posted),
        save_session,
    );
    let window = flow.window.as_weak();

    run(&flow, async move {
        let window = window.upgrade().ok_or("window dropped")?;
        wait_until("the home screen", || window.get_screen() == Screen::Home).await?;
        let tab = wait_role(&window, "Shows", AccessibleRole::Tab).await?;
        click(&window, &tab);

        let asked = gate.asked();
        open_series_menu(&window).await?;
        wait_until("the next episode asked for", || gate.asked() > asked).await?;
        if !bones_shown(&window) {
            return Err("the play row waiting for the server shows no bones".into());
        }
        choose(&window, "Add to favorites")?;
        wait_until("the favorite request", || {
            favorites.load(Ordering::SeqCst) == 1
        })
        .await?;

        gate.open();
        let card = wait_role(&window, TITLE, AccessibleRole::Button).await?;
        common::menu::right_click(&window, &card);
        let rows_once_answered = wait_menu(&window, TITLE).await?;
        if rows_once_answered.first().map(String::as_str) != Some("Resume S02E05")
            || rows_once_answered.last().map(String::as_str) != Some("Details")
        {
            return Err(format!("rows once answered: {rows_once_answered:?}"));
        }
        if bones_shown(&window) {
            return Err("bones are left once the server answered".into());
        }
        click_at(&window, LogicalPosition::new(1200., 700.));
        if !rows(&window).is_empty() {
            return Err("the menu stays open".into());
        }
        Ok(())
    });
}
