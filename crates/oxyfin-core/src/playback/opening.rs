//! Whether a server conversion sends the player its first data, to tell when its encoder failed.

use std::time::Duration;

use tokio::time::Instant;

/// The opening of one load: bounded in time for a server conversion only, as a file played as
/// is fails on its own. mpv opens a media whether it is paused or not, so a pause does not
/// stop the clock.
#[derive(Debug, Default)]
pub(super) struct Opening {
    deadline: Option<Instant>,
}

impl Opening {
    /// A media loaded at `now`; `converted` when the server converts it, which must then send
    /// its first data within `limit`.
    pub(super) fn new(converted: bool, now: Instant, limit: Duration) -> Self {
        Self {
            deadline: converted.then(|| now + limit),
        }
    }

    /// mpv opened the media: data arrived.
    pub(super) fn opened(&mut self) {
        self.deadline = None;
    }

    /// Whether a conversion still waits for its first data: a failure now is the server's.
    pub(super) fn waiting(&self) -> bool {
        self.deadline.is_some()
    }

    /// When the conversion counts as failed unless data arrives first.
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// Whether the conversion sent nothing by `now`.
    pub(super) fn failed(&self, now: Instant) -> bool {
        self.deadline.is_some_and(|deadline| deadline <= now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Duration = Duration::from_secs(60);

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn a_file_played_as_is_has_no_limit() {
        let now = Instant::now();
        let opening = Opening::new(false, now, LIMIT);
        assert!(!opening.waiting());
        assert_eq!(opening.deadline(), None);
        assert!(!opening.failed(now + secs(3600)));
    }

    #[test]
    fn a_conversion_that_sends_nothing_fails_at_the_limit() {
        let now = Instant::now();
        let opening = Opening::new(true, now, LIMIT);
        assert!(opening.waiting());
        assert_eq!(opening.deadline(), Some(now + LIMIT));
        assert!(!opening.failed(now + secs(59)));
        assert!(opening.failed(now + LIMIT));
    }

    #[test]
    fn a_conversion_that_opened_never_fails() {
        let now = Instant::now();
        let mut opening = Opening::new(true, now, LIMIT);
        opening.opened();
        assert!(!opening.waiting());
        assert_eq!(opening.deadline(), None);
        assert!(!opening.failed(now + secs(3600)));
    }
}
