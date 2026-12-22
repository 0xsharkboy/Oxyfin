//! A simulated Seerr server.
#![allow(dead_code)]

use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Mounts `verb route` (below `/api/v1/`) answering `status` with `body`.
pub async fn answer(mock: &MockServer, verb: &str, route: &str, status: u16, body: Value) {
    Mock::given(method(verb))
        .and(path(format!("/api/v1/{route}")))
        .respond_with(ResponseTemplate::new(status).set_body_json(body))
        .mount(mock)
        .await;
}

/// Public settings of a server that signs in with Jellyfin.
pub fn settings() -> Value {
    json!({
        "initialized": true,
        "mediaServerType": 2,
        "partialRequestsEnabled": true,
        "enableSpecialEpisodes": false,
        "cacheImages": false
    })
}

/// A server of `version` answering its public routes.
pub async fn seerr(version: &str) -> MockServer {
    let mock = MockServer::start().await;
    answer(&mock, "GET", "status", 200, json!({ "version": version })).await;
    answer(&mock, "GET", "settings/public", 200, settings()).await;
    mock
}

/// Paths of the requests received with `verb`, in order.
pub async fn paths(mock: &MockServer, verb: &str) -> Vec<String> {
    mock.received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|request| request.method.as_str() == verb)
        .map(|request| request.url.path().trim_start_matches("/api/v1/").to_owned())
        .collect()
}
