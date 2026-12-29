//! The update check: asked once at startup, run at most once a day while allowed, and its
//! announcement shown until closed.
//!
//! The testing backend starts once per process and some scenarios launch the app twice on one
//! configuration, so this binary has its own harness: the scenarios run in turn on the main
//! thread.

mod common;

use std::cell::RefCell;
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::{click, mount_browse_basics, pause, save_session, wait_role, wait_until};
use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use oxyfin::{App, AppWindow, Message, NoticeAction, Screen};
use oxyfin_api::ReleaseFeed;
use oxyfin_core::{Config, MemoryStore, Paths, SecretStore, TokenVault, UpdateCheck, account_key};
use slint::{ComponentHandle, LogicalSize};
use tempfile::TempDir;
use tokio::runtime::Runtime;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

const EMPTY: &str = r#"{"Items":[],"TotalRecordCount":0,"StartIndex":0}"#;
const RELEASES: &str = "/repos/0xsharkboy/Oxyfin/releases";
const RUNNING: &str = env!("CARGO_PKG_VERSION");
const TOKEN: &str = "5dabe43042264dc4960513e5e30552e3";
/// How long a scenario waits before telling that something did not happen.
const SETTLE: Duration = Duration::from_millis(600);

type Scenario = fn() -> Result<(), String>;

