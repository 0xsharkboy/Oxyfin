//! Titles: search, discovery, details and the requests of the user.

use crate::models::{Media, Rating, Request, RequestPage, ResultPage, Work};
use crate::rules::{request_status, requests_of, season_status, title_status};
use crate::{Account, MediaKind, MediaState, Result, SeerrClient, SeerrServer, TitleStatus};
use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;
use std::sync::Arc;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

/// Titles whose details are asked at the same time for a list of requests.
const DETAIL_FETCHES: usize = 4;

/// Identifies a title on TMDB. Written `movie:603` or `show:1399`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TitleId {
    /// Movie or show.
    pub kind: MediaKind,
    /// TMDB identifier.
    pub tmdb: u64,
}

impl Default for TitleId {
    fn default() -> Self {
        Self {
            kind: MediaKind::Movie,
            tmdb: 0,
        }
    }
}

impl TitleId {
    fn from_seerr(kind: &str, tmdb: u64) -> Option<Self> {
        let kind = match kind {
            "movie" => MediaKind::Movie,
            "tv" => MediaKind::Show,
            _ => return None,
        };
        Some(Self { kind, tmdb })
    }

    fn route(self) -> String {
        match self.kind {
            MediaKind::Movie => format!("movie/{}", self.tmdb),
            MediaKind::Show => format!("tv/{}", self.tmdb),
        }
    }
}

impl fmt::Display for TitleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self.kind {
            MediaKind::Movie => "movie",
            MediaKind::Show => "show",
        };
        write!(f, "{kind}:{}", self.tmdb)
    }
}

/// The text is not a [`TitleId`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not a title identifier")]
pub struct InvalidTitleId;

impl FromStr for TitleId {
    type Err = InvalidTitleId;

    fn from_str(text: &str) -> std::result::Result<Self, InvalidTitleId> {
        let (kind, tmdb) = text.split_once(':').ok_or(InvalidTitleId)?;
        let kind = match kind {
            "movie" => MediaKind::Movie,
            "show" => MediaKind::Show,
            _ => return Err(InvalidTitleId),
        };
        let tmdb = tmdb.parse().map_err(|_| InvalidTitleId)?;
        Ok(Self { kind, tmdb })
    }
}

/// A title as a list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Title {
    /// Identifier.
    pub id: TitleId,
    /// Name, empty when it could not be read.
    pub name: String,
    /// Year of the first release, empty when unknown.
    pub year: String,
    /// Path of the poster on TMDB.
    pub poster: Option<String>,
    /// Where it stands.
    pub status: TitleStatus,
    /// Identifier of the item in the Jellyfin library.
    pub jellyfin_id: Option<String>,
}

/// What someone did on a title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreditJob {
    /// Played in it.
    Actor,
    /// Directed it.
    Director,
    /// Wrote it.
    Writer,
    /// Composed its music.
    Composer,
    /// Produced it.
    Producer,
}

/// A member of the cast or the crew.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credit {
    /// Name.
    pub name: String,
    /// Character played, empty for the crew.
    pub role: String,
    /// What they did.
    pub job: CreditJob,
    /// Path of their photo on TMDB.
    pub photo: Option<String>,
}

/// A season and where it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeasonState {
    /// Number, 0 for the specials.
    pub number: u32,
    /// Name.
    pub name: String,
    /// Number of episodes.
    pub episodes: u32,
    /// Where it stands.
    pub status: TitleStatus,
}

impl SeasonState {
    /// Whether it can still be requested.
    pub fn is_free(&self) -> bool {
        matches!(self.status, TitleStatus::None | TitleStatus::Deleted)
    }
}

/// Everything the page of a title shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TitleDetails {
    /// The title itself.
    pub title: Title,
    /// Path of the backdrop on TMDB.
    pub backdrop: Option<String>,
    /// Names of the genres.
    pub genres: Vec<String>,
    /// Length of the movie or of an episode, 0 when unknown.
    pub minutes: u32,
    /// Community rating such as "8.4", empty when there is none.
    pub rating: String,
    /// Age rating, empty when unknown.
    pub certification: String,
    /// Summary.
    pub overview: String,
    /// Cast, then crew.
    pub people: Vec<Credit>,
    /// Every season, specials included.
    pub seasons: Vec<SeasonState>,
    /// What Seerr holds about it, once someone asked for it.
    pub media: Option<MediaState>,
}

impl TitleDetails {
    /// The seasons `server` lets users see: the specials only when it accepts them.
    pub fn listed_seasons(&self, server: &SeerrServer) -> impl Iterator<Item = &SeasonState> {
        let specials = server.specials;
        self.seasons
            .iter()
            .filter(move |season| season.number > 0 || specials)
    }
}

