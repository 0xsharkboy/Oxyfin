//! The seek bar shows how far the stream is buffered, for the playing item only.

use std::time::Duration;

use oxyfin::screens::player;
use oxyfin::{AppWindow, Screen};
use oxyfin_core::{PlaybackEvent, PlaybackTitle, Quality};
use slint::{ComponentHandle, LogicalSize};

#[test]
fn the_seek_bar_shows_the_buffered_range() {
    i_slint_backend_testing::init_no_event_loop();
    let window = AppWindow::new().unwrap();
    window.window().set_size(LogicalSize::new(1280., 720.));
    window.show().unwrap();
    player::bind(&window, std::rc::Rc::new(|_| {}));
    player::reset(&window);
    player::show_quality(&window, Quality::Original);
    window.set_screen(Screen::Player);
    player::apply(
        &window,
        PlaybackEvent::Ready {
            duration: Some(Duration::from_secs(100)),
            audio: Vec::new(),
            subtitles: Vec::new(),
            has_previous: true,
            has_next: false,
        },
    );
    player::apply(&window, PlaybackEvent::Position(Duration::from_secs(10)));
    player::apply(
        &window,
        PlaybackEvent::BufferedUntil(Duration::from_secs(40)),
    );
    assert_eq!(window.get_player_buffered(), 40.0);

    player::apply(
        &window,
        PlaybackEvent::Loading {
            item: "next".into(),
            title: PlaybackTitle {
                title: "Next".into(),
                series_name: None,
                episode_label: None,
                year: None,
                artwork: None,
            },
        },
    );
    assert_eq!(window.get_player_buffered(), 0.0);
}
