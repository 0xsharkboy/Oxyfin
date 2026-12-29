//! A simulated Seerr server, and flows that start signed in to Jellyfin beside it.

use std::cell::OnceCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use oxyfin::{App, AppWindow, Screen};
use oxyfin_core::{Config, Paths, SavedIntegration, TokenVault, account_key};
use serde_json::{Value, json};
use slint::platform::WindowEvent;
use slint::{ComponentHandle, LogicalSize};
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{
    Flow, USER_ID, click, mount_browse_basics, run, save_session, show_category, start_with,
    wait_role, wait_until,
};

/// Quick Connect code Seerr starts.
pub const CODE: &str = "123456";
/// Password the simulated server takes.
pub const PASSWORD: &str = "correct horse";
/// Identifier of the Seerr account.
pub const ACCOUNT: u64 = 7;

const EMPTY: &str = r#"{"Items":[],"TotalRecordCount":0,"StartIndex":0}"#;

/// A mock of `verb route`, below `/api/v1/`, answering `status` with `body`.
pub fn answer(verb: &str, route: &str, status: u16, body: Value) -> Mock {
    Mock::given(method(verb))
        .and(path(format!("/api/v1/{route}")))
        .respond_with(ResponseTemplate::new(status).set_body_json(body))
}

/// The Seerr account of the fixture user, with `permissions`.
pub fn account(permissions: u64) -> Value {
    json!({
        "id": ACCOUNT, "displayName": "oxyfin", "permissions": permissions,
        "jellyfinUserId": USER_ID
    })
}

/// A Seerr server of `version` with both sign-ins; its account may only request.
pub async fn seerr_server(version: &str) -> MockServer {
    // Not from the pool, so that dropping it closes the port.
    let mock = MockServer::builder().start().await;
    let signed_in = || {
        ResponseTemplate::new(200)
            .set_body_json(account(32))
            .insert_header("set-cookie", "connect.sid=s%3Anew; Path=/; HttpOnly")
    };
    let settings = json!({
        "initialized": true, "mediaServerType": 2, "partialRequestsEnabled": true,
        "enableSpecialEpisodes": false, "cacheImages": true
    });
    let quick_connect = "auth/jellyfin/quickconnect";
    for route in [
        answer("GET", "status", 200, json!({ "version": version })),
        answer("GET", "settings/public", 200, settings),
        answer("GET", "auth/me", 200, account(32)).with_priority(10),
        answer("POST", "auth/logout", 204, json!(null)),
        answer(
            "POST",
            &format!("{quick_connect}/initiate"),
            200,
            json!({ "code": CODE, "secret": "s3" }),
        ),
        answer(
            "GET",
            &format!("{quick_connect}/check"),
            200,
            json!({ "authenticated": true }),
        ),
        Mock::given(method("POST"))
            .and(path(format!("/api/v1/{quick_connect}/authenticate")))
            .respond_with(signed_in()),
        Mock::given(method("POST"))
            .and(path("/api/v1/auth/jellyfin"))
            .and(body_partial_json(json!({ "password": PASSWORD })))
            .respond_with(signed_in()),
        answer("POST", "auth/jellyfin", 401, json!({})).with_priority(10),
    ] {
        route.mount(&mock).await;
    }
    mock
}

fn seerr_account(jellyfin_url: &str) -> String {
    let base = format!("{}/", jellyfin_url.trim_end_matches('/'));
    account_key(&base, USER_ID)
}

/// Saves a Jellyfin session and a Seerr connection, as a previous run would have.
pub fn connected(paths: &Paths, vault: &TokenVault, jellyfin_url: &str, seerr_url: &str) {
    save_session(paths, vault, jellyfin_url);
    let account = seerr_account(jellyfin_url);
    let mut config =
        Config::load_or_create(paths).unwrap_or_else(|err| panic!("cannot read config: {err}"));
    config.integrations.insert(
        "seerr".to_owned(),
        SavedIntegration {
            address: format!("{}/", seerr_url.trim_end_matches('/')),
            account: account.clone(),
        },
    );
    config
        .save(paths)
        .unwrap_or_else(|err| panic!("cannot save config: {err}"));
    vault
        .save(&format!("seerr:{account}"), "s%3Aold")
        .unwrap_or_else(|err| panic!("cannot save the cookie: {err}"));
}

