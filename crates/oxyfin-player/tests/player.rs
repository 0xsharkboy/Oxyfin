//! Integration tests for the mpv-backed player.

#![cfg(feature = "mpv")]
#![allow(clippy::unwrap_used)]

mod support;

use std::time::{Duration, Instant};

use oxyfin_player::{
    MPV_CONFIG_FILE, MediaSource, Player, PlayerError, PlayerEvent, PlayerOptions, SeekTarget,
    Track, TrackId, TrackKind, UnloadReason, VideoOutput, VideoRenderer,
};
use support::{Events, HttpServer, fixture, headless};

const TIMEOUT: Duration = Duration::from_secs(10);

fn sample() -> MediaSource {
    MediaSource::new(fixture("sample.mkv").to_string_lossy())
}

fn is_file_loaded(event: &PlayerEvent) -> bool {
    matches!(event, PlayerEvent::FileLoaded { .. })
}

fn is_unload_error(event: &PlayerEvent) -> bool {
    matches!(event, PlayerEvent::Unloaded(UnloadReason::Error(_)))
}

#[test]
fn creates_and_drops_a_headless_player() {
    let (_events, on_event) = Events::new();
    drop(headless(on_event));
}

#[test]
fn loading_a_file_reports_file_loaded() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();

    let PlayerEvent::FileLoaded { duration, tracks } = events.wait_for(TIMEOUT, is_file_loaded)
    else {
        unreachable!()
    };
    let duration = duration.unwrap().as_secs_f64();
    assert!((2.9..=3.1).contains(&duration), "duration {duration}");
    assert_eq!(tracks.len(), 4, "tracks {tracks:#?}");
}

#[test]
fn playing_to_the_end_reports_ended_and_keeps_the_media() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();

    events.wait_for(TIMEOUT, |e| *e == PlayerEvent::Ended);
    events.wait_for(TIMEOUT, |e| {
        position_secs(e).is_some_and(|s| (s - 3.0).abs() <= 0.15)
    });
    player.stop().unwrap();
    events.wait_for(TIMEOUT, |e| {
        *e == PlayerEvent::Unloaded(UnloadReason::Stopped)
    });
}

#[test]
fn an_unreadable_file_reports_an_error() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    let manifest = support::manifest_dir()
        .join("Cargo.toml")
        .to_string_lossy()
        .into_owned();
    player.load(&MediaSource::new(manifest)).unwrap();

    events.wait_for(TIMEOUT, is_unload_error);
    assert!(!events.drain().iter().any(is_file_loaded));
}

#[test]
fn an_unreachable_server_reports_an_error() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player
        .load(&MediaSource::new("http://127.0.0.1:1/missing.mkv"))
        .unwrap();

    events.wait_for(TIMEOUT, is_unload_error);
}

#[test]
fn loading_again_reports_replaced() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    events.wait_for(TIMEOUT, is_file_loaded);

    player.load(&sample()).unwrap();
    events.wait_for(TIMEOUT, |e| {
        *e == PlayerEvent::Unloaded(UnloadReason::Replaced)
    });
    events.wait_for(TIMEOUT, is_file_loaded);
}

#[test]
fn loading_twice_quickly_ends_with_one_file_loaded() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    player.load(&sample()).unwrap();

    events.wait_for(TIMEOUT, is_file_loaded);
    let unexpected = events.drain().into_iter().find(|e| {
        matches!(
            e,
            PlayerEvent::Ended | PlayerEvent::Unloaded(UnloadReason::Stopped)
        )
    });
    assert_eq!(unexpected, None);
}

