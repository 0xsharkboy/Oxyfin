//! Mapping between Jellyfin media streams and mpv tracks.

use std::collections::HashMap;

use oxyfin_api::{MediaStream, MediaStreamType, SubtitleDeliveryMethod};
use oxyfin_player::{Track, TrackId, TrackKind};

use super::{AudioOption, SubtitleOption};

/// How the loaded media relates to the streams of its source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Delivery {
    /// The file itself: its tracks are the streams of the source.
    Direct,
    /// A server transcode: one audio track, the stream `audio`, and no
    /// subtitle track; the subtitle stream `burned` is drawn into its picture.
    Transcoded {
        audio: Option<i32>,
        burned: Option<i32>,
    },
}

/// The mpv track of the stream `index` in a file played as is: mpv numbers the tracks of each
/// kind from 1, in the order of the file. `None` for a stream outside the file.
pub(crate) fn file_track(streams: &[MediaStream], index: i32) -> Option<TrackId> {
    let inside = streams.iter().filter(|s| !s.is_external);
    let kind = &inside.clone().find(|s| s.index == index)?.r#type;
    let position = inside
        .filter(|s| s.r#type == *kind)
        .position(|s| s.index == index)?;
    i64::try_from(position + 1).ok().map(TrackId)
}

/// Correspondence between the streams of a media source and the tracks of the
/// loaded media.
///
/// Jellyfin lists external streams first, then the file's streams, so an
/// internal track of the file maps to `stream_index + number of external
/// streams`. A transcode carries only the audio stream it was made with.
/// mpv ids are unique only per kind, hence the kind in every key.
pub(crate) struct TrackMap {
    streams: Vec<MediaStream>,
    delivery: Delivery,
    tracks: Vec<Track>,
    to_mpv: HashMap<(TrackKind, i32), TrackId>,
    to_jellyfin: HashMap<(TrackKind, TrackId), i32>,
}

fn kind_of(stream: &MediaStream) -> Option<TrackKind> {
    match stream.r#type {
        MediaStreamType::Audio => Some(TrackKind::Audio),
        MediaStreamType::Subtitle => Some(TrackKind::Subtitle),
        _ => None,
    }
}

impl TrackMap {
    /// Builds the map.
    ///
    /// `externals` holds the (Jellyfin index, subtitle track id) pairs returned
    /// when external subtitles were added. `external_urls` holds the
    /// (Jellyfin index, URL) pairs the caller computed, used to recognise
    /// external tracks that `externals` does not cover.
    pub(crate) fn new(
        streams: &[MediaStream],
        tracks: &[Track],
        externals: &[(i32, TrackId)],
        external_urls: &[(i32, String)],
        delivery: Delivery,
    ) -> TrackMap {
        let offset = streams.iter().filter(|s| s.is_external).count() as i64;
        let kind_at = |index: i32| streams.iter().find(|s| s.index == index).and_then(kind_of);
        let mut to_mpv = HashMap::new();
        let mut to_jellyfin = HashMap::new();
        for track in tracks {
            if !matches!(track.kind, TrackKind::Audio | TrackKind::Subtitle) {
                continue;
            }
            let index = match (track.stream_index, track.is_external) {
                (Some(ff), false) => match delivery {
                    Delivery::Direct => i32::try_from(ff + offset).ok(),
                    Delivery::Transcoded { audio, .. } => {
                        audio.filter(|_| track.kind == TrackKind::Audio)
                    }
                },
                _ => externals
                    .iter()
                    .find(|(_, id)| track.kind == TrackKind::Subtitle && *id == track.id)
                    .map(|(index, _)| *index)
                    .or_else(|| {
                        let url = track.external_url.as_deref()?;
                        external_urls
                            .iter()
                            .find(|(_, candidate)| candidate == url)
                            .map(|(index, _)| *index)
                    }),
            };
            let Some(index) = index.filter(|i| kind_at(*i) == Some(track.kind)) else {
                continue;
            };
            to_mpv.insert((track.kind, index), track.id);
            to_jellyfin.insert((track.kind, track.id), index);
        }
        TrackMap {
            streams: streams.to_vec(),
            delivery,
            tracks: tracks.to_vec(),
            to_mpv,
            to_jellyfin,
        }
    }