/// What a scenario works with.
pub struct Stage {
    /// Main window, at home.
    pub window: AppWindow,
    /// The app under test.
    pub app: Rc<App>,
    /// Where it keeps its files.
    pub paths: Paths,
}

impl Stage {
    /// The connection saved, if any.
    pub fn saved(&self) -> Option<SavedIntegration> {
        let config = Config::load_or_create(&self.paths).ok()?;
        config.integrations.get("seerr").cloned()
    }

    /// Opens the integrations in the settings.
    pub async fn open_integrations(&self) -> Result<(), String> {
        self.open_settings().await?;
        show_category(&self.window, "Integrations").await
    }

    /// Opens the settings with their button.
    pub async fn open_settings(&self) -> Result<(), String> {
        let settings = wait_role(&self.window, "Settings", AccessibleRole::Button).await?;
        click(&self.window, &settings);
        wait_until("the settings", || {
            self.window.get_screen() == Screen::Settings
        })
        .await
    }

    /// Clicks the button `label`.
    pub async fn press(&self, label: &str) -> Result<(), String> {
        let button = wait_role(&self.window, label, AccessibleRole::Button).await?;
        click(&self.window, &button);
        Ok(())
    }

    /// Opens the tab `label` of the top bar.
    pub async fn open_tab(&self, label: &str) -> Result<(), String> {
        let tab = wait_role(&self.window, label, AccessibleRole::Tab).await?;
        click(&self.window, &tab);
        Ok(())
    }

    /// Clicks the last button `label`, the one of the dialog over the page.
    pub async fn confirm(&self, label: &str) -> Result<(), String> {
        let button = ElementHandle::find_by_accessible_label(&self.window, label)
            .last()
            .ok_or_else(|| format!("no button {label}"))?;
        click(&self.window, &button);
        Ok(())
    }

    /// Clicks the field `label` and types `text` in it.
    pub async fn write(&self, label: &str, text: &str) -> Result<(), String> {
        let field = wait_role(&self.window, label, AccessibleRole::TextInput).await?;
        click(&self.window, &field);
        type_text(&self.window, text);
        Ok(())
    }

    /// Whether `text` shows.
    pub fn shows(&self, text: &str) -> bool {
        ElementHandle::find_by_accessible_label(&self.window, text)
            .any(|element| element.size().height > 0.)
    }

    /// Waits until `text` shows.
    pub async fn wait(&self, text: &str) -> Result<(), String> {
        wait_until(text, || self.shows(text)).await
    }
}

/// Types `text` in the focused field.
pub fn type_text(window: &AppWindow, text: &str) {
    for character in text.chars() {
        let text = slint::SharedString::from(character.to_string());
        for event in [
            WindowEvent::KeyPressed { text: text.clone() },
            WindowEvent::KeyReleased { text },
        ] {
            window.window().dispatch_event(event);
        }
    }
}

/// Starts signed in to a Jellyfin server that also holds `mocks`, with `prepare` filling the
/// directories, and runs `scenario` from the home screen. Returns the flow for later checks.
pub fn stage(
    mocks: Vec<Mock>,
    prepare: impl FnOnce(&Paths, &TokenVault, &str),
    scenario: impl AsyncFnOnce(&Stage) -> Result<(), String> + 'static,
) -> Flow {
    let kept = Rc::new(OnceCell::new());
    let keep = Rc::clone(&kept);
    let flow = start_with(
        |mock: MockServer| async move {
            for extra in mocks {
                mock.register(extra).await;
            }
            mount_browse_basics(&mock, EMPTY).await;
            mock
        },
        move |paths, vault, url| {
            prepare(paths, vault, url);
            let _ = keep.set(paths.clone());
        },
    );
    flow.window
        .window()
        .set_size(LogicalSize::new(1280., 2600.));
    let stage = Stage {
        window: flow.window.clone_strong(),
        app: Rc::clone(&flow.app),
        paths: kept
            .get()
            .cloned()
            .unwrap_or_else(|| panic!("the app has no directories")),
    };
    run(&flow, async move {
        wait_until("the home screen", || {
            stage.window.get_screen() == Screen::Home
        })
        .await?;
        scenario(&stage).await
    });
    flow
}