#[test]
fn a_path_with_spaces_and_commas_loads() {
    let dir = std::env::temp_dir().join(format!("oxyfin-player-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("my, video file.mkv");
    std::fs::copy(fixture("sample.mkv"), &path).unwrap();

    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player
        .load(&MediaSource::new(path.to_string_lossy()))
        .unwrap();
    events.wait_for(TIMEOUT, is_file_loaded);

    drop(player);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn dropping_the_player_returns_promptly() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    events.wait_for(TIMEOUT, is_file_loaded);

    let started = Instant::now();
    drop(player);
    assert!(started.elapsed() < Duration::from_secs(2));
}

fn position_secs(event: &PlayerEvent) -> Option<f64> {
    match event {
        PlayerEvent::Position(position) => Some(position.as_secs_f64()),
        _ => None,
    }
}

/// Waits for `Seeked` and returns the position reported right before it.
fn position_before_seeked(events: &Events) -> Option<f64> {
    events.wait_for(TIMEOUT, |e| *e == PlayerEvent::Seeked);
    let seen = events.drain();
    let seeked = seen.iter().rposition(|e| *e == PlayerEvent::Seeked)?;
    position_secs(seen.get(seeked.checked_sub(1)?)?)
}

#[test]
fn start_position_is_honoured() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player
        .load(&sample().with_start(Duration::from_secs(2)))
        .unwrap();
    events.wait_for(TIMEOUT, is_file_loaded);

    let first = events.wait_for(TIMEOUT, |e| position_secs(e).is_some());
    let secs = position_secs(&first).unwrap();
    assert!(secs >= 1.9, "first position {secs}");
}

#[test]
fn the_buffered_time_is_reported_ahead_of_the_position() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    events.wait_for(TIMEOUT, is_file_loaded);

    // The cache can be empty at the first report on a slow machine.
    events.wait_for(
        TIMEOUT,
        |e| matches!(e, PlayerEvent::BufferedUntil(until) if *until > Duration::ZERO),
    );
}

#[test]
fn pause_is_reported() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    events.wait_for(TIMEOUT, is_file_loaded);

    player.set_paused(true).unwrap();
    events.wait_for(TIMEOUT, |e| *e == PlayerEvent::Paused(true));
    std::thread::sleep(Duration::from_millis(300));
    let settled = events.drain().len();
    std::thread::sleep(Duration::from_secs(1));
    let late = events.drain().split_off(settled);
    assert!(
        !late.iter().any(|e| position_secs(e).is_some()),
        "positions while paused: {late:#?}"
    );
}

#[test]
fn absolute_and_relative_seeks_move_the_position() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    events.wait_for(TIMEOUT, is_file_loaded);
    player.set_paused(true).unwrap();
    events.wait_for(TIMEOUT, |e| *e == PlayerEvent::Paused(true));

    player
        .seek(SeekTarget::Absolute(Duration::from_secs(2)))
        .unwrap();
    events.wait_for(TIMEOUT, |e| *e == PlayerEvent::Seeking);
    let position = position_before_seeked(&events);
    assert!(
        position.is_some_and(|s| (s - 2.0).abs() <= 0.15),
        "{position:?}"
    );

    player
        .seek(SeekTarget::Backward(Duration::from_secs(1)))
        .unwrap();
    let position = position_before_seeked(&events);
    assert!(
        position.is_some_and(|s| (s - 1.0).abs() <= 0.15),
        "{position:?}"
    );
}

#[test]
fn seeking_past_the_end_reports_ended() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    events.wait_for(TIMEOUT, is_file_loaded);

    player
        .seek(SeekTarget::Absolute(Duration::from_secs(10)))
        .unwrap();
    events.wait_for(TIMEOUT, |e| *e == PlayerEvent::Ended);

    player.seek(SeekTarget::Absolute(Duration::ZERO)).unwrap();
    events.wait_for(TIMEOUT, |e| *e == PlayerEvent::Seeked);
    events.wait_for(TIMEOUT, |e| position_secs(e).is_some_and(|s| s > 0.2));
}

#[test]
fn seek_right_after_load_never_panics() {
    let (_events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    let result = player.seek(SeekTarget::Absolute(Duration::from_secs(1)));
    assert!(
        matches!(result, Ok(()) | Err(PlayerError::NoMediaLoaded)),
        "{result:?}"
    );
}

#[test]
fn seek_without_media_fails() {
    let (_events, on_event) = Events::new();
    let player = headless(on_event);
    let result = player.seek(SeekTarget::Absolute(Duration::from_secs(1)));
    assert!(matches!(result, Err(PlayerError::NoMediaLoaded)));
}

#[test]
fn volume_and_mute_are_reported() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);

    player.set_volume(40.0).unwrap();
    events.wait_for(TIMEOUT, |e| *e == PlayerEvent::Volume(40.0));
    player.set_volume(150.0).unwrap();
    events.wait_for(TIMEOUT, |e| *e == PlayerEvent::Volume(100.0));
    player.set_muted(true).unwrap();
    events.wait_for(TIMEOUT, |e| *e == PlayerEvent::Muted(true));
}

#[test]
fn set_speed_reports_the_new_speed() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    events.wait_for(TIMEOUT, is_file_loaded);

    player.set_speed(1.5).unwrap();
    events.wait_for(TIMEOUT, |e| *e == PlayerEvent::Speed(1.5));
}

