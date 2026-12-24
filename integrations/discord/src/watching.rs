//! What the activity depends on.

use std::time::Duration;

use oxyfin_api::ItemId;

use crate::presence::{Presence, Title, presence_for};

/// How far the shown times may drift from the playback before they are sent again.
pub const DRIFT: i64 = 2;

/// A change the activity follows.
#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    /// The setting was turned on or off.
    Enabled(bool),
    /// The button to the Oxyfin page was turned on or off.
    Link(bool),
    /// The player screen was opened or closed.
    Active(bool),
    /// An item is being loaded.
    Loading {
        /// The item.
        item: ItemId,
        /// What the activity says of it.
        title: Title,
    },
    /// The item is loaded and starts playing.
    Ready {
        /// Duration, when known.
        duration: Option<Duration>,
    },
    /// Playback reached this position.
    Position(Duration),
    /// Playback was paused or resumed.
    Paused(bool),
    /// Playback jumped to another position, reported next.
    Seeked,
    /// Nothing plays anymore, whatever the reason.
    Stopped,
    /// The public poster found for `item`, when it still plays.
    Poster {
        /// Item the poster stands for.
        item: ItemId,
        /// Address of the poster.
        url: String,
    },
}

/// What the activity depends on, updated from [`Update`]s.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Watching {
    enabled: bool,
    link: bool,
    active: bool,
    item: Option<ItemId>,
    title: Option<Title>,
    poster: Option<String>,
    ready: bool,
    duration: Option<Duration>,
    position: Duration,
    paused: bool,
    /// Set by Ready and Seeked: the next position, such as a resume point, is sent soon.
    jumped: bool,
}

impl Watching {
    /// Takes `update` into account; returns whether the activity should be
    /// sent again soon rather than at the next refresh.
    pub(crate) fn apply(&mut self, update: &Update) -> bool {
        match update {
            Update::Enabled(enabled) => self.enabled = *enabled,
            Update::Link(link) => self.link = *link,
            Update::Poster { item, url } => {
                if self.item.as_ref() != Some(item) {
                    return false;
                }
                self.poster = Some(url.clone());
            }
            Update::Active(active) => {
                self.active = *active;
                if !active {
                    self.reset();
                }
            }
            Update::Loading { item, title } => {
                self.reset();
                self.item = Some(item.clone());
                self.title = Some(title.clone());
                return false;
            }
            Update::Ready { duration } => {
                self.ready = true;
                self.duration = *duration;
                self.jumped = true;
            }
            Update::Position(position) => {
                self.position = *position;
                return std::mem::take(&mut self.jumped);
            }
            Update::Paused(paused) => self.paused = *paused,
            Update::Seeked => self.jumped = true,
            Update::Stopped => self.reset(),
        }
        true
    }

    /// The activity to show at Unix time `now`, in seconds, or `None` to show none.
    pub(crate) fn presence(&self, now: i64) -> Option<Presence> {
        if !(self.enabled && self.active && self.ready) {
            return None;
        }
        let title = self.title.as_ref()?;
        let presence = presence_for(
            title,
            self.position,
            self.duration,
            self.paused,
            self.poster.clone(),
            now,
        );
        Some(Presence {
            link: self.link,
            ..presence
        })
    }

    fn reset(&mut self) {
        *self = Self {
            enabled: self.enabled,
            link: self.link,
            active: self.active,
            ..Self::default()
        };
    }
}

/// Whether `next` shows something else than `shown`, beyond a drift of the times.
pub(crate) fn differs(shown: Option<&Presence>, next: Option<&Presence>) -> bool {
    match (shown, next) {
        (None, None) => false,
        (Some(shown), Some(next)) => {
            let drifted = |a: Option<i64>, b: Option<i64>| match (a, b) {
                (Some(a), Some(b)) => (a - b).abs() > DRIFT,
                (a, b) => a.is_some() != b.is_some(),
            };
            shown.details != next.details
                || shown.state != next.state
                || shown.large_image != next.large_image
                || shown.large_text != next.large_text
                || shown.link != next.link
                || drifted(shown.start, next.start)
                || drifted(shown.end, next.end)
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{loading, playing, ready};

    #[test]
    fn shows_nothing_while_off_or_off_the_player() {
        let mut watching = playing();
        assert!(watching.presence(100).is_some());
        watching.apply(&Update::Enabled(false));
        assert_eq!(watching.presence(100), None);

        let mut watching = playing();
        watching.apply(&Update::Active(false));
        watching.apply(&Update::Active(true));
        assert_eq!(watching.presence(100), None);
    }

    #[test]
    fn shows_nothing_before_ready_or_after_a_stop() {
        let mut watching = Watching::default();
        for update in [Update::Enabled(true), Update::Active(true), loading()] {
            watching.apply(&update);
        }
        assert_eq!(watching.presence(100), None);

        let mut watching = playing();
        assert!(watching.apply(&Update::Stopped));
        assert_eq!(watching.presence(100), None);
    }

    #[test]
    fn follows_the_position_and_the_pause() {
        let mut watching = playing();
        watching.apply(&Update::Position(Duration::from_secs(60)));
        let presence = watching.presence(1000).unwrap();
        assert_eq!(presence.start, Some(940));
        assert_eq!(presence.end, Some(940 + 2400));

        assert!(watching.apply(&Update::Paused(true)));
        let presence = watching.presence(1000).unwrap();
        assert_eq!(presence.start, None);
        assert_eq!(presence.state, "S02E05 · The Pact · Paused");
        assert!(watching.apply(&Update::Seeked));
    }

    #[test]
    fn the_first_position_after_a_jump_is_sent_soon() {
        let mut watching = playing();
        let position = |secs| Update::Position(Duration::from_secs(secs));
        assert!(watching.apply(&position(600)));
        assert!(!watching.apply(&position(601)));
        watching.apply(&Update::Seeked);
        assert!(watching.apply(&position(900)));
        assert!(!watching.apply(&position(901)));
    }

    #[test]
    fn small_drifts_are_not_sent_again() {
        let watching = playing();
        let shown = watching.presence(1000);
        assert!(!differs(shown.as_ref(), watching.presence(1002).as_ref()));
        assert!(differs(shown.as_ref(), watching.presence(1003).as_ref()));
        assert!(differs(shown.as_ref(), None));
        assert!(!differs(None, None));
    }

    #[test]
    fn the_poster_shows_only_for_the_item_it_stands_for() {
        let poster = "https://image.tmdb.org/t/p/w500/s.jpg";
        let mut watching = playing();
        let other = Update::Poster {
            item: ItemId::from("0000000000000000000000000000000b"),
            url: poster.into(),
        };
        assert!(!watching.apply(&other));
        assert_eq!(watching.presence(1000).unwrap().large_image, "oxyfin");

        let own = Update::Poster {
            item: ItemId::from("0000000000000000000000000000000a"),
            url: poster.into(),
        };
        assert!(watching.apply(&own));
        let presence = watching.presence(1000).unwrap();
        assert_eq!(presence.large_image, poster);
        assert_eq!(presence.large_text, "Les Veilleurs");

        watching.apply(&loading());
        watching.apply(&ready());
        assert_eq!(watching.presence(1000).unwrap().large_image, "oxyfin");
    }
}
