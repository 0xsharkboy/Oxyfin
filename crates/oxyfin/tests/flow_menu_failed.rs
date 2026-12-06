//! When the server cannot tell the next episode of a series, its context menu says so and
//! keeps the rows the card decides.

mod common;

use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use common::menu::choose;
use common::series_menu::{Gate, KNOWN, bones_shown, mount, open_series_menu, rows};
use common::{click, run, save_session, start_with, wait_role, wait_until};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use oxyfin::Screen;
use slint::ComponentHandle;
use wiremock::ResponseTemplate;

#[test]
fn a_failed_answer_is_told_and_the_known_rows_stay() {
    let flow = start_with(
        move |mock| {
            mount(
                mock,
                Gate::default(),
                ResponseTemplate::new(500),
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

        open_series_menu(&window).await?;
        wait_until("the notice of the failure", || {
            ElementHandle::find_by_accessible_label(&window, "Some actions could not be loaded")
                .any(|element| element.size().height > 0.)
        })
        .await?;
        if rows(&window) != KNOWN || bones_shown(&window) {
            return Err(format!("rows after the failure: {:?}", rows(&window)));
        }
        choose(&window, "Details")?;
        wait_until("the series page", || window.get_screen() == Screen::Series).await?;
        Ok(())
    });
}
