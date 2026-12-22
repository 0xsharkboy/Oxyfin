//! Reading a server, cookies, redirects and images.

mod common;

use common::{answer, paths, seerr, settings};
use oxyfin_seerr::{SeerrClient, SeerrError, SeerrServer};
use serde_json::json;
use url::Url;
use wiremock::matchers::{any, method};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn client(address: &str) -> SeerrClient {
    SeerrClient::new(address, "0.0.0").unwrap_or_else(|error| panic!("{address}: {error}"))
}

fn info(cached_images: bool) -> SeerrServer {
    SeerrServer {
        version: "3.5.2".into(),
        quick_connect: true,
        partial_requests: true,
        specials: false,
        cached_images,
    }
}

#[tokio::test]
async fn versions_decide_quick_connect() {
    for (version, expected) in [
        ("2.7.3", false),
        ("3.3.0", false),
        ("3.4.0", true),
        ("3.10.1", true),
        ("4.0.0", true),
        ("develop-abc", true),
    ] {
        let mock = seerr(version).await;
        let server = client(&mock.uri()).server().await.unwrap();
        assert_eq!(server.quick_connect, expected, "{version}");
        assert!(server.partial_requests);
        assert!(!server.specials);
        assert!(!server.cached_images);
    }
}

#[tokio::test]
async fn an_address_that_is_not_seerr_is_explained() {
    let mock = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html></html>"))
        .mount(&mock)
        .await;
    assert_eq!(
        client(&mock.uri()).server().await,
        Err(SeerrError::NotSeerr)
    );
    let empty = MockServer::start().await;
    assert_eq!(
        client(&empty.uri()).server().await,
        Err(SeerrError::NotSeerr)
    );
}

#[tokio::test]
async fn a_server_without_jellyfin_or_not_set_up_is_refused() {
    for (key, value, error) in [
        ("mediaServerType", json!(1), SeerrError::NotJellyfin),
        ("initialized", json!(false), SeerrError::NotSetUp),
    ] {
        let mock = MockServer::start().await;
        let mut public = settings();
        public[key] = value;
        answer(&mock, "GET", "status", 200, json!({ "version": "3.5.2" })).await;
        answer(&mock, "GET", "settings/public", 200, public).await;
        assert_eq!(client(&mock.uri()).server().await, Err(error));
    }
}

#[tokio::test]
async fn a_sub_path_is_kept() {
    for end in ["", "/"] {
        let mock = MockServer::start().await;
        let _ = client(&format!("{}/seerr{end}", mock.uri())).server().await;
        assert_eq!(paths(&mock, "GET").await, ["/seerr/api/v1/status"]);
    }
}

#[test]
fn addresses_are_completed_or_refused() {
    assert_eq!(
        client(" seerr.example.com ").address(),
        "https://seerr.example.com/"
    );
    for address in ["", "ftp://example.com", "https://"] {
        assert_eq!(
            SeerrClient::new(address, "0.0.0").err(),
            Some(SeerrError::InvalidAddress),
            "{address}"
        );
    }
}

#[tokio::test]
async fn an_unreachable_server_is_told() {
    // A stopped mock server goes back to a pool and may still answer.
    let address = "http://127.0.0.1:1";
    assert_eq!(client(address).server().await, Err(SeerrError::Unreachable));
}

#[tokio::test]
async fn images_carry_no_credentials() {
    for cached in [true, false] {
        let mock = seerr("3.5.2").await;
        let host = MockServer::start().await;
        for server in [&mock, &host] {
            Mock::given(any())
                .respond_with(ResponseTemplate::new(200).set_body_bytes(b"img".to_vec()))
                .mount(server)
                .await;
        }
        let client = client(&mock.uri())
            .with_image_host(Url::parse(&host.uri()).unwrap())
            .with_session("s%3Asecret");
        let bytes = client.image(&info(cached), "/a.jpg", "w342").await.unwrap();
        assert_eq!(bytes, b"img");
        let (asked, idle, path) = if cached {
            (&mock, &host, "/imageproxy/tmdb/t/p/w342/a.jpg")
        } else {
            (&host, &mock, "/t/p/w342/a.jpg")
        };
        assert!(idle.received_requests().await.unwrap().is_empty());
        let requests = asked.received_requests().await.unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].url.path(), path);
        for header in ["cookie", "authorization", "x-xsrf-token"] {
            assert!(!requests[0].headers.contains_key(header), "{header}");
        }
    }
}

#[tokio::test]
async fn an_odd_image_path_is_refused() {
    let host = MockServer::start().await;
    let client =
        client("https://seerr.example.com").with_image_host(Url::parse(&host.uri()).unwrap());
    for path in [
        "/../x",
        "//evil/x",
        "https://evil/x",
        "",
        "/",
        "/a/b",
        "/..",
    ] {
        assert!(
            client.image(&info(false), path, "w342").await.is_err(),
            "{path}"
        );
    }
    assert!(host.received_requests().await.unwrap().is_empty());
}

#[test]
fn debug_hides_the_cookie() {
    let client = client("https://seerr.example.com").with_session("s%3Asecret");
    assert_eq!(client.session_cookie().as_deref(), Some("s%3Asecret"));
    let shown = format!("{client:?}");
    assert!(shown.contains("seerr.example.com"));
    assert!(!shown.contains("secret"));
}
