//! The system Back key before signing in: Quick Connect gives way to the sign-in form, whose
//! fields keep their text.

mod common;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use common::{pause, run, server, start, wait_role, wait_until};
use i_slint_backend_testing::AccessibleRole;
use oxyfin::{AppWindow, Screen, ServerState};
use slint::ComponentHandle;
use slint::platform::{Key, WindowEvent};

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

#[test]
fn back_returns_from_quick_connect_and_types_nothing() {
    let flow = start(|_| server());
    let window = flow.window.as_weak();
    let uri = flow.mock.uri();
    let left = Rc::new(Cell::new(0));
    let count = Rc::clone(&left);
    flow.app
        .set_leave_handler(move || count.set(count.get() + 1));

    run(&flow, async move {
        let window = window.upgrade().ok_or("window dropped")?;
        wait_until("the sign-in screen", || {
            window.get_screen() == Screen::SignIn
        })
        .await?;
        let field = wait_role(&window, "Server address", AccessibleRole::TextInput).await?;
        common::click(&window, &field);
        window
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: "a".into() });
        window
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text: "a".into() });
        if window.get_server_address() != "a" {
            return Err(format!("not typed: {:?}", window.get_server_address()));
        }
        back(&window).await;
        if window.get_server_address() != "a" {
            return Err(format!("typed: {:?}", window.get_server_address()));
        }
        if left.take() != 1 {
            return Err("Back does not leave from the sign-in screen".into());
        }

        window.invoke_server_changed(uri.as_str().into());
        wait_until("the server", || {
            window.get_server_status().state == ServerState::Found
        })
        .await?;
        window.invoke_open_quick_connect();
        wait_until("Quick Connect", || {
            window.get_screen() == Screen::QuickConnect
        })
        .await?;
        back(&window).await;
        if window.get_screen() != Screen::SignIn || left.get() != 0 {
            return Err(format!(
                "{:?} after Back, left {} times",
                window.get_screen(),
                left.get()
            ));
        }
        Ok(())
    });
}
