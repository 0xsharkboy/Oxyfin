//! Search, details and the requests of the user.

mod common;

use common::{answer, paths, seerr};
use oxyfin_seerr::{
    Account, CreditJob, Feed, MediaKind, SeerrClient, SeerrError, TitleId, TitleStatus,
};
use serde_json::{Value, json};
use wiremock::MockServer;

const MATRIX: TitleId = TitleId {
    kind: MediaKind::Movie,
    tmdb: 603,
};
const SHOW: TitleId = TitleId {
    kind: MediaKind::Show,
    tmdb: 1399,
};

fn client(mock: &MockServer) -> SeerrClient {
    SeerrClient::new(&mock.uri(), "0.0.0")
        .unwrap_or_else(|error| panic!("{error}"))
        .with_session("sid")
}

fn manager() -> Account {
    Account {
        id: 7,
        name: "Alice".into(),
        permissions: 2,
        jellyfin_user: None,
    }
}

fn request(id: u64, kind: &str, tmdb: u64, status: u32) -> Value {
    json!({
        "id": id, "type": kind, "status": status, "is4k": false, "requestedBy": { "id": 7 },
        "media": { "id": id, "tmdbId": tmdb, "status": 3 }
    })
}

async fn mount_requests(mock: &MockServer, requests: Value) {
    let count = requests.as_array().map_or(0, Vec::len);
    let page = json!({
        "pageInfo": { "pages": 3, "pageSize": 20, "results": count, "page": 1 },
        "results": requests
    });
    answer(mock, "GET", "request", 200, page).await;
}

#[test]
fn identifiers_are_written_and_read() {
    assert_eq!(MATRIX.to_string(), "movie:603");
    assert_eq!("show:1399".parse(), Ok(SHOW));
    for text in ["", "movie", "movie:", "movie:x", "tv:1", "movie:1:2"] {
        assert!(text.parse::<TitleId>().is_err(), "{text}");
    }
}

#[tokio::test]
async fn requests_are_always_filtered_by_account() {
    let mock = seerr("3.5.2").await;
    mount_requests(&mock, json!([])).await;
    client(&mock)
        .my_requests(&manager(), 20, 20, "en")
        .await
        .unwrap();
    let requests = mock.received_requests().await.unwrap();
    let query = requests[0].url.query().unwrap();
    for pair in ["requestedBy=7", "skip=20", "take=20", "filter=all"] {
        assert!(query.split('&').any(|part| part == pair), "{query}");
    }
}

#[tokio::test]
async fn a_request_gets_its_name_and_poster() {
    let mock = seerr("3.5.2").await;
    mount_requests(
        &mock,
        json!([
            request(9, "movie", 603, 2),
            request(8, "tv", 1399, 1),
            request(7, "movie", 603, 3)
        ]),
    )
    .await;
    let matrix = json!({
        "id": 603, "title": "The Matrix", "releaseDate": "1999-03-31", "posterPath": "/m.jpg"
    });
    answer(&mock, "GET", "movie/603", 200, matrix).await;
    answer(&mock, "GET", "tv/1399", 500, json!({})).await;
    let client = client(&mock);
    let list = client.my_requests(&manager(), 0, 20, "en").await.unwrap();
    assert_eq!((list.pages, list.total), (3, 3));
    let ids: Vec<TitleId> = list.titles.iter().map(|title| title.id).collect();
    assert_eq!(ids, [MATRIX, SHOW], "each title once, in order");
    let first = &list.titles[0];
    assert_eq!(
        (first.name.as_str(), first.year.as_str()),
        ("The Matrix", "1999")
    );
    assert_eq!(first.poster.as_deref(), Some("/m.jpg"));
    assert_eq!(first.status, TitleStatus::Processing);
    assert_eq!(list.titles[1].name, "", "a title that fails still shows");

    client.my_requests(&manager(), 0, 20, "en").await.unwrap();
    let asked = paths(&mock, "GET").await;
    assert_eq!(asked.iter().filter(|p| *p == "movie/603").count(), 1);
    client.my_requests(&manager(), 0, 20, "fr").await.unwrap();
    let asked = paths(&mock, "GET").await;
    assert_eq!(asked.iter().filter(|p| *p == "movie/603").count(), 2);
}

#[tokio::test]
async fn people_and_odd_entries_are_left_out_of_search() {
    let mock = seerr("3.5.2").await;
    let page = json!({
        "page": 1, "totalPages": 2, "totalResults": 30,
        "results": [
            { "id": 603, "mediaType": "movie", "title": "The Matrix", "releaseDate": "1999-03-31",
              "mediaInfo": { "id": 1, "status": 5, "jellyfinMediaId": "abc" } },
            { "id": 6384, "mediaType": "person", "name": "Keanu Reeves" },
            { "mediaType": "movie" },
            { "id": 1399, "mediaType": "tv", "name": "Thrones", "posterPath": null }
        ]
    });
    answer(&mock, "GET", "search", 200, page).await;
    let list = client(&mock).search("a & b*", 1, "fr").await.unwrap();
    let names: Vec<&str> = list.titles.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["The Matrix", "Thrones"]);
    assert_eq!(list.titles[0].status, TitleStatus::Available);
    assert_eq!(list.titles[0].jellyfin_id.as_deref(), Some("abc"));
    assert_eq!((list.pages, list.total), (2, 30));
    let requests = mock.received_requests().await.unwrap();
    // Seerr answers 400 to a plus sign, even for a space, and to an asterisk.
    assert_eq!(
        requests[0].url.query(),
        Some("query=a%20%26%20b%2A&page=1&language=fr")
    );
}

