//! Forwards mpv's warnings and errors to the `log` crate, with a cap on how
//! many reach it so that a flood cannot fill the log file.

use std::time::{Duration, Instant};

/// Lowest mpv message level forwarded.
pub(crate) const LEVEL: &str = "warn";

/// Span over which at most [`MAX_PER_WINDOW`] messages are forwarded.
const WINDOW: Duration = Duration::from_secs(10);

/// Messages forwarded per [`WINDOW`].
const MAX_PER_WINDOW: u32 = 20;

/// Caps the messages forwarded per window and counts those dropped.
#[derive(Debug)]
pub(crate) struct MessageLimit {
    window: Duration,
    max: u32,
    started: Option<Instant>,
    sent: u32,
    dropped: u32,
}

/// What to do with a message.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Admit {
    /// Forward it, after noting the given number of messages dropped
    /// before it, when not zero.
    Forward { dropped_before: u32 },
    /// Drop it.
    Drop,
}

impl MessageLimit {
    pub(crate) fn new(window: Duration, max: u32) -> Self {
        Self {
            window,
            max,
            started: None,
            sent: 0,
            dropped: 0,
        }
    }

    pub(crate) fn admit(&mut self, now: Instant) -> Admit {
        let expired = self
            .started
            .is_none_or(|started| now.saturating_duration_since(started) >= self.window);
        if expired {
            self.started = Some(now);
            self.sent = 0;
        }
        if self.sent >= self.max {
            self.dropped += 1;
            return Admit::Drop;
        }
        self.sent += 1;
        Admit::Forward {
            dropped_before: std::mem::take(&mut self.dropped),
        }
    }
}

impl Default for MessageLimit {
    fn default() -> Self {
        Self::new(WINDOW, MAX_PER_WINDOW)
    }
}

/// The `log` level of an mpv message level; `None` for levels not forwarded.
fn log_level(level: &str) -> Option<log::Level> {
    match level {
        "fatal" | "error" => Some(log::Level::Error),
        "warn" => Some(log::Level::Warn),
        _ => None,
    }
}

/// The line logged for an mpv message, or `None` for a blank one: mpv splits
/// some warnings into several messages, blank lines included.
fn line(prefix: &str, text: &str) -> Option<String> {
    let text = text.trim_end();
    (!text.trim().is_empty()).then(|| format!("mpv [{prefix}] {text}"))
}

/// The text of an mpv message telling that no decoder opens the video track, as mpv words it
/// once every decoder of the codec failed or none exists.
pub(crate) fn video_decoder_failure(prefix: &str, level: &str, text: &str) -> Option<String> {
    let text = text.trim();
    (prefix == "vd"
        && matches!(level, "fatal" | "error")
        && text.starts_with("Failed to initialize a decoder for codec"))
    .then(|| text.to_owned())
}

/// Logs one mpv message, unless `limit` drops it.
pub(crate) fn forward(limit: &mut MessageLimit, prefix: &str, level: &str, text: &str) {
    let (Some(level), Some(line)) = (log_level(level), line(prefix, text)) else {
        return;
    };
    if let Admit::Forward { dropped_before } = limit.admit(Instant::now()) {
        if dropped_before > 0 {
            log::warn!("mpv: {dropped_before} messages dropped");
        }
        log::log!(level, "{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flood_is_capped_per_window_and_counted() {
        let start = Instant::now();
        let mut limit = MessageLimit::new(Duration::from_secs(10), 2);
        assert_eq!(limit.admit(start), Admit::Forward { dropped_before: 0 });
        assert_eq!(limit.admit(start), Admit::Forward { dropped_before: 0 });
        assert_eq!(limit.admit(start + Duration::from_secs(1)), Admit::Drop);
        assert_eq!(limit.admit(start + Duration::from_secs(9)), Admit::Drop);
        assert_eq!(
            limit.admit(start + Duration::from_secs(10)),
            Admit::Forward { dropped_before: 2 }
        );
        assert_eq!(
            limit.admit(start + Duration::from_secs(11)),
            Admit::Forward { dropped_before: 0 }
        );
    }

    #[test]
    fn only_warnings_and_errors_are_forwarded() {
        assert_eq!(log_level("fatal"), Some(log::Level::Error));
        assert_eq!(log_level("error"), Some(log::Level::Error));
        assert_eq!(log_level("warn"), Some(log::Level::Warn));
        assert_eq!(log_level("info"), None);
        assert_eq!(log_level("v"), None);
    }

    #[test]
    fn only_a_video_decoder_that_cannot_open_is_a_failure() {
        assert_eq!(
            video_decoder_failure(
                "vd",
                "error",
                "Failed to initialize a decoder for codec 'mpeg4'.\n"
            ),
            Some("Failed to initialize a decoder for codec 'mpeg4'.".to_owned())
        );
        assert_eq!(
            video_decoder_failure(
                "ad",
                "error",
                "Failed to initialize a decoder for codec 'dts'."
            ),
            None
        );
        assert_eq!(
            video_decoder_failure("vd", "warn", "Error while decoding frame!"),
            None
        );
        assert_eq!(
            video_decoder_failure("vd", "error", "Error while decoding frame!"),
            None
        );
    }

    #[test]
    fn a_message_is_one_line_named_after_its_module() {
        assert_eq!(
            line(
                "ffmpeg/demuxer",
                "hls: Failed to open segment 12 of playlist 0\n"
            ),
            Some("mpv [ffmpeg/demuxer] hls: Failed to open segment 12 of playlist 0".to_owned())
        );
        assert_eq!(line("cplayer", "\n"), None);
        assert_eq!(line("cplayer", "   "), None);
    }
}
