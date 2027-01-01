//! A saved theme applies before anyone signs in.

mod common;

use common::{run, server, start_with, wait_until};
use oxyfin::{Appearance, Screen};
use oxyfin_core::{Config, ThemeChoice};
use slint::ComponentHandle;

#[test]
fn a_saved_theme_applies_before_signing_in() {
    let flow = start_with(
        |_| server(),
        |paths, _, _| {
            let mut config = Config::load_or_create(paths)
                .unwrap_or_else(|err| panic!("cannot create the config: {err}"));
            config.theme = ThemeChoice::Light;
            config
                .save(paths)
                .unwrap_or_else(|err| panic!("cannot save the config: {err}"));
        },
    );
    let window = flow.window.as_weak();
    run(&flow, async move {
        let window = window.upgrade().ok_or("window dropped")?;
        wait_until("the sign-in screen", || {
            window.get_screen() == Screen::SignIn
        })
        .await?;
        let theme = window.global::<Appearance>().get_theme();
        if theme != 1 {
            return Err(format!("theme {theme} before signing in"));
        }
        Ok(())
    });
}