#[test]
fn stop_then_load_reports_stopped_then_loads() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    events.wait_for(TIMEOUT, is_file_loaded);

    player.stop().unwrap();
    events.wait_for(TIMEOUT, |e| {
        *e == PlayerEvent::Unloaded(UnloadReason::Stopped)
    });
    player.load(&sample()).unwrap();
    events.wait_for(TIMEOUT, is_file_loaded);
}

fn tracks_of(event: &PlayerEvent) -> Option<&Vec<Track>> {
    match event {
        PlayerEvent::FileLoaded { tracks, .. } | PlayerEvent::Tracks(tracks) => Some(tracks),
        _ => None,
    }
}

fn audio(tracks: &[Track], language: &str) -> Track {
    tracks
        .iter()
        .find(|t| t.kind == TrackKind::Audio && t.language.as_deref() == Some(language))
        .unwrap()
        .clone()
}

fn subtitle(tracks: &[Track]) -> Track {
    tracks
        .iter()
        .find(|t| t.kind == TrackKind::Subtitle && !t.is_external)
        .unwrap()
        .clone()
}

fn loaded_tracks(events: &Events) -> Vec<Track> {
    let event = events.wait_for(TIMEOUT, is_file_loaded);
    tracks_of(&event).unwrap().clone()
}

#[test]
fn file_loaded_lists_tracks_with_stream_indexes() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    let tracks = loaded_tracks(&events);

    assert_eq!(tracks.len(), 4, "tracks {tracks:#?}");
    let video = &tracks[0];
    assert_eq!(video.kind, TrackKind::Video);
    assert_eq!(video.stream_index, Some(0));

    let english = audio(&tracks, "eng");
    assert_eq!(english.title.as_deref(), Some("English"));
    assert!(english.is_default && english.is_selected);
    assert_eq!(english.channels, Some(1));
    assert_eq!(english.stream_index, Some(1));
    assert!(!english.is_external && english.external_url.is_none());

    let french = audio(&tracks, "fra");
    assert_eq!(french.title.as_deref(), Some("French"));
    assert!(!french.is_selected);
    assert_eq!(french.stream_index, Some(2));

    let sub = subtitle(&tracks);
    assert_eq!(sub.language.as_deref(), Some("eng"));
    assert!(!sub.is_selected);
    assert_eq!(sub.stream_index, Some(3));
}

#[test]
fn a_file_opens_with_the_tracks_asked_for_it_only() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    let selected = |tracks: &[Track], kind| {
        let track = tracks.iter().find(|t| t.kind == kind && t.is_selected);
        track.map(|t| t.id)
    };
    let mut source = sample();
    source.audio = Some(TrackId(2));
    source.subtitle = Some(TrackId(1));
    player.load(&source).unwrap();
    let tracks = loaded_tracks(&events);
    assert_eq!(selected(&tracks, TrackKind::Audio), source.audio);
    assert_eq!(selected(&tracks, TrackKind::Subtitle), source.subtitle);

    player.load(&sample()).unwrap();
    let tracks = loaded_tracks(&events);
    assert_eq!(selected(&tracks, TrackKind::Audio), Some(TrackId(1)));
}

#[test]
fn selecting_tracks_is_reported() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    let tracks = loaded_tracks(&events);
    let (english, french, sub) = (
        audio(&tracks, "eng"),
        audio(&tracks, "fra"),
        subtitle(&tracks),
    );

    player.select_audio(Some(french.id)).unwrap();
    events.wait_for(TIMEOUT, |e| {
        tracks_of(e).is_some_and(|t| {
            t.iter()
                .any(|x| x.kind == TrackKind::Audio && x.id == french.id && x.is_selected)
                && t.iter()
                    .any(|x| x.kind == TrackKind::Audio && x.id == english.id && !x.is_selected)
        })
    });

    player.select_subtitle(Some(sub.id)).unwrap();
    events.wait_for(TIMEOUT, |e| {
        tracks_of(e).is_some_and(|t| {
            t.iter()
                .any(|x| x.kind == TrackKind::Subtitle && x.id == sub.id && x.is_selected)
        })
    });
    player.select_subtitle(None).unwrap();
    events.wait_for(TIMEOUT, |e| {
        tracks_of(e).is_some_and(|t| {
            t.iter()
                .any(|x| x.kind == TrackKind::Subtitle && x.id == sub.id && !x.is_selected)
        })
    });
}

