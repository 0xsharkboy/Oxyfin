//! HTTP client: requests, cookies, CSRF token, redirects and images.

use crate::models::{PublicSettings, Status};
use crate::titles::Briefs;
use crate::{Result, SeerrError};
use reqwest::header::{ACCEPT, COOKIE, HeaderMap, SET_COOKIE};
use reqwest::redirect::Policy;
use reqwest::{Client, Method};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use url::Url;

const TIMEOUT: Duration = Duration::from_secs(15);
const DELETE_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_REDIRECTS: usize = 5;
const IMAGE_HOST: &str = "https://image.tmdb.org/";
/// First version with Quick Connect.
const QUICK_CONNECT_VERSION: (u32, u32) = (3, 4);

const SESSION_COOKIE: &str = "connect.sid";
const CSRF_COOKIE: &str = "XSRF-TOKEN";
/// Cookies worth keeping: the session, the CSRF secret and the CSRF token.
const COOKIES: [&str; 3] = [SESSION_COOKIE, "_csrf", CSRF_COOKIE];

/// What a Seerr server says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeerrServer {
    /// Version of the server.
    pub version: String,
    /// Whether it knows how to sign in with Quick Connect.
    pub quick_connect: bool,
    /// Whether seasons can be requested one by one.
    pub partial_requests: bool,
    /// Whether specials can be requested.
    pub specials: bool,
    /// Whether it relays the posters.
    pub cached_images: bool,
}

#[derive(Default)]
struct Jar {
    cookies: BTreeMap<&'static str, String>,
    /// The server answered at least once, so it handed out its CSRF token if it uses one.
    primed: bool,
}

impl Jar {
    fn keep(&mut self, headers: &HeaderMap) {
        self.primed = true;
        for header in headers.get_all(SET_COOKIE) {
            let Some((name, value)) = header
                .to_str()
                .ok()
                .and_then(|text| text.split(';').next())
                .and_then(|pair| pair.trim().split_once('='))
            else {
                continue;
            };
            let Some(name) = COOKIES.into_iter().find(|known| *known == name) else {
                continue;
            };
            if value.is_empty() {
                self.cookies.remove(name);
            } else {
                self.cookies.insert(name, value.to_owned());
            }
        }
    }

    fn header(&self) -> Option<String> {
        let pairs: Vec<String> = self
            .cookies
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        (!pairs.is_empty()).then(|| pairs.join("; "))
    }
}

struct State {
    jar: Mutex<Jar>,
    address: Mutex<Url>,
    briefs: Mutex<Briefs>,
}

/// Talks to a Seerr server as one user. Cheap to clone; clones share the session.
#[derive(Clone)]
pub struct SeerrClient {
    http: Client,
    /// Has no part in the session, so that no credential can follow an image request.
    images: Client,
    state: Arc<State>,
    image_host: Url,
    delete_timeout: Duration,
}

impl fmt::Debug for SeerrClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SeerrClient")
            .field("address", &self.address())
            .finish_non_exhaustive()
    }
}

/// An answer with its status, whatever it is.
pub(crate) struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Answer {
    pub(crate) fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// Seerr answers 403 without a session as well as without a permission.
    pub(crate) fn is_refusal(&self) -> bool {
        matches!(self.status, 401 | 403)
    }

    pub(crate) fn decode<T: DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_slice(&self.body).map_err(|error| SeerrError::Decode(error.to_string()))
    }

    /// Whether the message of the error holds `word`, given in lowercase.
    pub(crate) fn mentions(&self, word: &str) -> bool {
        String::from_utf8_lossy(&self.body)
            .to_lowercase()
            .contains(word)
    }
}

