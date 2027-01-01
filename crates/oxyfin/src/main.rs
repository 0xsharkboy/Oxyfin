//! Oxyfin, a native Jellyfin desktop client.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::process::ExitCode;
use std::time::Duration;

use oxyfin::launch;
use oxyfin::{App, AppWindow};
use oxyfin_core::{Paths, TokenVault};
use slint::platform::WindowEvent;
use slint::winit_030::WinitWindowAccessor;
use slint::{BackendSelector, ComponentHandle, LogicalSize, PhysicalSize};

/// How long the exit waits for the sessions still shutting down.
const EXIT_GRACE: Duration = Duration::from_secs(3);
/// How long the window waits for the fallback fonts to be looked at.
const FONTS_GRACE: Duration = Duration::from_millis(300);

/// The feed the update check reads: GitHub, or the base address set in
/// [`launch::RELEASE_FEED_VAR`].
#[cfg(feature = "update-check")]
fn release_feed() -> Result<oxyfin_api::ReleaseFeed, Box<dyn std::error::Error>> {
    let version = env!("CARGO_PKG_VERSION");
    match std::env::var(launch::RELEASE_FEED_VAR) {
        Ok(base) => {
            log::info!("the update check reads {}", launch::RELEASE_FEED_VAR);
            Ok(oxyfin_api::ReleaseFeed::new(
                url::Url::parse(&base)?,
                version,
            )?)
        }
        Err(_) => Ok(oxyfin_api::ReleaseFeed::github(version)?),
    }
}

#[allow(clippy::print_stdout)]
fn main() -> ExitCode {
    if launch::version_requested(std::env::args_os().skip(1)) {
        println!("{}", launch::version_line());
        return ExitCode::SUCCESS;
    }
    let paths = Paths::from_system();
    oxyfin::logs::init(paths.as_ref().ok().map(oxyfin::logs::log_dir).as_deref());
    log::info!("{} on {}", launch::version_line(), oxyfin::logs::system());
    match paths.map_err(Into::into).and_then(run) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::error!("oxyfin failed to start: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(paths: Paths) -> Result<(), Box<dyn std::error::Error>> {
    // An explicit SLINT_BACKEND (headless agent runs) picks its own backend and renderer.
    if std::env::var("SLINT_BACKEND").map_or(true, |value| value.trim().is_empty()) {
        BackendSelector::new()
            .backend_name("winit".into())
            .renderer_name("femtovg".into())
            .require_opengl()
            .select()?;
    }

    // The runtime mostly waits on the network; decoding and disk work go to its blocking pool.
    let workers = std::thread::available_parallelism().map_or(2, |count| count.get().clamp(2, 4));
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .enable_all()
        .build()?;

    let vault = if launch::enabled(std::env::var(launch::MEMORY_TOKENS_VAR).ok().as_deref()) {
        log::info!("tokens are kept in memory only");
        TokenVault::memory()
    } else {
        TokenVault::system(&paths)
    };
    let window = AppWindow::new()?;
    let fonts = oxyfin::fonts::prefer_drawn_in_background();
    // Needs the platform set up by AppWindow::new(); it applies when the window is first shown.
    slint::set_xdg_app_id(oxyfin::APP_ID)?;
    let scale = std::env::var(launch::SCALE_FACTOR_VAR)
        .ok()
        .and_then(|value| {
            let scale = launch::scale_factor(&value);
            if scale.is_none() {
                log::warn!("ignoring {}={value:?}", launch::SCALE_FACTOR_VAR);
            }
            scale
        });
    if let Some(scale_factor) = scale {
        window
            .window()
            .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor });
    }
    if let Ok(value) = std::env::var(launch::WINDOW_SIZE_VAR) {
        match (launch::window_size(&value), scale) {
            // The headless backend keeps its physical size when the scale changes.
            (Some((width, height)), Some(scale)) => window.window().set_size(PhysicalSize::new(
                (width as f32 * scale).round() as u32,
                (height as f32 * scale).round() as u32,
            )),
            (Some((width, height)), None) => window
                .window()
                .set_size(LogicalSize::new(width as f32, height as f32)),
            (None, _) => log::warn!("ignoring {}={value:?}", launch::WINDOW_SIZE_VAR),
        }
    }
    let app = App::new(&window, runtime.handle().clone(), paths, vault)?;
    app.apply_language();
    app.read_mpv_version();
    #[cfg(feature = "mpv")]
    {
        let weak = std::rc::Rc::downgrade(&app);
        oxyfin::video::install(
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
    #[cfg(all(
        feature = "mpv",
        any(target_os = "linux", target_os = "windows", target_os = "macos")
    ))]
    app.start_inhibitor();
    app.start_integrations();
    #[cfg(feature = "update-check")]
    match release_feed() {
        Ok(feed) => app.start_update_check(feed),
        Err(error) => log::warn!("cannot prepare the update check: {error}"),
    }
    let fullscreen =
        launch::fullscreen_requested(std::env::args_os().skip(1)) || app.start_fullscreen();
    window.window().set_fullscreen(fullscreen);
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
    let weak = std::rc::Rc::downgrade(&app);
    let shown = window.clone_strong();
    slint::spawn_local(async move {
        // The native window is created once the event loop runs, after its first timers.
        if shown.window().winit_window().await.is_ok()
            && let Some(app) = weak.upgrade()
        {
            app.match_title_bar();
        }
    })?;
    if fullscreen {
        // Asked again once the event loop runs: the first configure of a Wayland window can undo it.
        let weak = window.as_weak();
        slint::Timer::single_shot(Duration::ZERO, move || {
            if let Some(window) = weak.upgrade() {
                window.window().set_fullscreen(true);
            }
        });
    }
    slint::run_event_loop_until_quit()?;
    if let Err(error) = window.hide() {
        log::warn!("cannot hide the window: {error}");
    }

    app.stop_integrations();
    let pending = app.take_pending_ends();
    runtime.block_on(async {
        let deadline = tokio::time::Instant::now() + EXIT_GRACE;
        #[cfg(all(
            feature = "mpv",
            any(target_os = "linux", target_os = "windows", target_os = "macos")
        ))]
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
