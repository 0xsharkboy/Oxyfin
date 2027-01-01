//! Sign-in, session restoration and sign-out.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use oxyfin_api::{ClientInfo, DiscoveredServer, Server, Session, UserId};

use crate::{
    AccentColor, Config, CoreError, Paths, PlaybackPrefs, QUICK_CONNECT_POLL_INTERVAL, Quality,
    Result, SavedIntegration, SavedSession, SubtitleStyle, ThemeChoice, TokenStorage, TokenVault,
    UpdateCheck, account_key,
};

/// How long a discovery waits for servers to answer.
pub const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(2);

/// How long a discovered server has to tell its version.
pub const SERVER_VERSION_TIMEOUT: Duration = Duration::from_secs(1);

/// A server that passed the version check.
#[derive(Debug, Clone)]
pub struct ServerHandle {
    /// Client for the server.
    pub server: Server,
    /// Display name published by the server.
    pub name: Option<String>,
    /// Version published by the server.
    pub version: String,
}

/// A signed-in user. `Debug` never shows the token.
#[derive(Debug, Clone)]
pub struct SignedIn {
    /// The authenticated session.
    pub session: Session,
    /// Display name of the user.
    pub user_name: String,
    /// Base URL of the server.
    pub server_url: String,
    /// Display name of the server, when it published one.
    pub server_name: Option<String>,
    /// Where the token is kept.
    pub token_storage: TokenStorage,
    /// True when the token sits in a plain file and the user was not told yet.
    pub show_file_token_warning: bool,
}

/// Owns the persisted session and drives its lifecycle.
#[derive(Debug)]
pub struct SessionManager {
    paths: Paths,
    vault: Arc<TokenVault>,
    config: Mutex<Config>,
    device_name: String,
    pub(crate) quick_connect_interval: Duration,
    discovery_targets: Mutex<Option<Vec<SocketAddr>>>,
}

fn key_of(session: &Session) -> String {
    account_key(
        session.server().base_url().as_ref(),
        session.user_id().as_str(),
    )
}

fn secret_key(name: &str, account: &str) -> String {
    format!("{name}:{account}")
}

fn blocking<E: std::fmt::Display>(error: E) -> CoreError {
    CoreError::Storage(error.to_string())
}

impl SessionManager {
    /// Loads the configuration and prepares the manager.
    pub fn new(paths: Paths, vault: TokenVault, device_name: impl Into<String>) -> Result<Self> {
        let config = Config::load_or_create(&paths)?;
        Ok(Self {
            paths,
            vault: Arc::new(vault),
            config: Mutex::new(config),
            device_name: device_name.into(),
            quick_connect_interval: QUICK_CONNECT_POLL_INTERVAL,
            discovery_targets: Mutex::new(None),
        })
    }

    /// Overrides the delay between Quick Connect checks, mainly for tests.
    pub fn with_quick_connect_interval(mut self, interval: Duration) -> Self {
        self.quick_connect_interval = interval;
        self
    }

    fn config(&self) -> MutexGuard<'_, Config> {
        self.config.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn update(&self, change: impl FnOnce(&mut Config)) -> Result<()> {
        let mut config = self.config();
        let mut next = config.clone();
        change(&mut next);
        next.save(&self.paths)?;
        *config = next;
        Ok(())
    }

    fn client_info(&self) -> ClientInfo {
        ClientInfo::new(self.device_name.clone(), self.config().device_id.clone())
    }