    /// The tracks of the loaded media the map was built from.
    pub(crate) fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// The mpv audio track for a Jellyfin stream index.
    pub(crate) fn mpv_audio(&self, index: i32) -> Option<TrackId> {
        self.to_mpv.get(&(TrackKind::Audio, index)).copied()
    }

    /// The mpv subtitle track for a Jellyfin stream index.
    pub(crate) fn mpv_subtitle(&self, index: i32) -> Option<TrackId> {
        self.to_mpv.get(&(TrackKind::Subtitle, index)).copied()
    }

    /// The Jellyfin stream index of an mpv track.
    pub(crate) fn jellyfin_index(&self, kind: TrackKind, id: TrackId) -> Option<i32> {
        self.to_jellyfin.get(&(kind, id)).copied()
    }

    /// The subtitle stream drawn into the picture of a transcode.
    pub(crate) fn burned(&self) -> Option<i32> {
        match self.delivery {
            Delivery::Direct => None,
            Delivery::Transcoded { burned, .. } => burned,
        }
    }

    fn selected(&self, kind: TrackKind, index: i32) -> bool {
        self.to_mpv
            .get(&(kind, index))
            .and_then(|id| self.tracks.iter().find(|t| t.kind == kind && t.id == *id))
            .is_some_and(|track| track.is_selected)
    }

    /// The audio tracks of the media source that mpv knows, in server order.
    /// During a transcode, every audio stream of the source: picking another
    /// one needs a new transcode.
    pub(crate) fn audio_options(&self) -> Vec<AudioOption> {
        let transcoded = matches!(self.delivery, Delivery::Transcoded { .. });
        self.streams
            .iter()
            .filter(|s| {
                s.r#type == MediaStreamType::Audio
                    && (transcoded || self.to_mpv.contains_key(&(TrackKind::Audio, s.index)))
            })
            .map(|s| AudioOption {
                index: s.index,
                label: label(s),
                language: s.language.clone(),
                channels: s.channels,
                selected: self.selected(TrackKind::Audio, s.index),
            })
            .collect()
    }

    /// The subtitle tracks of the media source that mpv knows, in server order.
    /// During a transcode, also the subtitles the server draws into the
    /// picture, and in direct play the files the player cannot load: picking
    /// one needs a new transcode.
    pub(crate) fn subtitle_options(&self) -> Vec<SubtitleOption> {
        let transcoded = matches!(self.delivery, Delivery::Transcoded { .. });
        self.streams
            .iter()
            .filter(|s| {
                s.r#type == MediaStreamType::Subtitle
                    && (self.to_mpv.contains_key(&(TrackKind::Subtitle, s.index))
                        || (transcoded && burnable(s))
                        || (!transcoded && unservable(s)))
            })
            .map(|s| SubtitleOption {
                index: s.index,
                label: label(s),
                language: s.language.clone(),
                forced: s.is_forced,
                external: s.is_external,
                selected: self.selected(TrackKind::Subtitle, s.index)
                    || self.burned() == Some(s.index),
            })
            .collect()
    }
}

fn label(stream: &MediaStream) -> String {
    let non_empty = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    non_empty(&stream.display_title)
        .or_else(|| non_empty(&stream.title))
        .or_else(|| stream.language.clone())
        .unwrap_or_default()
}

/// Whether the server draws `stream` into the picture of a transcode: an image
/// subtitle, which cannot be delivered as a file.
pub(crate) fn burnable(stream: &MediaStream) -> bool {
    stream.r#type == MediaStreamType::Subtitle
        && stream.delivery_method == Some(SubtitleDeliveryMethod::Encode)
}

/// Whether `stream` is a subtitle file beside the video that the player cannot
/// load, so that the server must draw it into the picture of a conversion.
pub(crate) fn unservable(stream: &MediaStream) -> bool {
    stream.r#type == MediaStreamType::Subtitle
        && stream.is_external
        && subtitle_format(stream.codec.as_deref()).is_none()
}

