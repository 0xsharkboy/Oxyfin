//! Newest published Oxyfin release, read from the GitHub releases API.

use crate::http::client_builder;
use crate::{Error, Result};
use reqwest::Client;
use reqwest::header::ACCEPT;
use serde::Deserialize;
use std::time::Duration;
use url::Url;

const GITHUB_API: &str = "https://api.github.com/";
const ROUTE: &str = "repos/0xsharkboy/Oxyfin/releases";
const TIMEOUT: Duration = Duration::from_secs(10);

/// A published release of Oxyfin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// Release tag without its leading `v`.
    pub version: String,
    /// Address of the release page.
    pub url: String,
}

#[derive(Deserialize)]
struct RawRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

/// Reads the list of Oxyfin releases from a GitHub-compatible API.
#[derive(Debug)]
pub struct ReleaseFeed {
    client: Client,
    endpoint: Url,
}

impl ReleaseFeed {
    /// Builds a feed reading from `base`, identifying itself as `Oxyfin/<app_version>`.
    pub fn new(base: Url, app_version: &str) -> Result<Self> {
        let mut endpoint = base;
        if let Ok(mut segments) = endpoint.path_segments_mut() {
            segments.pop_if_empty().extend(ROUTE.split('/'));
        }
        endpoint.query_pairs_mut().append_pair("per_page", "10");
        let client = client_builder()
            .timeout(TIMEOUT)
            .user_agent(format!("Oxyfin/{app_version}"))
            .build()
            .map_err(|source| Error::Transport {
                route: ROUTE.to_owned(),
                source,
            })?;
        Ok(Self { client, endpoint })
    }

    /// Builds a feed reading from the public GitHub API.
    pub fn github(app_version: &str) -> Result<Self> {
        let base = Url::parse(GITHUB_API).map_err(|e| Error::InvalidUrl(e.to_string()))?;
        Self::new(base, app_version)
    }

    /// The most recent release that is not a draft, skipping pre-releases unless
    /// `prereleases` is set, or `None` when there is none.
    pub async fn newest(&self, prereleases: bool) -> Result<Option<Release>> {
        let transport = |source: reqwest::Error| Error::Transport {
            route: ROUTE.to_owned(),
            source: source.without_url(),
        };
        let response = self
            .client
            .get(self.endpoint.clone())
            .header(ACCEPT, "application/vnd.github+json")
            .send()
            .await
            .map_err(transport)?;
        let status = response.status();
        if !status.is_success() {
            return Err(Error::status(ROUTE, status.as_u16(), ""));
        }
        let bytes = response.bytes().await.map_err(transport)?;
        let releases: Vec<RawRelease> =
            serde_json::from_slice(&bytes).map_err(|source| Error::Decode {
                route: ROUTE.to_owned(),
                source,
            })?;
        Ok(releases
            .into_iter()
            .find(|r| !r.draft && (prereleases || !r.prerelease))
            .map(|r| Release {
                version: r
                    .tag_name
                    .strip_prefix('v')
                    .unwrap_or(&r.tag_name)
                    .to_owned(),
                url: r.html_url,
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const TAG_URL: &str = "https://github.com/0xsharkboy/Oxyfin/releases/tag";

    async fn feed(mock: &MockServer) -> ReleaseFeed {
        ReleaseFeed::new(Url::parse(&format!("{}/", mock.uri())).unwrap(), "9.9.9").unwrap()
    }

    #[tokio::test]
    async fn newest_skips_drafts_and_keeps_prereleases() {
        let mock = MockServer::start().await;
        let body = serde_json::json!([
            {"tag_name": "v0.3.0", "html_url": format!("{TAG_URL}/v0.3.0"), "draft": true, "prerelease": false},
            {"tag_name": "v0.2.3", "html_url": format!("{TAG_URL}/v0.2.3"), "draft": false, "prerelease": true},
        ]);
        Mock::given(method("GET"))
            .and(path("/repos/0xsharkboy/Oxyfin/releases"))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&mock)
            .await;
        let release = feed(&mock).await.newest(true).await.unwrap();
        assert_eq!(
            release,
            Some(Release {
                version: "0.2.3".to_owned(),
                url: format!("{TAG_URL}/v0.2.3"),
            })
        );
    }

    #[tokio::test]
    async fn newest_can_skip_prereleases() {
        let mock = MockServer::start().await;
        let body = serde_json::json!([
            {"tag_name": "v1.1.0", "html_url": format!("{TAG_URL}/v1.1.0"), "draft": false, "prerelease": true},
            {"tag_name": "v1.0.1", "html_url": format!("{TAG_URL}/v1.0.1"), "draft": false, "prerelease": false},
        ]);
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&mock)
            .await;
        let release = feed(&mock).await.newest(false).await.unwrap();
        assert_eq!(release.map(|r| r.version), Some("1.0.1".to_owned()));
    }

    #[tokio::test]
    async fn newest_sends_the_user_agent_and_accept_headers() {
        let mock = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/0xsharkboy/Oxyfin/releases"))
            .and(query_param("per_page", "10"))
            .and(header("User-Agent", "Oxyfin/9.9.9"))
            .and(header("Accept", "application/vnd.github+json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .expect(1)
            .mount(&mock)
            .await;
        feed(&mock).await.newest(true).await.unwrap();
    }

    #[tokio::test]
    async fn newest_of_an_empty_list_is_none() {
        let mock = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
            .mount(&mock)
            .await;
        assert_eq!(feed(&mock).await.newest(true).await.unwrap(), None);
    }

    #[tokio::test]
    async fn newest_reports_http_errors() {
        let mock = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(403))
            .mount(&mock)
            .await;
        assert!(feed(&mock).await.newest(true).await.is_err());
    }
}
