//! Signing in with the Jellyfin account of the user, and what that account may do.

use crate::{Result, SeerrClient, SeerrError};
use serde::Deserialize;
use serde_json::json;
use std::time::Duration;

const POLL_INTERVAL: Duration = Duration::from_secs(1);
/// The code is approved before the first check, so it settles at once or not at all.
const MAX_CHECKS: u32 = 15;

const ADMIN: u64 = 2;
const MANAGE_REQUESTS: u64 = 16;
const REQUEST: u64 = 32;
const REQUEST_MOVIE: u64 = 262_144;
const REQUEST_SHOW: u64 = 524_288;

/// Whether a title is a movie or a show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MediaKind {
    /// A movie.
    Movie,
    /// A show.
    Show,
}

/// The Seerr account signed in.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    /// Identifier on the Seerr server.
    pub id: u64,
    /// Name to show.
    #[serde(rename = "displayName", default)]
    pub name: String,
    /// Bits of the permissions Seerr gave.
    #[serde(default)]
    pub permissions: u64,
    /// Jellyfin user this account belongs to.
    #[serde(rename = "jellyfinUserId", default)]
    pub jellyfin_user: Option<String>,
}

impl Account {
    fn has(&self, permission: u64) -> bool {
        self.permissions & (permission | ADMIN) != 0
    }

    /// Whether the account may cancel approved requests and delete media.
    pub fn manages_requests(&self) -> bool {
        self.has(MANAGE_REQUESTS)
    }

    /// Whether the account may request titles of `kind`.
    pub fn may_request(&self, kind: MediaKind) -> bool {
        self.has(REQUEST)
            || self.has(match kind {
                MediaKind::Movie => REQUEST_MOVIE,
                MediaKind::Show => REQUEST_SHOW,
            })
    }
}

#[derive(Deserialize)]
struct Initiated {
    code: String,
    secret: String,
}

#[derive(Deserialize)]
struct Checked {
    authenticated: bool,
}

impl SeerrClient {
    /// Signs in the Jellyfin user `jellyfin_user` with Quick Connect: `authorize` approves the
    /// code it is given on the Jellyfin server and tells whether that worked.
    ///
    /// [`SeerrError::QuickConnectFailed`] means that a password may still work.
    pub async fn quick_connect<F, Fut>(&self, jellyfin_user: &str, authorize: F) -> Result<Account>
    where
        F: FnOnce(String) -> Fut,
        Fut: Future<Output = bool>,
    {
        const ROUTE: &str = "auth/jellyfin/quickconnect";
        let answer = self.post(&format!("{ROUTE}/initiate"), &json!({})).await?;
        let started: Initiated = match answer.decode() {
            Ok(started) if answer.is_success() => started,
            _ => return Err(SeerrError::QuickConnectFailed),
        };
        if !authorize(started.code).await {
            return Err(SeerrError::QuickConnectFailed);
        }
        let query = [("secret", started.secret.clone())];
        let mut checks = 0;
        loop {
            let answer = self.get_answer(&format!("{ROUTE}/check"), &query).await?;
            match answer.decode::<Checked>() {
                Ok(checked) if answer.is_success() && checked.authenticated => break,
                Ok(_) if answer.is_success() => {}
                _ => return Err(SeerrError::QuickConnectFailed),
            }
            checks += 1;
            if checks == MAX_CHECKS {
                return Err(SeerrError::QuickConnectFailed);
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
        let body = json!({ "secret": started.secret });
        let answer = self.post(&format!("{ROUTE}/authenticate"), &body).await?;
        match answer.status {
            200..300 => self.verified(jellyfin_user).await,
            403 => Err(SeerrError::AccessDenied),
            _ => Err(SeerrError::QuickConnectFailed),
        }
    }

    /// Signs in the Jellyfin user `jellyfin_user`, named `user_name`, with their password, which
    /// is sent once and not kept.
    pub async fn sign_in(
        &self,
        jellyfin_user: &str,
        user_name: &str,
        password: &str,
    ) -> Result<Account> {
        let body = json!({ "username": user_name, "password": password });
        let answer = self.post("auth/jellyfin", &body).await?;
        match answer.status {
            200..300 => self.verified(jellyfin_user).await,
            401 => Err(SeerrError::WrongPassword),
            403 => Err(SeerrError::AccessDenied),
            status => Err(SeerrError::Server(status)),
        }
    }

    /// The account signed in, with its current permissions.
    pub async fn account(&self) -> Result<Account> {
        let answer = self.get_answer("auth/me", &[]).await?;
        if answer.is_refusal() {
            return Err(SeerrError::Expired);
        }
        if !answer.is_success() {
            return Err(SeerrError::Server(answer.status));
        }
        answer.decode()
    }

    /// Ends the session on the server when it answers, and forgets it in any case.
    pub async fn sign_out(&self) {
        if self.session_cookie().is_some()
            && let Err(error) = self.post("auth/logout", &json!({})).await
        {
            log::warn!("cannot sign out of Seerr: {error}");
        }
        self.forget_session();
    }

    /// The account just signed in, or a sign-out when it is not the one of `jellyfin_user`.
    async fn verified(&self, jellyfin_user: &str) -> Result<Account> {
        let result = match self.account().await {
            Ok(account)
                if account
                    .jellyfin_user
                    .as_deref()
                    .is_some_and(|user| same_user(user, jellyfin_user)) =>
            {
                return Ok(account);
            }
            Ok(_) => SeerrError::OtherAccount,
            Err(error) => error,
        };
        self.sign_out().await;
        Err(result)
    }
}

/// Jellyfin writes identifiers with or without dashes.
fn same_user(a: &str, b: &str) -> bool {
    let plain = |id: &str| id.replace('-', "").to_ascii_lowercase();
    plain(a) == plain(b)
}
