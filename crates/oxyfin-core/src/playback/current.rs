//! State of the item being played.

use std::time::Duration;

use oxyfin_api::{ItemId, MediaSourceInfo, PlayMethod, PlaySessionId, PlaybackReport, Ticks};
use oxyfin_player::{Track, TrackId, TrackKind};

use super::loader::{LoadRequest, Resume};
use super::opening::Opening;
use super::segments::{SkippableSegment, active};
use super::stalls::Stalls;
use super::tracks::{Delivery, TrackMap};
use super::video_check::VideoCheck;
use super::{AudioOption, Chapter, SubtitleOption};
use crate::models::Episode;
use crate::trickplay::Trickplay;

/// A last position at most this far from the duration counts as the real end.
const END_MARGIN: Duration = Duration::from_secs(10);
/// A last position past this fraction of the duration counts as the real end.
const END_FRACTION: f64 = 0.95;

/// The items around the current one.
#[derive(Default)]
pub(super) struct Siblings {
    pub(super) previous: Option<Episode>,
    pub(super) next: Option<Episode>,
}

/// State of the item being played.
pub(super) struct Current {
    pub(super) item: ItemId,
    /// The series of the item, when it is an episode.
    pub(super) series: Option<ItemId>,
    pub(super) source: MediaSourceInfo,
    pub(super) play_session_id: Option<PlaySessionId>,
    pub(super) delivery: Delivery,
    /// State to restore once the media is loaded, when it loads again.
    pub(super) resume: Option<Resume>,
    /// The request that loaded the item.
    pub(super) request: Option<LoadRequest>,
    pub(super) loaded: bool,
    /// Whether a server conversion sent its first data in time.
    pub(super) opening: Opening,
    pub(super) map: Option<TrackMap>,
    pub(super) externals: Vec<(i32, TrackId)>,
    pub(super) external_urls: Vec<(i32, String)>,
    pub(super) audio: Option<i32>,
    pub(super) subtitle: Option<i32>,
    pub(super) options: (Vec<AudioOption>, Vec<SubtitleOption>),
    pub(super) position: Duration,
    /// Position at which the media was loaded.
    pub(super) start: Duration,
    pub(super) paused: bool,
    pub(super) seek_pending: bool,
    /// mpv waits for data.
    pub(super) waiting: bool,
    /// The wait for data, as last emitted.
    pub(super) buffering: bool,
    pub(super) stalls: Stalls,
    /// Whether mpv decodes the picture of the video.
    pub(super) video: VideoCheck,
    pub(super) duration: Option<Duration>,
    /// The media reached its real end; reset by each load since a load makes a new `Current`.
    pub(super) ended: bool,
    pub(super) siblings: Siblings,
    /// Seek bar thumbnails of the source, when the server has some.
    pub(super) trickplay: Option<Trickplay>,
    /// Chapters of the item.
    pub(super) chapters: Vec<Chapter>,
    /// Parts of the item the user can skip, ordered by start.
    pub(super) segments: Vec<SkippableSegment>,
    /// The segment offered at the last position, as last emitted.
    pub(super) segment: Option<SkippableSegment>,
    /// The default selection asked of mpv and not yet seen in a track list:
    /// until it is, track lists show mpv's earlier choice and are ignored.
    pub(super) expected_audio: Option<TrackId>,
    pub(super) expected_subtitle: Option<Option<TrackId>>,
    /// Subtitle stream to select once its file, added in the background, is listed.
    pub(super) pending_subtitle: Option<i32>,
}

impl Current {
    pub(super) fn new(
        item: ItemId,
        source: MediaSourceInfo,
        play_session_id: Option<PlaySessionId>,
        position: Duration,
        siblings: Siblings,
    ) -> Self {
        Self {
            item,
            series: None,
            source,
            play_session_id,
            delivery: Delivery::Direct,
            resume: None,
            request: None,
            loaded: false,
            opening: Opening::default(),
            map: None,
            externals: Vec::new(),
            external_urls: Vec::new(),
            audio: None,
            subtitle: None,
            options: (Vec::new(), Vec::new()),
            position,
            start: position,
            paused: false,
            seek_pending: false,
            waiting: false,
            buffering: false,
            stalls: Stalls::default(),
            video: VideoCheck::default(),
            duration: None,
            ended: false,
            siblings,
            trickplay: None,
            chapters: Vec::new(),
            segments: Vec::new(),
            segment: None,
            expected_audio: None,
            expected_subtitle: None,
            pending_subtitle: None,
        }
    }

    /// The track of the subtitle file added for the stream `index`, once mpv listed it.
    pub(super) fn external(&self, index: i32) -> Option<TrackId> {
        self.externals
            .iter()
            .find(|(added, _)| *added == index)
            .map(|(_, id)| *id)
    }

    /// Records the ids of the subtitle files that arrived. Two files can share a URL once a
    /// search shifted the streams, so an id is matched by URL only once, when it first shows.
    pub(super) fn record_externals(&mut self, tracks: &[Track]) {
        for track in tracks.iter().filter(|t| t.kind == TrackKind::Subtitle) {
            if self.externals.iter().any(|(_, id)| *id == track.id) {
                continue;
            }
            let arrived = track.external_url.as_deref().and_then(|url| {
                self.external_urls
                    .iter()
                    .find(|(index, added)| added == url && self.external(*index).is_none())
            });
            if let Some((index, _)) = arrived {
                self.externals.push((*index, track.id));
            }
        }
    }

