//! What a title is doing, and what an account may do about it. No I/O.

use crate::models::{Media, Request};
use crate::{Account, MediaKind, SeerrServer, TitleDetails};

/// Where a title, a season or a request stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum TitleStatus {
    /// Nobody asked for it.
    #[default]
    None,
    /// Waits for an approval.
    Pending,
    /// Approved, not on the server yet.
    Processing,
    /// Some of its seasons are on the server.
    Partial,
    /// On the server.
    Available,
    /// The last request was declined.
    Declined,
    /// The last request failed.
    Failed,
    /// Cannot be requested.
    Blocklisted,
    /// Was on the server.
    Deleted,
    /// A status this version does not know.
    Unknown,
}

/// A request made for a title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestState {
    /// Identifier of the request.
    pub id: u64,
    /// Identifier of the account that made it.
    pub by: u64,
    /// Where it stands.
    pub status: TitleStatus,
    /// Seasons it asks for.
    pub seasons: Vec<u32>,
}

impl RequestState {
    /// Whether Seerr counts it when it looks for duplicates.
    fn is_active(&self) -> bool {
        !matches!(self.status, TitleStatus::Declined | TitleStatus::Available)
    }
}

/// What Seerr holds about a title someone asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaState {
    /// Identifier of the media.
    pub id: u64,
    /// Whether Radarr or Sonarr has it.
    pub in_service: bool,
    /// Requests of the standard version, the newest first.
    pub requests: Vec<RequestState>,
}

/// What is left of a quota.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaLeft {
    /// Requests left.
    pub left: u32,
    /// Requests allowed.
    pub limit: u32,
    /// Days the limit covers.
    pub days: u32,
}

/// Quotas of an account; `None` when there is no limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Quota {
    /// Counts movies.
    pub movies: Option<QuotaLeft>,
    /// Counts seasons.
    pub shows: Option<QuotaLeft>,
}

impl Quota {
    /// Requests left for `kind`, `None` when there is no limit.
    pub fn left(&self, kind: MediaKind) -> Option<u32> {
        match kind {
            MediaKind::Movie => self.movies,
            MediaKind::Show => self.shows,
        }
        .map(|quota| quota.left)
    }
}

/// How a title can be requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RequestOffer {
    /// It cannot.
    #[default]
    Hidden,
    /// As a movie.
    Movie,
    /// As a whole show.
    AllSeasons,
    /// Season by season.
    PickSeasons,
    /// Not until the quota allows it.
    QuotaReached,
}

/// What an account may do with a title: only what Seerr accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Actions {
    /// How it can be requested.
    pub request: RequestOffer,
    /// Request that can be cancelled.
    pub cancel: Option<u64>,
    /// Media that can be deleted.
    pub delete: Option<u64>,
    /// Whether the library has something to open.
    pub open_library: bool,
}

/// What `account` may do with the title of `details`.
pub fn actions(
    details: &TitleDetails,
    account: &Account,
    server: &SeerrServer,
    quota: &Quota,
) -> Actions {
    use TitleStatus::{
        Available, Blocklisted, Declined, Deleted, Failed, None, Partial, Pending, Processing,
        Unknown,
    };
    let status = details.title.status;
    let manages = account.manages_requests();
    if status == Unknown {
        return Actions::default();
    }
    let requests = details
        .media
        .as_ref()
        .map_or(&[][..], |media| &media.requests);
    let own = || requests.iter().filter(|request| request.by == account.id);
    let cancel = own()
        .find(|request| match request.status {
            Pending => true,
            Processing => manages && status != Available,
            Failed => manages,
            _ => false,
        })
        .map(|request| request.id);
    let delete = details
        .media
        .as_ref()
        .filter(|media| media.in_service && manages && own().next().is_some())
        .filter(|_| matches!(status, Processing | Partial | Available))
        .map(|media| media.id);
    let kind = details.title.id.kind;
    let offer = match kind {
        _ if status == Blocklisted || !account.may_request(kind) => RequestOffer::Hidden,
        MediaKind::Movie => {
            let free = matches!(status, None | Declined | Deleted)
                && !requests.iter().any(RequestState::is_active);
            if free {
                RequestOffer::Movie
            } else {
                RequestOffer::Hidden
            }
        }
        MediaKind::Show => {
            let free = details
                .listed_seasons(server)
                .filter(|season| season.is_free())
                .count();
            let left = quota.left(kind);
            if free == 0 {
                RequestOffer::Hidden
            } else if server.partial_requests {
                RequestOffer::PickSeasons
            } else if left.is_some_and(|left| (left as usize) < free) {
                RequestOffer::QuotaReached
            } else {
                RequestOffer::AllSeasons
            }
        }
    };
    let spent = quota.left(kind) == Some(0) && offer != RequestOffer::Hidden;
    Actions {
        request: if spent {
            RequestOffer::QuotaReached
        } else {
            offer
        },
        cancel,
        delete,
        open_library: details.title.jellyfin_id.is_some() && matches!(status, Partial | Available),
    }
}

