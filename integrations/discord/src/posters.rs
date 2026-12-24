//! The public posters of what plays.

use std::collections::HashMap;
use std::sync::Mutex;

use oxyfin_api::{BaseItemKind, ItemId, Session};

use crate::tmdb::{Tmdb, TmdbKind};

/// Read-only API token of Oxyfin on TMDB; `OXYFIN_TMDB_TOKEN` at build time
/// replaces it, and an empty one keeps the Oxyfin art.
const TMDB_TOKEN: &str = match option_env!("OXYFIN_TMDB_TOKEN") {
    Some(token) => token,
    None => {
        "eyJhbGciOiJIUzI1NiJ9.eyJhdWQiOiJiODVkNTA5NDY2MmVlZDE1YTVhNTNlYzAyZmE4MTlkOCIsIm5iZiI6MTc4NDY2NjEwMy4zMjE5OTk4LCJzdWIiOiI2YTVmZDdmNzExNDA4MjU5YzFhZjgyMjciLCJzY29wZXMiOlsiYXBpX3JlYWQiXSwidmVyc2lvbiI6MX0.vIF5NvPGSawhrNKgSwe-wHGBpThKAlqVkeK4awN9eq4"
    }
};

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

    /// Finds posters on the public TMDB, as Oxyfin `app_version`, unless the build emptied the
    /// TMDB token.
    pub fn public(app_version: &str) -> Option<Self> {
        if TMDB_TOKEN.is_empty() {
            return None;
        }
        match Tmdb::public(TMDB_TOKEN, app_version) {
            Ok(tmdb) => Some(Self::new(tmdb)),
            Err(error) => {
                log::warn!("cannot reach TMDB for the activity poster: {error}");
                None
            }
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
