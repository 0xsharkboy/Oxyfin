//! The thread that turns mpv events into [`PlayerEvent`]s.

use std::ffi::CString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use libmpv2::events::{Event, PropertyData};
use libmpv2::{Format, Mpv, mpv_end_file_reason, mpv_format};

use crate::error::{describe, is_output};
use crate::mpv_log::{self, MessageLimit};
use crate::pipeline::{LastPipeline, RefreshInterval, VideoPipeline};
use crate::{PlayerEvent, UnloadReason, tracks};

/// Name of the observed property that signals the end of the media.
pub(crate) const EOF_REACHED: &str = "eof-reached";
const TIME_POS: &str = "time-pos";
const PAUSE: &str = "pause";
const VOLUME: &str = "volume";
const SPEED: &str = "speed";
const MUTE: &str = "mute";
const PAUSED_FOR_CACHE: &str = "paused-for-cache";
/// Media time up to which the demuxer cache reaches.
const DEMUXER_CACHE_TIME: &str = "demuxer-cache-time";
const TRACK_COUNT: &str = "track-list/count";
const AID: &str = "aid";
const SID: &str = "sid";
/// Available once a frame of the current media is decoded; `vo-configured`
/// stays set from the previous media.
const VIDEO_FORMAT: &str = "video-params/pixelformat";

/// Minimum distance between two reported positions.
const POSITION_STEP: Duration = Duration::from_millis(250);
/// Time between two reads of the video pipeline during playback.
const PIPELINE_REFRESH: Duration = Duration::from_secs(1);

/// Playback state shared between the [`crate::Player`] and its event thread.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    /// True between `file-loaded` and `end-file`.
    pub(crate) loaded: AtomicBool,
    /// Set by `stop()` so the next stop-type end is reported as `Stopped`.
    pub(crate) stopping: AtomicBool,
    /// The video pipeline last read during the current file.
    pub(crate) pipeline: LastPipeline,
}

/// Drops position updates that are too close to the last reported one.
#[derive(Debug)]
struct PositionThrottle {
    min_step: Duration,
    last: Option<Duration>,
}

impl PositionThrottle {
    fn new(min_step: Duration) -> Self {
        Self {
            min_step,
            last: None,
        }
    }

    fn accept(&mut self, position: Duration) -> bool {
        let moved = self
            .last
            .is_none_or(|last| position.abs_diff(last) >= self.min_step);
        if moved {
            self.last = Some(position);
        }
        moved
    }

    /// Makes the next position pass regardless of distance.
    fn force_next(&mut self) {
        self.last = None;
    }
}

/// Time from the start of a load to its first playback restart, when mpv has
/// shown a frame and chosen its decoder.
#[derive(Debug, Default)]
struct FirstFrame {
    since: Option<Instant>,
}

impl FirstFrame {
    fn loading(&mut self, now: Instant) {
        self.since = Some(now);
    }

    /// The wait since the load, for the first restart after it only.
    fn restarted(&mut self, now: Instant) -> Option<Duration> {
        self.since
            .take()
            .map(|since| now.saturating_duration_since(since))
    }
}

/// Registers the property observers the event loop relies on.
pub(crate) fn observe(mpv: &Mpv) -> libmpv2::Result<()> {
    mpv.observe_property(EOF_REACHED, Format::Flag, 0)?;
    mpv.observe_property(TIME_POS, Format::Double, 0)?;
    mpv.observe_property(PAUSE, Format::Flag, 0)?;
    mpv.observe_property(VOLUME, Format::Double, 0)?;
    mpv.observe_property(SPEED, Format::Double, 0)?;
    mpv.observe_property(MUTE, Format::Flag, 0)?;
    mpv.observe_property(PAUSED_FOR_CACHE, Format::Flag, 0)?;
    mpv.observe_property(DEMUXER_CACHE_TIME, Format::Double, 0)?;
    observe_changes(mpv, TRACK_COUNT)?;
    observe_changes(mpv, AID)?;
    observe_changes(mpv, SID)?;
    observe_changes(mpv, VIDEO_FORMAT)?;
    request_log_messages(mpv, mpv_log::LEVEL)
}

