//! Ctrl+F (Cmd+F on macOS, which Slint reports as control) opens the search from every screen of
//! a session, leaves the player first, and gives the focus back to the field of the search.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use oxyfin::screens::player;
use oxyfin::{AppWindow, Screen, TopBarPage};
use oxyfin_core::PlaybackCommand;
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, LogicalSize, SharedString};

fn send(window: &AppWindow, text: impl Into<SharedString>, pressed: bool) {
    let text = text.into();
    window.window().dispatch_event(if pressed {
        WindowEvent::KeyPressed { text }
    } else {
        WindowEvent::KeyReleased { text }
    });
}

fn press(window: &AppWindow, text: &str) {
    send(window, text, true);
    send(window, text, false);
}

fn control_f(window: &AppWindow) {
    send(window, Key::Control, true);
    press(window, "f");
    send(window, Key::Control, false);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(16));
}

#[test]
fn control_f_opens_the_search_from_any_screen_of_a_session() {
    i_slint_backend_testing::init_no_event_loop();
    let window = AppWindow::new().unwrap();
    window.window().set_size(LogicalSize::new(1280., 720.));
    window.show().unwrap();
    window
        .window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));

    let log = Rc::new(RefCell::new(Vec::new()));
    let recorder = Rc::clone(&log);
    player::bind(
        &window,
        Rc::new(move |command| {
            assert_eq!(command, PlaybackCommand::Stop);
            recorder.borrow_mut().push("stop");
        }),
    );
    let recorder = Rc::clone(&log);
    window.on_close_player(move || recorder.borrow_mut().push("close"));
    let recorder = Rc::clone(&log);
    window.on_open_tab(move |page| {
        assert_eq!(page, TopBarPage::Search);
        recorder.borrow_mut().push("search");
    });

    for screen in [Screen::SignIn, Screen::QuickConnect, Screen::Starting] {
        window.set_screen(screen);
        control_f(&window);
        assert!(log.borrow().is_empty(), "{screen:?} has no search");
    }

    for screen in [
        Screen::Home,
        Screen::Library,
        Screen::Movie,
        Screen::Series,
        Screen::Person,
        Screen::Collection,
        Screen::Settings,
        #[cfg(feature = "seerr")]
        Screen::Requests,
        #[cfg(feature = "seerr")]
        Screen::RequestList,
        #[cfg(feature = "seerr")]
        Screen::RequestTitle,
    ] {
        window.set_screen(screen);
        control_f(&window);
        assert_eq!(*log.borrow(), ["search"], "{screen:?}");
        log.borrow_mut().clear();
    }

    player::reset(&window);
    window.set_player_loading(false);
    window.set_screen(Screen::Player);
    control_f(&window);
    assert_eq!(*log.borrow(), ["stop", "close", "search"]);
    assert!(!window.window().is_fullscreen());
    log.borrow_mut().clear();

    window.set_screen(Screen::Search);
    let field = ElementHandle::find_by_accessible_label(&window, "Search titles")
        .find(|element| element.accessible_role() == Some(AccessibleRole::TextInput))
        .expect("the search field");
    press(&window, "a");
    assert_eq!(field.accessible_value().as_deref(), Some("a"));
    press(&window, &SharedString::from(Key::Tab));
    press(&window, "b");
    assert_eq!(field.accessible_value().as_deref(), Some("a"));
    control_f(&window);
    press(&window, "c");
    assert_eq!(field.accessible_value().as_deref(), Some("ac"));
    assert!(log.borrow().is_empty(), "the search is already shown");
}