fn main() -> ExitCode {
    let filter = std::env::args().skip(1).find(|arg| !arg.starts_with('-'));
    let scenarios: [(&str, Scenario); 11] = [
        ("asks_once_then_remembers_no", asks_once_then_remembers_no),
        ("yes_checks_and_announces", yes_checks_and_announces),
        (
            "closing_the_announcement_remembers_the_version",
            closing_the_announcement_remembers_the_version,
        ),
        ("no_request_within_a_day", no_request_within_a_day),
        (
            "update_notice_waits_for_a_free_banner",
            update_notice_waits_for_a_free_banner,
        ),
        (
            "switch_off_drops_a_check_in_flight",
            switch_off_drops_a_check_in_flight,
        ),
        (
            "failed_check_retries_next_launch",
            failed_check_retries_next_launch,
        ),
        (
            "waiting_announcement_checks_again_next_launch",
            waiting_announcement_checks_again_next_launch,
        ),
        (
            "up_to_date_tells_the_settings",
            up_to_date_tells_the_settings,
        ),
        (
            "switch_off_drops_the_announcement",
            switch_off_drops_the_announcement,
        ),
        (
            "a_replaced_question_comes_back",
            a_replaced_question_comes_back,
        ),
    ];
    i_slint_backend_testing::init_integration_test_with_system_time();
    let mut failed = Vec::new();
    let mut ran = 0;
    for (name, scenario) in scenarios {
        if filter
            .as_deref()
            .is_some_and(|filter| !name.contains(filter))
        {
            continue;
        }
        ran += 1;
        let outcome = catch_unwind(AssertUnwindSafe(scenario))
            .unwrap_or_else(|_| Err("the scenario panicked".to_owned()));
        match outcome {
            Ok(()) => eprintln!("test {name} ... ok"),
            Err(error) => {
                eprintln!("test {name} ... FAILED: {error}");
                failed.push(name);
            }
        }
    }
    eprintln!(
        "test result: {}. {} passed; {} failed",
        if failed.is_empty() { "ok" } else { "FAILED" },
        ran - failed.len(),
        failed.len()
    );
    if failed.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The version one patch above the running one.
fn next_version() -> String {
    let mut parts: Vec<u64> = RUNNING
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect();
    if let Some(patch) = parts.last_mut() {
        *patch += 1;
    }
    parts
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(".")
}

fn release_url(version: &str) -> String {
    format!("https://github.com/0xsharkboy/Oxyfin/releases/tag/v{version}")
}

/// A feed listing the release one patch above the running version.
fn newer() -> ResponseTemplate {
    listing(&next_version())
}

/// A feed listing `version`.
fn listing(version: &str) -> ResponseTemplate {
    let body = format!(
        r#"[{{"tag_name":"v{version}","html_url":"{}","draft":false,"prerelease":false}}]"#,
        release_url(version)
    );
    ResponseTemplate::new(200).set_body_raw(body, "application/json")
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Answers with `answer` and counts the requests.
struct Counted {
    answer: ResponseTemplate,
    count: Arc<AtomicUsize>,
}

impl Respond for Counted {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        self.count.fetch_add(1, Ordering::SeqCst);
        self.answer.clone()
    }
}

/// What a scenario keeps across its launches: one signed-in configuration, a Jellyfin server,
/// a release feed and the release pages opened.
struct World {
    runtime: Runtime,
    jellyfin: MockServer,
    feed: MockServer,
    requests: Arc<AtomicUsize>,
    paths: Paths,
    keyring: Arc<MemoryStore>,
    file: Arc<MemoryStore>,
    opened: Rc<RefCell<Vec<String>>>,
    _dir: TempDir,
}

impl World {
    /// A signed-in configuration whose release feed answers with `answer`.
    fn new(answer: ResponseTemplate) -> World {
        let runtime = common::runtime();
        let requests = Arc::new(AtomicUsize::new(0));
        let counted = Counted {
            answer,
            count: Arc::clone(&requests),
        };
        let (jellyfin, feed) = runtime.block_on(async {
            let jellyfin = MockServer::start().await;
            mount_browse_basics(&jellyfin, EMPTY).await;
            let feed = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path(RELEASES))
                .respond_with(counted)
                .mount(&feed)
                .await;
            (jellyfin, feed)
        });
        let (dir, paths) = common::paths();
        let keyring = Arc::new(MemoryStore::default());
        let file = Arc::new(MemoryStore::default());
        save_session(
            &paths,
            &TokenVault::new(keyring.clone(), file.clone()),
            &jellyfin.uri(),
        );
        World {
            runtime,
            jellyfin,
            feed,
            requests,
            paths,
            keyring,
            file,
            opened: Rc::default(),
            _dir: dir,
        }
    }

    /// Moves the saved token from the keyring to the private file, as when the keyring failed.
    fn token_in_file(&self) -> Result<(), String> {
        let account = account_key(&format!("{}/", self.jellyfin.uri()), common::USER_ID);
        self.file
            .set(&account, TOKEN)
            .map_err(|error| error.to_string())?;
        self.keyring
            .delete(&account)
            .map_err(|error| error.to_string())
    }

    /// Makes the server reject the session once `delay` passed, as when the token was revoked.
    fn reject_session_after(&self, delay: Duration) {
        let rejection = Mock::given(method("GET"))
            .and(path("/Users/Me"))
            .respond_with(ResponseTemplate::new(401).set_delay(delay))
            .with_priority(1);
        self.runtime.block_on(self.jellyfin.register(rejection));
    }

    fn change(&self, change: impl FnOnce(&mut Config)) -> Result<(), String> {
        let mut config = saved(&self.paths)?;
        change(&mut config);
        config.save(&self.paths).map_err(|error| error.to_string())
    }

    /// Requests the feed received.
    fn requests(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }

    /// Starts the app on the configuration, as a launch would.
    fn launch(&self) -> Result<Launch, String> {
        let window = AppWindow::new().map_err(|error| format!("no window: {error}"))?;
        let _ = slint::select_bundled_translation("en");
        let vault = TokenVault::new(self.keyring.clone(), self.file.clone());
        let app = App::new(
            &window,
            self.runtime.handle().clone(),
            self.paths.clone(),
            vault,
        )
        .map_err(|error| format!("no app: {error}"))?;
        app.set_discovery_targets(Vec::new());
        app.set_prefetch(false);
        let opened = Rc::clone(&self.opened);
        app.set_link_opener(move |url| {
            opened.borrow_mut().push(url.to_owned());
            true
        });
        let base = url::Url::parse(&format!("{}/", self.feed.uri()))
            .map_err(|error| format!("bad feed address: {error}"))?;
        let feed = ReleaseFeed::new(base, RUNNING).map_err(|error| format!("no feed: {error}"))?;
        app.start_update_check(feed);
        // Tall enough for the About section of the settings, which ends the page.
        window.window().set_size(LogicalSize::new(1280., 3000.));
        window
            .show()
            .map_err(|error| format!("cannot show the window: {error}"))?;
        Ok(Launch { window, _app: app })
    }

    /// Launches the app and runs `scenario` with it on the event loop.
    fn run<Fut>(&self, scenario: impl FnOnce(Launch) -> Fut) -> Result<(), String>
    where
        Fut: Future<Output = Result<(), String>> + 'static,
    {
        let future = scenario(self.launch()?);
        let _guard = self.runtime.enter();
        let outcome = Rc::new(RefCell::new(None));
        let slot = Rc::clone(&outcome);
        slint::spawn_local(async move {
            *slot.borrow_mut() = Some(future.await);
            let _ = slint::quit_event_loop();
        })
        .map_err(|error| format!("cannot spawn the scenario: {error}"))?;
        // Unlike `run_event_loop`, hiding the window of a launch does not end the loop.
        slint::run_event_loop_until_quit()
            .map_err(|error| format!("event loop failed: {error}"))?;
        outcome
            .take()
            .unwrap_or_else(|| Err("the scenario did not finish".to_owned()))
    }
}

