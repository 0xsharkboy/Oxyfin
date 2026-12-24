//! The desktop entry point: command line, windowing backend and what only a desktop has.

use std::cell::Cell;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

use oxyfin::run::Host;
use oxyfin::{App, AppWindow, launch};
use oxyfin_core::{Paths, TokenVault};
use slint::platform::WindowEvent;
use slint::{BackendSelector, ComponentHandle, LogicalSize, PhysicalSize};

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
pub fn main() -> ExitCode {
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

    let vault = if launch::enabled(std::env::var(launch::MEMORY_TOKENS_VAR).ok().as_deref()) {
        log::info!("tokens are kept in memory only");
        TokenVault::memory()
    } else {
        TokenVault::system(&paths)
    };
    oxyfin::run::run(paths, vault, &Desktop::default())
}

/// What the desktop adds to the shared start-up.
#[derive(Default)]
struct Desktop {
    fullscreen: Cell<bool>,
}

impl Host for Desktop {
    fn window_created(&self, window: &AppWindow) -> Result<(), Box<dyn std::error::Error>> {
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
                (Some((width, height)), Some(scale)) => {
                    window.window().set_size(PhysicalSize::new(
                        (width as f32 * scale).round() as u32,
                        (height as f32 * scale).round() as u32,
                    ))
                }
                (Some((width, height)), None) => window
                    .window()
                    .set_size(LogicalSize::new(width as f32, height as f32)),
                (None, _) => log::warn!("ignoring {}={value:?}", launch::WINDOW_SIZE_VAR),
            }
        }
        Ok(())
    }

    fn before_show(&self, app: &Rc<App>, window: &AppWindow) {
        app.start_discord();
        #[cfg(feature = "update-check")]
        match release_feed() {
            Ok(feed) => app.start_update_check(feed),
            Err(error) => log::warn!("cannot prepare the update check: {error}"),
        }
        let fullscreen =
            launch::fullscreen_requested(std::env::args_os().skip(1)) || app.start_fullscreen();
        window.window().set_fullscreen(fullscreen);
        self.fullscreen.set(fullscreen);
    }

    fn shown(&self, _: &Rc<App>, window: &AppWindow) {
        if self.fullscreen.get() {
            // Asked again once the event loop runs: the first configure of a Wayland window can undo it.
            let weak = window.as_weak();
            slint::Timer::single_shot(Duration::ZERO, move || {
                if let Some(window) = weak.upgrade() {
                    window.window().set_fullscreen(true);
                }
            });
        }
    }
}
