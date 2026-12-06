//! The title of the player's top bar is centred on its back button, alone or with the episode
//! line under it.

use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use oxyfin::screens::player;
use oxyfin::{AppWindow, Screen};
use oxyfin_core::PlaybackCommand;
use slint::platform::WindowEvent;
use slint::{ComponentHandle, LogicalSize};

fn player_window(title: &str, subtitle: &str) -> AppWindow {
    i_slint_backend_testing::init_no_event_loop();
    let window = AppWindow::new().unwrap_or_else(|err| panic!("cannot create the window: {err}"));
    window.window().set_size(LogicalSize::new(1280., 720.));
    window
        .show()
        .unwrap_or_else(|err| panic!("cannot show the window: {err}"));
    window
        .window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    player::bind(&window, std::rc::Rc::new(|_: PlaybackCommand| {}));
    player::reset(&window);
    player::enter(&window);
    window.set_screen(Screen::Player);
    window.set_player_title(title.into());
    window.set_player_subtitle(subtitle.into());
    window
}

fn find(window: &AppWindow, label: &str, role: AccessibleRole) -> ElementHandle {
    ElementHandle::find_by_accessible_label(window, label)
        .find(|element| element.accessible_role() == Some(role) && element.size().height > 0.)
        .unwrap_or_else(|| panic!("no {label}"))
}

fn top(element: &ElementHandle) -> f32 {
    element.absolute_position().y
}

fn bottom(element: &ElementHandle) -> f32 {
    element.absolute_position().y + element.size().height
}

#[test]
fn a_title_alone_is_centred_on_the_back_button() {
    let window = player_window("Ghost in the Shell", "");
    let back = find(&window, "Back", AccessibleRole::Button);
    let title = find(&window, "Ghost in the Shell", AccessibleRole::Text);
    let button = (top(&back) + bottom(&back)) / 2.;
    let text = (top(&title) + bottom(&title)) / 2.;
    assert!(
        (button - text).abs() <= 0.5,
        "the title is centred at {text}, the back button at {button}"
    );
}

#[test]
fn a_title_and_its_episode_line_are_centred_on_the_back_button() {
    let window = player_window("Serial Experiments Lain", "S01E01 \u{b7} Weird");
    let back = find(&window, "Back", AccessibleRole::Button);
    let title = find(&window, "Serial Experiments Lain", AccessibleRole::Text);
    let line = find(&window, "S01E01 \u{b7} Weird", AccessibleRole::Text);
    let button = (top(&back) + bottom(&back)) / 2.;
    let block = (top(&title) + bottom(&line)) / 2.;
    assert!(
        (button - block).abs() <= 0.5,
        "the title block is centred at {block}, the back button at {button}"
    );
}