fn saved(paths: &Paths) -> Result<Config, String> {
    Config::load_or_create(paths).map_err(|error| format!("cannot read the config: {error}"))
}

/// A running app, whose window closes when it is dropped.
struct Launch {
    window: AppWindow,
    _app: Rc<App>,
}

impl Launch {
    async fn home(&self) -> Result<(), String> {
        wait_until("the home screen", || {
            self.window.get_screen() == Screen::Home
        })
        .await
    }

    fn shows(&self, message: Message) -> bool {
        let notice = self.window.get_notice();
        notice.visible && notice.message == message
    }

    async fn wait_notice(&self, message: Message) -> Result<(), String> {
        wait_until(&format!("the notice {message:?}"), || self.shows(message)).await
    }

    /// Fails when a notice shows once things settled.
    async fn no_notice(&self, when: &str) -> Result<(), String> {
        pause(SETTLE).await;
        let notice = self.window.get_notice();
        if notice.visible {
            return Err(format!("{when}, the banner shows {notice:?}"));
        }
        Ok(())
    }

    /// The visible button labelled `label` inside the notice banner.
    fn banner_button(&self, label: &str) -> Result<ElementHandle, String> {
        let banner = ElementHandle::find_by_accessible_label(&self.window, "Notice")
            .find(|element| element.accessible_role() == Some(AccessibleRole::Groupbox))
            .ok_or("no notice banner")?;
        let (top, height) = (banner.absolute_position().y, banner.size().height);
        ElementHandle::find_by_accessible_label(&self.window, label)
            .find(|element| {
                let y = element.absolute_position().y;
                element.accessible_role() == Some(AccessibleRole::Button)
                    && element.size().height > 0.
                    && y >= top
                    && y <= top + height
            })
            .ok_or_else(|| format!("no {label} button in the notice banner"))
    }

    async fn open_settings(&self) -> Result<(), String> {
        let settings = wait_role(&self.window, "Settings", AccessibleRole::Button).await?;
        click(&self.window, &settings);
        wait_until("the settings", || {
            self.window.get_screen() == Screen::Settings
        })
        .await?;
        common::show_category(&self.window, "About").await
    }

