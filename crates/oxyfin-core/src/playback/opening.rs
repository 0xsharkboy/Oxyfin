//! Whether a server conversion sends the player its first data, to tell when its encoder failed.

use std::time::Duration;

use tokio::time::Instant;

/// The opening of one load: bounded in time for a server conversion only, as a file played as
/// is fails on its own. The clock runs only while the user does not pause.
#[derive(Debug, Default)]
pub(super) struct Opening {
    /// Time the conversion has left, until data arrives.
    left: Option<Duration>,
    /// When the clock last started, while it runs.
    since: Option<Instant>,
}

impl Opening {
    /// A media loaded at `now`, `paused` or not; `converted` when the server converts it, which
    /// must then send its first data within `limit` of unpaused time.
    pub(super) fn new(converted: bool, paused: bool, now: Instant, limit: Duration) -> Self {
        Self {
            left: converted.then_some(limit),
            since: (!paused).then_some(now),
        }
    }

    /// mpv opened the media: data arrived.
    pub(super) fn opened(&mut self) {
        self.left = None;
    }

    /// The user paused (`true`) or resumed (`false`) at `now`.
    pub(super) fn paused(&mut self, paused: bool, now: Instant) {
        match (paused, self.since) {
            (true, Some(since)) => {
                self.left = self
                    .left
                    .map(|left| left.saturating_sub(now.saturating_duration_since(since)));
                self.since = None;
            }
            (false, None) => self.since = Some(now),
            _ => {}
        }
    }

    /// Whether a conversion still waits for its first data: a failure now is the server's.
    pub(super) fn waiting(&self) -> bool {
        self.left.is_some()
    }

    /// When the conversion counts as failed unless data arrives or the user pauses first.
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.left.zip(self.since).map(|(left, since)| since + left)
    }

    /// Whether the conversion sent nothing by `now`.
    pub(super) fn failed(&self, now: Instant) -> bool {
        self.deadline().is_some_and(|deadline| deadline <= now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Duration = Duration::from_secs(90);

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn a_file_played_as_is_has_no_limit() {
        let now = Instant::now();
        let opening = Opening::new(false, false, now, LIMIT);
        assert!(!opening.waiting());
        assert_eq!(opening.deadline(), None);
        assert!(!opening.failed(now + secs(3600)));
    }

    #[test]
    fn a_conversion_that_sends_nothing_fails_at_the_limit() {
        let now = Instant::now();
        let opening = Opening::new(true, false, now, LIMIT);
        assert!(opening.waiting());
        assert_eq!(opening.deadline(), Some(now + LIMIT));
        assert!(!opening.failed(now + secs(89)));
        assert!(opening.failed(now + LIMIT));
    }

    #[test]
    fn a_conversion_that_opened_never_fails() {
        let now = Instant::now();
        let mut opening = Opening::new(true, false, now, LIMIT);
        opening.opened();
        assert!(!opening.waiting());
        assert_eq!(opening.deadline(), None);
        assert!(!opening.failed(now + secs(3600)));
    }

    #[test]
    fn the_clock_stops_while_paused() {
        let now = Instant::now();
        let mut opening = Opening::new(true, true, now, LIMIT);
        assert!(opening.waiting());
        assert_eq!(opening.deadline(), None);
        assert!(!opening.failed(now + secs(3600)));
        opening.paused(false, now + secs(100));
        assert_eq!(opening.deadline(), Some(now + secs(190)));
        opening.paused(true, now + secs(130));
        assert!(!opening.failed(now + secs(500)));
        opening.paused(false, now + secs(500));
        assert_eq!(opening.deadline(), Some(now + secs(560)));
    }
}