/// A page of titles.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listing {
    /// Titles of the page.
    pub titles: Vec<Title>,
    /// Number of the page, from 1.
    pub page: u32,
    /// Number of pages.
    pub pages: u32,
    /// Number of entries of every page.
    pub total: u32,
}

/// A list of titles Seerr suggests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Feed {
    /// What is trending.
    Trending,
    /// Popular movies.
    Movies,
    /// Popular shows.
    Shows,
}

/// What a list of requests lacks about a title.
#[derive(Clone, Default)]
pub(crate) struct Brief {
    name: String,
    year: String,
    poster: Option<String>,
}

/// Names and posters already read, by language and title.
pub(crate) type Briefs = HashMap<(String, TitleId), Brief>;

impl SeerrClient {
    /// Page `page`, from 1, of the movies and shows matching `text`.
    pub async fn search(&self, text: &str, page: u32, language: &str) -> Result<Listing> {
        let query = [
            ("query", text.to_owned()),
            ("page", page.to_string()),
            ("language", language.to_owned()),
        ];
        Ok(listing(self.get("search", &query).await?))
    }

    /// First page of `feed`.
    pub async fn feed(&self, feed: Feed, language: &str) -> Result<Listing> {
        let route = match feed {
            Feed::Trending => "discover/trending",
            Feed::Movies => "discover/movies",
            Feed::Shows => "discover/tv",
        };
        let query = [("page", "1".to_owned()), ("language", language.to_owned())];
        Ok(listing(self.get(route, &query).await?))
    }

    /// Everything about the title `id`.
    pub async fn details(&self, id: &TitleId, language: &str) -> Result<TitleDetails> {
        let work: Work = self
            .get(&id.route(), &[("language", language.to_owned())])
            .await?;
        Ok(details(*id, work, language))
    }

    /// Requests of `account`, `take` at most after the first `skip`, the newest first. A title
    /// requested several times shows once.
    pub async fn my_requests(
        &self,
        account: &Account,
        skip: u32,
        take: u32,
        language: &str,
    ) -> Result<Listing> {
        // An account that manages requests gets everybody's without the last filter.
        let query = [
            ("take", take.to_string()),
            ("skip", skip.to_string()),
            ("sort", "added".to_owned()),
            ("filter", "all".to_owned()),
            ("requestedBy", account.id.to_string()),
        ];
        let page: RequestPage = self.get("request", &query).await?;
        let titles = grouped(page.results);
        let briefs = self
            .briefs(titles.iter().map(|(id, _)| *id).collect(), language)
            .await;
        let titles = titles
            .into_iter()
            .map(|(id, media)| {
                let brief = briefs.get(&id).cloned().unwrap_or_default();
                Title {
                    id,
                    name: brief.name,
                    year: brief.year,
                    poster: brief.poster,
                    status: title_status(Some(&media)),
                    jellyfin_id: media.jellyfin_media_id,
                }
            })
            .collect();
        Ok(Listing {
            titles,
            page: page.page_info.page,
            pages: page.page_info.pages,
            total: page.page_info.results,
        })
    }

    async fn briefs(&self, ids: Vec<TitleId>, language: &str) -> HashMap<TitleId, Brief> {
        let mut known = HashMap::new();
        let mut fetches = JoinSet::new();
        let slots = Arc::new(Semaphore::new(DETAIL_FETCHES));
        for id in ids {
            let key = (language.to_owned(), id);
            if let Some(brief) = self.known_briefs().get(&key) {
                known.insert(id, brief.clone());
                continue;
            }
            let client = self.clone();
            let slots = Arc::clone(&slots);
            fetches.spawn(async move {
                let _slot = slots.acquire().await.ok();
                let query = [("language", key.0.clone())];
                let work = client.get::<Work>(&id.route(), &query).await;
                (key, work)
            });
        }
        while let Some(fetched) = fetches.join_next().await {
            match fetched {
                Ok((key, Ok(work))) => {
                    let brief = Brief {
                        year: year(&work.release_date),
                        name: work.title,
                        poster: work.poster_path,
                    };
                    known.insert(key.1, brief.clone());
                    self.known_briefs().insert(key, brief);
                }
                Ok((key, Err(error))) => log::warn!("cannot read the title {}: {error}", key.1),
                Err(error) => log::warn!("cannot read a title: {error}"),
            }
        }
        known
    }
}