/// Where a request stands, from the number Seerr gives.
pub(crate) fn request_status(status: u32) -> TitleStatus {
    match status {
        1 => TitleStatus::Pending,
        2 => TitleStatus::Processing,
        3 => TitleStatus::Declined,
        4 => TitleStatus::Failed,
        5 => TitleStatus::Available,
        _ => TitleStatus::Unknown,
    }
}

/// Where a season stands, from the number Seerr gives.
pub(crate) fn season_status(status: u32) -> TitleStatus {
    match status {
        1 => TitleStatus::None,
        2 => TitleStatus::Pending,
        3 => TitleStatus::Processing,
        4 => TitleStatus::Partial,
        5 => TitleStatus::Available,
        7 => TitleStatus::Deleted,
        _ => TitleStatus::Unknown,
    }
}

/// Requests of the standard version made for `media`, the newest first.
pub(crate) fn requests_of(media: &Media) -> Vec<RequestState> {
    let mut requests: Vec<RequestState> = media
        .requests
        .iter()
        .filter(|request| !request.is4k)
        .map(request_state)
        .collect();
    requests.sort_by_key(|request| std::cmp::Reverse(request.id));
    requests
}

fn request_state(request: &Request) -> RequestState {
    RequestState {
        id: request.id,
        by: request.requested_by.as_ref().map_or(0, |user| user.id),
        status: request_status(request.status),
        seasons: request
            .seasons
            .iter()
            .map(|season| season.season_number)
            .collect(),
    }
}

