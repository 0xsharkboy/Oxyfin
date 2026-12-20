//! Playback shown to the system media controls (MPRIS on Linux, the system
//! media transport controls on Windows, Now Playing on macOS), and the calls
//! they make.
//!
//! [`PlayerState`] follows the playback events the app forwards as [`Update`]s
//! to a [`MediaSession`]. Calls from the system come back as [`Request`]s,
//! which the app performs on the Slint thread with [`perform`], through the
//! same callbacks as the player controls.

use std::sync::Arc;
use std::time::Duration;

use oxyfin_core::{PlaybackEvent, PlaybackTitle, SPEEDS};
use oxyfin_player::media_controls::{
    Commands, MediaCommand, NowPlaying, PlaybackStatus, same_artwork,
};

use crate::{AppWindow, Screen};

/// A call from the system, performed on the Slint thread with [`perform`].
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Resume playback.
    Play,
    /// Pause playback.
    Pause,
    /// Toggle pause.
    PlayPause,
    /// Stop playback and leave the player.
    Stop,
    /// Play the next episode.
    Next,
    /// Play the previous episode, or restart the item.
    Previous,
    /// Seek by this offset, backward when negative.
    SeekBy(f64),
    /// Seek to this position, in seconds.
    SeekTo(f64),
    /// Set the playback speed.
    SetRate(f64),
    /// Set the volume, from 0 to 1.
    SetVolume(f64),
}

/// A change of the playback the system shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    /// The player screen was opened or closed.
    Active(bool),
    /// An event of the playback controller.
    Event(PlaybackEvent),
    /// URL of the artwork of the item being played.
    Artwork(Option<String>),
    /// Encoded artwork of an item, ignored once another item plays.
    Thumbnail {
        /// Jellyfin item id.
        item: String,
        /// The image, PNG encoded.
        image: Arc<[u8]>,
    },
}

/// A system media session, fed with the playback changes on the Slint thread.
pub trait MediaSession {
    /// Shows `update` to the system.
    fn update(&self, update: Update);
}

/// The item shown to the system.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    /// Jellyfin item id.
    pub item: String,
    /// Titles of the item.
    pub title: Option<PlaybackTitle>,
    /// Artwork URL.
    pub art: Option<String>,
    /// Encoded artwork.
    pub thumbnail: Option<Arc<[u8]>>,
}

/// What the system shows, updated from [`Update`]s.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerState {
    /// Whether the player screen is shown.
    pub active: bool,
    /// The item being played.
    pub track: Option<Track>,
    /// Whether the item is loaded and playing or paused.
    pub ready: bool,
    /// Whether playback is paused.
    pub paused: bool,
    /// Playback position.
    pub position: Duration,
    /// Duration of the item, when known.
    pub duration: Option<Duration>,
    /// Whether a previous episode, or a restart, is possible.
    pub has_previous: bool,
    /// Whether a next episode exists.
    pub has_next: bool,
    /// Playback speed.
    pub rate: f64,
    /// Volume, in percent.
    pub volume: f64,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            active: false,
            track: None,
            ready: false,
            paused: false,
            position: Duration::ZERO,
            duration: None,
            has_previous: false,
            has_next: false,
            rate: 1.0,
            volume: 100.0,
        }
    }
}

impl PlayerState {
    /// Applies `update`; returns whether it was a finished seek, which the
    /// system is told about.
    pub fn apply(&mut self, update: Update) -> bool {
        match update {
            Update::Active(active) => {
                self.active = active;
                if !active {
                    *self = Self {
                        rate: self.rate,
                        volume: self.volume,
                        ..Self::default()
                    };
                }
            }
            Update::Artwork(art) => {
                if let Some(track) = self.track.as_mut() {
                    track.art = art;
                }
            }
            Update::Thumbnail { item, image } => {
                if let Some(track) = self.track.as_mut().filter(|track| track.item == item) {
                    track.thumbnail = Some(image);
                }
            }
            Update::Event(event) => return self.apply_event(event),
        }
        false
    }