/// The titles of `requests` in order, each with what Seerr holds and its requests.
fn grouped(requests: Vec<Request>) -> Vec<(TitleId, Media)> {
    let mut titles: Vec<(TitleId, Media)> = Vec::new();
    for mut request in requests.into_iter().filter(|request| !request.is4k) {
        let Some(media) = request.media.take() else {
            continue;
        };
        let Some(id) = TitleId::from_seerr(&request.kind, media.tmdb_id) else {
            continue;
        };
        match titles.iter_mut().find(|(known, _)| *known == id) {
            Some((_, media)) => media.requests.push(request),
            None => titles.push((
                id,
                Media {
                    requests: vec![request],
                    ..*media
                },
            )),
        }
    }
    titles
}

fn listing(page: ResultPage) -> Listing {
    let titles = page
        .results
        .into_iter()
        .filter_map(|entry| serde_json::from_value::<Work>(entry).ok())
        .filter_map(|work| {
            let id = TitleId::from_seerr(work.media_type.as_deref()?, work.id)?;
            Some(title(id, &work))
        })
        .collect();
    Listing {
        titles,
        page: page.page,
        pages: page.total_pages,
        total: page.total_results,
    }
}

fn title(id: TitleId, work: &Work) -> Title {
    let media = work.media_info.as_ref();
    Title {
        id,
        name: work.title.clone(),
        year: year(&work.release_date),
        poster: work.poster_path.clone(),
        status: title_status(media),
        jellyfin_id: media.and_then(|media| media.jellyfin_media_id.clone()),
    }
}

fn year(date: &str) -> String {
    date.split('-').next().unwrap_or_default().to_owned()
}

fn details(id: TitleId, work: Work, language: &str) -> TitleDetails {
    let title = title(id, &work);
    let media = work.media_info.as_ref();
    let requests = media.map(requests_of).unwrap_or_default();
    let seasons = work
        .seasons
        .iter()
        .map(|season| {
            let number = season.season_number;
            let on_server = media
                .and_then(|media| {
                    let mut seasons = media.seasons.iter();
                    seasons.find(|known| known.season_number == number)
                })
                .map_or(TitleStatus::None, |known| season_status(known.status));
            let asked = media.into_iter().flat_map(|media| &media.requests);
            let asked = asked
                .filter(|request| !request.is4k && !matches!(request.status, 3 | 5))
                .find(|request| request.seasons.iter().any(|s| s.season_number == number))
                .map(|request| request_status(request.status));
            let status = match on_server {
                TitleStatus::None | TitleStatus::Deleted => asked.unwrap_or(on_server),
                _ => on_server,
            };
            SeasonState {
                number,
                name: season.name.clone(),
                episodes: season.episode_count,
                status,
            }
        })
        .collect();
    let certification = match id.kind {
        MediaKind::Movie => certification(&work.releases.results, language),
        MediaKind::Show => certification(&work.content_ratings.results, language),
    };
    TitleDetails {
        media: media.map(|media| MediaState {
            id: media.id,
            in_service: media.service_id.is_some(),
            requests,
        }),
        title,
        genres: work.genres.into_iter().map(|genre| genre.name).collect(),
        minutes: match id.kind {
            MediaKind::Movie => work.runtime,
            MediaKind::Show => work.episode_run_time.first().copied().unwrap_or(0),
        },
        rating: if work.vote_average > 0.0 {
            format!("{:.1}", work.vote_average)
        } else {
            String::new()
        },
        certification,
        overview: work.overview,
        people: people(work.credits),
        seasons,
        backdrop: work.backdrop_path,
    }
}

fn people(credits: crate::models::Credits) -> Vec<Credit> {
    let cast = credits.cast.into_iter().map(|member| Credit {
        name: member.name,
        role: member.character,
        job: CreditJob::Actor,
        photo: member.profile_path,
    });
    let crew = credits.crew.into_iter().filter_map(|member| {
        let job = match member.job.as_str() {
            "Director" => CreditJob::Director,
            "Writer" | "Screenplay" => CreditJob::Writer,
            "Original Music Composer" => CreditJob::Composer,
            "Producer" => CreditJob::Producer,
            _ => return None,
        };
        Some(Credit {
            name: member.name,
            role: String::new(),
            job,
            photo: member.profile_path,
        })
    });
    cast.chain(crew).collect()
}

/// Age rating in the country of `language`, else in the United States.
fn certification(ratings: &[Rating], language: &str) -> String {
    let in_country = |country: &str| {
        let rating = ratings.iter().find(|rating| rating.country == country)?;
        std::iter::once(&rating.rating)
            .chain(rating.release_dates.iter().map(|date| &date.certification))
            .find(|text| !text.is_empty())
            .cloned()
    };
    in_country(&language.to_uppercase())
        .or_else(|| in_country("US"))
        .unwrap_or_default()
}