#[test]
fn selection_restored_before_the_next_read_is_reported() {
    let (events, on_event, gate) = Events::gated();
    let player = headless(on_event);
    // Rebound so it drops before the player, which joins the held thread.
    let gate = gate;
    player.load(&sample()).unwrap();
    let sub = subtitle(&loaded_tracks(&events));
    player.set_paused(true).unwrap();
    events.wait_for(TIMEOUT, |e| *e == PlayerEvent::Paused(true));

    gate.arm();
    player.set_volume(50.0).unwrap();
    gate.hold_at(TIMEOUT, |e| *e == PlayerEvent::Volume(50.0));
    player.select_subtitle(Some(sub.id)).unwrap();
    player.select_subtitle(None).unwrap();
    gate.release();

    events.wait_for(TIMEOUT, |e| *e == PlayerEvent::Volume(50.0));
    events.wait_for(TIMEOUT, |e| match e {
        PlayerEvent::Tracks(tracks) => tracks
            .iter()
            .any(|t| t.kind == TrackKind::Subtitle && t.id == sub.id && !t.is_selected),
        _ => false,
    });
}

#[test]
fn external_subtitle_is_added_and_selectable() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    loaded_tracks(&events);

    let url = fixture("external.srt").to_string_lossy().into_owned();
    let id = player
        .add_external_subtitle(&url, Some("External"), Some("fra"))
        .unwrap();
    let event = events.wait_for(TIMEOUT, |e| {
        tracks_of(e).is_some_and(|t| {
            t.iter()
                .any(|x| x.kind == TrackKind::Subtitle && x.id == id && x.is_external)
        })
    });
    let track = tracks_of(&event)
        .unwrap()
        .iter()
        .find(|t| t.kind == TrackKind::Subtitle && t.id == id)
        .unwrap();
    assert_eq!(track.kind, TrackKind::Subtitle);
    assert_eq!(track.title.as_deref(), Some("External"));
    assert_eq!(track.language.as_deref(), Some("fra"));
    assert_eq!(track.external_url.as_deref(), Some(url.as_str()));

    player.select_subtitle(Some(id)).unwrap();
    events.wait_for(TIMEOUT, |e| {
        tracks_of(e).is_some_and(|t| {
            t.iter()
                .any(|x| x.kind == TrackKind::Subtitle && x.id == id && x.is_selected)
        })
    });
}

#[test]
fn a_removed_subtitle_can_be_added_again() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    loaded_tracks(&events);

    let url = fixture("external.srt").to_string_lossy().into_owned();
    let externals = |event: &PlayerEvent| -> Option<Vec<_>> {
        Some(
            tracks_of(event)?
                .iter()
                .filter(|t| t.kind == TrackKind::Subtitle && t.is_external)
                .map(|t| (t.id, t.title.clone(), t.language.clone()))
                .collect(),
        )
    };
    let first = player
        .add_external_subtitle(&url, Some("External"), Some("fra"))
        .unwrap();
    events.wait_for(TIMEOUT, |e| externals(e).is_some_and(|t| t.len() == 1));
    player.remove_subtitle(first).unwrap();
    events.wait_for(TIMEOUT, |e| externals(e).is_some_and(|t| t.is_empty()));

    let again = player
        .add_external_subtitle(&url, Some("External"), Some("fra"))
        .unwrap();
    let event = events.wait_for(TIMEOUT, |e| externals(e).is_some_and(|t| !t.is_empty()));
    assert_eq!(
        externals(&event).unwrap(),
        vec![(again, Some("External".to_owned()), Some("fra".to_owned()))]
    );
}

#[test]
fn a_subtitle_added_later_does_not_wait_for_the_server() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/slow.srt", listener.local_addr().unwrap());
    let held = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        std::thread::sleep(Duration::from_secs(3));
        drop(stream);
    });
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    loaded_tracks(&events);

    let start = Instant::now();
    player
        .add_external_subtitle_later(&url, None, None)
        .unwrap();
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "waited {:?} for the server",
        start.elapsed()
    );
    held.join().unwrap();
}

