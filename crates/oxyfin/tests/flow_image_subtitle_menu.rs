//! The subtitle menu of a conversion offers the image subtitles the server
//! draws into the picture, and picking one sends its stream.

mod common;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use common::click;
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use oxyfin::screens::player;
use oxyfin::{AppWindow, Screen};
use oxyfin_core::{PlaybackCommand, PlaybackEvent, SubtitleOption};
use slint::platform::WindowEvent;
use slint::{ComponentHandle, LogicalSize};

fn option(window: &AppWindow, label: &str) -> ElementHandle {
    ElementHandle::find_by_accessible_label(window, label)
        .find(|element| element.accessible_role() == Some(AccessibleRole::ListItem))
        .unwrap_or_else(|| panic!("no menu option labelled {label}"))
}

fn subtitle(index: i32, label: &str, language: &str, selected: bool) -> SubtitleOption {
    SubtitleOption {
        index,
        label: label.to_owned(),
        language: Some(language.to_owned()),
        forced: false,
        external: false,
        selected,
    }
}

#[test]
fn an_image_subtitle_of_a_conversion_is_offered_and_sent() {
    i_slint_backend_testing::init_no_event_loop();
    let window = AppWindow::new().unwrap();
    window.window().set_size(LogicalSize::new(1280., 900.));
    window.show().unwrap();
    window
        .window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));

    let sent = Rc::new(RefCell::new(Vec::new()));
    let recorder = Rc::clone(&sent);
    player::bind(
        &window,
        Rc::new(move |command| recorder.borrow_mut().push(command)),
    );
    player::reset(&window);
    window.set_screen(Screen::Player);
    player::apply(
        &window,
        PlaybackEvent::Ready {
            duration: Some(Duration::from_secs(30)),
            audio: Vec::new(),
            subtitles: vec![
                subtitle(0, "English - PGSSUB", "eng", true),
                subtitle(1, "French - DVDSUB", "fre", false),
            ],
            has_previous: false,
            has_next: false,
        },
    );

    let open = ElementHandle::find_by_accessible_label(&window, "Audio and subtitles")
        .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .unwrap();
    click(&window, &open);
    let burned = option(&window, "English - PGSSUB eng");
    assert_eq!(burned.accessible_item_selected(), Some(true));
    click(&window, &option(&window, "French - DVDSUB fre"));

    assert_eq!(
        *sent.borrow(),
        vec![PlaybackCommand::SelectSubtitle(Some(1))]
    );
}
