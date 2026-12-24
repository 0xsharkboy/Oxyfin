//! Start-up and orderly end of the application, shared by every platform.

use std::error::Error;
use std::rc::Rc;
use std::time::Duration;

use oxyfin_core::{Paths, TokenVault};
use slint::ComponentHandle;

use crate::{App, AppWindow};

/// How long the exit waits for the sessions still shutting down.
const EXIT_GRACE: Duration = Duration::from_secs(3);
/// How long the exit waits for the Discord activity to clear.
const DISCORD_GRACE: Duration = Duration::from_secs(1);
/// How long the window waits for the fallback fonts to be looked at.
const FONTS_GRACE: Duration = Duration::from_millis(300);

/// The file of the cache directory with the authorities mpv trusts, on macOS and Android.
pub const CA_FILE: &str = "tls-ca.pem";

/// What a platform adds to the shared start-up. Every method does nothing by default.
pub trait Host {
    /// The window exists and is not shown yet; the app does not exist yet.
    fn window_created(&self, _window: &AppWindow) -> Result<(), Box<dyn Error>> {
        Ok(())
    }

    /// The app exists and the window is about to show.
    fn before_show(&self, _app: &Rc<App>, _window: &AppWindow) {}

    /// The window was just shown.
    fn shown(&self, _app: &Rc<App>, _window: &AppWindow) {}
}

/// Runs the application until it quits, then waits for a bounded time for what is still ending.
/// The Slint platform must be chosen before.
pub fn run(paths: Paths, vault: TokenVault, host: &dyn Host) -> Result<(), Box<dyn Error>> {
    // The runtime mostly waits on the network; decoding and disk work go to its blocking pool.
    let workers = std::thread::available_parallelism().map_or(2, |count| count.get().clamp(2, 4));
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .enable_all()
        .build()?;

    let window = AppWindow::new()?;
    let fonts = crate::fonts::prefer_drawn_in_background();
    host.window_created(&window)?;
    let app = App::new(&window, runtime.handle().clone(), paths, vault)?;
    app.apply_language();
    app.read_mpv_version();
    #[cfg(feature = "mpv")]
    {
        let weak = Rc::downgrade(&app);
        crate::video::install(
            &window,
            app.video_source(),
            runtime.handle().clone(),
            move |id| {
                let weak = weak.clone();
                // Leaves the rendering notifier before touching the window.
                slint::Timer::single_shot(Duration::ZERO, move || {
                    if let Some(app) = weak.upgrade() {
                        app.video_failed(id);
                    }
                });
            },
        )?;
    }
    #[cfg(all(target_os = "linux", feature = "mpv"))]
    app.start_inhibitor();
    host.before_show(&app, &window);
    if let Some(fonts) = fonts
        && !fonts.wait(FONTS_GRACE)
    {
        log::warn!("the window shows before the fallback fonts are all looked at");
    }
    window.show()?;
    #[cfg(all(
        feature = "mpv",
        any(target_os = "linux", target_os = "windows", target_os = "macos")
    ))]
    app.start_media_session();
    host.shown(&app, &window);
    slint::run_event_loop_until_quit()?;
    if let Err(error) = window.hide() {
        log::warn!("cannot hide the window: {error}");
    }

    if let Some(discord) = app.take_discord() {
        discord.shutdown(DISCORD_GRACE);
    }
    let pending = app.take_pending_ends();
    runtime.block_on(async {
        let deadline = tokio::time::Instant::now() + EXIT_GRACE;
        #[cfg(all(target_os = "linux", feature = "mpv"))]
        if let Some(inhibitor) = app.take_inhibitor()
            && tokio::time::timeout_at(deadline, inhibitor.release())
                .await
                .is_err()
        {
            log::warn!("the screen inhibition was not released before exit");
        }
        for task in pending {
            if tokio::time::timeout_at(deadline, task).await.is_err() {
                log::warn!("a session did not finish shutting down before exit");
                break;
            }
        }
    });
    drop(app);
    runtime.shutdown_timeout(Duration::from_millis(500));
    Ok(())
}