#[test]
fn a_subtitle_added_later_is_listed_with_its_url() {
    let server = HttpServer::serve(&[("/sub.srt", fixture("external.srt"))]);
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    loaded_tracks(&events);

    let url = server.url("/sub.srt");
    player
        .add_external_subtitle_later(&url, Some("External"), Some("fra"))
        .unwrap();
    let event = events.wait_for(TIMEOUT, |e| {
        tracks_of(e).is_some_and(|t| {
            t.iter()
                .any(|x| x.kind == TrackKind::Subtitle && x.external_url.as_deref() == Some(&url))
        })
    });
    let track = tracks_of(&event)
        .unwrap()
        .iter()
        .find(|t| t.kind == TrackKind::Subtitle && t.external_url.as_deref() == Some(&url))
        .unwrap();
    assert_eq!(track.language.as_deref(), Some("fra"));
    assert!(!track.is_selected);
}
#[test]
fn selecting_without_media_fails() {
    let (_events, on_event) = Events::new();
    let player = headless(on_event);
    assert!(matches!(
        player.select_audio(Some(TrackId(1))),
        Err(PlayerError::NoMediaLoaded)
    ));
    assert!(matches!(
        player.select_subtitle(None),
        Err(PlayerError::NoMediaLoaded)
    ));
    assert!(matches!(
        player.add_external_subtitle("x.srt", None, None),
        Err(PlayerError::NoMediaLoaded)
    ));
}

#[test]
fn http_headers_reach_the_server() {
    const AUTHORIZATION: &str = r#"MediaBrowser Client="Oxyfin", Device="Test", DeviceId="abc", Version="0.1.0", Token="secret""#;

    let server = HttpServer::serve(&[
        ("/video.mkv", fixture("sample.mkv")),
        ("/sub.srt", fixture("external.srt")),
    ]);
    let (events, on_event) = Events::new();
    let player = headless(on_event);

    player
        .load(
            &MediaSource::new(server.url("/video.mkv")).with_header("Authorization", AUTHORIZATION),
        )
        .unwrap();
    events.wait_for(TIMEOUT, is_file_loaded);
    player
        .add_external_subtitle(&server.url("/sub.srt"), None, None)
        .unwrap();

    let requests = server.requests();
    for path in ["/video.mkv", "/sub.srt"] {
        let for_path: Vec<_> = requests.iter().filter(|(p, _)| p == path).collect();
        assert!(!for_path.is_empty(), "no request for {path}: {requests:#?}");
        for (_, headers) in for_path {
            let values: Vec<_> = headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("authorization"))
                .map(|(_, value)| value.as_str())
                .collect();
            assert_eq!(values, [AUTHORIZATION], "headers for {path}: {headers:#?}");
        }
    }
}

#[test]
fn renderer_needs_an_embedded_output() {
    let (_events, on_event) = Events::new();
    let player = headless(on_event);

    let renderer = VideoRenderer::new(&player, &|_| std::ptr::null(), None);
    assert!(matches!(renderer, Err(PlayerError::Render(_))));
}

#[test]
fn player_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<oxyfin_player::Player>();
}

#[test]
fn dropping_the_player_from_its_own_callback_does_not_hang() {
    use std::sync::{Arc, Mutex, mpsc};

    let slot: Arc<Mutex<Option<oxyfin_player::Player>>> = Arc::new(Mutex::new(None));
    let (done_tx, done_rx) = mpsc::channel();
    let player = headless({
        let slot = Arc::clone(&slot);
        move |event| {
            if is_file_loaded(&event) {
                let player = slot.lock().unwrap().take();
                drop(player);
                let _ = done_tx.send(());
            }
        }
    });
    *slot.lock().unwrap() = Some(player);
    slot.lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .load(&sample())
        .unwrap();

    assert!(done_rx.recv_timeout(TIMEOUT).is_ok());
}

#[test]
fn small_seek_reports_the_position_before_seeked() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    events.wait_for(TIMEOUT, is_file_loaded);
    player.set_paused(true).unwrap();
    events.wait_for(TIMEOUT, |e| *e == PlayerEvent::Paused(true));
    player
        .seek(SeekTarget::Absolute(Duration::from_secs(2)))
        .unwrap();
    position_before_seeked(&events);

    player
        .seek(SeekTarget::Absolute(Duration::from_millis(2100)))
        .unwrap();
    let position = position_before_seeked(&events);
    assert!(
        position.is_some_and(|s| (s - 2.1).abs() <= 0.05),
        "{position:?}"
    );
}

#[test]
#[should_panic(expected = "failure while the event thread is held")]
fn a_gated_test_failing_while_held_does_not_hang() {
    let (events, on_event, gate) = Events::gated();
    let player = headless(on_event);
    // Rebound so it drops before the player, which joins the held thread.
    let gate = gate;
    player.load(&sample()).unwrap();
    loaded_tracks(&events);

    gate.arm();
    player.set_volume(50.0).unwrap();
    gate.hold_at(TIMEOUT, |e| *e == PlayerEvent::Volume(50.0));
    panic!("failure while the event thread is held");
}

