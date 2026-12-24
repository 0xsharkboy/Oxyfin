//! Leaving the app pauses what plays and never lets anything start behind its back; the screen
//! stays on only while an item plays.
#![cfg(feature = "mpv")]

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{mount_browse_basics, run, save_session, start_with, wait_until};
use oxyfin::Screen;
use oxyfin::state::Msg;
use oxyfin_core::{PlaybackCommand, PlaybackEvent, PlaybackTitle};
use slint::ComponentHandle;
use wiremock::MockServer;

const EMPTY: &str = r#"{"Items":[],"TotalRecordCount":0,"StartIndex":0}"#;

fn loading() -> PlaybackEvent {
    PlaybackEvent::Loading {
        item: "0000000000000000000000000000000b".into(),
        title: PlaybackTitle {
            title: "Movie".into(),
            series_name: None,
            episode_label: None,
            year: None,
            artwork: None,
        },
    }
}

fn ready() -> PlaybackEvent {
    PlaybackEvent::Ready {
        duration: None,
        audio: Vec::new(),
        subtitles: Vec::new(),
        has_previous: true,
        has_next: false,
    }
}

/// Fails with `what` unless exactly `expected` was recorded, then forgets it.
fn expect<T: PartialEq + std::fmt::Debug>(
    what: &str,
    record: &RefCell<Vec<T>>,
    expected: &[T],
) -> Result<(), String> {
    let found = record.take();
    if found == expected {
        return Ok(());
    }
    Err(format!("{what}: {found:?} instead of {expected:?}"))
}

#[test]
fn leaving_pauses_the_playback_and_lets_the_screen_sleep() {
    let flow = start_with(
        |mock: MockServer| async move {
            mount_browse_basics(&mock, EMPTY).await;
            mock
        },
        save_session,
    );
    let window = flow.window.as_weak();
    let app = Rc::clone(&flow.app);
    let sent = Rc::new(RefCell::new(Vec::new()));
    let recorder = Rc::clone(&sent);
    app.set_playback_observer(move |command| recorder.borrow_mut().push(command.clone()));
    let awake = Rc::new(RefCell::new(Vec::new()));
    let recorder = Rc::clone(&awake);
    app.set_awake_handler(move |on| recorder.borrow_mut().push(on));

    run(&flow, async move {
        let window = window.upgrade().ok_or("window dropped")?;
        wait_until("the home screen", || window.get_screen() == Screen::Home).await?;

        app.suspend();
        app.resume();
        expect("left from the home screen", &sent, &[])?;

        app.dispatch(Msg::OpenPlayer);
        app.show_playback(loading());
        app.show_playback(ready());
        expect("playing", &awake, &[true])?;
        app.suspend();
        expect(
            "left while playing",
            &sent,
            &[
                PlaybackCommand::CancelNextUp,
                PlaybackCommand::SetPaused(true),
            ],
        )?;
        app.show_playback(PlaybackEvent::Paused(true));
        expect("paused", &awake, &[false])?;
        app.resume();
        expect("came back", &sent, &[])?;

        app.show_playback(loading());
        app.suspend();
        sent.take();
        app.show_playback(ready());
        expect(
            "loaded behind the app's back",
            &sent,
            &[PlaybackCommand::SetPaused(true)],
        )?;
        app.show_playback(PlaybackEvent::Paused(true));
        app.resume();
        app.show_playback(loading());
        app.show_playback(ready());
        expect("loaded in front", &sent, &[])?;

        app.show_playback(PlaybackEvent::Paused(false));
        awake.take();
        app.show_playback(PlaybackEvent::Paused(true));
        app.show_playback(PlaybackEvent::Paused(false));
        expect("paused then played", &awake, &[false, true])?;
        app.dispatch(Msg::ClosePlayer);
        wait_until("the player to close", || {
            window.get_screen() != Screen::Player
        })
        .await?;
        expect("left the player screen", &awake, &[false])
    });
}