    /// The chip labelled `label` on the row of the update check.
    fn switch_chip(&self, label: &str) -> Result<ElementHandle, String> {
        let row = ElementHandle::find_by_accessible_label(&self.window, "Check for updates")
            .find(|element| element.size().height > 0.)
            .ok_or("no update check setting")?;
        let top = row.absolute_position().y;
        ElementHandle::find_by_accessible_label(&self.window, label)
            .find(|chip| {
                let y = chip.absolute_position().y;
                chip.accessible_role() == Some(AccessibleRole::Button)
                    && chip.size().height > 0.
                    && y >= top - 8.
                    && y <= top + 40.
            })
            .ok_or_else(|| format!("no {label} chip next to the update check setting"))
    }

    fn switched_on(&self) -> bool {
        self.switch_chip("On")
            .ok()
            .and_then(|chip| chip.accessible_checked())
            .unwrap_or(false)
    }
}

impl Drop for Launch {
    fn drop(&mut self) {
        let _ = self.window.hide();
    }
}

fn asks_once_then_remembers_no() -> Result<(), String> {
    let world = World::new(newer());
    let paths = world.paths.clone();
    world.run(|launch| async move {
        launch.home().await?;
        launch.wait_notice(Message::UpdateCheckQuestion).await?;
        let notice = launch.window.get_notice();
        if notice.dismissible || notice.action != NoticeAction::EnableUpdateCheck {
            return Err(format!("the question shows as {notice:?}"));
        }
        launch.banner_button("Yes")?;
        click(&launch.window, &launch.banner_button("No")?);
        wait_until("the question gone", || !launch.window.get_notice().visible).await?;
        let choice = saved(&paths)?.update_check;
        if choice != UpdateCheck::Off {
            return Err(format!("No saved {choice:?}"));
        }
        Ok(())
    })?;
    world.run(|launch| async move {
        launch.home().await?;
        launch.no_notice("at the next launch").await
    })?;
    match world.requests() {
        0 => Ok(()),
        count => Err(format!("the feed got {count} requests after No")),
    }
}

fn yes_checks_and_announces() -> Result<(), String> {
    let world = World::new(newer());
    let next = next_version();
    let paths = world.paths.clone();
    let opened = Rc::clone(&world.opened);
    world.run(|launch| async move {
        launch.home().await?;
        launch.wait_notice(Message::UpdateCheckQuestion).await?;
        click(&launch.window, &launch.banner_button("Yes")?);
        launch.wait_notice(Message::UpdateAvailable).await?;
        let notice = launch.window.get_notice();
        if notice.detail != next.as_str()
            || !notice.dismissible
            || notice.action != NoticeAction::OpenUpdate
        {
            return Err(format!("the announcement shows as {notice:?}"));
        }
        let config = saved(&paths)?;
        if config.update_check != UpdateCheck::On || config.last_update_check.is_none() {
            return Err(format!(
                "Yes saved {:?} checked at {:?}",
                config.update_check, config.last_update_check
            ));
        }
        click(&launch.window, &launch.banner_button("Download")?);
        wait_until("the release page opened", || !opened.borrow().is_empty()).await?;
        if *opened.borrow() != [release_url(&next)] {
            return Err(format!("Download opened {:?}", opened.borrow()));
        }
        Ok(())
    })?;
    match world.requests() {
        1 => Ok(()),
        count => Err(format!("the feed got {count} requests after Yes")),
    }
}