#[test]
fn delays_are_set_in_milliseconds_and_kept_across_loads() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    assert_eq!(player.subtitle_delay().unwrap(), 0);
    assert_eq!(player.audio_delay().unwrap(), 0);

    player.set_subtitle_delay(300).unwrap();
    player.set_audio_delay(-1200).unwrap();
    assert_eq!(player.subtitle_delay().unwrap(), 300);
    assert_eq!(player.audio_delay().unwrap(), -1200);

    player.load(&sample()).unwrap();
    events.wait_for(TIMEOUT, is_file_loaded);
    // mpv keeps both delays from one file to the next: resetting them is up to the caller.
    assert_eq!(player.subtitle_delay().unwrap(), 300);
    assert_eq!(player.audio_delay().unwrap(), -1200);

    player.set_subtitle_delay(0).unwrap();
    assert_eq!(player.subtitle_delay().unwrap(), 0);
}

#[test]
fn stats_report_video_size() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    let idle = player.stats();
    assert_eq!(idle.source_size, None);
    assert_eq!(idle.video_codec, None);

    player.load(&sample()).unwrap();
    events.wait_for(TIMEOUT, is_file_loaded);
    // mpv fills the video parameters once the first frame is decoded.
    let deadline = Instant::now() + TIMEOUT;
    let stats = loop {
        let stats = player.stats();
        if stats.source_size.is_some() || Instant::now() > deadline {
            break stats;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(stats.source_size, Some((64, 48)), "{stats:#?}");
    assert!(stats.video_codec.is_some(), "{stats:#?}");
    assert!(stats.audio_codec.is_some(), "{stats:#?}");
    assert_eq!(stats.file_format.as_deref(), Some("mkv"), "{stats:#?}");
    assert!(!stats.to_string().is_empty());
}

#[test]
fn the_video_pipeline_outlives_the_stopped_file() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    events.wait_for(TIMEOUT, |e| *e == PlayerEvent::Seeked);

    player.stop().unwrap();
    events.wait_for(TIMEOUT, |e| {
        *e == PlayerEvent::Unloaded(UnloadReason::Stopped)
    });
    let line = player.video_pipeline();
    assert!(line.starts_with("hwdec=no "), "{line}");
    assert!(!line.contains("dropped=-"), "{line}");
    assert!(!line.contains("delayed=-"), "{line}");
}

#[test]
fn a_decoded_picture_is_reported_per_file() {
    let (events, on_event) = Events::new();
    let player = headless(on_event);
    player.load(&sample()).unwrap();
    events.wait_for(TIMEOUT, |e| *e == PlayerEvent::VideoDecoded(true));

    player.load(&sample()).unwrap();
    events.wait_for(TIMEOUT, |e| *e == PlayerEvent::VideoDecoded(false));
    events.wait_for(TIMEOUT, |e| *e == PlayerEvent::VideoDecoded(true));
    assert!(
        !events
            .drain()
            .iter()
            .any(|e| matches!(e, PlayerEvent::VideoDecoderFailed(_)))
    );
}

#[test]
fn a_video_without_a_decoder_is_reported_while_the_sound_plays() {
    let dir = std::env::temp_dir().join(format!("oxyfin-no-decoder-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // The sample is MPEG-4 part 2: allowing only the H.264 decoder leaves it none.
    std::fs::write(dir.join(MPV_CONFIG_FILE), "vd=h264,-\n").unwrap();
    let (events, on_event) = Events::new();
    let options = PlayerOptions {
        video_output: VideoOutput::None,
        config_dir: Some(dir.clone()),
        ..PlayerOptions::default()
    };
    let player = Player::new(options, on_event).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    player.load(&sample()).unwrap();

    let failure = events.wait_for(TIMEOUT, |e| matches!(e, PlayerEvent::VideoDecoderFailed(_)));
    assert_eq!(
        failure,
        PlayerEvent::VideoDecoderFailed(
            "Failed to initialize a decoder for codec 'mpeg4'.".to_owned()
        )
    );
    events.wait_for(TIMEOUT, |e| position_secs(e).is_some_and(|s| s > 0.5));
    assert!(!events.drain().contains(&PlayerEvent::VideoDecoded(true)));
}
