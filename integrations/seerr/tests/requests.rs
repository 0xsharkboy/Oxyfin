//! Requesting, cancelling, deleting and quotas.

mod common;

use common::{answer, seerr};
use oxyfin_seerr::{Account, QuotaLeft, Seasons, SeerrClient, SeerrError};
use serde_json::{Value, json};
use std::time::Duration;
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

fn client(mock: &MockServer) -> SeerrClient {
    SeerrClient::new(&mock.uri(), "0.0.0")
        .unwrap_or_else(|error| panic!("{error}"))
        .with_session("sid")
}

async fn bodies(mock: &MockServer) -> Vec<Value> {
    let requests = mock.received_requests().await.unwrap_or_default();
    let sent = requests.iter().filter(|r| r.method.as_str() == "POST");
    sent.filter_map(|r| r.body_json().ok()).collect()
}

#[tokio::test]
async fn requests_say_what_they_ask_for() {
    let mock = seerr("3.5.2").await;
    answer(&mock, "POST", "request", 201, json!({ "id": 1 })).await;
    let client = client(&mock);
    client.request_movie(603).await.unwrap();
    client
        .request_show(1399, Seasons::Only(vec![2, 3]))
        .await
        .unwrap();
    client.request_show(1399, Seasons::All).await.unwrap();
    assert_eq!(
        bodies(&mock).await,
        [
            json!({ "mediaType": "movie", "mediaId": 603, "is4k": false }),
            json!({ "mediaType": "tv", "mediaId": 1399, "is4k": false, "seasons": [2, 3] }),
            json!({ "mediaType": "tv", "mediaId": 1399, "is4k": false, "seasons": "all" }),
        ]
    );
}

#[tokio::test]
async fn each_refusal_has_its_error() {
    for (status, message, me, error) in [
        (
            409,
            "Request for this media already exists.",
            200,
            SeerrError::AlreadyRequested,
        ),
        (
            202,
            "No seasons available to request",
            200,
            SeerrError::NothingToRequest,
        ),
        (403, "Movie Quota exceeded.", 200, SeerrError::QuotaReached),
        (
            403,
            "This media is blocklisted.",
            200,
            SeerrError::Blocklisted,
        ),
        (
            403,
            "You do not have permission",
            200,
            SeerrError::NotAllowed,
        ),
        (403, "You do not have permission", 403, SeerrError::Expired),
        (500, "", 200, SeerrError::Server(500)),
    ] {
        let mock = seerr("3.5.2").await;
        answer(
            &mock,
            "POST",
            "request",
            status,
            json!({ "message": message }),
        )
        .await;
        answer(&mock, "GET", "auth/me", me, json!({ "id": 7 })).await;
        assert_eq!(
            client(&mock).request_movie(603).await,
            Err(error),
            "{message}"
        );
    }
}

#[tokio::test]
async fn cancelling_what_is_gone_succeeds() {
    for (status, me, result) in [
        (204, 200, Ok(())),
        (404, 200, Ok(())),
        (401, 200, Err(SeerrError::NotAllowed)),
        (401, 403, Err(SeerrError::Expired)),
    ] {
        let mock = seerr("3.5.2").await;
        answer(&mock, "DELETE", "request/12", status, json!({})).await;
        answer(&mock, "GET", "auth/me", me, json!({ "id": 7 })).await;
        assert_eq!(client(&mock).cancel_request(12).await, result, "{status}");
    }
}

#[tokio::test]
async fn deleting_asks_for_the_standard_version() {
    let mock = seerr("3.5.2").await;
    answer(&mock, "DELETE", "media/5/file", 204, json!({})).await;
    client(&mock).delete_media(5).await.unwrap();
    let requests = mock.received_requests().await.unwrap();
    assert_eq!(requests[1].url.path(), "/api/v1/media/5/file");
    assert_eq!(requests[1].url.query(), Some("is4k=false"));
}

#[tokio::test]
async fn a_deletion_answered_not_found_is_a_failure() {
    // Seerr 3.3.0 answers 404 whatever went wrong, also when nothing was deleted.
    let mock = seerr("3.3.0").await;
    answer(&mock, "DELETE", "media/5/file", 404, json!({})).await;
    let result = client(&mock).delete_media(5).await;
    assert_eq!(result, Err(SeerrError::Server(404)));
}

#[tokio::test]
async fn a_deletion_without_an_answer_is_unconfirmed() {
    let mock = seerr("3.3.0").await;
    Mock::given(method("DELETE"))
        .respond_with(ResponseTemplate::new(204).set_delay(Duration::from_secs(5)))
        .mount(&mock)
        .await;
    let client = client(&mock).with_delete_timeout(Duration::from_millis(200));
    assert_eq!(client.delete_media(5).await, Err(SeerrError::Unconfirmed));
    let gone = SeerrClient::new("http://127.0.0.1:1", "0.0.0").unwrap();
    assert_eq!(
        gone.delete_media(5).await,
        Err(SeerrError::Unreachable),
        "nothing was sent"
    );
}

#[tokio::test]
async fn a_quota_gives_what_is_left() {
    let mock = seerr("3.5.2").await;
    let quota = json!({
        "movie": { "days": 7, "limit": 5, "used": 6, "remaining": 0, "restricted": true },
        "tv": { "used": 3, "restricted": false }
    });
    answer(&mock, "GET", "user/7/quota", 200, quota).await;
    let account = Account {
        id: 7,
        name: String::new(),
        permissions: 32,
        jellyfin_user: None,
    };
    let quota = client(&mock).quota(&account).await.unwrap();
    let movies = QuotaLeft {
        left: 0,
        limit: 5,
        days: 7,
    };
    assert_eq!((quota.movies, quota.shows), (Some(movies), None));
}