    async fn vault_call<T: Send + 'static>(
        &self,
        call: impl FnOnce(&TokenVault) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let vault = Arc::clone(&self.vault);
        tokio::task::spawn_blocking(move || call(&vault))
            .await
            .map_err(blocking)?
    }

    /// Returns the last server address a sign-in succeeded on.
    pub fn last_server_url(&self) -> Option<String> {
        self.config().last_server_url.clone()
    }

    /// Sends discovery requests to these addresses instead of the local broadcast, for tests.
    pub fn set_discovery_targets(&self, targets: Vec<SocketAddr>) {
        *self
            .discovery_targets
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(targets);
    }

    /// Lists the Jellyfin servers that answer on the local network within [`DISCOVERY_TIMEOUT`].
    ///
    /// Finds nothing, rather than failing, when the network refuses the request.
    pub async fn discover(&self) -> Vec<DiscoveredServer> {
        let targets = self
            .discovery_targets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(oxyfin_api::default_targets);
        oxyfin_api::discover(DISCOVERY_TIMEOUT, &targets).await
    }

    /// Version a discovered server publishes, or `None` when it does not tell within
    /// [`SERVER_VERSION_TIMEOUT`]. The request carries no client identity and follows no
    /// redirect.
    pub async fn discovered_version(&self, server: &DiscoveredServer) -> Option<String> {
        oxyfin_api::discovered_version(server, SERVER_VERSION_TIMEOUT).await
    }

    /// Returns how subtitles look, as last saved.
    pub fn subtitle_style(&self) -> SubtitleStyle {
        self.config().subtitles
    }

    /// Saves how subtitles look. The saved style is unchanged on failure.
    pub fn set_subtitle_style(&self, style: SubtitleStyle) -> Result<()> {
        self.update(|config| config.subtitles = style)
    }

    /// Returns the highest streaming quality, as last saved.
    pub fn quality(&self) -> Quality {
        self.config().quality
    }

    /// Saves the highest streaming quality. The saved quality is unchanged on failure.
    pub fn set_quality(&self, quality: Quality) -> Result<()> {
        self.update(|config| config.quality = quality)
    }

    /// Returns the code of the interface language the user picked; `None` follows the system.
    pub fn language(&self) -> Option<String> {
        self.config().language.clone()
    }

    /// Saves the interface language, `None` to follow the system. The saved choice is unchanged
    /// on failure.
    pub fn set_language(&self, language: Option<&str>) -> Result<()> {
        self.update(|config| config.language = language.map(str::to_owned))
    }

    /// Returns the theme of the interface, as last saved.
    pub fn theme(&self) -> ThemeChoice {
        self.config().theme
    }

    /// Saves the theme of the interface. The saved choice is unchanged on failure.
    pub fn set_theme(&self, theme: ThemeChoice) -> Result<()> {
        self.update(|config| config.theme = theme)
    }

    /// Returns the accent color of the interface, as last saved.
    pub fn accent(&self) -> AccentColor {
        self.config().accent
    }

    /// Saves the accent color of the interface. The saved choice is unchanged on failure.
    pub fn set_accent(&self, accent: AccentColor) -> Result<()> {
        self.update(|config| config.accent = accent)
    }

    /// Returns whether the window opens fullscreen, as last saved.
    pub fn start_fullscreen(&self) -> bool {
        self.config().start_fullscreen
    }

    /// Saves whether the window opens fullscreen. The saved choice is unchanged on failure.
    pub fn set_start_fullscreen(&self, on: bool) -> Result<()> {
        self.update(|config| config.start_fullscreen = on)
    }

    /// Returns whether Discord shows what plays, as last saved.
    pub fn discord(&self) -> bool {
        self.config().discord
    }

    /// Saves whether Discord shows what plays. The saved choice is unchanged on failure.
    pub fn set_discord(&self, on: bool) -> Result<()> {
        self.update(|config| config.discord = on)
    }

    /// Returns whether the Discord activity offers a button to the Oxyfin page, as last saved.
    pub fn discord_link(&self) -> bool {
        self.config().discord_link
    }

    /// Saves whether the Discord activity offers a button to the Oxyfin page. The saved
    /// choice is unchanged on failure.
    pub fn set_discord_link(&self, on: bool) -> Result<()> {
        self.update(|config| config.discord_link = on)
    }

    /// Returns what the user chose about checking for new releases, as last saved.
    pub fn update_check(&self) -> UpdateCheck {
        self.config().update_check
    }

    /// Saves what the user chose about checking for new releases. The saved choice is
    /// unchanged on failure.
    pub fn set_update_check(&self, choice: UpdateCheck) -> Result<()> {
        self.update(|config| config.update_check = choice)
    }

    /// Returns the Unix seconds of the last successful update check, as last saved.
    pub fn last_update_check(&self) -> Option<u64> {
        self.config().last_update_check
    }

    /// Saves the Unix seconds of a successful update check. The saved time is unchanged on
    /// failure.
    pub fn set_last_update_check(&self, secs: u64) -> Result<()> {
        self.update(|config| config.last_update_check = Some(secs))
    }

    /// Returns the version whose announcement the user closed, as last saved.
    pub fn dismissed_update(&self) -> Option<String> {
        self.config().dismissed_update.clone()
    }

    /// Saves the version whose announcement the user closed. The saved version is unchanged
    /// on failure.
    pub fn set_dismissed_update(&self, version: &str) -> Result<()> {
        self.update(|config| config.dismissed_update = Some(version.to_owned()))
    }

    /// Returns whether the player shows the time left, as last saved.
    pub fn time_remaining(&self) -> bool {
        self.config().time_remaining
    }

    /// Saves whether the player shows the time left. The saved choice is unchanged on failure.
    pub fn set_time_remaining(&self, on: bool) -> Result<()> {
        self.update(|config| config.time_remaining = on)
    }

    /// Returns the player volume in percent, as last saved: full volume before any change.
    pub fn volume(&self) -> f64 {
        f64::from(self.config().volume.unwrap_or(100).min(100))
    }

    /// Saves the player volume in percent, rounded and kept within 0 to 100. The saved volume is
    /// unchanged on failure.
    pub fn set_volume(&self, volume: f64) -> Result<()> {
        // In range after the clamp, so the cast cannot truncate.
        let percent = volume.clamp(0.0, 100.0).round() as u8;
        self.update(|config| config.volume = Some(percent))
    }

    /// Returns the playback choices, as last saved.
    pub fn playback_prefs(&self) -> PlaybackPrefs {
        self.config().playback
    }

    /// Saves the playback choices. The saved choices are unchanged on failure.
    pub fn set_playback_prefs(&self, prefs: PlaybackPrefs) -> Result<()> {
        self.update(|config| config.playback = prefs)
    }

    /// Returns the connection of the integration `name`, when the account of `session` made it.
    pub fn integration(&self, name: &str, session: &Session) -> Option<SavedIntegration> {
        let account = key_of(session);
        let saved = self.config().integrations.get(name).cloned();
        saved.filter(|saved| saved.account == account)
    }

    /// Returns the secret of the integration `name` of the account of `session`.
    pub async fn integration_secret(
        &self,
        name: &str,
        session: &Session,
    ) -> Result<Option<String>> {
        let key = secret_key(name, &key_of(session));
        let secret = self.vault_call(move |vault| vault.load(&key)).await?;
        Ok(secret.map(|(secret, _)| secret))
    }

    /// Saves the connection of the integration `name` for the account of `session`, its
    /// `secret` in the keyring. Fails once that account is no longer the one signed in.
    pub async fn save_integration(
        &self,
        name: &str,
        session: &Session,
        address: &str,
        secret: &str,
    ) -> Result<()> {
        let account = key_of(session);
        let key = secret_key(name, &account);
        let (stored, secret) = (key.clone(), secret.to_owned());
        self.vault_call(move |vault| vault.save(&stored, &secret))
            .await?;
        let saved = SavedIntegration {
            address: address.to_owned(),
            account: account.clone(),
        };
        let mut current = false;
        let result = self.update(|config| {
            current = config.session.as_ref().is_some_and(|session| {
                account_key(&session.server_url, &session.user_id) == account
            });
            if current {
                config.integrations.insert(name.to_owned(), saved);
            }
        });
        if result.is_ok() && current {
            return Ok(());
        }
        let _ = self.vault_call(move |vault| vault.clear(&key)).await;
        result.and(Err(CoreError::SessionExpired))
    }

    /// Forgets the connection of the integration `name` and its secret.
    pub async fn forget_integration(&self, name: &str) -> Result<()> {
        self.forget_integrations(|known, _| known == name).await
    }

    async fn forget_integrations(
        &self,
        forgotten: impl Fn(&str, &SavedIntegration) -> bool,
    ) -> Result<()> {
        let keys: Vec<String> = self
            .config()
            .integrations
            .iter()
            .filter(|(name, saved)| forgotten(name, saved))
            .map(|(name, saved)| secret_key(name, &saved.account))
            .collect();
        if keys.is_empty() {
            return Ok(());
        }
        self.update(|config| {
            config
                .integrations
                .retain(|name, saved| !forgotten(name, saved));
        })?;
        self.vault_call(move |vault| keys.iter().try_for_each(|key| vault.clear(key)))
            .await
    }

    /// Reaches the server at `url` and checks that its version is supported.
    pub async fn connect(&self, url: &str) -> Result<ServerHandle> {
        let server = Server::new(url, self.client_info())?;
        let info = server.check_version().await?;
        Ok(ServerHandle {
            server,
            name: info.server_name,
            version: info.version,
        })
    }

    /// Signs in with a user name and password and remembers the session.
    pub async fn sign_in(
        &self,
        server: &ServerHandle,
        user: &str,
        password: &str,
    ) -> Result<SignedIn> {
        let session = server
            .server
            .authenticate_by_name(user, password)
            .await
            .map_err(|error| {
                if error.is_unauthorized() {
                    CoreError::InvalidCredentials
                } else {
                    error.into()
                }
            })?;
        let user_name = session.me().await?.name;
        self.remember(server, session, user_name).await
    }

    pub(crate) async fn remember(
        &self,
        server: &ServerHandle,
        session: Session,
        user_name: String,
    ) -> Result<SignedIn> {
        let server_url = server.server.base_url().to_string();
        let account = account_key(&server_url, session.user_id().as_str());
        let token = session.token().to_owned();
        let previous = self.config().session.clone();

        let saved_account = account.clone();
        let token_storage = self
            .vault_call(move |vault| vault.save(&saved_account, &token))
            .await?;

        let saved = SavedSession {
            server_url: server_url.clone(),
            user_id: session.user_id().to_string(),
            user_name: user_name.clone(),
            server_id: session.server_id().map(str::to_owned),
            server_name: server.name.clone(),
        };
        let url = server_url.clone();
        let result = self.update(move |config| {
            config.session = Some(saved);
            config.last_server_url = Some(url);
        });
        if let Err(error) = result {
            let _ = self.vault_call(move |vault| vault.clear(&account)).await;
            return Err(error);
        }
        if let Some(old) = previous {
            let old_account = account_key(&old.server_url, &old.user_id);
            if old_account != account {
                let _ = self
                    .vault_call(move |vault| vault.clear(&old_account))
                    .await;
            }
        }
        if let Err(error) = self
            .forget_integrations(|_, saved| saved.account != account)
            .await
        {
            log::warn!("cannot forget the integrations of another account: {error}");
        }
        let show_file_token_warning =
            token_storage == TokenStorage::File && !self.config().file_token_warning_shown;
        Ok(SignedIn {
            session,
            user_name,
            server_url,
            server_name: server.name.clone(),
            token_storage,
            show_file_token_warning,
        })
    }

    /// Rebuilds the remembered session without any network request.
    pub async fn restore(&self) -> Result<Option<SignedIn>> {
        let Some(saved) = self.config().session.clone() else {
            crate::pages::remove_saved(&self.paths);
            return Ok(None);
        };
        let server = Server::new(&saved.server_url, self.client_info())?;
        let account = account_key(&saved.server_url, &saved.user_id);
        let Some((token, token_storage)) =
            self.vault_call(move |vault| vault.load(&account)).await?
        else {
            crate::pages::remove_saved(&self.paths);
            return Ok(None);
        };
        let session = server.restore_session(token, UserId::from(saved.user_id), saved.server_id);
        let show_file_token_warning =
            token_storage == TokenStorage::File && !self.config().file_token_warning_shown;
        Ok(Some(SignedIn {
            session,
            user_name: saved.user_name,
            server_url: saved.server_url,
            server_name: saved.server_name,
            token_storage,
            show_file_token_warning,
        }))
    }

    /// Checks the session with the server, expiring it when the server rejects the token.
    pub async fn validate(&self, session: &Session) -> Result<()> {
        match session.me().await {
            Ok(_) => Ok(()),
            Err(error) if error.is_unauthorized() => {
                self.expire(session).await?;
                Err(CoreError::SessionExpired)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Forgets `session` after the server rejected its token, keeping the last server address.
    ///
    /// Like `sign_out`, it leaves alone a later sign-in on the same account. The integrations
    /// stay for when the same account signs in again.
    pub async fn expire(&self, session: &Session) -> Result<()> {
        self.forget(session).await.map(|_| ())
    }

    /// Forgets `session` and its integrations locally, then ends it on the server, ignoring any server error.
    ///
    /// Only the account of `session` is forgotten, and only while it still holds
    /// the token of `session`, so a later sign-in survives a late sign-out.
    pub async fn sign_out(&self, session: &Session) -> Result<()> {
        let forgotten = match self.forget(session).await {
            Ok(true) => {
                let account = key_of(session);
                self.forget_integrations(|_, saved| saved.account == account)
                    .await
            }
            other => other.map(|_| ()),
        };
        let _ = session.logout().await;
        forgotten
    }

    /// Whether `session` was forgotten: a later sign-in on the same account is not.
    async fn forget(&self, session: &Session) -> Result<bool> {
        let server_url = session.server().base_url().to_string();
        let user_id = session.user_id().to_string();
        let account = account_key(&server_url, &user_id);
        let token = session.token().to_owned();
        let cleared = self
            .vault_call(move |vault| match vault.load(&account) {
                Ok(Some((stored, _))) if stored != token => Ok(false),
                _ => vault.clear(&account).map(|()| true),
            })
            .await?;
        if !cleared {
            return Ok(false);
        }
        self.update(|config| {
            if config
                .session
                .as_ref()
                .is_some_and(|saved| saved.server_url == server_url && saved.user_id == user_id)
            {
                config.session = None;
            }
        })
        .map(|()| true)
    }

    /// Records that the user has seen the plain-file token warning.
    pub fn acknowledge_file_token_warning(&self) -> Result<()> {
        self.update(|config| config.file_token_warning_shown = true)
    }
}
