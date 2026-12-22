//! Signing in with Quick Connect or a password, and what the account may do.

mod common;

use common::{answer, paths, seerr};
use oxyfin_seerr::{Account, MediaKind, SeerrClient, SeerrError};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const USER: &str = "28dd79b9f3564a398568f3d0ca90f9de";
const CODE: &str = "123456";

fn client(mock: &MockServer) -> SeerrClient {
    SeerrClient::new(&mock.uri(), "0.0.0").unwrap_or_else(|error| panic!("{error}"))
}

fn me(jellyfin: &str) -> Value {
    json!({ "id": 7, "displayName": "Alice", "permissions": 32, "jellyfinUserId": jellyfin })
}

async fn signs_in(mock: &MockServer, route: &str) {
    Mock::given(method("POST"))
        .and(path(format!("/api/v1/{route}")))
        .respond_with(
            ResponseTemplate::new(200)
                .append_header("set-cookie", "connect.sid=s%3Anew; Path=/; HttpOnly")
                .set_body_json(json!({ "id": 7 })),
        )
        .mount(mock)
        .await;
}

/// A server whose Quick Connect code is approved at the second check.
async fn quick_connect() -> MockServer {
    let mock = seerr("3.5.2").await;
    answer(
        &mock,
        "POST",
        "auth/jellyfin/quickconnect/initiate",
        200,
        json!({ "code": CODE, "secret": "s3" }),
    )
    .await;
    Mock::given(method("GET"))
        .and(path("/api/v1/auth/jellyfin/quickconnect/check"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "authenticated": false })))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&mock)
        .await;
    answer(
        &mock,
        "GET",
        "auth/jellyfin/quickconnect/check",
        200,
        json!({ "authenticated": true }),
    )
    .await;
    mock
}

#[tokio::test]
async fn quick_connect_signs_in() {
    let mock = quick_connect().await;
    signs_in(&mock, "auth/jellyfin/quickconnect/authenticate").await;
    answer(&mock, "GET", "auth/me", 200, me(USER)).await;
    let codes = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&codes);
    let client = client(&mock);
    let account = client
        .quick_connect(USER, |code| async move {
            seen.lock().unwrap().push(code);
            true
        })
        .await
        .unwrap();
    assert_eq!((account.id, account.name.as_str()), (7, "Alice"));
    assert_eq!(*codes.lock().unwrap(), [CODE]);
    assert_eq!(client.session_cookie().as_deref(), Some("s%3Anew"));
    let requests = mock.received_requests().await.unwrap();
    let last = requests
        .iter()
        .rfind(|r| r.method.as_str() == "POST")
        .unwrap();
    assert_eq!(
        last.body_json::<Value>().unwrap(),
        json!({ "secret": "s3" })
    );
}

#[tokio::test]
async fn a_code_jellyfin_refuses_falls_back() {
    let mock = quick_connect().await;
    let result = client(&mock).quick_connect(USER, |_| async { false }).await;
    assert_eq!(result, Err(SeerrError::QuickConnectFailed));
    assert_eq!(
        paths(&mock, "POST").await,
        ["auth/jellyfin/quickconnect/initiate"]
    );
}

#[tokio::test]
async fn a_server_without_quick_connect_falls_back() {
    let mock = seerr("3.5.2").await;
    let result = client(&mock).quick_connect(USER, |_| async { true }).await;
    assert_eq!(result, Err(SeerrError::QuickConnectFailed));
}

#[tokio::test]
async fn an_account_seerr_does_not_take_is_denied() {
    let mock = quick_connect().await;
    let route = "auth/jellyfin/quickconnect/authenticate";
    answer(
        &mock,
        "POST",
        route,
        403,
        json!({ "message": "Access denied." }),
    )
    .await;
    let result = client(&mock).quick_connect(USER, |_| async { true }).await;
    assert_eq!(result, Err(SeerrError::AccessDenied));
}

#[tokio::test]
async fn a_password_signs_in() {
    let mock = seerr("3.3.0").await;
    signs_in(&mock, "auth/jellyfin").await;
    answer(&mock, "GET", "auth/me", 200, me(USER)).await;
    let client = client(&mock);
    client.sign_in(USER, "alice", "pw").await.unwrap();
    assert!(client.session_cookie().is_some());
    let requests = mock.received_requests().await.unwrap();
    let sent = requests
        .iter()
        .find(|r| r.method.as_str() == "POST")
        .unwrap();
    assert_eq!(
        sent.body_json::<Value>().unwrap(),
        json!({ "username": "alice", "password": "pw" })
    );
}

#[tokio::test]
async fn a_refused_password_or_account_is_told() {
    for (status, error) in [
        (401, SeerrError::WrongPassword),
        (403, SeerrError::AccessDenied),
        (500, SeerrError::Server(500)),
    ] {
        let mock = seerr("3.3.0").await;
        answer(&mock, "POST", "auth/jellyfin", status, json!({})).await;
        let client = client(&mock);
        assert_eq!(client.sign_in(USER, "alice", "pw").await, Err(error));
        assert_eq!(client.session_cookie(), None);
    }
}

#[tokio::test]
async fn another_jellyfin_account_is_signed_out() {
    for other in [json!("ffffffffffffffffffffffffffffffff"), Value::Null] {
        let mock = seerr("3.3.0").await;
        signs_in(&mock, "auth/jellyfin").await;
        let mut account = me(USER);
        account["jellyfinUserId"] = other;
        answer(&mock, "GET", "auth/me", 200, account).await;
        answer(&mock, "POST", "auth/logout", 200, json!({})).await;
        let client = client(&mock);
        assert_eq!(
            client.sign_in(USER, "alice", "pw").await,
            Err(SeerrError::OtherAccount)
        );
        assert_eq!(paths(&mock, "POST").await, ["auth/jellyfin", "auth/logout"]);
        assert_eq!(client.session_cookie(), None);
    }
}

#[tokio::test]
async fn identifiers_match_without_dashes_or_case() {
    let mock = seerr("3.3.0").await;
    signs_in(&mock, "auth/jellyfin").await;
    let dashed = "28DD79B9-f356-4a39-8568-f3d0ca90f9de";
    answer(&mock, "GET", "auth/me", 200, me(dashed)).await;
    assert!(client(&mock).sign_in(USER, "alice", "pw").await.is_ok());
}

#[tokio::test]
async fn a_dead_session_is_expired() {
    let mock = seerr("3.5.2").await;
    answer(&mock, "GET", "auth/me", 403, json!({ "status": 403 })).await;
    let client = client(&mock).with_session("old");
    assert_eq!(client.account().await, Err(SeerrError::Expired));
}

#[tokio::test]
async fn signing_out_works_without_an_answer() {
    let client = SeerrClient::new("http://127.0.0.1:1", "0.0.0")
        .unwrap()
        .with_session("old");
    client.sign_out().await;
    assert_eq!(client.session_cookie(), None);
}

#[test]
fn permissions_decide_what_is_allowed() {
    let account = |permissions| Account {
        id: 1,
        name: String::new(),
        permissions,
        jellyfin_user: None,
    };
    let allowed = |permissions| {
        let account = account(permissions);
        (
            account.may_request(MediaKind::Movie),
            account.may_request(MediaKind::Show),
            account.manages_requests(),
        )
    };
    assert_eq!(allowed(2), (true, true, true));
    assert_eq!(allowed(32), (true, true, false));
    assert_eq!(allowed(262_144), (true, false, false));
    assert_eq!(allowed(524_288), (false, true, false));
    assert_eq!(allowed(16), (false, false, true));
    assert_eq!(allowed(0), (false, false, false));
}
