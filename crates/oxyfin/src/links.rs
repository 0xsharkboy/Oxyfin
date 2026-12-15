//! Opens the page of an Oxyfin release in the browser, off the interface thread.

#[cfg(target_os = "linux")]
use std::sync::atomic::AtomicU32;

use url::Url;

/// Path segments every release page starts with.
const RELEASE_PATH: [&str; 3] = ["0xsharkboy", "Oxyfin", "releases"];

/// Opens `url`, the page of an Oxyfin release, in the browser and tells whether it was accepted
/// and dispatched to the opener thread; whether a browser then shows it is only logged. Any
/// other address is refused and logged.
pub fn open_release_page(url: &str) -> bool {
    let Some(url) = release_page(url) else {
        log::warn!("refusing to open a release page outside the Oxyfin releases");
        return false;
    };
    let spawned = std::thread::Builder::new()
        .name("open-release".into())
        .spawn(move || open(&url));
    if let Err(error) = spawned {
        log::warn!("cannot open the release page: {error}");
        return false;
    }
    true
}

/// `raw` normalized, when it is an Oxyfin release page on GitHub over HTTPS.
fn release_page(raw: &str) -> Option<String> {
    if raw
        .chars()
        .any(|c| c.is_whitespace() || c == '"' || c == ',')
    {
        return None;
    }
    // Parsing resolves dot segments, so they are refused in the raw text first.
    let raw_path = raw.split(['?', '#']).next().unwrap_or_default();
    if raw_path.split(['/', '\\']).any(dot_segment) {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    let mut segments = url.path_segments()?;
    let release = url.scheme() == "https"
        && url.host_str() == Some("github.com")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && RELEASE_PATH
            .iter()
            .all(|expected| segments.next() == Some(*expected))
        && !segments.any(dot_segment);
    release.then(|| url.to_string())
}

/// Whether `segment` is `.` or `..`, percent-encoded or not.
fn dot_segment(segment: &str) -> bool {
    let decoded = segment.to_ascii_lowercase().replace("%2e", ".");
    decoded == "." || decoded == ".."
}

#[cfg(target_os = "linux")]
fn open(url: &str) {
    if let Err(error) = portal_open(url) {
        log::info!("the OpenURI portal did not open the release page: {error}");
        run("xdg-open", url);
    }
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
fn open(url: &str) {
    run("xdg-open", url);
}

#[cfg(target_os = "macos")]
fn open(url: &str) {
    run("open", url);
}

#[cfg(target_os = "windows")]
fn open(url: &str) {
    run("explorer.exe", url);
}

/// Runs `program` with `url` and waits for it; the exit status is ignored, since some openers
/// report failure after opening the page.
fn run(program: &str, url: &str) {
    if let Err(error) = std::process::Command::new(program).arg(url).status() {
        log::warn!("cannot open the release page with {program}: {error}");
    }
}

/// Asks the desktop to open `url` through the OpenURI portal, which also works in the Flatpak,
/// and stays on the bus until the portal answers, since it may drop the requests of a caller
/// that left.
#[cfg(target_os = "linux")]
fn portal_open(url: &str) -> Result<(), String> {
    use std::collections::HashMap;
    use std::pin::Pin;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    use zbus::connection::Builder;
    use zbus::export::futures_core::Stream;
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

    const PORTAL: &str = "org.freedesktop.portal.Desktop";
    // The portal answers a denied or failed request with this code; 1 is a user cancel.
    const FAILED: u32 = 2;

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .map_err(|error| error.to_string())?;
    runtime.block_on(async {
        let connection =
            tokio::time::timeout(CALL_TIMEOUT, async { Builder::session()?.build().await })
                .await
                .map_err(|_| "no session bus in time".to_owned())?
                .map_err(|error| error.to_string())?;
        let sender = connection
            .unique_name()
            .map(|name| name.as_str().trim_start_matches(':').replace('.', "_"))
            .unwrap_or_default();
        let token = format!(
            "oxyfin_{}_{}",
            std::process::id(),
            REQUESTS.fetch_add(1, Ordering::Relaxed)
        );
        let request = zbus::Proxy::new(
            &connection,
            PORTAL,
            format!("/org/freedesktop/portal/desktop/request/{sender}/{token}"),
            "org.freedesktop.portal.Request",
        )
        .await
        .map_err(|error| error.to_string())?;
        let mut responses = request
            .receive_signal("Response")
            .await
            .map_err(|error| error.to_string())?;
        let options = HashMap::from([("handle_token", Value::from(token.as_str()))]);
        let body = ("", url, options);
        let call = connection.call_method(
            Some(PORTAL),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.OpenURI"),
            "OpenURI",
            &body,
        );
        tokio::time::timeout(CALL_TIMEOUT, call)
            .await
            .map_err(|_| "no answer in time".to_owned())?
            .and_then(|reply| reply.body().deserialize::<OwnedObjectPath>())
            .map_err(|error| error.to_string())?;
        let answer = std::future::poll_fn(|cx| Pin::new(&mut responses).poll_next(cx));
        match tokio::time::timeout(Duration::from_secs(120), answer).await {
            Ok(Some(message)) => {
                let (code, _) = message
                    .body()
                    .deserialize::<(u32, HashMap<String, OwnedValue>)>()
                    .map_err(|error| error.to_string())?;
                if code == FAILED {
                    return Err("the portal could not open it".to_owned());
                }
                Ok(())
            }
            // The request went through: no answer means the desktop is still busy with it.
            Ok(None) | Err(_) => Ok(()),
        }
    })
}

/// Number of portal requests made, which keeps their handle tokens apart.
#[cfg(target_os = "linux")]
static REQUESTS: AtomicU32 = AtomicU32::new(0);

/// How long the session bus and the portal have to take the request.
#[cfg(target_os = "linux")]
const CALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "https://github.com/0xsharkboy/Oxyfin/releases/tag/v0.2.3";

    #[test]
    fn refuses_foreign_release_urls() {
        for url in [
            "https://evil.example/x",
            "http://github.com/0xsharkboy/Oxyfin/releases/tag/v1",
            "https://github.com/0xsharkboy/Oxyfin/releases/../../../evil/repo",
            "https://github.com/0xsharkboy/Oxyfin/releases/%2e%2e/%2E%2E/evil",
            "https://github.com/0xsharkboy/Oxyfin/releases/..\\..\\evil",
            "https://github.com/0xsharkboy/Oxyfin/releases/tag/v1 --flag",
            "https://github.com/0xsharkboy/Oxyfin/releases/tag/v1,https://evil.example",
            "https://user:pass@github.com/0xsharkboy/Oxyfin/releases/tag/v1",
            "https://github.com:8443/0xsharkboy/Oxyfin/releases/tag/v1",
            "https://github.com.evil.example/0xsharkboy/Oxyfin/releases/tag/v1",
            "https://github.com/0xsharkboy/Oxyfin/issues",
            "https://github.com/0xsharkboy/Oxyfin/releases\"",
        ] {
            assert_eq!(release_page(url), None, "{url}");
            assert!(!open_release_page(url), "{url}");
        }
    }

    #[test]
    fn accepts_and_normalizes_release_pages() {
        assert_eq!(release_page(PAGE).as_deref(), Some(PAGE));
        assert_eq!(
            release_page("HTTPS://GitHub.com/0xsharkboy/Oxyfin/releases/tag/v0.2.3").as_deref(),
            Some(PAGE)
        );
    }
}
