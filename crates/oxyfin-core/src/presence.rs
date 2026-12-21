//! What a chat app such as Discord shows of the item playing.
//!
//! Built only from the titles of the item, its position and an optional
//! public poster: never from the server address, item ids or user names.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use oxyfin_api::{BaseItemKind, ItemId, Session, Tmdb, TmdbKind};
use serde::Serialize;

use crate::playback::PlaybackTitle;

/// Image key of the Oxyfin art uploaded with the Discord application.
pub const PRESENCE_ASSET: &str = "oxyfin";
/// Only posters under this address are shown: a public image, unrelated to the server.
pub const TMDB_IMAGES: &str = "https://image.tmdb.org/";
/// Longest text Discord accepts in an activity field, in characters.
pub const PRESENCE_TEXT_LIMIT: usize = 128;
/// Page the activity button leads to.
pub const OXYFIN_PAGE: &str = "https://github.com/0xsharkboy/Oxyfin";
/// Text of the activity button.
pub const OXYFIN_PAGE_LABEL: &str = "Get Oxyfin";

/// An activity to show, as Discord takes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Presence {
    /// First line: the series name, or the title.
    pub details: String,
    /// Second line: the episode or the year, suffixed while paused. May be empty.
    pub state: String,
    /// When playback started from the beginning, in Unix seconds; `None` while paused.
    pub start: Option<i64>,
    /// When playback will end, in Unix seconds; `None` while paused or when the duration is unknown.
    pub end: Option<i64>,
    /// A public poster URL, or [`PRESENCE_ASSET`].
    pub large_image: String,
    /// Text shown over the image.
    pub large_text: String,
    /// Whether to offer a button to [`OXYFIN_PAGE`]. [`presence_for`] leaves it off.
    pub link: bool,
}

/// Builds the activity for `title` played at `position` out of `duration`, at
/// Unix time `now` in seconds. `poster` is used only when it is a public TMDB
/// image, else the Oxyfin art stands for the item.
pub fn presence_for(
    title: &PlaybackTitle,
    position: Duration,
    duration: Option<Duration>,
    paused: bool,
    poster: Option<String>,
    now: i64,
) -> Presence {
    let details = title
        .series_name
        .clone()
        .unwrap_or_else(|| title.title.clone());
    let mut state = match &title.episode_label {
        Some(label) if title.series_name.is_some() => format!("{label} · {}", title.title),
        _ => title.year.map(|year| year.to_string()).unwrap_or_default(),
    };
    if paused {
        state = if state.is_empty() {
            "Paused".to_owned()
        } else {
            format!("{state} · Paused")
        };
    }
    let (start, end) = if paused {
        (None, None)
    } else {
        let start = now.saturating_sub(seconds(position));
        (
            Some(start),
            duration.map(|duration| start.saturating_add(seconds(duration))),
        )
    };
    let poster = poster.filter(|url| url.starts_with(TMDB_IMAGES));
    let large_text = if poster.is_some() {
        details.clone()
    } else {
        "Oxyfin".to_owned()
    };
    Presence {
        details: fit(details),
        state: fit(state),
        start,
        end,
        large_image: poster.unwrap_or_else(|| PRESENCE_ASSET.to_owned()),
        large_text: fit(large_text),
        link: false,
    }
}

fn seconds(duration: Duration) -> i64 {
    i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
}

fn fit(text: String) -> String {
    if text.chars().count() <= PRESENCE_TEXT_LIMIT {
        return text;
    }
    let mut cut: String = text.chars().take(PRESENCE_TEXT_LIMIT - 1).collect();
    cut.push('…');
    cut
}

/// How many TMDB items [`Posters`] remembers before starting over.
const POSTERS_KEPT: usize = 256;

/// Finds the public poster shown for an item, remembering what TMDB answered.
#[derive(Debug)]
pub struct Posters {
    tmdb: Tmdb,
    known: Mutex<HashMap<(TmdbKind, String), Option<String>>>,
}

impl Posters {
    /// Finds posters with `tmdb`.
    pub fn new(tmdb: Tmdb) -> Self {
        Self {
            tmdb,
            known: Mutex::new(HashMap::new()),
        }
    }

    /// The public poster of `item`: its own for a movie or a series, its
    /// series' for an episode. `None` when the item has no TMDB identifier,
    /// TMDB has no poster for it, or a request fails.
    pub async fn poster_of(&self, session: &Session, item: &ItemId) -> Option<String> {
        let (kind, id) = match tmdb_ref(session, item).await {
            Ok(found) => found?,
            Err(error) => {
                log::warn!("cannot read the item behind the activity poster: {error}");
                return None;
            }
        };
        let key = (kind, id);
        if let Some(known) = self.known.lock().ok()?.get(&key) {
            return known.clone();
        }
        match self.tmdb.poster(kind, &key.1).await {
            Ok(poster) => {
                let mut known = self.known.lock().ok()?;
                if known.len() >= POSTERS_KEPT {
                    known.clear();
                }
                known.insert(key, poster.clone());
                poster
            }
            Err(error) => {
                log::warn!("cannot read the poster from TMDB: {error}");
                None
            }
        }
    }
}

async fn tmdb_ref(
    session: &Session,
    item: &ItemId,
) -> oxyfin_api::Result<Option<(TmdbKind, String)>> {
    let mut dto = session.item(item).await?;
    if dto.r#type == BaseItemKind::Episode {
        let Some(series) = dto.series_id.clone() else {
            return Ok(None);
        };
        dto = session.item(&series).await?;
    }
    let kind = match dto.r#type {
        BaseItemKind::Movie => TmdbKind::Movie,
        BaseItemKind::Series => TmdbKind::Show,
        _ => return Ok(None),
    };
    Ok(dto.provider_id("Tmdb").map(|id| (kind, id.to_owned())))
}