fn closing_the_announcement_remembers_the_version() -> Result<(), String> {
    let world = World::new(newer());
    world.change(|config| config.update_check = UpdateCheck::On)?;
    let next = next_version();
    let paths = world.paths.clone();
    world.run(|launch| async move {
        launch.home().await?;
        launch.wait_notice(Message::UpdateAvailable).await?;
        launch.open_settings().await?;
        let version = format!("Oxyfin {RUNNING} \u{b7} {next} available");
        wait_until("the version row telling the new version", || {
            common::exists(&launch.window, &version)
        })
        .await?;
        if !launch.shows(Message::UpdateAvailable) {
            return Err("the settings hid the announcement".into());
        }
        click(&launch.window, &launch.banner_button("Close")?);
        wait_until("the announcement gone", || {
            !launch.window.get_notice().visible
        })
        .await?;
        let dismissed = saved(&paths)?.dismissed_update;
        if dismissed.as_deref() != Some(next.as_str()) {
            return Err(format!("closing saved {dismissed:?}"));
        }
        Ok(())
    })?;
    world.change(|config| config.last_update_check = None)?;
    let requests = Arc::clone(&world.requests);
    world.run(|launch| async move {
        launch.home().await?;
        wait_until("the second check", || requests.load(Ordering::SeqCst) == 2).await?;
        launch.no_notice("once the version was closed").await
    })
}

fn no_request_within_a_day() -> Result<(), String> {
    let world = World::new(newer());
    world.change(|config| {
        config.update_check = UpdateCheck::On;
        config.last_update_check = Some(now() - 3600);
    })?;
    world.run(|launch| async move {
        launch.home().await?;
        launch.no_notice("an hour after a check").await
    })?;
    match world.requests() {
        0 => Ok(()),
        count => Err(format!("the feed got {count} requests within a day")),
    }
}

fn update_notice_waits_for_a_free_banner() -> Result<(), String> {
    let world = World::new(newer());
    world.token_in_file()?;
    world.run(|launch| async move {
        launch.home().await?;
        launch.wait_notice(Message::FileTokenWarning).await?;
        pause(SETTLE).await;
        if !launch.shows(Message::FileTokenWarning) {
            return Err(format!(
                "the warning gave way to {:?}",
                launch.window.get_notice()
            ));
        }
        click(&launch.window, &launch.banner_button("Close")?);
        launch.wait_notice(Message::UpdateCheckQuestion).await
    })
}

fn switch_off_drops_a_check_in_flight() -> Result<(), String> {
    let delay = Duration::from_secs(2);
    let world = World::new(newer().set_delay(delay));
    world.change(|config| config.update_check = UpdateCheck::On)?;
    let paths = world.paths.clone();
    let requests = Arc::clone(&world.requests);
    world.run(|launch| async move {
        launch.home().await?;
        wait_until("the check", || requests.load(Ordering::SeqCst) == 1).await?;
        launch.open_settings().await?;
        wait_until("the update check shown on", || launch.switched_on()).await?;
        click(&launch.window, &launch.switch_chip("Off")?);
        wait_until("the update check saved off", || {
            saved(&paths).is_ok_and(|config| config.update_check == UpdateCheck::Off)
        })
        .await?;
        pause(delay).await;
        launch.no_notice("once a check answered after Off").await?;
        if saved(&paths)?.last_update_check.is_some() {
            return Err("a check answered after Off was recorded".into());
        }
        let version = format!("Oxyfin {RUNNING}");
        if !common::exists(&launch.window, &version) {
            return Err("the version row tells the dropped answer".into());
        }
        Ok(())
    })
}

fn failed_check_retries_next_launch() -> Result<(), String> {
    let world = World::new(ResponseTemplate::new(403));
    world.change(|config| config.update_check = UpdateCheck::On)?;
    let paths = world.paths.clone();
    let requests = Arc::clone(&world.requests);
    world.run(|launch| async move {
        launch.home().await?;
        wait_until("the check", || requests.load(Ordering::SeqCst) == 1).await?;
        launch.no_notice("after a failed check").await?;
        if saved(&paths)?.last_update_check.is_some() {
            return Err("a failed check was recorded".into());
        }
        Ok(())
    })?;
    let requests = Arc::clone(&world.requests);
    world.run(|launch| async move {
        launch.home().await?;
        wait_until("a check at the next launch", || {
            requests.load(Ordering::SeqCst) == 2
        })
        .await
    })
}

