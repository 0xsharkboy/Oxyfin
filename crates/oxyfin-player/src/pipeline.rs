//! How video reaches the screen, as logged when playback starts and when the
//! video output closes.

use std::fmt;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use libmpv2::Mpv;

/// The decoder, timing and frame counters of a playback. A field mpv did not
/// report is `None` and shows as `-`.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct VideoPipeline {
    hwdec_current: Option<String>,
    hwdec: Option<String>,
    video_sync: Option<String>,
    display_fps: Option<f64>,
    estimated_display_fps: Option<f64>,
    decoder_drops: Option<u64>,
    output_drops: Option<u64>,
    delayed: Option<u64>,
}

impl VideoPipeline {
    /// Reads the pipeline from `mpv`; properties that are unavailable stay `None`.
    pub(crate) fn read(mpv: &Mpv) -> Self {
        let text = |name: &str| {
            mpv.get_property::<String>(name)
                .ok()
                .filter(|value| !value.is_empty())
        };
        let rate = |name: &str| {
            mpv.get_property::<f64>(name)
                .ok()
                .filter(|fps| *fps > 0.0 && fps.is_finite())
        };
        let count = |name: &str| {
            mpv.get_property::<i64>(name)
                .ok()
                .and_then(|value| u64::try_from(value).ok())
        };
        Self {
            hwdec_current: text("hwdec-current"),
            hwdec: text("hwdec"),
            video_sync: text("video-sync"),
            display_fps: rate("display-fps"),
            estimated_display_fps: rate("estimated-display-fps"),
            decoder_drops: count("decoder-frame-drop-count"),
            output_drops: count("frame-drop-count"),
            delayed: count("vo-delayed-frame-count"),
        }
    }

    /// `newer`, with the fields it lacks taken from `self`.
    pub(crate) fn updated(self, newer: Self) -> Self {
        Self {
            hwdec_current: newer.hwdec_current.or(self.hwdec_current),
            hwdec: newer.hwdec.or(self.hwdec),
            video_sync: newer.video_sync.or(self.video_sync),
            display_fps: newer.display_fps.or(self.display_fps),
            estimated_display_fps: newer.estimated_display_fps.or(self.estimated_display_fps),
            decoder_drops: newer.decoder_drops.or(self.decoder_drops),
            output_drops: newer.output_drops.or(self.output_drops),
            delayed: newer.delayed.or(self.delayed),
        }
    }
}

impl fmt::Display for VideoPipeline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn or_dash<T: fmt::Display>(value: Option<&T>) -> String {
            value.map_or_else(|| "-".to_owned(), ToString::to_string)
        }
        let rate = |fps: Option<f64>| fps.map_or_else(|| "-".to_owned(), |fps| format!("{fps:.3}"));
        write!(
            f,
            "hwdec={} (asked {}) video-sync={} display-fps={} estimated-display-fps={} \
             dropped={} decoder/{} output delayed={}",
            or_dash(self.hwdec_current.as_ref()),
            or_dash(self.hwdec.as_ref()),
            or_dash(self.video_sync.as_ref()),
            rate(self.display_fps),
            rate(self.estimated_display_fps),
            or_dash(self.decoder_drops.as_ref()),
            or_dash(self.output_drops.as_ref()),
            or_dash(self.delayed.as_ref()),
        )
    }
}

/// The last pipeline read during the current file, kept for when mpv no longer
/// reports it: once the file is unloaded, its decoder and counters are gone.
#[derive(Debug, Default)]
pub(crate) struct LastPipeline(Mutex<VideoPipeline>);

impl LastPipeline {
    /// Forgets the previous file.
    pub(crate) fn clear(&self) {
        *self.lock() = VideoPipeline::default();
    }

    /// Records `read`, keeping the known values it lacks.
    pub(crate) fn record(&self, read: VideoPipeline) {
        let mut last = self.lock();
        *last = std::mem::take(&mut *last).updated(read);
    }

    /// The last known pipeline, updated with `live`.
    pub(crate) fn with(&self, live: VideoPipeline) -> VideoPipeline {
        self.lock().clone().updated(live)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, VideoPipeline> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Spaces the reads of the pipeline during playback.
#[derive(Debug)]
pub(crate) struct RefreshInterval {
    every: Duration,
    last: Option<Instant>,
}

impl RefreshInterval {
    pub(crate) fn new(every: Duration) -> Self {
        Self { every, last: None }
    }

    /// Whether a read is due at `now`; a due read counts as done.
    pub(crate) fn due(&mut self, now: Instant) -> bool {
        let due = self
            .last
            .is_none_or(|last| now.saturating_duration_since(last) >= self.every);
        if due {
            self.last = Some(now);
        }
        due
    }

    /// Records a read made at `now` outside the interval.
    pub(crate) fn done(&mut self, now: Instant) {
        self.last = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing() -> VideoPipeline {
        VideoPipeline {
            hwdec_current: Some("vaapi".into()),
            hwdec: Some("auto-safe".into()),
            video_sync: Some("audio".into()),
            display_fps: Some(60.0),
            estimated_display_fps: None,
            decoder_drops: Some(0),
            output_drops: Some(3),
            delayed: Some(1),
        }
    }

    /// What mpv still reports once the file is unloaded: its options only.
    fn unloaded() -> VideoPipeline {
        VideoPipeline {
            hwdec: Some("auto-safe".into()),
            video_sync: Some("audio".into()),
            ..VideoPipeline::default()
        }
    }

    #[test]
    fn unknown_fields_show_as_dashes() {
        assert_eq!(
            unloaded().to_string(),
            "hwdec=- (asked auto-safe) video-sync=audio display-fps=- \
             estimated-display-fps=- dropped=- decoder/- output delayed=-"
        );
    }

    #[test]
    fn the_closing_line_keeps_the_last_values_of_the_playback() {
        let last = LastPipeline::default();
        last.record(playing());
        assert_eq!(
            last.with(unloaded()).to_string(),
            "hwdec=vaapi (asked auto-safe) video-sync=audio display-fps=60.000 \
             estimated-display-fps=- dropped=0 decoder/3 output delayed=1"
        );
    }

    #[test]
    fn newer_values_replace_older_ones() {
        let last = LastPipeline::default();
        last.record(playing());
        last.record(VideoPipeline {
            hwdec_current: Some("no".into()),
            output_drops: Some(7),
            ..unloaded()
        });
        let line = last.with(unloaded()).to_string();
        assert!(line.starts_with("hwdec=no "), "{line}");
        assert!(
            line.contains("dropped=0 decoder/7 output delayed=1"),
            "{line}"
        );
    }

    #[test]
    fn a_new_file_forgets_the_previous_one() {
        let last = LastPipeline::default();
        last.record(playing());
        last.clear();
        assert_eq!(last.with(unloaded()), unloaded());
    }

    #[test]
    fn reads_are_spaced_by_the_interval() {
        let start = Instant::now();
        let mut refresh = RefreshInterval::new(Duration::from_secs(1));
        assert!(refresh.due(start));
        assert!(!refresh.due(start + Duration::from_millis(500)));
        assert!(refresh.due(start + Duration::from_secs(1)));
        refresh.done(start + Duration::from_secs(2));
        assert!(!refresh.due(start + Duration::from_millis(2500)));
        assert!(refresh.due(start + Duration::from_secs(3)));
    }
}
