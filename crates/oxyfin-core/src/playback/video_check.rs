//! Whether mpv decodes the picture of the video it plays, to tell when only the sound plays.

use std::time::Duration;

/// Sound played with a video track selected and no picture decoded, after which the video
/// counts as one mpv cannot decode. mpv starts the sound once the first frame is ready, so a
/// video that decodes never takes that long.
pub(super) const VIDEO_GRACE: Duration = Duration::from_secs(3);

/// A move of the position longer than this is a jump, such as a seek, not playback.
const LONGEST_STEP: Duration = Duration::from_secs(1);

/// What one load of a media tells about its video.
#[derive(Debug, Default)]
pub(super) struct VideoCheck {
    /// mpv decoded a picture since the media loaded.
    decoded: bool,
    /// A video track is selected.
    selected: bool,
    /// mpv found no decoder that opens the video track.
    failed: bool,
    /// Sound played since the last jump, while a video track is selected.
    played: Duration,
    /// The last position played.
    last: Option<Duration>,
    /// The video was found undecodable: it is told once per load.
    told: bool,
}

impl VideoCheck {
    /// mpv decoded a picture (`true`), or unloaded the video (`false`). A media that showed a
    /// picture once decodes.
    pub(super) fn decoded(&mut self, decoded: bool) {
        self.decoded |= decoded;
    }

    /// A video track is selected or no longer; mpv deselects it while it has no output.
    pub(super) fn selected(&mut self, selected: bool) {
        if selected != self.selected {
            self.selected = selected;
            self.jumped();
        }
    }

    /// mpv found no decoder that opens the video track.
    pub(super) fn decoder_failed(&mut self) {
        self.failed = true;
    }

    /// The position jumped, as for a seek: the sound played before it no longer counts.
    pub(super) fn jumped(&mut self) {
        self.played = Duration::ZERO;
        self.last = None;
    }

    /// The position moved to `position`.
    pub(super) fn position(&mut self, position: Duration) {
        let step = self
            .last
            .and_then(|last| position.checked_sub(last))
            .filter(|step| *step <= LONGEST_STEP);
        match step {
            Some(step) if self.selected => self.played += step,
            Some(_) => {}
            None => self.played = Duration::ZERO,
        }
        self.last = Some(position);
    }

    /// Whether the video of a media that has one (`has_video`) turned out undecodable: true
    /// once per load, when mpv found no decoder for it, or when the sound played
    /// [`VIDEO_GRACE`] with a video track selected and no picture decoded.
    pub(super) fn undecodable(&mut self, has_video: bool) -> bool {
        if self.told || self.decoded || !has_video {
            return false;
        }
        self.told = self.failed || (self.selected && self.played >= VIDEO_GRACE);
        self.told
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    /// Plays from `from` to `to` in the 250 ms steps of the player.
    fn play(check: &mut VideoCheck, from: u64, to: u64) {
        for millis in (from..=to).step_by(250) {
            check.position(ms(millis));
        }
    }

    fn selected() -> VideoCheck {
        let mut check = VideoCheck::default();
        check.selected(true);
        check
    }

    #[test]
    fn sound_without_a_picture_past_the_grace_is_undecodable_once() {
        let mut check = selected();
        play(&mut check, 10_000, 12_750);
        assert!(!check.undecodable(true));
        play(&mut check, 13_000, 13_000);
        assert!(check.undecodable(true));
        play(&mut check, 13_250, 20_000);
        assert!(!check.undecodable(true), "told once");
    }

    #[test]
    fn a_decoded_picture_is_never_undecodable() {
        let mut check = selected();
        check.decoded(true);
        check.decoded(false);
        play(&mut check, 0, 10_000);
        check.decoder_failed();
        assert!(!check.undecodable(true));
    }

    #[test]
    fn a_media_without_video_is_never_undecodable() {
        let mut check = selected();
        check.decoder_failed();
        play(&mut check, 0, 10_000);
        assert!(!check.undecodable(false));
    }

    #[test]
    fn a_missing_decoder_is_undecodable_at_once() {
        let mut check = VideoCheck::default();
        check.decoder_failed();
        assert!(check.undecodable(true));
    }

    #[test]
    fn sound_without_a_selected_video_track_does_not_count() {
        let mut check = VideoCheck::default();
        play(&mut check, 0, 10_000);
        assert!(
            !check.undecodable(true),
            "no output yet: mpv deselects video"
        );
        check.selected(true);
        play(&mut check, 10_250, 12_000);
        assert!(
            !check.undecodable(true),
            "the grace starts at the selection"
        );
        play(&mut check, 12_250, 13_250);
        assert!(check.undecodable(true));
    }

    #[test]
    fn jumps_and_pauses_restart_the_grace() {
        let mut check = selected();
        play(&mut check, 0, 2_500);
        check.position(ms(60_000));
        play(&mut check, 60_250, 62_500);
        assert!(!check.undecodable(true), "a jump of the position");
        check.jumped();
        play(&mut check, 30_000, 32_500);
        assert!(!check.undecodable(true), "a seek");
        play(&mut check, 32_750, 33_000);
        assert!(check.undecodable(true));
    }
}