#[tokio::test]
async fn feeds_have_their_routes() {
    let mock = seerr("3.5.2").await;
    for route in ["trending", "movies", "tv"] {
        let page = json!({ "page": 1, "totalPages": 1, "totalResults": 0, "results": [] });
        answer(&mock, "GET", &format!("discover/{route}"), 200, page).await;
    }
    let client = client(&mock);
    for feed in [Feed::Trending, Feed::Movies, Feed::Shows] {
        client.feed(feed, "en").await.unwrap();
    }
    assert_eq!(
        paths(&mock, "GET").await,
        ["discover/trending", "discover/movies", "discover/tv"]
    );
}

#[tokio::test]
async fn a_movie_has_what_its_page_shows() {
    let mock = seerr("3.5.2").await;
    let movie = json!({
        "id": 603, "title": "The Matrix", "releaseDate": "1999-03-31", "runtime": 136,
        "overview": "A hacker.", "backdropPath": "/b.jpg", "voteAverage": 8.226,
        "genres": [{ "id": 28, "name": "Action" }],
        "releases": { "results": [
            { "iso_3166_1": "US", "release_dates": [{ "certification": "" }, { "certification": "R" }] },
            { "iso_3166_1": "FR", "release_dates": [{ "certification": "12" }] }
        ] },
        "credits": {
            "cast": [{ "name": "Keanu Reeves", "character": "Neo", "profilePath": "/k.jpg" }],
            "crew": [{ "name": "Lana Wachowski", "job": "Director" }, { "name": "X", "job": "Grip" }]
        },
        "mediaInfo": {
            "id": 5, "status": 3, "serviceId": 0,
            "requests": [{ "id": 12, "status": 2, "is4k": false, "requestedBy": { "id": 7 } }]
        }
    });
    answer(&mock, "GET", "movie/603", 200, movie).await;
    let client = client(&mock);
    let details = client.details(&MATRIX, "fr").await.unwrap();
    assert_eq!(details.minutes, 136);
    assert_eq!(details.rating, "8.2");
    assert_eq!(details.certification, "12");
    assert_eq!(details.genres, ["Action"]);
    assert_eq!(details.people.len(), 2);
    assert_eq!(details.people[0].role, "Neo");
    assert_eq!(details.people[1].job, CreditJob::Director);
    let media = details.media.unwrap();
    assert!(media.in_service, "0 is the first Radarr server");
    assert_eq!((media.id, media.requests[0].by), (5, 7));
    for language in ["en", "de"] {
        let details = client.details(&MATRIX, language).await.unwrap();
        assert_eq!(details.certification, "R", "{language}");
    }
}

#[tokio::test]
async fn seasons_know_who_has_them() {
    let mock = seerr("3.5.2").await;
    let seasons: Vec<Value> = (0..=5)
        .map(|n| json!({ "seasonNumber": n, "name": format!("Season {n}"), "episodeCount": 10 }))
        .collect();
    let show = json!({
        "id": 1399, "name": "Thrones", "firstAirDate": "2011-04-17", "seasons": seasons,
        "episodeRunTime": [60],
        "contentRatings": { "results": [{ "iso_3166_1": "US", "rating": "TV-MA" }] },
        "mediaInfo": {
            "id": 5, "status": 4,
            "seasons": [{ "seasonNumber": 1, "status": 5 }, { "seasonNumber": 4, "status": 7 }],
            "requests": [
                { "id": 1, "status": 2, "seasons": [{ "seasonNumber": 2 }] },
                { "id": 2, "status": 3, "seasons": [{ "seasonNumber": 3 }] },
                { "id": 3, "status": 2, "is4k": true, "seasons": [{ "seasonNumber": 5 }] }
            ]
        }
    });
    answer(&mock, "GET", "tv/1399", 200, show).await;
    let details = client(&mock).details(&SHOW, "en").await.unwrap();
    let statuses: Vec<TitleStatus> = details.seasons.iter().map(|s| s.status).collect();
    assert_eq!(
        statuses,
        [
            TitleStatus::None,
            TitleStatus::Available,
            TitleStatus::Processing,
            TitleStatus::None,
            TitleStatus::Deleted,
            TitleStatus::None
        ]
    );
    assert_eq!(
        (details.minutes, details.certification.as_str()),
        (60, "TV-MA")
    );
    assert_eq!(details.title.year, "2011");
}

#[tokio::test]
async fn missing_and_null_fields_are_accepted() {
    let mock = seerr("3.5.2").await;
    answer(
        &mock,
        "GET",
        "movie/603",
        200,
        json!({ "id": 603, "title": "X" }),
    )
    .await;
    let nulls = json!({
        "id": 1399, "name": null, "firstAirDate": null, "overview": null, "credits": null,
        "episodeRunTime": null, "seasons": null, "mediaInfo": null, "voteAverage": null
    });
    answer(&mock, "GET", "tv/1399", 200, nulls).await;
    let client = client(&mock);
    assert_eq!(client.details(&MATRIX, "en").await.unwrap().title.name, "X");
    let show = client.details(&SHOW, "en").await.unwrap();
    assert_eq!((show.rating.as_str(), show.minutes), ("", 0));
}

#[tokio::test]
async fn a_403_is_expired_only_with_a_dead_session() {
    for (me, error) in [(200, SeerrError::NotAllowed), (403, SeerrError::Expired)] {
        let mock = seerr("3.5.2").await;
        answer(&mock, "GET", "movie/603", 403, json!({})).await;
        answer(&mock, "GET", "auth/me", me, json!({ "id": 7 })).await;
        assert_eq!(client(&mock).details(&MATRIX, "en").await, Err(error));
    }
}