/// Asks mpv for its messages of `level` and above, as events.
#[allow(unsafe_code)]
fn request_log_messages(mpv: &Mpv, level: &str) -> libmpv2::Result<()> {
    let level = CString::new(level)?;
    // SAFETY: called before the event thread starts; `mpv.ctx` is a live handle
    // for the lifetime of `mpv` and `level` is a valid C string that mpv reads
    // during the call.
    let code = unsafe { libmpv2_sys::mpv_request_log_messages(mpv.ctx.as_ptr(), level.as_ptr()) };
    if code < 0 {
        Err(libmpv2::Error::Raw(code))
    } else {
        Ok(())
    }
}

/// Observes `name` without a value, so mpv reports every change it flags
/// instead of only those that differ from the last value it read.
#[allow(unsafe_code)]
fn observe_changes(mpv: &Mpv, name: &str) -> libmpv2::Result<()> {
    let name = CString::new(name)?;
    // SAFETY: called before the event thread starts; `mpv.ctx` is a live handle
    // for the lifetime of `mpv`, `name` is a valid C string that mpv copies,
    // and the NONE format needs no data buffer.
    let code = unsafe {
        libmpv2_sys::mpv_observe_property(mpv.ctx.as_ptr(), 0, name.as_ptr(), mpv_format::None)
    };
    if code < 0 {
        Err(libmpv2::Error::Raw(code))
    } else {
        Ok(())
    }
}

/// Runs the event loop until mpv shuts down.
pub(crate) fn run(mpv: &Mpv, shared: &Shared, on_event: &(impl Fn(PlayerEvent) + ?Sized)) {
    let mut throttle = PositionThrottle::new(POSITION_STEP);
    let mut cached = PositionThrottle::new(POSITION_STEP);
    let mut messages = MessageLimit::default();
    let mut first_frame = FirstFrame::default();
    let mut refresh = RefreshInterval::new(PIPELINE_REFRESH);
    let mut decoded = false;
    let mut report_decoded = |now: bool| {
        if now != decoded {
            decoded = now;
            on_event(PlayerEvent::VideoDecoded(now));
        }
    };
    loop {
        let event = match mpv.wait_event(-1.0) {
            None => continue,
            Some(event) => event,
        };
        match event {
            Ok(Event::Shutdown) => return,
            Ok(Event::StartFile) => {
                first_frame.loading(Instant::now());
                cached.force_next();
                shared.pipeline.clear();
                report_decoded(false);
            }
            Ok(Event::FileLoaded) => {
                shared.loaded.store(true, Ordering::SeqCst);
                throttle.force_next();
                on_event(file_loaded(mpv));
            }
            Ok(Event::LogMessage {
                prefix,
                level,
                text,
                ..
            }) => {
                if let Some(message) = mpv_log::video_decoder_failure(prefix, level, text) {
                    on_event(PlayerEvent::VideoDecoderFailed(message));
                }
                mpv_log::forward(&mut messages, prefix, level, text);
            }
            Ok(Event::PropertyChange {
                name: VIDEO_FORMAT, ..
            }) => report_decoded(mpv.get_property::<String>(VIDEO_FORMAT).is_ok()),
            Ok(Event::Seek) => on_event(PlayerEvent::Seeking),
            Ok(Event::PlaybackRestart) => {
                let now = Instant::now();
                if let Some(waited) = first_frame.restarted(now) {
                    let pipeline = VideoPipeline::read(mpv);
                    log::info!(
                        "playback started {:.1} s after the load: {pipeline}",
                        waited.as_secs_f64(),
                    );
                    shared.pipeline.record(pipeline);
                    refresh.done(now);
                }
                cached.force_next();
                report_position_now(mpv, &mut throttle, on_event);
                on_event(PlayerEvent::Seeked);
            }
            Ok(Event::PropertyChange {
                name: EOF_REACHED,
                change: PropertyData::Flag(true),
                ..
            }) => {
                on_event(PlayerEvent::Ended);
                // time-pos stops changing at the end, so the throttle could
                // otherwise drop the last position.
                report_position_now(mpv, &mut throttle, on_event);
                shared.pipeline.record(VideoPipeline::read(mpv));
            }
            Ok(Event::PropertyChange {
                name: TIME_POS,
                change: PropertyData::Double(secs),
                ..
            }) => {
                if refresh.due(Instant::now()) {
                    shared.pipeline.record(VideoPipeline::read(mpv));
                }
                if let Some(position) = to_duration(secs)
                    && throttle.accept(position)
                {
                    on_event(PlayerEvent::Position(position));
                }
            }
            Ok(Event::PropertyChange {
                name: PAUSE,
                change: PropertyData::Flag(paused),
                ..
            }) => {
                on_event(PlayerEvent::Paused(paused));
                report_position_now(mpv, &mut throttle, on_event);
                if paused {
                    shared.pipeline.record(VideoPipeline::read(mpv));
                }
            }
            Ok(Event::PropertyChange {
                name: VOLUME,
                change: PropertyData::Double(volume),
                ..
            }) => on_event(PlayerEvent::Volume(volume)),
            Ok(Event::PropertyChange {
                name: SPEED,
                change: PropertyData::Double(speed),
                ..
            }) => on_event(PlayerEvent::Speed(speed)),
            Ok(Event::PropertyChange {
                name: MUTE,
                change: PropertyData::Flag(muted),
                ..
            }) => on_event(PlayerEvent::Muted(muted)),
            Ok(Event::PropertyChange {
                name: DEMUXER_CACHE_TIME,
                change: PropertyData::Double(secs),
                ..
            }) => {
                if let Some(until) = to_duration(secs)
                    && cached.accept(until)
                {
                    on_event(PlayerEvent::BufferedUntil(until));
                }
            }
            Ok(Event::PropertyChange {
                name: PAUSED_FOR_CACHE,
                change: PropertyData::Flag(waiting),
                ..
            }) => on_event(PlayerEvent::Buffering(waiting)),
            Ok(Event::PropertyChange {
                name: TRACK_COUNT | AID | SID,
                ..
            }) => {
                // On a read failure the previous list stays valid, so nothing is sent.
                if shared.loaded.load(Ordering::SeqCst)
                    && let Ok(tracks) = tracks::read(mpv)
                {
                    on_event(PlayerEvent::Tracks(tracks));
                }
            }
            Ok(Event::EndFile(reason)) => {
                shared.loaded.store(false, Ordering::SeqCst);
                let stopping = shared.stopping.swap(false, Ordering::SeqCst);
                match reason {
                    mpv_end_file_reason::Quit => {}
                    mpv_end_file_reason::Stop if !stopping => {
                        on_event(PlayerEvent::Unloaded(UnloadReason::Replaced));
                    }
                    _ => on_event(PlayerEvent::Unloaded(UnloadReason::Stopped)),
                }
            }
            // libmpv2 reports an `end-file` carrying an error this way.
            Err(error) => {
                shared.loaded.store(false, Ordering::SeqCst);
                shared.stopping.store(false, Ordering::SeqCst);
                let message = describe(&error);
                on_event(PlayerEvent::Unloaded(if is_output(&error) {
                    UnloadReason::Output(message)
                } else {
                    UnloadReason::Error(message)
                }));
            }
            Ok(_) => {}
        }
    }
}

