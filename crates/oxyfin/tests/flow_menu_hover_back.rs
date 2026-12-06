//! A card whose context menu closes under the pointer is hovered again at once, without waiting
//! for the pointer to move.

mod common;

use common::menu::{is_open, right_click, wait_menu};
use common::person::press_escape;
use common::{fixture, mount_browse_basics, run, save_session, start_with, wait_role, wait_until};
use i_slint_backend_testing::AccessibleRole;
use oxyfin::Screen;
use slint::ComponentHandle;
use slint::platform::WindowEvent;
use wiremock::MockServer;

const TITLE: &str = "Test Show";

#[test]
fn a_card_is_hovered_again_once_its_menu_closes() {
    let flow = start_with(
        |mock: MockServer| async move {
            mount_browse_basics(&mock, &fixture("next_up_series")).await;
            mock
        },
        save_session,
    );
    let window = flow.window.as_weak();

    run(&flow, async move {
        let window = window.upgrade().ok_or("window dropped")?;
        wait_until("the home screen", || window.get_screen() == Screen::Home).await?;
        let card = wait_role(&window, TITLE, AccessibleRole::Button).await?;
        let at = card.absolute_position();
        window.window().dispatch_event(WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(at.x + 20., at.y + 20.),
        });
        if !window.get_content_held() {
            return Err("the hovered card holds nothing".into());
        }

        right_click(&window, &card);
        wait_menu(&window, TITLE).await?;
        // The menu takes the pointer, so the card loses its hover.
        window.window().dispatch_event(WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(at.x + 24., at.y + 24.),
        });
        press_escape(&window);
        if is_open(&window) {
            return Err("Escape left the menu open".into());
        }
        wait_until("the card hovered again", || window.get_content_held()).await
    });
}