    fn apply_event(&mut self, event: PlaybackEvent) -> bool {
        match event {
            PlaybackEvent::Loading { item, title } => {
                self.track = Some(Track {
                    item: item.to_string(),
                    title: Some(title),
                    art: None,
                    thumbnail: None,
                });
                self.ready = false;
                self.paused = false;
                self.position = Duration::ZERO;
                self.duration = None;
                self.has_previous = false;
                self.has_next = false;
            }
            PlaybackEvent::Ready {
                duration,
                has_previous,
                has_next,
                ..
            } => {
                self.ready = true;
                self.duration = duration;
                self.has_previous = has_previous;
                self.has_next = has_next;
            }
            PlaybackEvent::Position(position) => self.position = position,
            PlaybackEvent::Paused(paused) => self.paused = paused,
            PlaybackEvent::Speed(speed) => self.rate = speed,
            PlaybackEvent::Volume(volume) => self.volume = volume,
            PlaybackEvent::Seeked => return self.ready,
            PlaybackEvent::Stopped | PlaybackEvent::SessionExpired => {
                self.track = None;
                self.ready = false;
            }
            PlaybackEvent::Error(oxyfin_core::PlaybackError::Command { .. }) => {}
            PlaybackEvent::Error(_) => self.ready = false,
            PlaybackEvent::Muted(_)
            | PlaybackEvent::SubtitleDelay(_)
            | PlaybackEvent::AudioDelay(_)
            | PlaybackEvent::Seeking
            | PlaybackEvent::BufferedUntil(_)
            | PlaybackEvent::Segment(_)
            | PlaybackEvent::Trickplay(_)
            | PlaybackEvent::Chapters(_)
            | PlaybackEvent::StopReported
            | PlaybackEvent::Converting
            | PlaybackEvent::Buffering(_)
            | PlaybackEvent::LowerQualityAdvised(_)
            | PlaybackEvent::VideoUndecodable { .. }
            | PlaybackEvent::Ended
            | PlaybackEvent::TracksChanged { .. }
            | PlaybackEvent::NextUpCountdown { .. }
            | PlaybackEvent::NextUpReady { .. }
            | PlaybackEvent::SegmentSkipped { .. }
            | PlaybackEvent::NextUpCancelled
            | PlaybackEvent::SubtitlesReloaded { .. }
            | PlaybackEvent::Stats(_) => {}
        }
        false
    }

    /// Whether the system should show the playback: the player screen shows an item.
    pub fn present(&self) -> bool {
        self.active && self.track.is_some()
    }

    /// Whether playing and pausing are possible.
    pub fn can_play(&self) -> bool {
        self.track.is_some()
    }

    /// Whether seeking is possible.
    pub fn can_seek(&self) -> bool {
        self.ready && self.duration.is_some()
    }

    /// Whether a next episode can be played.
    pub fn can_go_next(&self) -> bool {
        self.ready && self.has_next
    }

    /// Whether a previous episode, or a restart, can be played.
    pub fn can_go_previous(&self) -> bool {
        self.ready && self.has_previous
    }
}

/// Performs a call from the system with the player controls of `window`;
/// ignored when the player screen is not shown.
pub fn perform(window: &AppWindow, request: Request) {
    if window.get_screen() != Screen::Player {
        return;
    }
    let paused = window.get_player_paused();
    let duration = f64::from(window.get_player_duration());
    let seek = |seconds: f64| {
        if duration > 0.0 {
            window.invoke_player_command_seek(seconds.clamp(0.0, duration) as f32);
        }
    };
    match request {
        Request::Play if paused => window.invoke_player_command_set_paused(false),
        Request::Pause if !paused => window.invoke_player_command_set_paused(true),
        Request::Play | Request::Pause => {}
        Request::PlayPause => window.invoke_player_command_set_paused(!paused),
        Request::Stop => {
            window.invoke_player_command_stop();
            window.invoke_close_player();
        }
        Request::Next if window.get_player_has_next() => window.invoke_player_command_next(),
        Request::Next => {}
        Request::Previous => window.invoke_player_command_previous(),
        Request::SeekBy(offset) => seek(f64::from(window.get_player_position()) + offset),
        Request::SeekTo(position) => seek(position),
        Request::SetRate(rate) => {
            let (min, max) = rate_range();
            window.invoke_player_command_set_speed(rate.clamp(min, max) as f32);
        }
        Request::SetVolume(volume) => {
            window.invoke_player_command_set_volume((volume * 100.0).clamp(0.0, 100.0) as f32);
        }
    }
}

