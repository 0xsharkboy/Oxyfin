//! A video the player cannot decode offers a conversion in the notice; a conversion that still
//! shows no picture is told without an offer, until another item loads.
#![cfg(feature = "mpv")]

mod common;

use std::rc::Rc;

use common::{click, run, start, wait_role, wait_until};
use i_slint_backend_testing::AccessibleRole;
use oxyfin::{Message, NoticeAction};
use oxyfin_core::{PlaybackEvent, PlaybackTitle};
use slint::ComponentHandle;

#[test]
fn a_video_that_cannot_be_decoded_offers_a_conversion() {
    let flow = start(|mock| async { mock });
    let window = flow.window.as_weak();
    let app = Rc::clone(&flow.app);

    run(&flow, async move {
        let window = window.upgrade().ok_or("window dropped")?;
        app.show_playback(PlaybackEvent::VideoUndecodable { convertible: true });
        let notice = window.get_notice();
        if !notice.visible
            || notice.message != Message::VideoUndecodable
            || notice.action != NoticeAction::ConvertVideo
            || !notice.dismissible
        {
            return Err(format!("no offer: {notice:?}"));
        }
        let convert = wait_role(&window, "Convert", AccessibleRole::Button).await?;
        click(&window, &convert);
        wait_until("the offer to leave", || !window.get_notice().visible).await?;

        app.show_playback(PlaybackEvent::VideoUndecodable { convertible: false });
        let notice = window.get_notice();
        if !notice.visible
            || notice.message != Message::VideoStillUndecodable
            || notice.action != NoticeAction::None
        {
            return Err(format!("no error: {notice:?}"));
        }
        app.show_playback(PlaybackEvent::Loading {
            item: "0000000000000000000000000000000b".into(),
            title: PlaybackTitle {
                title: "Other".into(),
                series_name: None,
                episode_label: None,
                year: None,
                artwork: None,
            },
        });
        if window.get_notice().visible {
            return Err("the error stayed for another item".into());
        }
        Ok(())
    });
}