fn to_duration(secs: f64) -> Option<Duration> {
    (secs.is_finite() && secs >= 0.0).then(|| Duration::from_secs_f64(secs))
}

/// Reports the current position even when `time-pos` did not change, as it
/// does not after a pause or a seek while paused.
fn report_position_now(
    mpv: &Mpv,
    throttle: &mut PositionThrottle,
    on_event: &(impl Fn(PlayerEvent) + ?Sized),
) {
    throttle.force_next();
    if let Some(position) = mpv.get_property::<f64>(TIME_POS).ok().and_then(to_duration)
        && throttle.accept(position)
    {
        on_event(PlayerEvent::Position(position));
    }
}

fn file_loaded(mpv: &Mpv) -> PlayerEvent {
    let duration = mpv
        .get_property::<f64>("duration")
        .ok()
        .and_then(to_duration);
    let tracks = tracks::read(mpv).unwrap_or_default();
    PlayerEvent::FileLoaded { duration, tracks }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_restart_of_a_load_is_timed() {
        let start = Instant::now();
        let mut first = FirstFrame::default();
        assert_eq!(first.restarted(start), None);
        first.loading(start);
        assert_eq!(
            first.restarted(start + Duration::from_secs(2)),
            Some(Duration::from_secs(2))
        );
        assert_eq!(first.restarted(start + Duration::from_secs(3)), None);
    }

    #[test]
    fn throttle_accepts_only_moves_of_at_least_the_step() {
        let ms = Duration::from_millis;
        let mut throttle = PositionThrottle::new(ms(250));
        assert!(throttle.accept(ms(0)));
        assert!(!throttle.accept(ms(100)));
        assert!(throttle.accept(ms(300)));
        assert!(!throttle.accept(ms(200)));
        throttle.force_next();
        assert!(throttle.accept(ms(210)));
    }
}
