//! Connecting, signing in again and disconnecting, from the settings.

use std::rc::Rc;
use std::sync::Arc;

use oxyfin_api::Session;
use oxyfin_core::{Catalog, CoreError, SessionManager};
use oxyfin_seerr::{Account, SeerrClient, SeerrError, SeerrServer};
use slint::{ComponentHandle, SharedString};

use super::{Link, NAME, SeerrController};
use crate::app::App;
use crate::state::{Msg, Screen};
use crate::{RequestsTab, Seerr, SeerrConnection, SeerrProblem};

/// Version of Oxyfin, which the server sees.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How an attempt to connect ended.
enum Outcome {
    Connected(Link),
    NeedsPassword(SeerrClient),
}

/// Why an attempt failed.
enum Failure {
    Seerr(SeerrError),
    Storage(CoreError),
}

impl From<SeerrError> for Failure {
    fn from(error: SeerrError) -> Self {
        Self::Seerr(error)
    }
}

impl Failure {
    fn problem(&self) -> SeerrProblem {
        match self {
            Self::Seerr(error) => {
                log::warn!("cannot connect to Seerr: {error}");
                problem_of(error)
            }
            Self::Storage(error) => {
                log::warn!("cannot save the Seerr connection: {error}");
                SeerrProblem::Storage
            }
        }
    }
}

/// What the interface says about `error`.
pub(super) fn problem_of(error: &SeerrError) -> SeerrProblem {
    match error {
        SeerrError::InvalidAddress => SeerrProblem::InvalidAddress,
        SeerrError::Unreachable => SeerrProblem::Unreachable,
        SeerrError::NotSeerr => SeerrProblem::NotSeerr,
        SeerrError::NotJellyfin => SeerrProblem::NotJellyfin,
        SeerrError::NotSetUp => SeerrProblem::NotSetUp,
        SeerrError::WrongPassword => SeerrProblem::WrongPassword,
        SeerrError::AccessDenied => SeerrProblem::AccessDenied,
        SeerrError::OtherAccount => SeerrProblem::OtherAccount,
        SeerrError::NotAllowed => SeerrProblem::NotAllowed,
        SeerrError::QuotaReached => SeerrProblem::QuotaReached,
        SeerrError::Unconfirmed => SeerrProblem::Unconfirmed,
        SeerrError::Blocklisted => SeerrProblem::Blocklisted,
        SeerrError::AlreadyRequested => SeerrProblem::AlreadyRequested,
        SeerrError::NothingToRequest => SeerrProblem::NothingToRequest,
        _ => SeerrProblem::Server,
    }
}

/// Saves the connection `client` signed in; one that cannot be kept is signed out again.
async fn save(
    manager: &SessionManager,
    session: &Session,
    client: SeerrClient,
    server: Option<SeerrServer>,
    account: Account,
) -> Result<Outcome, Failure> {
    let cookie = client.session_cookie().unwrap_or_default();
    let saved = manager
        .save_integration(NAME, session, &client.address(), &cookie)
        .await;
    if let Err(error) = saved {
        client.sign_out().await;
        return Err(Failure::Storage(error));
    }
    Ok(Outcome::Connected(Link {
        client,
        server,
        account: Some(account),
    }))
}