    /// Whether `tracks` shows the default selection asked of mpv; once it
    /// does, every later track list counts. An expected track missing from
    /// the list is no longer awaited, since mpv will never select it. While a
    /// selection is awaited, a list without an external subtitle added for
    /// this load was read before mpv finished adding it and is ignored.
    pub(super) fn selection_settled(&mut self, tracks: &[Track]) -> bool {
        let listed = |kind: TrackKind, id: TrackId| {
            tracks
                .iter()
                .any(|track| track.kind == kind && track.id == id)
        };
        let awaiting = self.expected_audio.is_some() || self.expected_subtitle.is_some();
        if awaiting
            && self
                .externals
                .iter()
                .any(|(_, id)| !listed(TrackKind::Subtitle, *id))
        {
            return false;
        }
        let selected = |kind: TrackKind| {
            tracks
                .iter()
                .find(|track| track.kind == kind && track.is_selected)
                .map(|track| track.id)
        };
        self.expected_audio = self
            .expected_audio
            .filter(|id| listed(TrackKind::Audio, *id) && selected(TrackKind::Audio) != Some(*id));
        self.expected_subtitle = self.expected_subtitle.filter(|expected| {
            let possible = expected.is_none_or(|id| listed(TrackKind::Subtitle, id));
            possible && selected(TrackKind::Subtitle) != *expected
        });
        self.expected_audio.is_none() && self.expected_subtitle.is_none()
    }

    /// Recomputes the segment offered at the current position; returns it
    /// when it changed. None is offered after the real end.
    pub(super) fn update_segment(&mut self) -> Option<Option<SkippableSegment>> {
        let segment = if self.ended {
            None
        } else {
            active(&self.segments, self.position, self.duration)
        };
        if segment == self.segment {
            return None;
        }
        self.segment = segment;
        Some(segment)
    }

    /// Stops waiting for the default selection once playback has moved from
    /// where it started: mpv has applied the selection by then, or never will.
    pub(super) fn position_moved(&mut self, position: Duration) {
        if self.loaded && position != self.start {
            self.expected_audio = None;
            self.expected_subtitle = None;
        }
    }

    /// A user pick replaces the default selection of that kind.
    pub(super) fn forget_expected(&mut self, kind: TrackKind) {
        match kind {
            TrackKind::Audio => self.expected_audio = None,
            TrackKind::Subtitle => {
                self.expected_subtitle = None;
                self.pending_subtitle = None;
            }
            TrackKind::Video => {}
        }
    }

    /// Whether the server session is open: started and not ended.
    pub(super) fn reporting(&self) -> bool {
        self.loaded && !self.ended
    }

    /// Whether the last position is close enough to the duration to count as
    /// the end of the item; true when the duration is unknown.
    pub(super) fn at_real_end(&self) -> bool {
        let Some(duration) = self.duration else {
            return true;
        };
        self.position + END_MARGIN >= duration
            || self.position.as_secs_f64() >= duration.as_secs_f64() * END_FRACTION
    }

    pub(super) fn report(&self) -> PlaybackReport {
        PlaybackReport {
            item_id: self.item.clone(),
            media_source_id: self.source.id.clone(),
            play_session_id: self.play_session_id.clone(),
            position: Ticks::from_duration(self.position),
            is_paused: self.paused,
            audio_stream_index: self.audio,
            subtitle_stream_index: self.subtitle,
            play_method: self.play_method(),
        }
    }

    /// How the server delivers the item.
    pub(super) fn play_method(&self) -> PlayMethod {
        match self.delivery {
            Delivery::Direct => PlayMethod::DirectPlay,
            Delivery::Transcoded { .. } => PlayMethod::Transcode,
        }
    }

    /// Rebuilds the track map from `tracks`; returns whether the selection changed. A subtitle
    /// file on its way counts as selected.
    pub(super) fn update_tracks(&mut self, tracks: &[Track]) -> bool {
        let map = TrackMap::new(
            &self.source.media_streams,
            tracks,
            &self.externals,
            &self.external_urls,
            self.delivery,
        );
        let selected = |kind: TrackKind| {
            tracks
                .iter()
                .find(|track| track.kind == kind && track.is_selected)
                .and_then(|track| map.jellyfin_index(kind, track.id))
        };
        let subtitle = selected(TrackKind::Subtitle)
            .or_else(|| map.burned())
            .or(self.pending_subtitle);
        let selection = (selected(TrackKind::Audio), subtitle);
        let changed = selection != (self.audio, self.subtitle);
        (self.audio, self.subtitle) = selection;
        self.map = Some(map);
        changed
    }

    /// Updates the track options; returns them when they changed.
    pub(super) fn refresh_options(&mut self) -> Option<(Vec<AudioOption>, Vec<SubtitleOption>)> {
        let map = self.map.as_ref()?;
        let options = (map.audio_options(), map.subtitle_options());
        if options == self.options {
            return None;
        }
        self.options = options.clone();
        Some(options)
    }
}

pub(super) fn mark_selected(tracks: &mut [Track], kind: TrackKind, id: Option<TrackId>) {
    for track in tracks.iter_mut().filter(|track| track.kind == kind) {
        track.is_selected = Some(track.id) == id;
    }
}