fn waiting_announcement_checks_again_next_launch() -> Result<(), String> {
    let world = World::new(newer());
    world.token_in_file()?;
    world.change(|config| config.update_check = UpdateCheck::On)?;
    let paths = world.paths.clone();
    let requests = Arc::clone(&world.requests);
    world.run(|launch| async move {
        launch.home().await?;
        launch.wait_notice(Message::FileTokenWarning).await?;
        wait_until("the check", || requests.load(Ordering::SeqCst) == 1).await?;
        pause(SETTLE).await;
        if !launch.shows(Message::FileTokenWarning) {
            return Err(format!(
                "the warning gave way to {:?}",
                launch.window.get_notice()
            ));
        }
        if saved(&paths)?.last_update_check.is_some() {
            return Err("a check whose announcement never showed was recorded".into());
        }
        Ok(())
    })?;
    let requests = Arc::clone(&world.requests);
    world.run(|launch| async move {
        launch.home().await?;
        wait_until("a check at the next launch", || {
            requests.load(Ordering::SeqCst) == 2
        })
        .await
    })
}

fn up_to_date_tells_the_settings() -> Result<(), String> {
    let world = World::new(listing(RUNNING));
    world.change(|config| config.update_check = UpdateCheck::On)?;
    let paths = world.paths.clone();
    let requests = Arc::clone(&world.requests);
    world.run(|launch| async move {
        launch.home().await?;
        wait_until("the check", || requests.load(Ordering::SeqCst) == 1).await?;
        launch.open_settings().await?;
        let version = format!("Oxyfin {RUNNING} \u{b7} Up to date");
        wait_until("the version row telling it is up to date", || {
            common::exists(&launch.window, &version)
        })
        .await?;
        launch.no_notice("when up to date").await?;
        if saved(&paths)?.last_update_check.is_none() {
            return Err("an up to date answer was not recorded".into());
        }
        Ok(())
    })
}

fn switch_off_drops_the_announcement() -> Result<(), String> {
    let world = World::new(newer());
    world.token_in_file()?;
    world.change(|config| config.update_check = UpdateCheck::On)?;
    let paths = world.paths.clone();
    let requests = Arc::clone(&world.requests);
    world.run(|launch| async move {
        launch.home().await?;
        launch.wait_notice(Message::FileTokenWarning).await?;
        wait_until("the check", || requests.load(Ordering::SeqCst) == 1).await?;
        pause(SETTLE).await;
        launch.open_settings().await?;
        wait_until("the update check shown on", || launch.switched_on()).await?;
        click(&launch.window, &launch.switch_chip("Off")?);
        wait_until("the update check saved off", || {
            saved(&paths).is_ok_and(|config| config.update_check == UpdateCheck::Off)
        })
        .await?;
        click(&launch.window, &launch.banner_button("Close")?);
        launch
            .no_notice("once Off dropped the waiting announcement")
            .await?;
        if saved(&paths)?.last_update_check.is_some() {
            return Err("a dropped announcement recorded its check".into());
        }

        click(&launch.window, &launch.switch_chip("On")?);
        launch.wait_notice(Message::UpdateAvailable).await?;
        click(&launch.window, &launch.switch_chip("Off")?);
        wait_until("the announcement withdrawn", || {
            !launch.window.get_notice().visible
        })
        .await?;
        launch.no_notice("once Off withdrew the announcement").await
    })
}

fn a_replaced_question_comes_back() -> Result<(), String> {
    let world = World::new(newer());
    world.reject_session_after(Duration::from_millis(800));
    world.run(|launch| async move {
        launch.home().await?;
        launch.wait_notice(Message::UpdateCheckQuestion).await?;
        launch.wait_notice(Message::SessionExpired).await?;
        click(&launch.window, &launch.banner_button("Close")?);
        launch.wait_notice(Message::UpdateCheckQuestion).await
    })
}
