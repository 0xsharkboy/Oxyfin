//! Android ends the event loop without asking the window to close: the session must still be
//! closed, so that the server learns that the playback stopped.

mod common;

use std::rc::Rc;

use common::{mount_browse_basics, run, save_session, start_with, wait_until};
use oxyfin::Screen;
use slint::ComponentHandle;
use wiremock::MockServer;

const EMPTY: &str = r#"{"Items":[],"TotalRecordCount":0,"StartIndex":0}"#;

#[test]
fn a_loop_ended_by_the_system_closes_the_session() {
    let flow = start_with(
        |mock: MockServer| async move {
            mount_browse_basics(&mock, EMPTY).await;
            mock
        },
        save_session,
    );
    let window = flow.window.as_weak();
    let app = Rc::clone(&flow.app);

    run(&flow, async move {
        let window = window.upgrade().ok_or("window dropped")?;
        wait_until("the home screen", || window.get_screen() == Screen::Home).await?;

        let ends = app.take_pending_ends().len();
        if ends != 1 {
            return Err(format!("{ends} sessions to wait for instead of 1"));
        }
        let ends = app.take_pending_ends().len();
        if ends != 0 {
            return Err(format!("the session was closed twice ({ends})"));
        }
        Ok(())
    });
}