async fn connect(
    address: String,
    catalog: Catalog,
    manager: Arc<SessionManager>,
    session: Session,
) -> Result<Outcome, Failure> {
    let client = SeerrClient::new(&address, VERSION)?;
    let server = client.server().await?;
    if server.quick_connect {
        let authorize = |code: String| async move {
            // A refusal, whatever it is, only leads to the password.
            matches!(catalog.authorize_device(&code).await, Ok(true))
        };
        match client
            .quick_connect(session.user_id().as_str(), authorize)
            .await
        {
            Ok(account) => {
                return save(&manager, &session, client, Some(server), account).await;
            }
            Err(SeerrError::QuickConnectFailed) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(Outcome::NeedsPassword(client))
}

impl SeerrController {
    /// Forgets the connection held in memory and returns it.
    pub(super) fn clear(&self, app: &App) -> Option<Link> {
        self.next_epoch();
        self.waiting.borrow_mut().take();
        self.tab.reset(app);
        self.title.clear(app);
        self.title.disconnected();
        if let Some(window) = app.window() {
            window.global::<RequestsTab>().set_shown(false);
            let seerr = window.global::<Seerr>();
            seerr.set_connection(SeerrConnection::Off);
            seerr.set_error(SeerrProblem::None);
            seerr.set_address(SharedString::default());
            seerr.set_user_name(SharedString::default());
        }
        self.link.borrow_mut().take()
    }

    /// Reads the connection saved for the account signed in, then checks its session.
    pub(super) fn restore(&self, app: &Rc<App>) {
        self.clear(app);
        let (Some((session, name)), Some(window)) = (self.jellyfin.borrow().clone(), app.window())
        else {
            return;
        };
        let seerr = window.global::<Seerr>();
        seerr.set_account(name.into());
        let manager = app.manager();
        let Some(saved) = manager.integration(NAME, &session) else {
            return;
        };
        app.knows_server(&saved.address);
        seerr.set_address(saved.address.as_str().into());
        seerr.set_connection(SeerrConnection::Checking);
        let epoch = self.epoch.get();
        app.spawn(
            async move { manager.integration_secret(NAME, &session).await },
            move |app, secret| {
                if app.seerr.epoch.get() != epoch {
                    return;
                }
                let cookie = secret.unwrap_or_else(|error| {
                    log::warn!("cannot read the Seerr session: {error}");
                    None
                });
                let client = SeerrClient::new(&saved.address, VERSION);
                match (client, cookie) {
                    (Ok(client), Some(cookie)) => {
                        *app.seerr.link.borrow_mut() = Some(Link {
                            client: client.with_session(&cookie),
                            server: None,
                            account: None,
                        });
                        app.seerr.show(app, SeerrConnection::Connected);
                        app.seerr.check(app);
                    }
                    _ => app.seerr.show(app, SeerrConnection::Expired),
                }
            },
        );
    }

    /// Asks the server for the account and what it allows, which may have changed. Only a session
    /// it refuses changes the connection.
    pub(super) fn check(&self, app: &Rc<App>) {
        let Some(client) = self.client() else { return };
        let epoch = self.epoch.get();
        app.spawn(
            async move {
                let (server, account) = tokio::join!(client.server(), client.account());
                (server, account)
            },
            move |app, (server, account)| {
                if app.seerr.epoch.get() != epoch {
                    return;
                }
                if let Some(link) = app.seerr.link.borrow_mut().as_mut() {
                    match server {
                        Ok(server) => link.server = Some(server),
                        Err(error) => log::warn!("cannot read the Seerr settings: {error}"),
                    }
                    if let Ok(account) = &account {
                        link.account = Some(account.clone());
                    }
                }
                match account {
                    Ok(_) => {
                        app.seerr.show(app, SeerrConnection::Connected);
                        app.seerr.ready(app);
                    }
                    Err(SeerrError::Expired) => app.seerr.expired(app),
                    Err(error) => {
                        log::warn!("cannot read the Seerr account: {error}");
                        app.seerr.unavailable(app, problem_of(&error));
                    }
                }
            },
        );
    }

    /// The server refused the session: the address stays, to sign in again.
    pub(super) fn expired(&self, app: &App) {
        self.next_epoch();
        self.link.borrow_mut().take();
        self.tab.reset(app);
        self.title.clear(app);
        self.show(app, SeerrConnection::Expired);
    }

    /// Shows where the connection stands, one made or one to renew, with the address and the account it holds.
    fn show(&self, app: &App, connection: SeerrConnection) {
        let Some(window) = app.window() else { return };
        let seerr = window.global::<Seerr>();
        if let Some(link) = self.link.borrow().as_ref() {
            seerr.set_address(link.client.address().into());
            let name = link.account.as_ref().map(|account| account.name.as_str());
            seerr.set_user_name(name.unwrap_or_default().into());
        }
        seerr.set_connection(connection);
        window.global::<RequestsTab>().set_shown(true);
    }

    pub(super) fn connect(&self, app: &Rc<App>, address: &str) {
        let (Some((_, catalog, _)), Some((session, _)), Some(window)) =
            (app.services(), self.jellyfin.borrow().clone(), app.window())
        else {
            return;
        };
        let address = address.trim().to_owned();
        app.knows_server(&address);
        self.waiting.borrow_mut().take();
        let seerr = window.global::<Seerr>();
        let before = match seerr.get_connection() {
            SeerrConnection::Expired => SeerrConnection::Expired,
            _ => SeerrConnection::Off,
        };
        seerr.set_error(SeerrProblem::None);
        seerr.set_connection(SeerrConnection::Checking);
        let epoch = self.next_epoch();
        let manager = app.manager();
        app.spawn(
            connect(address, catalog, manager, session),
            move |app, result| app.seerr.answered(app, epoch, before, result),
        );
    }

    /// Signs in with the password of the Jellyfin account, which is not kept.
    pub(super) fn sign_in(&self, app: &Rc<App>, password: &str) {
        let (Some(client), Some((session, name)), Some(window)) = (
            self.waiting.borrow().clone(),
            self.jellyfin.borrow().clone(),
            app.window(),
        ) else {
            return;
        };
        let seerr = window.global::<Seerr>();
        seerr.set_error(SeerrProblem::None);
        seerr.set_connection(SeerrConnection::Checking);
        let epoch = self.next_epoch();
        let (manager, password) = (app.manager(), password.to_owned());
        app.spawn(
            async move {
                let user = session.user_id().as_str();
                let account = client.sign_in(user, &name, &password).await?;
                save(&manager, &session, client, None, account).await
            },
            move |app, result| {
                app.seerr
                    .answered(app, epoch, SeerrConnection::NeedsPassword, result);
            },
        );
    }

    /// An attempt to connect ended; a failed one goes back to `before`.
    fn answered(
        &self,
        app: &Rc<App>,
        epoch: u64,
        before: SeerrConnection,
        result: Result<Outcome, Failure>,
    ) {
        if self.epoch.get() != epoch {
            // The Jellyfin session ended meanwhile, and its connections with it.
            if let Ok(Outcome::Connected(link)) = result {
                app.spawn(async move { link.client.sign_out().await }, |_, ()| {});
            }
            return;
        }
        let Some(window) = app.window() else { return };
        let seerr = window.global::<Seerr>();
        match result {
            Ok(Outcome::Connected(link)) => {
                app.knows_server(&link.client.address());
                self.waiting.borrow_mut().take();
                let known = link.server.is_some();
                *self.link.borrow_mut() = Some(link);
                self.show(app, SeerrConnection::Connected);
                if known {
                    self.ready(app);
                } else {
                    self.check(app);
                }
            }
            Ok(Outcome::NeedsPassword(client)) => {
                let address = client.address();
                app.knows_server(&address);
                seerr.set_plain_http(address.starts_with("http:"));
                seerr.set_address(address.into());
                *self.waiting.borrow_mut() = Some(client);
                seerr.set_connection(SeerrConnection::NeedsPassword);
                // The password field is in the settings.
                if app.screen() != Screen::Settings {
                    if let Some(window) = app.window() {
                        window.set_settings_category(crate::SettingsCategory::Integrations);
                    }
                    app.dispatch(Msg::OpenSettings);
                }
            }
            Err(failure) => {
                seerr.set_error(failure.problem());
                seerr.set_connection(before);
            }
        }
    }

    /// Signs in again to the server of the expired connection.
    pub(super) fn reconnect(&self, app: &Rc<App>) {
        if let Some(window) = app.window() {
            let address = window.global::<Seerr>().get_address();
            self.connect(app, &address);
        }
    }

    /// Forgets the connection here, then signs out of the server.
    pub(super) fn disconnect(&self, app: &Rc<App>) {
        let link = self.clear(app);
        let manager = app.manager();
        app.spawn(
            async move {
                let forgotten = manager.forget_integration(NAME).await;
                if let Some(link) = link {
                    link.client.sign_out().await;
                }
                forgotten
            },
            |app, forgotten| {
                if let Err(error) = forgotten {
                    log::warn!("cannot forget the Seerr connection: {error}");
                    app.notify(crate::Message::StorageError);
                }
            },
        );
    }
}