impl SeerrClient {
    /// Builds a client for the server at `address`, `https` unless it says otherwise,
    /// identifying itself as `Oxyfin/<app_version>`.
    pub fn new(address: &str, app_version: &str) -> Result<Self> {
        let address = parse_address(address)?;
        let agent = format!("Oxyfin/{app_version}");
        let build = |policy: Policy| {
            oxyfin_api::client_builder()
                .timeout(TIMEOUT)
                .user_agent(agent.clone())
                .redirect(policy)
                .build()
                .map_err(|_| SeerrError::Unreachable)
        };
        Ok(Self {
            http: build(Policy::custom(|attempt| {
                let same = attempt
                    .previous()
                    .last()
                    .is_some_and(|from| same_server(from, attempt.url()));
                if same && attempt.previous().len() <= MAX_REDIRECTS {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))?,
            images: build(Policy::none())?,
            state: Arc::new(State {
                jar: Mutex::default(),
                address: Mutex::new(address),
                briefs: Mutex::default(),
            }),
            image_host: Url::parse(IMAGE_HOST).map_err(|_| SeerrError::InvalidAddress)?,
            delete_timeout: DELETE_TIMEOUT,
        })
    }

    /// Continues the session `cookie`, given earlier by [`SeerrClient::session_cookie`].
    pub fn with_session(self, cookie: &str) -> Self {
        self.jar().cookies.insert(SESSION_COOKIE, cookie.to_owned());
        self
    }

    /// Reads images from `host` instead of TMDB, for tests.
    #[doc(hidden)]
    pub fn with_image_host(mut self, host: Url) -> Self {
        self.image_host = host;
        self
    }

    /// Gives up on a deletion after `timeout`, for tests.
    #[doc(hidden)]
    pub fn with_delete_timeout(mut self, timeout: Duration) -> Self {
        self.delete_timeout = timeout;
        self
    }

    /// Session to store for [`SeerrClient::with_session`]. Never log it.
    pub fn session_cookie(&self) -> Option<String> {
        self.jar().cookies.get(SESSION_COOKIE).cloned()
    }

    /// Address of the server, with a final slash.
    pub fn address(&self) -> String {
        self.base().to_string()
    }

    /// Reads what the server says about itself, and adopts the address it redirects to.
    pub async fn server(&self) -> Result<SeerrServer> {
        let answer = self.get_answer("status", &[]).await?;
        if answer.status >= 500 {
            return Err(SeerrError::Server(answer.status));
        }
        let version = match answer.decode::<Status>() {
            Ok(status) if answer.is_success() => status.version,
            _ => return Err(SeerrError::NotSeerr),
        };
        let settings: PublicSettings = self.get("settings/public", &[]).await?;
        if settings.media_server_type != 2 {
            return Err(SeerrError::NotJellyfin);
        }
        if !settings.initialized {
            return Err(SeerrError::NotSetUp);
        }
        Ok(SeerrServer {
            quick_connect: has_quick_connect(&version),
            version,
            partial_requests: settings.partial_requests_enabled,
            specials: settings.enable_special_episodes,
            cached_images: settings.cache_images,
        })
    }

    /// Fetches the TMDB image `path` at `size`, such as `w342`: from the server when it relays
    /// images, from TMDB otherwise. Neither gets any credential.
    pub async fn image(&self, server: &SeerrServer, path: &str, size: &str) -> Result<Vec<u8>> {
        let name = path.strip_prefix('/').unwrap_or_default();
        let plain = |text: &str| {
            text.bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
        };
        if name.trim_start_matches('.').is_empty() || !plain(name) || !plain(size) {
            return Err(SeerrError::Decode("not an image path".into()));
        }
        let url = if server.cached_images {
            join(&self.base(), &format!("imageproxy/tmdb/t/p/{size}/{name}"))
        } else {
            join(&self.image_host, &format!("t/p/{size}/{name}"))
        };
        let response = self
            .images
            .get(url)
            .send()
            .await
            .map_err(|_| SeerrError::Unreachable)?;
        if !response.status().is_success() {
            return Err(SeerrError::Server(response.status().as_u16()));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|_| SeerrError::Unreachable)?;
        Ok(bytes.to_vec())
    }

    pub(crate) fn delete_timeout(&self) -> Duration {
        self.delete_timeout
    }

    /// Forgets the session and the CSRF token.
    pub(crate) fn forget_session(&self) {
        *self.jar() = Jar::default();
    }

    /// `GET route`, decoding the answer.
    pub(crate) async fn get<T: DeserializeOwned>(
        &self,
        route: &str,
        query: &[(&str, String)],
    ) -> Result<T> {
        let answer = self.get_answer(route, query).await?;
        if answer.is_refusal() {
            return Err(self.refused(SeerrError::NotAllowed).await);
        }
        if !answer.is_success() {
            return Err(SeerrError::Server(answer.status));
        }
        answer.decode()
    }

    /// `GET route`, whatever its status.
    pub(crate) async fn get_answer(&self, route: &str, query: &[(&str, String)]) -> Result<Answer> {
        self.send(Method::GET, route, query, None::<&()>, TIMEOUT)
            .await
    }

    /// `POST route` with `body` as JSON, whatever its status.
    pub(crate) async fn post<B: Serialize + ?Sized>(
        &self,
        route: &str,
        body: &B,
    ) -> Result<Answer> {
        self.prime().await?;
        self.send(Method::POST, route, &[], Some(body), TIMEOUT)
            .await
    }

    /// `DELETE route`, whatever its status.
    pub(crate) async fn delete(
        &self,
        route: &str,
        query: &[(&str, String)],
        timeout: Duration,
    ) -> Result<Answer> {
        self.prime().await?;
        self.send(Method::DELETE, route, query, None::<&()>, timeout)
            .await
    }

    /// The reason of a refusal: `Expired` when the session no longer works, else `otherwise`.
    pub(crate) async fn refused(&self, otherwise: SeerrError) -> SeerrError {
        match self.get_answer("auth/me", &[]).await {
            Ok(answer) if answer.is_refusal() => SeerrError::Expired,
            _ => otherwise,
        }
    }

    /// A server with CSRF protection refuses the first change without a token from an answer.
    pub(crate) async fn prime(&self) -> Result<()> {
        if !self.jar().primed {
            self.get_answer("status", &[]).await?;
        }
        Ok(())
    }

    async fn send<B: Serialize + ?Sized>(
        &self,
        method: Method,
        route: &str,
        query: &[(&str, String)],
        body: Option<&B>,
        timeout: Duration,
    ) -> Result<Answer> {
        let changes = method != Method::GET;
        let mut url = join(&self.base(), &format!("api/v1/{route}"));
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
            // Seerr refuses a plus sign, even for a space, and an asterisk.
            let encoded = url
                .query()
                .map(|query| query.replace('+', "%20").replace('*', "%2A"));
            url.set_query(encoded.as_deref());
        }
        let mut request = self
            .http
            .request(method, url)
            .timeout(timeout)
            .header(ACCEPT, "application/json");
        {
            let jar = self.jar();
            if let Some(cookies) = jar.header() {
                request = request.header(COOKIE, cookies);
            }
            if let Some(token) = jar.cookies.get(CSRF_COOKIE).filter(|_| changes) {
                request = request.header("X-XSRF-TOKEN", percent_decode(token));
            }
        }
        if let Some(body) = body {
            request = request.json(body);
        }
        // The URL can hold the Quick Connect secret, so it stays out of the log.
        let unreachable = |error: reqwest::Error| {
            log::warn!("Seerr {route}: {}", error.without_url());
            SeerrError::Unreachable
        };
        let response = request.send().await.map_err(unreachable)?;
        let status = response.status().as_u16();
        self.jar().keep(response.headers());
        if !changes && response.status().is_success() {
            self.adopt(response.url(), route);
        }
        let body = response.bytes().await.map_err(unreachable)?.to_vec();
        Ok(Answer { status, body })
    }

    /// Moves to the address `answered` came from, so that changes are never redirected.
    fn adopt(&self, answered: &Url, route: &str) {
        let suffix = format!("api/v1/{route}");
        if let Some(path) = answered.path().strip_suffix(&suffix) {
            let mut base = answered.clone();
            base.set_query(None);
            base.set_fragment(None);
            base.set_path(path);
            *self.lock_address() = base;
        }
    }

    fn base(&self) -> Url {
        self.lock_address().clone()
    }

    fn lock_address(&self) -> MutexGuard<'_, Url> {
        self.state
            .address
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn known_briefs(&self) -> MutexGuard<'_, Briefs> {
        self.state
            .briefs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn jar(&self) -> MutexGuard<'_, Jar> {
        self.state
            .jar
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

fn parse_address(address: &str) -> Result<Url> {
    let address = address.trim();
    let full = if address.contains("://") {
        address.to_owned()
    } else {
        format!("https://{address}")
    };
    let mut url = Url::parse(&full).map_err(|_| SeerrError::InvalidAddress)?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none_or(str::is_empty) {
        return Err(SeerrError::InvalidAddress);
    }
    // Credentials typed in the address would be shown and stored with it.
    if !url.username().is_empty() || url.password().is_some() {
        return Err(SeerrError::InvalidAddress);
    }
    url.set_query(None);
    url.set_fragment(None);
    if !url.path().ends_with('/') {
        let path = format!("{}/", url.path());
        url.set_path(&path);
    }
    Ok(url)
}

/// Whether `to` is the server `from` is on, perhaps over https instead of http.
fn same_server(from: &Url, to: &Url) -> bool {
    let ports = (from.port_or_known_default(), to.port_or_known_default());
    from.host_str() == to.host_str()
        && match (from.scheme(), to.scheme()) {
            ("http", "https") => ports == (Some(80), Some(443)) || ports.0 == ports.1,
            (from, to) => from == to && ports.0 == ports.1,
        }
}

/// `route` below `base`, whose path ends with a slash.
fn join(base: &Url, route: &str) -> Url {
    let mut url = base.clone();
    url.set_path(&format!("{}{route}", base.path()));
    url
}

fn has_quick_connect(version: &str) -> bool {
    let mut parts = version
        .split(['.', '-'])
        .map_while(|part| part.parse::<u32>().ok());
    match (parts.next(), parts.next()) {
        (Some(major), Some(minor)) => (major, minor) >= QUICK_CONNECT_VERSION,
        // Development builds are named after a commit.
        _ => true,
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = (bytes[at] == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match hex {
            Some(byte) => {
                decoded.push(byte);
                at += 3;
            }
            None => {
                decoded.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::matchers::{any, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn client(mock: &MockServer) -> SeerrClient {
        SeerrClient::new(&mock.uri(), "0.0.0").unwrap_or_else(|error| panic!("{error}"))
    }

    async fn csrf_server() -> MockServer {
        let mock = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(200)
                    .append_header("set-cookie", "_csrf=s; Path=/; HttpOnly")
                    .append_header("set-cookie", "XSRF-TOKEN=a%2Fb; Path=/")
                    .append_header("set-cookie", "other=1")
                    .set_body_json(json!({ "version": "3.5.2" })),
            )
            .mount(&mock)
            .await;
        Mock::given(any())
            .respond_with(ResponseTemplate::new(204))
            .with_priority(9)
            .mount(&mock)
            .await;
        mock
    }

    #[tokio::test]
    async fn a_first_change_fetches_the_csrf_token_and_sends_it_back() {
        let mock = csrf_server().await;
        let client = client(&mock).with_session("sid");
        client.post("request", &json!({})).await.unwrap();
        client.delete("request/1", &[], TIMEOUT).await.unwrap();
        let requests = mock.received_requests().await.unwrap();
        let methods: Vec<&str> = requests.iter().map(|r| r.method.as_str()).collect();
        assert_eq!(methods, ["GET", "POST", "DELETE"]);
        assert!(!requests[0].headers.contains_key("x-xsrf-token"));
        for request in &requests[1..] {
            assert_eq!(request.headers["x-xsrf-token"], "a/b");
            assert_eq!(
                request.headers["cookie"],
                "XSRF-TOKEN=a%2Fb; _csrf=s; connect.sid=sid"
            );
        }
    }

    #[tokio::test]
    async fn another_server_gets_nothing() {
        let other = MockServer::start().await;
        let mock = MockServer::start().await;
        Mock::given(any())
            .respond_with(
                ResponseTemplate::new(307)
                    .insert_header("location", format!("{}/api/v1/x", other.uri())),
            )
            .mount(&mock)
            .await;
        let client = client(&mock).with_session("sid");
        let read = client.get_answer("x", &[]).await.unwrap();
        let sent = client
            .post("x", &json!({ "password": "pw" }))
            .await
            .unwrap();
        assert!(!read.is_success() && !sent.is_success());
        assert!(other.received_requests().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_redirect_on_the_same_server_is_adopted() {
        let mock = MockServer::start().await;
        Mock::given(path("/api/v1/status"))
            .respond_with(
                ResponseTemplate::new(301).insert_header("location", "/seerr/api/v1/status"),
            )
            .mount(&mock)
            .await;
        Mock::given(path("/seerr/api/v1/status"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&mock)
            .await;
        let client = client(&mock);
        client.get_answer("status", &[]).await.unwrap();
        assert_eq!(client.address(), format!("{}/seerr/", mock.uri()));
    }

    #[test]
    fn only_the_same_server_or_its_https_is_followed() {
        let same = |from: &str, to: &str| {
            same_server(&Url::parse(from).unwrap(), &Url::parse(to).unwrap())
        };
        assert!(same("http://a.example", "https://a.example/x"));
        assert!(same("https://a.example:5055", "https://a.example:5055/x"));
        assert!(!same("https://a.example", "http://a.example"));
        assert!(!same("https://a.example", "https://b.example"));
        assert!(!same("https://a.example", "https://a.example:8443"));
    }

    #[tokio::test]
    async fn errors_hold_no_secret() {
        let client = SeerrClient::new("http://127.0.0.1:1", "0.0.0").unwrap();
        let error = client
            .get_answer("check", &[("secret", "abc123".to_owned())])
            .await
            .err()
            .unwrap();
        assert_eq!(error, SeerrError::Unreachable);
        assert!(!format!("{error} {error:?}").contains("abc123"));
    }

    #[test]
    fn credentials_in_the_address_are_refused() {
        assert_eq!(
            parse_address("https://user:pw@seerr.example.com"),
            Err(SeerrError::InvalidAddress)
        );
    }
}