/// `verb path?query` of the requests `mock` received, in order.
pub async fn requests(mock: &MockServer) -> Vec<String> {
    let received = mock.received_requests().await.unwrap_or_default();
    let line = |request: &wiremock::Request| {
        let query = request.url.query().map(|query| format!("?{query}"));
        let path = request.url.path().trim_start_matches("/api/v1/");
        format!("{} {path}{}", request.method, query.unwrap_or_default())
    };
    received.iter().map(line).collect()
}

/// The secret of the Seerr connection of the account on `jellyfin_url`.
pub fn secret(vault: &TokenVault, jellyfin_url: &str) -> Option<String> {
    let key = format!("seerr:{}", seerr_account(jellyfin_url));
    vault.load(&key).ok()?.map(|(secret, _)| secret)
}

/// Jellyfin identifier of the movie of the `item_movie` fixture.
pub const MOVIE: &str = "76282b1c408f374beeee50519e9157a4";

/// One request of the account, for the movie "Waiting", with the `status` of a request; and its
/// quota: three movies left.
pub async fn my_request(mock: &MockServer, status: u32) {
    let request = json!({
        "id": 12, "type": "movie", "status": status, "is4k": false,
        "requestedBy": { "id": ACCOUNT },
        "media": { "id": 5, "tmdbId": 100, "status": if status == 1 { 2 } else { 3 } }
    });
    let page = json!({
        "pageInfo": { "pages": 1, "pageSize": 20, "results": 1, "page": 1 },
        "results": [request]
    });
    let waiting = json!({ "id": 100, "title": "Waiting", "releaseDate": "2026-01-01" });
    let quota = json!({ "movie": { "limit": 5, "used": 2, "days": 7 }, "tv": { "limit": 0 } });
    for route in [
        answer("GET", "request", 200, page),
        answer("GET", "movie/100", 200, waiting),
        answer("GET", &format!("user/{ACCOUNT}/quota"), 200, quota),
    ] {
        mock.register(route).await;
    }
}

/// One title in each list Seerr suggests: "Trend", "Hit" and "Series".
pub async fn feeds(mock: &MockServer) {
    for (route, id, kind, name) in [
        ("trending", 10, "movie", "Trend"),
        ("movies", 11, "movie", "Hit"),
        ("tv", 12, "tv", "Series"),
    ] {
        let key = if kind == "movie" { "title" } else { "name" };
        let page = json!({
            "page": 1, "totalPages": 1, "totalResults": 1,
            "results": [{ "id": id, "mediaType": kind, key: name }]
        });
        mock.register(answer("GET", &format!("discover/{route}"), 200, page))
            .await;
    }
}

/// A mock of `verb route` answering `before` until `done` is set, then `after`.
pub fn turning(
    verb: &str,
    route: &str,
    done: &Arc<AtomicBool>,
    before: Value,
    after: Value,
) -> Mock {
    let done = Arc::clone(done);
    Mock::given(method(verb))
        .and(path(format!("/api/v1/{route}")))
        .respond_with(move |_: &wiremock::Request| {
            let body = if done.load(Ordering::SeqCst) {
                &after
            } else {
                &before
            };
            ResponseTemplate::new(200).set_body_json(body)
        })
}

/// A mock of `verb route` answering `status` after half a second, and setting `done`.
pub fn doing(verb: &str, route: &str, status: u16, done: &Arc<AtomicBool>) -> Mock {
    let done = Arc::clone(done);
    Mock::given(method(verb))
        .and(path(format!("/api/v1/{route}")))
        .respond_with(move |_: &wiremock::Request| {
            done.store(true, Ordering::SeqCst);
            ResponseTemplate::new(status)
                .set_body_json(json!({}))
                .set_delay(Duration::from_millis(500))
        })
}

/// A page of requests that only holds those of `requests`.
pub fn request_page(requests: &[Value]) -> Value {
    json!({
        "pageInfo": { "pages": 1, "pageSize": 20, "results": requests.len(), "page": 1 },
        "results": requests
    })
}

/// The request `id` of `user` for the media `media`, with the `status` of a request.
pub fn request(id: u64, user: u64, status: u32, media: &Value) -> Value {
    json!({
        "id": id, "type": "movie", "status": status, "is4k": false,
        "requestedBy": { "id": user }, "media": media
    })
}