/// How far the position may move before the system is told again, for the
/// systems that do not advance it on their own.
pub const POSITION_REFRESH: Duration = Duration::from_secs(5);

/// What the Windows and macOS media controls show of `state`, or `None` when
/// they should hide.
pub fn now_playing(state: &PlayerState) -> Option<NowPlaying> {
    if !state.present() {
        return None;
    }
    let track = state.track.as_ref()?;
    let (title, subtitle, album) = match &track.title {
        Some(title) => {
            let subtitle = match (&title.series_name, &title.episode_label) {
                (Some(series), Some(label)) => Some(format!("{series} \u{b7} {label}")),
                (Some(series), None) => Some(series.clone()),
                (None, _) => title.year.map(|year| year.to_string()),
            };
            (title.title.clone(), subtitle, title.series_name.clone())
        }
        None => (String::new(), None, None),
    };
    Some(NowPlaying {
        title,
        subtitle,
        album,
        duration: state.duration,
        position: state.position,
        rate: state.rate,
        status: if state.paused {
            PlaybackStatus::Paused
        } else {
            PlaybackStatus::Playing
        },
        commands: Commands {
            play: state.can_play(),
            pause: state.can_play(),
            next: state.can_go_next(),
            previous: state.can_go_previous(),
            seek: state.can_seek(),
        },
        artwork: track.thumbnail.clone(),
    })
}

/// Whether `next` must be published when `shown` is: anything but the
/// position changed, playback jumped, or the position moved by
/// [`POSITION_REFRESH`].
pub fn republish(shown: Option<&NowPlaying>, next: Option<&NowPlaying>, seeked: bool) -> bool {
    let (Some(shown), Some(next)) = (shown, next) else {
        return shown.is_some() != next.is_some();
    };
    let still = |now: &NowPlaying| NowPlaying {
        position: Duration::ZERO,
        artwork: None,
        ..now.clone()
    };
    seeked
        || still(shown) != still(next)
        || !same_artwork(&shown.artwork, &next.artwork)
        || shown.position.abs_diff(next.position) >= POSITION_REFRESH
}

/// The call a command of the Windows or macOS media controls stands for.
pub fn request(command: MediaCommand) -> Request {
    match command {
        MediaCommand::Play => Request::Play,
        MediaCommand::Pause => Request::Pause,
        MediaCommand::Toggle => Request::PlayPause,
        MediaCommand::Stop => Request::Stop,
        MediaCommand::Next => Request::Next,
        MediaCommand::Previous => Request::Previous,
        MediaCommand::SkipForward(step) => Request::SeekBy(step.as_secs_f64()),
        MediaCommand::SkipBackward(step) => Request::SeekBy(-step.as_secs_f64()),
        MediaCommand::SetPosition(position) => Request::SeekTo(position.as_secs_f64()),
    }
}

