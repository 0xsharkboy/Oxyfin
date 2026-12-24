//! The Android entry point of Oxyfin.
#![cfg(target_os = "android")]

use std::cell::RefCell;
use std::error::Error;
use std::rc::{Rc, Weak};

use oxyfin::run::Host;
use oxyfin::{App, AppWindow, Platform, launch, logs};
use oxyfin_core::{Paths, TokenVault};
use oxyfin_player::android;
use slint::ComponentHandle;
use slint::android::AndroidApp;
use slint::android::android_activity::{MainEvent, PollEvent};

thread_local! {
    /// The app of this thread, for the activity events that come before and after it.
    static APP: RefCell<Weak<App>> = const { RefCell::new(Weak::new()) };
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
fn android_main(activity: AndroidApp) {
    let started = android::init(&activity);
    let paths = paths(&activity);
    let console = android_logger::AndroidLogger::new(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("oxyfin"),
    );
    logs::init_with_console(
        paths.as_ref().map(logs::log_dir).as_deref(),
        Box::new(console),
    );
    std::panic::set_hook(Box::new(|info| log::error!("{info}")));
    log::info!("{} on {}", launch::version_line(), logs::system());
    if let Err(error) = started {
        log::error!("no hardware decoding: {error}");
    }

    let result = paths
        .ok_or_else(|| "Android gave no private storage".into())
        .and_then(|paths| run(activity, paths));
    if let Err(error) = result {
        log::error!("oxyfin failed to start: {error}");
    }
    log::logger().flush();
    // Android may call `android_main` again in this process, where Slint cannot start twice.
    std::process::exit(0);
}

/// Where the app keeps its files. Without a cache directory, a private one is used.
fn paths(activity: &AndroidApp) -> Option<Paths> {
    let files = activity.internal_data_path()?;
    let cache = android::cache_dir().unwrap_or_else(|| files.join("cache"));
    Some(Paths::in_app_storage(&files, &cache))
}

fn run(activity: AndroidApp, paths: Paths) -> Result<(), Box<dyn Error>> {
    slint::android::init_with_event_listener(activity, |event| {
        let app = APP.with_borrow(Weak::upgrade);
        match (event, app) {
            (PollEvent::Main(MainEvent::Pause), Some(app)) => app.suspend(),
            (PollEvent::Main(MainEvent::Resume { .. }), Some(app)) => app.resume(),
            _ => {}
        }
    })?;
    if let Some(model) = android::device_model() {
        App::set_device_name(model);
    }
    let vault = TokenVault::file(&paths);
    oxyfin::run::run(paths, vault, &Phone)
}

/// What a phone or a tablet adds to the shared start-up.
struct Phone;

impl Host for Phone {
    fn window_created(&self, window: &AppWindow) -> Result<(), Box<dyn Error>> {
        window.global::<Platform>().set_desktop(false);
        Ok(())
    }

    fn before_show(&self, app: &Rc<App>, _: &AppWindow) {
        app.set_awake_handler(android::keep_screen_on);
        app.set_leave_handler(android::leave);
        APP.set(Rc::downgrade(app));
    }
}
