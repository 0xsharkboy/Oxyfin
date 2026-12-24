//! What the Discord activity shows for the item playing.

use std::time::Duration;

use oxyfin_api::{ClientInfo, ItemId, Server, UserId};
use oxyfin_discord::{Posters, Presence, Title, Tmdb, presence_for};
use serde_json::json;
use url::Url;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const NOW: i64 = 1_800_000_000;

fn episode() -> Title {
    Title {
        title: "The Pact".into(),
        series_name: Some("Les Veilleurs".into()),
        episode_label: Some("S02E05".into()),
        year: Some(2024),
    }
}

fn movie(year: Option<i32>) -> Title {
    Title {
        title: "Night Train".into(),
        series_name: None,
        episode_label: None,
        year,
    }
}

fn serialized(presence: &Presence) -> String {
    serde_json::to_string(presence).unwrap_or_else(|error| panic!("cannot serialize: {error}"))
}

#[test]
fn presence_episode_fields() {
    let presence = presence_for(
        &episode(),
        Duration::from_secs(600),
        Some(Duration::from_secs(2400)),
        false,
        None,
        NOW,
    );
    assert_eq!(presence.details, "Les Veilleurs");
    assert_eq!(presence.state, "S02E05 · The Pact");
    assert_eq!(presence.start, Some(NOW - 600));
    assert_eq!(presence.end, Some(NOW - 600 + 2400));
    let (start, end) = (presence.start.unwrap(), presence.end.unwrap());
    assert_eq!(end - start, 2400);
}

#[test]
fn presence_movie_shows_its_year() {
    let presence = presence_for(&movie(Some(2019)), Duration::ZERO, None, false, None, NOW);
    assert_eq!(presence.details, "Night Train");
    assert_eq!(presence.state, "2019");
    assert_eq!(presence.start, Some(NOW));
    assert_eq!(presence.end, None);

    let presence = presence_for(&movie(None), Duration::ZERO, None, false, None, NOW);
    assert_eq!(presence.state, "");
}

#[test]
fn presence_paused_has_no_timestamps() {
    let presence = presence_for(
        &episode(),
        Duration::from_secs(600),
        Some(Duration::from_secs(2400)),
        true,
        None,
        NOW,
    );
    assert!(presence.state.ends_with(" · Paused"), "{}", presence.state);
    assert_eq!(presence.start, None);
    assert_eq!(presence.end, None);

    let presence = presence_for(&movie(None), Duration::ZERO, None, true, None, NOW);
    assert_eq!(presence.state, "Paused");
}

#[test]
fn presence_never_contains_server() {
    let poster = "https://image.tmdb.org/t/p/w500/abc.jpg".to_owned();
    let presence = presence_for(
        &episode(),
        Duration::from_secs(1),
        Some(Duration::from_secs(2)),
        false,
        Some(poster.clone()),
        NOW,
    );
    assert_eq!(presence.large_image, poster);
    let json = serialized(&presence).replace(&poster, "");
    assert!(!json.contains("http"), "{json}");

    let presence = presence_for(
        &episode(),
        Duration::from_secs(1),
        None,
        false,
        Some("https://jellyfin.example.org/Items/abc/Images/Primary".into()),
        NOW,
    );
    assert!(!serialized(&presence).contains("http"));
    assert_eq!(presence.large_image, "oxyfin");
}

#[test]
fn presence_fallback_image() {
    let presence = presence_for(&episode(), Duration::ZERO, None, false, None, NOW);
    assert_eq!(presence.large_image, "oxyfin");
    assert_eq!(presence.large_text, "Oxyfin");
}

#[test]
fn presence_long_texts_are_cut_to_what_discord_accepts() {
    let mut title = movie(None);
    title.title = "é".repeat(300);
    let presence = presence_for(&title, Duration::ZERO, None, false, None, NOW);
    assert_eq!(presence.details.chars().count(), 128);
    assert!(presence.details.ends_with('…'));
}

async fn item(mock: &MockServer, id: &str, body: serde_json::Value) {
    Mock::given(method("GET"))
        .and(path(format!("/Items/{id}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(mock)
        .await;
}

#[tokio::test]
async fn posters_show_the_series_of_an_episode_once_asked() {
    let mock = MockServer::start().await;
    item(
        &mock,
        "e1",
        json!({"Id": "e1", "Type": "Episode", "SeriesId": "s1", "ProviderIds": {"Tmdb": "999"}}),
    )
    .await;
    item(
        &mock,
        "e2",
        json!({"Id": "e2", "Type": "Episode", "SeriesId": "s1"}),
    )
    .await;
    item(
        &mock,
        "s1",
        json!({"Id": "s1", "Type": "Series", "ProviderIds": {"Tmdb": "1399"}}),
    )
    .await;
    item(
        &mock,
        "m1",
        json!({"Id": "m1", "Type": "Movie", "ProviderIds": {}}),
    )
    .await;
    Mock::given(method("GET"))
        .and(path("/3/tv/1399"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"poster_path": "/s.jpg"})))
        .expect(1)
        .mount(&mock)
        .await;
    let base = Url::parse(&format!("{}/", mock.uri())).unwrap();
    let posters = Posters::new(Tmdb::new(base, "token", "9.9.9").unwrap());
    let session = Server::new(
        &mock.uri(),
        ClientInfo::new("Test Device", "test-device-id"),
    )
    .unwrap()
    .restore_session(
        "test-token",
        UserId::from("0123456789abcdef0123456789abcdef"),
        None,
    );
    let poster = Some("https://image.tmdb.org/t/p/w500/s.jpg".to_owned());
    assert_eq!(
        posters.poster_of(&session, &ItemId::from("e1")).await,
        poster
    );
    assert_eq!(
        posters.poster_of(&session, &ItemId::from("e2")).await,
        poster
    );
    assert_eq!(posters.poster_of(&session, &ItemId::from("m1")).await, None);
}
