//! The player shortcuts show what they changed over the video, and raising the volume unmutes.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use oxyfin::screens::player;
use oxyfin::{AppWindow, Screen};
use oxyfin_core::{Chapter, PlaybackCommand, PlaybackEvent};
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize};

type Sent = Rc<RefCell<Vec<PlaybackCommand>>>;

#[allow(clippy::unwrap_used)]
fn player_window() -> (AppWindow, Sent) {
    i_slint_backend_testing::init_no_event_loop();
    let window = AppWindow::new().unwrap();
    window.window().set_size(LogicalSize::new(1280., 720.));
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
            duration: Some(Duration::from_secs(180)),
            audio: Vec::new(),
            subtitles: Vec::new(),
            has_previous: false,
            has_next: false,
        },
    );
    player::apply(&window, PlaybackEvent::Volume(50.0));
    (window, sent)
}

fn press(window: &AppWindow, text: impl Into<slint::SharedString>) {
    let text = text.into();
    window
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window
        .window()
        .dispatch_event(WindowEvent::KeyReleased { text });
}

fn wheel(window: &AppWindow, delta_y: f32) {
    let position = LogicalPosition::new(640., 300.);
    window
        .window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    window
        .window()
        .dispatch_event(WindowEvent::PointerScrolled {
            position,
            delta_x: 0.,
            delta_y,
        });
}

/// The feedback over the video with this label.
fn feedback(window: &AppWindow, label: &str) -> Option<ElementHandle> {
    ElementHandle::find_by_accessible_label(window, label)
        .find(|element| element.accessible_role() == Some(AccessibleRole::Text))
}

fn shown(window: &AppWindow, label: &str) -> bool {
    feedback(window, label).is_some()
}

fn chapters(names: &[&str]) -> Vec<Chapter> {
    names
        .iter()
        .zip(0..)
        .map(|(name, minute)| Chapter {
            start: Duration::from_secs(60 * minute),
            name: (*name).to_owned(),
            image: None,
        })
        .collect()
}

#[test]
fn the_volume_keys_show_the_volume() {
    let (window, _) = player_window();
    press(&window, Key::UpArrow);
    assert!(shown(&window, "Volume: 55%"));
    press(&window, Key::DownArrow);
    assert!(shown(&window, "Volume: 50%"));
}

#[test]
fn the_mute_key_shows_the_sound_state_at_once() {
    let (window, sent) = player_window();
    press(&window, "m");
    assert!(shown(&window, "Volume: Muted"));
    press(&window, "m");
    assert!(shown(&window, "Volume: 50%"));
    assert_eq!(
        *sent.borrow(),
        [
            PlaybackCommand::SetMuted(true),
            PlaybackCommand::SetMuted(false)
        ]
    );
}

#[test]
fn quick_speed_steps_add_up_and_show_the_speed() {
    let (window, sent) = player_window();
    press(&window, "]");
    press(&window, "]");
    assert_eq!(
        *sent.borrow(),
        [
            PlaybackCommand::SetSpeed(1.25),
            PlaybackCommand::SetSpeed(1.5)
        ],
        "the second step starts from the first"
    );
    assert!(shown(&window, "Speed: 1.5×"));
    press(&window, "[");
    press(&window, "[");
    assert!(shown(&window, "Speed: Normal"));
}

#[test]
fn the_chapter_keys_show_the_chapter() {
    let (window, _) = player_window();
    let long = "A very long chapter title ".repeat(20);
    player::apply(
        &window,
        PlaybackEvent::Chapters(chapters(&["Opening", "", &long])),
    );
    press(&window, Key::PageDown);
    assert!(shown(&window, "Chapter: 2"), "an unnamed one is numbered");
    press(&window, Key::PageUp);
    assert!(shown(&window, "Chapter: Opening"));

    press(&window, Key::PageDown);
    press(&window, Key::PageDown);
    let pill = feedback(&window, &format!("Chapter: {long}")).expect("the long title shows");
    let left = pill.absolute_position().x;
    assert!(
        left >= 0. && left + pill.size().width <= 1280.,
        "the title stays inside the window"
    );
}

#[test]
fn the_chapter_keys_show_nothing_without_chapters() {
    let (window, _) = player_window();
    press(&window, Key::PageDown);
    assert!(!shown(&window, "Chapter: 0"));
}

#[test]
fn raising_the_volume_unmutes_and_lowering_it_does_not() {
    let (window, sent) = player_window();
    let raise: [fn(&AppWindow); 2] = [
        |window| press(window, Key::UpArrow),
        |window| wheel(window, 60.),
    ];
    for raise in raise {
        player::apply(&window, PlaybackEvent::Volume(50.0));
        player::apply(&window, PlaybackEvent::Muted(true));
        sent.borrow_mut().clear();
        press(&window, Key::DownArrow);
        wheel(&window, -60.);
        assert!(window.get_player_muted());
        raise(&window);
        assert!(!window.get_player_muted());
        assert_eq!(
            *sent.borrow(),
            [
                PlaybackCommand::SetVolume(45.0),
                PlaybackCommand::SetVolume(40.0),
                PlaybackCommand::SetMuted(false),
                PlaybackCommand::SetVolume(45.0),
            ]
        );
    }
}

#[test]
fn raising_the_volume_slider_unmutes() {
    let (window, sent) = player_window();
    player::apply(&window, PlaybackEvent::Muted(true));
    let slider = ElementHandle::find_by_accessible_label(&window, "Volume")
        .find(|element| element.accessible_role() == Some(AccessibleRole::Slider))
        .expect("the volume slider");
    slider.set_accessible_value("20");
    assert!(window.get_player_muted());
    slider.set_accessible_value("80");
    assert!(!window.get_player_muted());
    assert_eq!(
        *sent.borrow(),
        [
            PlaybackCommand::SetVolume(20.0),
            PlaybackCommand::SetMuted(false),
            PlaybackCommand::SetVolume(80.0),
        ]
    );
}
