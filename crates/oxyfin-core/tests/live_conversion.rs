//! Opt-in: a conversion the server's encoder cannot make ends on an error, with the real mpv
//! player and the disposable test server started with `OXYFIN_TEST_UNDECODABLE_VIDEO=1`.
#![cfg(feature = "mpv")]

use std::sync::Arc;
use std::time::Duration;

use oxyfin_api::{BaseItemKind, ClientInfo, ItemsQuery, Server};
use oxyfin_core::{
    Paths, PlayMode, PlaybackCommand, PlaybackController, PlaybackError, PlaybackEvent,
    TrackMemory, player_events,
};
use oxyfin_player::{Player, PlayerOptions, VideoOutput};
use tokio::sync::mpsc::UnboundedReceiver;

const TITLE: &str = "Video Without A Picture";

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| {
        panic!(
            "{name} is not set: start the test server with \
             `eval \"$(OXYFIN_TEST_UNDECODABLE_VIDEO=1 scripts/jellyfin-test-server.sh up 12.4)\"`"
        )
    })
}

/// Receives events until one matches `pred`, waiting up to `limit`; returns them all.
async fn until(
    events: &mut UnboundedReceiver<PlaybackEvent>,
    limit: Duration,
    pred: impl Fn(&PlaybackEvent) -> bool,
) -> Vec<PlaybackEvent> {
    let mut seen = Vec::new();
    let found = tokio::time::timeout(limit, async {
        while let Some(event) = events.recv().await {
            let done = pred(&event);
            if !matches!(event, PlaybackEvent::Position(_)) {
                seen.push(event);
            }
            if done {
                return true;
            }
        }
        false
    })
    .await;
    assert!(
        matches!(found, Ok(true)),
        "no matching event, received {seen:?}"
    );
    seen
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the disposable test server with OXYFIN_TEST_UNDECODABLE_VIDEO=1"]
async fn a_conversion_the_server_cannot_make_ends_on_an_error() {
    assert_eq!(
        std::env::var("OXYFIN_TEST_DISPOSABLE").as_deref(),
        Ok("1"),
        "only for the disposable test server"
    );
    let _ = env_logger::builder().is_test(true).try_init();
    let server = Server::new(
        &env("OXYFIN_TEST_SERVER"),
        ClientInfo::new("Oxyfin live test", "oxyfin-live-conversion"),
    )
    .unwrap_or_else(|err| panic!("invalid server address: {err}"));
    let session = server
        .authenticate_by_name(&env("OXYFIN_TEST_USER"), &env("OXYFIN_TEST_PASSWORD"))
        .await
        .unwrap_or_else(|err| panic!("cannot sign in: {err}"));
    let found = session
        .items(&ItemsQuery {
            include_item_types: vec![BaseItemKind::Movie],
            recursive: true,
            search_term: Some(TITLE.to_owned()),
            ..ItemsQuery::default()
        })
        .await
        .unwrap_or_else(|err| panic!("cannot search the movie: {err}"));
    let item = found
        .items
        .into_iter()
        .find(|item| {
            item.name
                .as_deref()
                .is_some_and(|name| name.starts_with(TITLE))
        })
        .unwrap_or_else(|| panic!("the server has no \"{TITLE}\""));

    let (sink, events) = player_events();
    let player = Player::new(
        PlayerOptions {
            video_output: VideoOutput::None,
            ..PlayerOptions::default()
        },
        move |event| sink.send(event),
    )
    .unwrap_or_else(|err| panic!("cannot create the player: {err}"));
    let data = tempfile::tempdir().unwrap_or_else(|err| panic!("no temporary directory: {err}"));
    let (handle, mut events) = PlaybackController::spawn(
        session,
        Arc::new(player),
        events,
        TrackMemory::load(&Paths::under(data.path()), "live@test"),
    );
    handle.send(PlaybackCommand::Play {
        item: item.id,
        mode: PlayMode::FromStart,
    });

    until(&mut events, Duration::from_secs(60), |event| {
        matches!(event, PlaybackEvent::VideoUndecodable { convertible: true })
    })
    .await;
    handle.send(PlaybackCommand::ConvertVideo);
    let seen = until(&mut events, Duration::from_secs(150), |event| {
        matches!(event, PlaybackEvent::Error(_))
    })
    .await;
    log::info!("events after the conversion: {seen:?}");
    assert!(
        seen.iter()
            .any(|event| matches!(event, PlaybackEvent::Converting)),
        "{seen:?}"
    );
    assert!(
        matches!(
            seen.last(),
            Some(PlaybackEvent::Error(PlaybackError::ConversionFailed))
        ),
        "{seen:?}"
    );
    handle.shutdown().await;
}