/// Encodes an image as PNG, which every system decodes, unlike the WebP a
/// server may send.
pub fn png_artwork(bytes: &[u8]) -> Option<Vec<u8>> {
    let image = image::load_from_memory(bytes).ok()?;
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// The slowest and fastest playback speeds.
pub fn rate_range() -> (f64, f64) {
    (SPEEDS[0], SPEEDS[SPEEDS.len() - 1])
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxyfin_api::ItemId;

    fn episode() -> PlaybackEvent {
        PlaybackEvent::Loading {
            item: ItemId::from("6c1b-2f"),
            title: PlaybackTitle {
                title: "Pilot".to_owned(),
                series_name: Some("The Show".to_owned()),
                episode_label: Some("S01E01".to_owned()),
                year: None,
                artwork: None,
            },
        }
    }

    fn ready(has_next: bool) -> PlaybackEvent {
        PlaybackEvent::Ready {
            duration: Some(Duration::from_secs(90)),
            audio: Vec::new(),
            subtitles: Vec::new(),
            has_previous: true,
            has_next,
        }
    }

    fn playing() -> PlayerState {
        let mut state = PlayerState::default();
        state.apply(Update::Active(true));
        state.apply(Update::Event(episode()));
        state.apply(Update::Event(ready(true)));
        state
    }

    #[test]
    fn the_playback_is_shown_only_while_the_player_shows_an_item() {
        let mut state = PlayerState::default();
        state.apply(Update::Active(true));
        assert!(!state.present());
        state.apply(Update::Event(episode()));
        assert!(state.present());
        state.apply(Update::Active(false));
        assert!(!state.present());
        assert_eq!(state.track, None);
    }

    #[test]
    fn navigation_and_seeking_wait_for_the_item_to_be_ready() {
        let mut state = PlayerState::default();
        state.apply(Update::Event(episode()));
        assert!(state.can_play());
        assert!(!state.can_seek() && !state.can_go_next() && !state.can_go_previous());
        state.apply(Update::Event(ready(false)));
        assert!(state.can_seek() && state.can_go_previous());
        assert!(!state.can_go_next());
    }

    #[test]
    fn the_next_episode_stays_reachable_during_the_countdown() {
        let mut state = playing();
        state.apply(Update::Event(PlaybackEvent::Ended));
        assert!(state.can_go_next() && state.can_go_previous() && state.can_seek());
    }

    #[test]
    fn only_a_finished_seek_of_a_ready_item_is_reported() {
        let mut state = playing();
        assert!(!state.apply(Update::Event(PlaybackEvent::Seeking)));
        assert!(state.apply(Update::Event(PlaybackEvent::Seeked)));
        state.apply(Update::Event(episode()));
        assert!(!state.apply(Update::Event(PlaybackEvent::Seeked)));
    }

    #[test]
    fn nothing_loaded_allows_nothing() {
        let state = PlayerState::default();
        assert!(!state.can_play() && !state.can_seek() && !state.can_go_next());
        assert_eq!(rate_range(), (0.5, 2.0));
    }

    fn movie() -> PlaybackEvent {
        PlaybackEvent::Loading {
            item: ItemId::from("m1"),
            title: PlaybackTitle {
                title: "Film".to_owned(),
                series_name: None,
                episode_label: None,
                year: Some(1999),
                artwork: None,
            },
        }
    }

    fn thumbnail(item: &str) -> Update {
        Update::Thumbnail {
            item: item.to_owned(),
            image: Arc::from(vec![1u8, 2, 3]),
        }
    }

    #[test]
    fn an_episode_shows_its_series_and_label_under_its_title() {
        let mut state = playing();
        state.apply(Update::Event(PlaybackEvent::Position(Duration::from_secs(
            30,
        ))));
        let now = now_playing(&state).unwrap();
        assert_eq!(now.title, "Pilot");
        assert_eq!(now.subtitle.as_deref(), Some("The Show \u{b7} S01E01"));
        assert_eq!(now.album.as_deref(), Some("The Show"));
        assert_eq!(now.duration, Some(Duration::from_secs(90)));
        assert_eq!(now.position, Duration::from_secs(30));
        assert_eq!(now.status, PlaybackStatus::Playing);
        assert_eq!(now.rate, 1.0);
        assert_eq!(now.artwork, None);
    }

    #[test]
    fn a_movie_shows_its_year_under_its_title() {
        let mut state = PlayerState::default();
        state.apply(Update::Active(true));
        state.apply(Update::Event(movie()));
        let now = now_playing(&state).unwrap();
        assert_eq!(now.title, "Film");
        assert_eq!(now.subtitle.as_deref(), Some("1999"));
        assert_eq!(now.album, None);
    }

    #[test]
    fn the_controls_hide_when_the_player_shows_nothing() {
        let mut state = PlayerState::default();
        assert_eq!(now_playing(&state), None);
        state.apply(Update::Event(episode()));
        assert_eq!(now_playing(&state), None, "not on the player screen");
        state.apply(Update::Active(true));
        assert!(now_playing(&state).is_some());
        state.apply(Update::Event(PlaybackEvent::Stopped));
        assert_eq!(now_playing(&state), None);
    }

    #[test]
    fn commands_are_enabled_only_when_possible() {
        let mut state = PlayerState::default();
        state.apply(Update::Active(true));
        state.apply(Update::Event(episode()));
        let loading = now_playing(&state).unwrap().commands;
        assert_eq!(
            loading,
            Commands {
                play: true,
                pause: true,
                next: false,
                previous: false,
                seek: false,
            }
        );
        state.apply(Update::Event(ready(false)));
        let ready = now_playing(&state).unwrap().commands;
        assert!(ready.previous && ready.seek && !ready.next);
        state.apply(Update::Event(PlaybackEvent::Paused(true)));
        assert_eq!(now_playing(&state).unwrap().status, PlaybackStatus::Paused);
    }

    #[test]
    fn the_thumbnail_of_a_previous_item_is_ignored() {
        let mut state = playing();
        state.apply(thumbnail("other"));
        assert_eq!(now_playing(&state).unwrap().artwork, None);
        state.apply(thumbnail("6c1b-2f"));
        assert_eq!(
            now_playing(&state).unwrap().artwork.as_deref(),
            Some(&[1u8, 2, 3][..])
        );
        state.apply(Update::Event(movie()));
        assert_eq!(now_playing(&state).unwrap().artwork, None);
    }

    #[test]
    fn the_position_alone_is_republished_only_after_a_while() {
        let mut state = playing();
        let shown = now_playing(&state);
        assert!(republish(None, shown.as_ref(), false));
        assert!(!republish(shown.as_ref(), shown.as_ref(), false));
        state.apply(Update::Event(PlaybackEvent::Position(Duration::from_secs(
            4,
        ))));
        let moved = now_playing(&state);
        assert!(!republish(shown.as_ref(), moved.as_ref(), false));
        assert!(republish(shown.as_ref(), moved.as_ref(), true));
        state.apply(Update::Event(PlaybackEvent::Position(Duration::from_secs(
            5,
        ))));
        assert!(republish(
            shown.as_ref(),
            now_playing(&state).as_ref(),
            false
        ));
        state.apply(Update::Event(PlaybackEvent::Paused(true)));
        let paused = now_playing(&state);
        assert!(republish(moved.as_ref(), paused.as_ref(), false));
        state.apply(thumbnail("6c1b-2f"));
        assert!(republish(
            paused.as_ref(),
            now_playing(&state).as_ref(),
            false
        ));
        assert!(republish(paused.as_ref(), None, false));
        assert!(!republish(None, None, true));
    }

    #[test]
    fn commands_become_calls() {
        let step = Duration::from_secs(10);
        assert_eq!(request(MediaCommand::Play), Request::Play);
        assert_eq!(request(MediaCommand::Pause), Request::Pause);
        assert_eq!(request(MediaCommand::Toggle), Request::PlayPause);
        assert_eq!(request(MediaCommand::Stop), Request::Stop);
        assert_eq!(request(MediaCommand::Next), Request::Next);
        assert_eq!(request(MediaCommand::Previous), Request::Previous);
        assert_eq!(
            request(MediaCommand::SkipForward(step)),
            Request::SeekBy(10.0)
        );
        assert_eq!(
            request(MediaCommand::SkipBackward(step)),
            Request::SeekBy(-10.0)
        );
        assert_eq!(
            request(MediaCommand::SetPosition(Duration::from_millis(1500))),
            Request::SeekTo(1.5)
        );
    }

    #[test]
    fn artwork_is_encoded_as_png() {
        let mut jpeg = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(4, 3)
            .write_to(&mut jpeg, image::ImageFormat::Jpeg)
            .unwrap();
        let png = png_artwork(jpeg.get_ref()).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        assert_eq!(png_artwork(b"not an image"), None);
    }
}