/// Where the title of `media` stands.
pub(crate) fn title_status(media: Option<&Media>) -> TitleStatus {
    let Some(media) = media else {
        return TitleStatus::None;
    };
    let requests = requests_of(media);
    match media.status {
        6 => TitleStatus::Blocklisted,
        1..=3 => match requests.first().map(|request| request.status) {
            Some(TitleStatus::Failed) => TitleStatus::Failed,
            // Another request can still be going for a show.
            Some(TitleStatus::Declined) if !requests.iter().any(RequestState::is_active) => {
                TitleStatus::Declined
            }
            _ => season_status(media.status),
        },
        status => season_status(status),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SeasonState, Title, TitleId};
    use serde_json::json;

    const ME: u64 = 7;
    const REGULAR: u64 = 32;
    const MANAGER: u64 = 32 | 16;

    fn account(permissions: u64) -> Account {
        Account {
            id: ME,
            name: String::new(),
            permissions,
            jellyfin_user: None,
        }
    }

    fn server() -> SeerrServer {
        SeerrServer {
            version: "3.5.2".into(),
            quick_connect: true,
            partial_requests: true,
            specials: false,
            cached_images: false,
        }
    }

    fn request(id: u64, by: u64, status: TitleStatus) -> RequestState {
        RequestState {
            id,
            by,
            status,
            seasons: Vec::new(),
        }
    }

    fn details(kind: MediaKind, status: TitleStatus, requests: Vec<RequestState>) -> TitleDetails {
        TitleDetails {
            title: Title {
                id: TitleId { kind, tmdb: 603 },
                status,
                jellyfin_id: matches!(status, TitleStatus::Partial | TitleStatus::Available)
                    .then(|| "abc".to_owned()),
                ..Title::default()
            },
            media: Some(MediaState {
                id: 5,
                in_service: true,
                requests,
            }),
            ..TitleDetails::default()
        }
    }

    fn movie(status: TitleStatus, requests: Vec<RequestState>) -> TitleDetails {
        details(MediaKind::Movie, status, requests)
    }

    fn season(number: u32, status: TitleStatus) -> SeasonState {
        SeasonState {
            number,
            name: String::new(),
            episodes: 8,
            status,
        }
    }

    fn show(status: TitleStatus, seasons: Vec<SeasonState>) -> TitleDetails {
        TitleDetails {
            seasons,
            ..details(MediaKind::Show, status, Vec::new())
        }
    }

    fn allowed(details: &TitleDetails, permissions: u64) -> Actions {
        actions(details, &account(permissions), &server(), &Quota::default())
    }

    #[test]
    fn a_title_nobody_asked_for_can_be_requested() {
        let expected = Actions {
            request: RequestOffer::Movie,
            ..Actions::default()
        };
        assert_eq!(
            allowed(&movie(TitleStatus::None, vec![]), REGULAR),
            expected
        );
        assert_eq!(
            allowed(&movie(TitleStatus::None, vec![]), MANAGER),
            expected
        );
    }

    #[test]
    fn without_the_permission_nothing_is_offered() {
        assert_eq!(
            allowed(&movie(TitleStatus::None, vec![]), 0),
            Actions::default()
        );
    }

    #[test]
    fn a_pending_own_request_can_be_cancelled() {
        let title = movie(
            TitleStatus::Pending,
            vec![request(12, ME, TitleStatus::Pending)],
        );
        let expected = Actions {
            cancel: Some(12),
            ..Actions::default()
        };
        assert_eq!(allowed(&title, REGULAR), expected);
    }

    #[test]
    fn an_approved_request_is_status_only_for_a_regular_account() {
        let title = movie(
            TitleStatus::Processing,
            vec![request(12, ME, TitleStatus::Processing)],
        );
        assert_eq!(allowed(&title, REGULAR), Actions::default());
    }

    #[test]
    fn a_manager_cancels_and_deletes_their_own_approved_request() {
        let title = movie(
            TitleStatus::Processing,
            vec![request(12, ME, TitleStatus::Processing)],
        );
        let expected = Actions {
            cancel: Some(12),
            delete: Some(5),
            ..Actions::default()
        };
        assert_eq!(allowed(&title, MANAGER), expected);
        assert_eq!(allowed(&title, 2), expected);
    }

    #[test]
    fn a_manager_gets_nothing_on_the_request_of_someone_else() {
        for status in [TitleStatus::Pending, TitleStatus::Processing] {
            let title = movie(status, vec![request(12, 8, status)]);
            assert_eq!(allowed(&title, MANAGER), Actions::default());
        }
    }

    #[test]
    fn an_available_title_opens_and_its_manager_can_delete_it() {
        let title = movie(
            TitleStatus::Available,
            vec![request(12, ME, TitleStatus::Processing)],
        );
        let open = Actions {
            open_library: true,
            ..Actions::default()
        };
        assert_eq!(allowed(&title, REGULAR), open);
        let expected = Actions {
            delete: Some(5),
            ..open
        };
        assert_eq!(allowed(&title, MANAGER), expected);
    }

    #[test]
    fn a_partial_show_opens_and_offers_the_other_seasons() {
        let seasons = vec![
            season(1, TitleStatus::Available),
            season(2, TitleStatus::None),
        ];
        let expected = Actions {
            request: RequestOffer::PickSeasons,
            open_library: true,
            ..Actions::default()
        };
        assert_eq!(
            allowed(&show(TitleStatus::Partial, seasons), REGULAR),
            expected
        );
    }

    #[test]
    fn a_show_without_a_free_season_cannot_be_requested() {
        let seasons = vec![
            season(1, TitleStatus::Available),
            season(2, TitleStatus::Pending),
        ];
        assert_eq!(
            allowed(&show(TitleStatus::Partial, seasons), REGULAR).request,
            RequestOffer::Hidden
        );
    }

    #[test]
    fn a_server_without_partial_requests_takes_whole_shows() {
        let title = show(
            TitleStatus::None,
            vec![season(1, TitleStatus::None), season(2, TitleStatus::None)],
        );
        let whole = SeerrServer {
            partial_requests: false,
            ..server()
        };
        let offer = |left: Option<u32>| {
            let quota = Quota {
                movies: None,
                shows: left.map(|left| QuotaLeft {
                    left,
                    limit: 5,
                    days: 7,
                }),
            };
            actions(&title, &account(REGULAR), &whole, &quota).request
        };
        assert_eq!(offer(None), RequestOffer::AllSeasons);
        assert_eq!(offer(Some(2)), RequestOffer::AllSeasons);
        assert_eq!(offer(Some(1)), RequestOffer::QuotaReached);
    }

    #[test]
    fn a_declined_movie_can_be_requested_again_but_a_failed_one_cannot() {
        let declined = movie(
            TitleStatus::Declined,
            vec![request(12, ME, TitleStatus::Declined)],
        );
        assert_eq!(allowed(&declined, REGULAR).request, RequestOffer::Movie);
        let failed = movie(
            TitleStatus::Failed,
            vec![request(12, ME, TitleStatus::Failed)],
        );
        assert_eq!(allowed(&failed, REGULAR), Actions::default());
        assert_eq!(allowed(&failed, MANAGER).cancel, Some(12));
    }

    #[test]
    fn a_blocklisted_or_unknown_title_offers_nothing() {
        for status in [TitleStatus::Blocklisted, TitleStatus::Unknown] {
            assert_eq!(allowed(&movie(status, vec![]), 2), Actions::default());
        }
    }

    #[test]
    fn a_spent_quota_is_told() {
        let quota = Quota {
            movies: Some(QuotaLeft {
                left: 0,
                limit: 5,
                days: 7,
            }),
            shows: None,
        };
        let title = movie(TitleStatus::None, vec![]);
        assert_eq!(
            actions(&title, &account(REGULAR), &server(), &quota).request,
            RequestOffer::QuotaReached
        );
    }

    #[test]
    fn nothing_to_delete_without_a_service() {
        let mut title = movie(
            TitleStatus::Processing,
            vec![request(12, ME, TitleStatus::Processing)],
        );
        if let Some(media) = &mut title.media {
            media.in_service = false;
        }
        assert_eq!(allowed(&title, MANAGER).delete, None);
    }

    #[test]
    fn specials_need_the_server_setting() {
        let title = show(TitleStatus::None, vec![season(0, TitleStatus::None)]);
        assert_eq!(allowed(&title, REGULAR).request, RequestOffer::Hidden);
        let specials = SeerrServer {
            specials: true,
            ..server()
        };
        assert_eq!(
            actions(&title, &account(REGULAR), &specials, &Quota::default()).request,
            RequestOffer::PickSeasons
        );
    }

    #[test]
    fn the_status_comes_from_the_media_then_from_its_newest_request() {
        let status = |media: u32, requests: serde_json::Value| {
            let media: Media =
                serde_json::from_value(json!({ "id": 1, "status": media, "requests": requests }))
                    .unwrap();
            title_status(Some(&media))
        };
        assert_eq!(title_status(None), TitleStatus::None);
        assert_eq!(status(1, json!([])), TitleStatus::None);
        assert_eq!(status(2, json!(null)), TitleStatus::Pending);
        assert_eq!(status(3, json!([])), TitleStatus::Processing);
        assert_eq!(status(4, json!([])), TitleStatus::Partial);
        assert_eq!(status(5, json!([])), TitleStatus::Available);
        assert_eq!(status(6, json!([])), TitleStatus::Blocklisted);
        assert_eq!(status(7, json!([])), TitleStatus::Deleted);
        assert_eq!(status(9, json!([])), TitleStatus::Unknown);
        let declined = json!([{ "id": 1, "status": 2 }, { "id": 2, "status": 3 }]);
        assert_eq!(status(3, declined), TitleStatus::Processing);
        assert_eq!(
            status(1, json!([{ "id": 2, "status": 3 }])),
            TitleStatus::Declined
        );
        assert_eq!(
            status(1, json!([{ "id": 2, "status": 4 }])),
            TitleStatus::Failed
        );
        assert_eq!(
            status(1, json!([{ "id": 2, "status": 4, "is4k": true }])),
            TitleStatus::None
        );
    }
}