/// The format to ask the server for an external subtitle file of a codec: a
/// PGS file as is, any other in a text format mpv reads. `None` for a VobSub
/// file, whose two files (`.idx` and `.sub`) the server does not both serve.
pub(crate) fn subtitle_format(codec: Option<&str>) -> Option<&'static str> {
    let codec = codec.map(str::to_ascii_lowercase);
    Some(match codec.as_deref() {
        Some("subrip") => "srt",
        Some("webvtt") => "vtt",
        Some("ass") => "ass",
        Some("ssa") => "ssa",
        Some("pgssub" | "pgs" | "hdmv_pgs_subtitle") => "pgssub",
        Some("dvdsub" | "dvd_subtitle" | "vobsub") => return None,
        _ => "srt",
    })
}

/// Whether the external subtitle file of a codec is an image subtitle, which
/// can be large.
pub(crate) fn image_format(codec: Option<&str>) -> bool {
    subtitle_format(codec) == Some("pgssub")
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxyfin_api::PlaybackInfoResponse;

    fn stream(index: i32, r#type: MediaStreamType, external: bool) -> MediaStream {
        MediaStream {
            index,
            r#type,
            is_external: external,
            ..MediaStream::default()
        }
    }

    fn track(id: i64, kind: TrackKind, ff: Option<i64>) -> Track {
        Track {
            id: TrackId(id),
            kind,
            language: None,
            title: None,
            codec: None,
            channels: None,
            is_default: false,
            is_forced: false,
            is_external: ff.is_none(),
            is_selected: false,
            stream_index: ff,
            external_url: None,
        }
    }

    #[test]
    fn fixture_default_audio_maps_to_english() {
        let info: PlaybackInfoResponse =
            serde_json::from_str(include_str!("../../tests/fixtures/playback_info.json")).unwrap();
        let streams = &info.media_sources[0].media_streams;
        let tracks = [
            track(1, TrackKind::Video, Some(0)),
            track(1, TrackKind::Audio, Some(1)),
            track(2, TrackKind::Audio, Some(2)),
        ];
        let map = TrackMap::new(streams, &tracks, &[], &[], Delivery::Direct);
        assert_eq!(map.mpv_audio(2), Some(TrackId(1)));
        assert_eq!(map.mpv_audio(3), Some(TrackId(2)));
    }

    #[test]
    fn no_external_streams_keep_indexes() {
        let streams = [
            stream(0, MediaStreamType::Video, false),
            stream(1, MediaStreamType::Audio, false),
        ];
        let tracks = [
            track(1, TrackKind::Video, Some(0)),
            track(1, TrackKind::Audio, Some(1)),
        ];
        let map = TrackMap::new(&streams, &tracks, &[], &[], Delivery::Direct);
        assert_eq!(map.mpv_audio(1), Some(TrackId(1)));
    }

    #[test]
    fn two_external_streams_shift_by_two() {
        let streams = [
            stream(0, MediaStreamType::Subtitle, true),
            stream(1, MediaStreamType::Subtitle, true),
            stream(2, MediaStreamType::Video, false),
            stream(3, MediaStreamType::Audio, false),
        ];
        let tracks = [
            track(1, TrackKind::Video, Some(0)),
            track(1, TrackKind::Audio, Some(1)),
        ];
        let map = TrackMap::new(&streams, &tracks, &[], &[], Delivery::Direct);
        assert_eq!(map.mpv_audio(3), Some(TrackId(1)));
        assert_eq!(map.mpv_audio(1), None);
    }

    #[test]
    fn mismatched_kind_is_ignored() {
        let streams = [
            stream(0, MediaStreamType::Video, false),
            stream(1, MediaStreamType::Subtitle, false),
        ];
        let tracks = [track(1, TrackKind::Audio, Some(1))];
        let map = TrackMap::new(&streams, &tracks, &[], &[], Delivery::Direct);
        assert_eq!(map.mpv_audio(1), None);
        assert_eq!(map.mpv_subtitle(1), None);
        assert_eq!(map.jellyfin_index(TrackKind::Audio, TrackId(1)), None);
    }

    #[test]
    fn external_maps_by_added_id() {
        let streams = [
            stream(0, MediaStreamType::Subtitle, true),
            stream(1, MediaStreamType::Audio, false),
        ];
        let tracks = [
            track(1, TrackKind::Audio, Some(0)),
            track(1, TrackKind::Subtitle, None),
        ];
        let map = TrackMap::new(&streams, &tracks, &[(0, TrackId(1))], &[], Delivery::Direct);
        assert_eq!(map.mpv_subtitle(0), Some(TrackId(1)));
        assert_eq!(map.mpv_audio(1), Some(TrackId(1)));

        let mut by_url = track(5, TrackKind::Subtitle, None);
        by_url.external_url = Some("http://x/sub.srt".to_owned());
        let map = TrackMap::new(
            &streams,
            &[by_url],
            &[],
            &[(0, "http://x/sub.srt".to_owned())],
            Delivery::Direct,
        );
        assert_eq!(map.mpv_subtitle(0), Some(TrackId(5)));
    }

    #[test]
    fn reverse_mapping_for_reports() {
        let streams = [
            stream(0, MediaStreamType::Subtitle, true),
            stream(1, MediaStreamType::Video, false),
            stream(2, MediaStreamType::Audio, false),
        ];
        let mut audio = track(1, TrackKind::Audio, Some(1));
        audio.is_selected = true;
        let tracks = [audio, track(1, TrackKind::Subtitle, None)];
        let map = TrackMap::new(&streams, &tracks, &[(0, TrackId(1))], &[], Delivery::Direct);
        assert_eq!(map.jellyfin_index(TrackKind::Audio, TrackId(1)), Some(2));
        assert_eq!(map.jellyfin_index(TrackKind::Subtitle, TrackId(1)), Some(0));
        let audio = map.audio_options();
        assert_eq!(audio.len(), 1);
        assert!(audio[0].selected);
        let subs = map.subtitle_options();
        assert!(subs[0].external && !subs[0].selected);
    }

    #[test]
    fn a_transcode_carries_only_its_audio_stream() {
        let streams = [
            stream(0, MediaStreamType::Subtitle, true),
            stream(1, MediaStreamType::Video, false),
            stream(2, MediaStreamType::Audio, false),
            stream(3, MediaStreamType::Audio, false),
            stream(4, MediaStreamType::Subtitle, false),
        ];
        let mut audio = track(1, TrackKind::Audio, Some(1));
        audio.is_selected = true;
        let tracks = [
            track(1, TrackKind::Video, Some(0)),
            audio,
            track(1, TrackKind::Subtitle, Some(2)),
            track(2, TrackKind::Subtitle, None),
        ];
        let map = TrackMap::new(
            &streams,
            &tracks,
            &[(0, TrackId(2))],
            &[],
            Delivery::Transcoded {
                audio: Some(3),
                burned: None,
            },
        );
        assert_eq!(map.mpv_audio(3), Some(TrackId(1)));
        assert_eq!(map.mpv_audio(2), None);
        assert_eq!(map.mpv_subtitle(0), Some(TrackId(2)));
        assert_eq!(map.mpv_subtitle(4), None);
        let audio: Vec<_> = map
            .audio_options()
            .iter()
            .map(|o| (o.index, o.selected))
            .collect();
        assert_eq!(audio, [(2, false), (3, true)]);
        let subs: Vec<_> = map.subtitle_options().iter().map(|o| o.index).collect();
        assert_eq!(subs, [0]);
    }

    #[test]
    fn unmapped_streams_are_not_offered() {
        let streams = [
            stream(0, MediaStreamType::Video, false),
            stream(1, MediaStreamType::Audio, false),
            stream(2, MediaStreamType::Audio, false),
            stream(3, MediaStreamType::Subtitle, false),
            stream(4, MediaStreamType::Subtitle, false),
        ];
        let tracks = [
            track(1, TrackKind::Audio, Some(1)),
            track(1, TrackKind::Subtitle, Some(3)),
        ];
        let map = TrackMap::new(&streams, &tracks, &[], &[], Delivery::Direct);
        let audio: Vec<_> = map.audio_options().iter().map(|o| o.index).collect();
        let subs: Vec<_> = map.subtitle_options().iter().map(|o| o.index).collect();
        assert_eq!(audio, [1]);
        assert_eq!(subs, [3]);
    }

    #[test]
    fn label_skips_empty_titles() {
        let mut s = stream(0, MediaStreamType::Audio, false);
        s.display_title = Some(String::new());
        s.title = Some(String::new());
        s.language = Some("fra".to_owned());
        assert_eq!(label(&s), "fra");
        s.title = Some("Commentary".to_owned());
        assert_eq!(label(&s), "Commentary");
    }

    #[test]
    fn tracks_of_the_file_are_numbered_by_kind() {
        let streams = [
            stream(0, MediaStreamType::Subtitle, true),
            stream(1, MediaStreamType::Video, false),
            stream(2, MediaStreamType::Audio, false),
            stream(3, MediaStreamType::Audio, false),
            stream(4, MediaStreamType::Subtitle, false),
        ];
        let found = [0, 2, 3, 4, 9].map(|index| file_track(&streams, index));
        let ids = [None, Some(1), Some(2), Some(1), None];
        assert_eq!(found, ids.map(|id| id.map(TrackId)));
    }

    #[test]
    fn subtitle_formats() {
        assert_eq!(subtitle_format(Some("subrip")), Some("srt"));
        assert_eq!(subtitle_format(Some("webvtt")), Some("vtt"));
        assert_eq!(subtitle_format(Some("ass")), Some("ass"));
        assert_eq!(subtitle_format(Some("ssa")), Some("ssa"));
        assert_eq!(subtitle_format(None), Some("srt"));
    }

    #[test]
    fn pgs_files_are_asked_as_is_and_vobsub_files_not_at_all() {
        for codec in ["PGSSUB", "pgssub", "pgs", "hdmv_pgs_subtitle"] {
            assert_eq!(subtitle_format(Some(codec)), Some("pgssub"), "{codec}");
            assert!(image_format(Some(codec)), "{codec}");
        }
        for codec in ["DVDSUB", "dvd_subtitle", "vobsub"] {
            assert_eq!(subtitle_format(Some(codec)), None, "{codec}");
        }
        assert!(!image_format(Some("subrip")));
    }

    #[test]
    fn a_transcode_offers_the_subtitles_it_can_burn() {
        let mut text = stream(0, MediaStreamType::Subtitle, true);
        text.delivery_method = Some(SubtitleDeliveryMethod::External);
        let mut pgs = stream(1, MediaStreamType::Subtitle, true);
        pgs.delivery_method = Some(SubtitleDeliveryMethod::Encode);
        let mut vobsub = stream(2, MediaStreamType::Subtitle, false);
        vobsub.delivery_method = Some(SubtitleDeliveryMethod::Encode);
        let streams = [
            text,
            pgs,
            vobsub,
            stream(3, MediaStreamType::Video, false),
            stream(4, MediaStreamType::Audio, false),
        ];
        let tracks = [
            track(1, TrackKind::Video, Some(0)),
            track(1, TrackKind::Audio, Some(1)),
        ];
        let options = |burned| {
            let delivery = Delivery::Transcoded {
                audio: Some(4),
                burned,
            };
            TrackMap::new(&streams, &tracks, &[], &[], delivery)
                .subtitle_options()
                .iter()
                .map(|option| (option.index, option.selected))
                .collect::<Vec<_>>()
        };
        assert_eq!(options(None), [(1, false), (2, false)]);
        assert_eq!(options(Some(2)), [(1, false), (2, true)]);
        let direct = TrackMap::new(&streams, &tracks, &[], &[], Delivery::Direct);
        assert!(direct.subtitle_options().is_empty());
    }

    #[test]
    fn direct_play_offers_the_vobsub_files_the_player_cannot_load() {
        let mut vobsub = stream(0, MediaStreamType::Subtitle, true);
        vobsub.codec = Some("DVDSUB".to_owned());
        let mut pgs = stream(1, MediaStreamType::Subtitle, true);
        pgs.codec = Some("PGSSUB".to_owned());
        let streams = [vobsub, pgs, stream(2, MediaStreamType::Video, false)];
        let map = TrackMap::new(&streams, &[], &[], &[], Delivery::Direct);
        let offered: Vec<i32> = map.subtitle_options().iter().map(|o| o.index).collect();
        assert_eq!(offered, [0]);
    }
}
