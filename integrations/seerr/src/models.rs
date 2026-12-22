//! The parts of Seerr's JSON answers that are read.

use serde::{Deserialize, Deserializer};

#[derive(Deserialize)]
pub(crate) struct Status {
    pub version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PublicSettings {
    #[serde(default)]
    pub initialized: bool,
    #[serde(default)]
    pub media_server_type: u32,
    #[serde(default)]
    pub partial_requests_enabled: bool,
    #[serde(default)]
    pub enable_special_episodes: bool,
    #[serde(default)]
    pub cache_images: bool,
}

/// Reads `null` as the default value: TMDB and Seerr use it freely.
fn nullable<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ResultPage {
    #[serde(default)]
    pub page: u32,
    #[serde(default)]
    pub total_pages: u32,
    #[serde(default)]
    pub total_results: u32,
    /// Read one by one, so that an odd entry does not hide the others.
    #[serde(default)]
    pub results: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
pub(crate) struct Named {
    #[serde(default, deserialize_with = "nullable")]
    pub name: String,
}

/// A movie or a show, from a search or from its own page.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Work {
    pub id: u64,
    pub media_type: Option<String>,
    #[serde(alias = "name", default, deserialize_with = "nullable")]
    pub title: String,
    #[serde(alias = "firstAirDate", default, deserialize_with = "nullable")]
    pub release_date: String,
    pub poster_path: Option<String>,
    pub backdrop_path: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub overview: String,
    #[serde(default, deserialize_with = "nullable")]
    pub genres: Vec<Named>,
    #[serde(default, deserialize_with = "nullable")]
    pub runtime: u32,
    #[serde(default, deserialize_with = "nullable")]
    pub episode_run_time: Vec<u32>,
    #[serde(default, deserialize_with = "nullable")]
    pub vote_average: f32,
    #[serde(default, deserialize_with = "nullable")]
    pub credits: Credits,
    #[serde(default, deserialize_with = "nullable")]
    pub releases: Ratings,
    #[serde(default, deserialize_with = "nullable")]
    pub content_ratings: Ratings,
    #[serde(default, deserialize_with = "nullable")]
    pub seasons: Vec<Season>,
    pub media_info: Option<Media>,
}

#[derive(Default, Deserialize)]
pub(crate) struct Credits {
    #[serde(default, deserialize_with = "nullable")]
    pub cast: Vec<Member>,
    #[serde(default, deserialize_with = "nullable")]
    pub crew: Vec<Member>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Member {
    #[serde(default, deserialize_with = "nullable")]
    pub name: String,
    #[serde(default, deserialize_with = "nullable")]
    pub character: String,
    #[serde(default, deserialize_with = "nullable")]
    pub job: String,
    pub profile_path: Option<String>,
}

#[derive(Default, Deserialize)]
pub(crate) struct Ratings {
    #[serde(default, deserialize_with = "nullable")]
    pub results: Vec<Rating>,
}

/// The age rating in one country: of a show, or of each release of a movie.
#[derive(Deserialize)]
pub(crate) struct Rating {
    #[serde(rename = "iso_3166_1", default, deserialize_with = "nullable")]
    pub country: String,
    #[serde(default, deserialize_with = "nullable")]
    pub rating: String,
    #[serde(default, deserialize_with = "nullable")]
    pub release_dates: Vec<Release>,
}

#[derive(Deserialize)]
pub(crate) struct Release {
    #[serde(default, deserialize_with = "nullable")]
    pub certification: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Season {
    pub season_number: u32,
    #[serde(default, deserialize_with = "nullable")]
    pub name: String,
    #[serde(default, deserialize_with = "nullable")]
    pub episode_count: u32,
}

/// What Seerr knows about a title it handled.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Media {
    pub id: u64,
    #[serde(default, deserialize_with = "nullable")]
    pub tmdb_id: u64,
    #[serde(default, deserialize_with = "nullable")]
    pub status: u32,
    pub service_id: Option<i64>,
    pub jellyfin_media_id: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub requests: Vec<Request>,
    #[serde(default, deserialize_with = "nullable")]
    pub seasons: Vec<SeasonStatus>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SeasonStatus {
    pub season_number: u32,
    #[serde(default, deserialize_with = "nullable")]
    pub status: u32,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Request {
    pub id: u64,
    #[serde(default, deserialize_with = "nullable")]
    pub status: u32,
    #[serde(default, deserialize_with = "nullable")]
    pub is4k: bool,
    #[serde(rename = "type", default, deserialize_with = "nullable")]
    pub kind: String,
    pub requested_by: Option<Requester>,
    #[serde(default, deserialize_with = "nullable")]
    pub seasons: Vec<SeasonStatus>,
    pub media: Option<Box<Media>>,
}

#[derive(Clone, Deserialize)]
pub(crate) struct Requester {
    pub id: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RequestPage {
    pub page_info: PageInfo,
    #[serde(default)]
    pub results: Vec<Request>,
}

#[derive(Deserialize)]
pub(crate) struct PageInfo {
    #[serde(default)]
    pub pages: u32,
    #[serde(default)]
    pub page: u32,
    #[serde(default)]
    pub results: u32,
}

#[derive(Deserialize)]
pub(crate) struct Quotas {
    pub movie: KindQuota,
    pub tv: KindQuota,
}

#[derive(Deserialize)]
pub(crate) struct KindQuota {
    #[serde(default, deserialize_with = "nullable")]
    pub days: u32,
    #[serde(default, deserialize_with = "nullable")]
    pub limit: u32,
    #[serde(default, deserialize_with = "nullable")]
    pub used: u32,
}
