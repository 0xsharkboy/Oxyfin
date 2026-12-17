//! A video the player cannot decode offers a conversion in the notice, which comes back after
//! a notice shown over it and leaves with the playback; a conversion that still shows no picture
//! is told without an offer, until another item loads.
#![cfg(feature = "mpv")]

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{click, run, start, wait_role, wait_until};
use i_slint_backend_testing::AccessibleRole;
use oxyfin::{Message, NoticeAction};
use oxyfin_core::{PlaybackCommand, PlaybackEvent, PlaybackTitle, QUALITIES};
use slint::ComponentHandle;

fn loading() -> PlaybackEvent {
    PlaybackEvent::Loading {
        item: "0000000000000000000000000000000b".into(),
        title: PlaybackTitle {
            title: "Other".into(),
            series_name: None,
            episode_label: None,
            year: None,
            artwork: None,
        },
    }
}

#[test]
fn a_video_that_cannot_be_decoded_offers_a_conversion() {
    let flow = start(|mock| async { mock });
    let window = flow.window.as_weak();
    let app = Rc::clone(&flow.app);
    let sent = Rc::new(RefCell::new(Vec::new()));
    let recorder = Rc::clone(&sent);
    app.set_playback_observer(move |command| recorder.borrow_mut().push(command.clone()));

    run(&flow, async move {
        let window = window.upgrade().ok_or("window dropped")?;
        let offered = || {
            let notice = window.get_notice();
            notice.visible
                && notice.message == Message::VideoUndecodable
                && notice.action == NoticeAction::ConvertVideo
                && notice.dismissible
        };
        app.show_playback(PlaybackEvent::VideoUndecodable { convertible: true });
        if !offered() {
            return Err(format!("no offer: {:?}", window.get_notice()));
        }

        // Another notice takes the banner; the offer comes back once it is closed.
        app.show_playback(PlaybackEvent::LowerQualityAdvised(QUALITIES[3]));
        if window.get_notice().message != Message::SlowStream {
            return Err(format!("no advice: {:?}", window.get_notice()));
        }
        let close = wait_role(&window, "Close", AccessibleRole::Button).await?;
        click(&window, &close);
        wait_until("the offer to come back", offered).await?;

        let convert = wait_role(&window, "Convert", AccessibleRole::Button).await?;
        click(&window, &convert);
        wait_until("the offer to leave", || !window.get_notice().visible).await?;
        if !sent.borrow().contains(&PlaybackCommand::ConvertVideo) {
            return Err(format!("not sent: {:?}", sent.borrow()));
        }

        app.show_playback(PlaybackEvent::VideoUndecodable { convertible: false });
        let notice = window.get_notice();
        if !notice.visible
            || notice.message != Message::VideoStillUndecodable
            || notice.action != NoticeAction::None
        {
            return Err(format!("no error: {notice:?}"));
        }
        app.show_playback(loading());
        if window.get_notice().visible {
            return Err("the error stayed for another item".into());
        }

        // Leaving the playback withdraws the offer for good.
        app.show_playback(PlaybackEvent::VideoUndecodable { convertible: true });
        app.show_playback(PlaybackEvent::Stopped);
        if window.get_notice().visible {
            return Err(format!("the offer stayed: {:?}", window.get_notice()));
        }
        Ok(())
    });
}
