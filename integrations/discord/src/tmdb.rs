//! Public posters from The Movie Database (TMDB), for an activity that must not
//! point at the Jellyfin server.

use crate::error::{Result, TmdbError};
use oxyfin_api::client_builder;
use reqwest::Client;
use reqwest::header::{ACCEPT, AUTHORIZATION};
use serde::Deserialize;
use std::time::Duration;
use url::Url;

const TMDB_API: &str = "https://api.themoviedb.org/";
const TIMEOUT: Duration = Duration::from_secs(10);
/// Where TMDB serves posters, 500 pixels wide.
pub const TMDB_POSTERS: &str = "https://image.tmdb.org/t/p/w500";

/// What a TMDB identifier names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TmdbKind {
    /// A movie.
    Movie,
    /// A TV series.
    Show,
}

impl TmdbKind {
    fn segment(self) -> &'static str {
        match self {
            Self::Movie => "movie",
            Self::Show => "tv",
        }
    }
}

#[derive(Deserialize)]
struct Details {
    #[serde(default)]
    poster_path: Option<String>,
}

/// Reads posters from a TMDB-compatible API.
pub struct Tmdb {
    client: Client,
    base: Url,
    token: String,
}

impl std::fmt::Debug for Tmdb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tmdb")
            .field("base", &self.base.as_str())
            .finish_non_exhaustive()
    }
}

impl Tmdb {
    /// Builds a client reading from `base` with the API read access `token`,
    /// identifying itself as `Oxyfin/<app_version>`.
    pub fn new(base: Url, token: &str, app_version: &str) -> Result<Self> {
        let client = client_builder()
            .timeout(TIMEOUT)
            .user_agent(format!("Oxyfin/{app_version}"))
            .build()
            .map_err(|source| TmdbError::Transport {
                route: "tmdb".to_owned(),
                source,
            })?;
        Ok(Self {
            client,
            base,
            token: token.to_owned(),
        })
    }

    /// Builds a client reading from the public TMDB API.
    pub fn public(token: &str, app_version: &str) -> Result<Self> {
        let base = Url::parse(TMDB_API).map_err(|e| TmdbError::InvalidAddress(e.to_string()))?;
        Self::new(base, token, app_version)
    }

    /// The address of the poster of the `kind` with TMDB identifier `id`, or
    /// `None` when TMDB has none or `id` is not a TMDB identifier.
    pub async fn poster(&self, kind: TmdbKind, id: &str) -> Result<Option<String>> {
        if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
            return Ok(None);
        }
        let route = format!("3/{}/{id}", kind.segment());
        let transport = |source: reqwest::Error| TmdbError::Transport {
            route: route.clone(),
            source: source.without_url(),
        };
        let mut endpoint = self.base.clone();
        if let Ok(mut segments) = endpoint.path_segments_mut() {
            segments.pop_if_empty().extend(route.split('/'));
        }
        let response = self
            .client
            .get(endpoint)
            .header(ACCEPT, "application/json")
            .header(AUTHORIZATION, format!("Bearer {}", self.token))
            .send()
            .await
            .map_err(transport)?;
        let status = response.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(TmdbError::Status {
                route,
                status: status.as_u16(),
            });
        }
        let bytes = response.bytes().await.map_err(transport)?;
        let details: Details =
            serde_json::from_slice(&bytes).map_err(|source| TmdbError::Decode {
                route: route.clone(),
                source,
            })?;
        Ok(details
            .poster_path
            .filter(|path| {
                path.starts_with('/')
                    && path.len() > 1
                    && path
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"/._-".contains(&byte))
            })
            .map(|path| format!("{TMDB_POSTERS}{path}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn tmdb(mock: &MockServer) -> Tmdb {
        Tmdb::new(
            Url::parse(&format!("{}/", mock.uri())).unwrap(),
            "secret",
            "9.9.9",
        )
        .unwrap()
    }

    #[tokio::test]
    async fn reads_the_poster_of_a_movie_and_a_show() {
        let mock = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/3/movie/603"))
            .and(header("authorization", "Bearer secret"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"id": 603, "poster_path": "/m.jpg"})),
            )
            .mount(&mock)
            .await;
        Mock::given(method("GET"))
            .and(path("/3/tv/1399"))
            .and(header("authorization", "Bearer secret"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"poster_path": "/s.jpg"})),
            )
            .mount(&mock)
            .await;
        let tmdb = tmdb(&mock).await;
        assert_eq!(
            tmdb.poster(TmdbKind::Movie, "603")
                .await
                .unwrap()
                .as_deref(),
            Some("https://image.tmdb.org/t/p/w500/m.jpg")
        );
        assert_eq!(
            tmdb.poster(TmdbKind::Show, "1399")
                .await
                .unwrap()
                .as_deref(),
            Some("https://image.tmdb.org/t/p/w500/s.jpg")
        );
    }

    #[tokio::test]
    async fn no_poster_unknown_items_and_odd_ids_give_none() {
        let mock = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/3/movie/1"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"poster_path": null})),
            )
            .mount(&mock)
            .await;
        Mock::given(method("GET"))
            .and(path("/3/movie/2"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&mock)
            .await;
        Mock::given(method("GET"))
            .and(path("/3/movie/3"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"poster_path": "/../x?y.jpg"})),
            )
            .mount(&mock)
            .await;
        let tmdb = tmdb(&mock).await;
        for id in ["1", "2", "3", "", "12/../34", "abc"] {
            assert_eq!(
                tmdb.poster(TmdbKind::Movie, id).await.unwrap(),
                None,
                "{id}"
            );
        }
    }

    #[tokio::test]
    async fn errors_never_show_the_token() {
        let mock = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&mock)
            .await;
        let error = tmdb(&mock)
            .await
            .poster(TmdbKind::Movie, "603")
            .await
            .unwrap_err();
        assert!(matches!(error, TmdbError::Status { status: 401, .. }));
        assert!(!format!("{error:?}").contains("secret"));
        assert!(!format!("{:?}", tmdb(&mock).await).contains("secret"));
    }
}
