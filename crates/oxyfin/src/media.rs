//! Playback shown to the system media controls (MPRIS on Linux), and the calls
//! they make.
//!
//! [`PlayerState`] follows the playback events the app forwards as [`Update`]s
//! to a [`MediaSession`]. Calls from the system come back as [`Request`]s,
//! which the app performs on the Slint thread with [`perform`], through the
//! same callbacks as the player controls.

use std::time::Duration;

use oxyfin_core::{PlaybackEvent, PlaybackTitle, SPEEDS};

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
            | PlaybackEvent::Segment(_)
            | PlaybackEvent::Trickplay(_)
            | PlaybackEvent::Chapters(_)
            | PlaybackEvent::StopReported
            | PlaybackEvent::Converting
            | PlaybackEvent::Buffering(_)
            | PlaybackEvent::LowerQualityAdvised(_)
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
}
