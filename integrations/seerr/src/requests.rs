//! Requesting, cancelling and deleting.

use crate::client::Answer;
use crate::models::{KindQuota, Quotas};
use crate::{Account, Quota, QuotaLeft, Result, SeerrClient, SeerrError};
use serde_json::{Value, json};

/// Seasons a request asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seasons {
    /// Every season.
    All,
    /// These ones.
    Only(Vec<u32>),
}

impl SeerrClient {
    /// Requests the movie `tmdb`.
    pub async fn request_movie(&self, tmdb: u64) -> Result<()> {
        self.request(json!({ "mediaType": "movie", "mediaId": tmdb, "is4k": false }))
            .await
    }

    /// Requests `seasons` of the show `tmdb`.
    pub async fn request_show(&self, tmdb: u64, seasons: Seasons) -> Result<()> {
        let seasons = match seasons {
            Seasons::All => json!("all"),
            Seasons::Only(numbers) => json!(numbers),
        };
        self.request(json!({
            "mediaType": "tv", "mediaId": tmdb, "is4k": false, "seasons": seasons
        }))
        .await
    }

    // Seerr 3.3.0 misses duplicates unless `is4k` is sent.
    async fn request(&self, body: Value) -> Result<()> {
        let answer = self.post("request", &body).await?;
        match answer.status {
            202 => Err(SeerrError::NothingToRequest),
            200..300 => Ok(()),
            409 => Err(SeerrError::AlreadyRequested),
            401 | 403 => {
                let reason = if answer.mentions("quota") {
                    SeerrError::QuotaReached
                } else if answer.mentions("blocklisted") {
                    SeerrError::Blocklisted
                } else {
                    SeerrError::NotAllowed
                };
                Err(self.refused(reason).await)
            }
            status => Err(SeerrError::Server(status)),
        }
    }

    /// Cancels the request `id`. A request already gone counts as cancelled.
    pub async fn cancel_request(&self, id: u64) -> Result<()> {
        let route = format!("request/{id}");
        let answer = self.delete(&route, &[], self.delete_timeout()).await?;
        match answer.status {
            404 => Ok(()),
            _ => self.deleted(answer).await,
        }
    }

    /// Deletes the media `id` and its files from Radarr or Sonarr, for every user.
    ///
    /// [`SeerrError::Unconfirmed`] means that the server never said whether it did. "Not found" is
    /// a failure too: Seerr 3.3.0 answers it whatever went wrong.
    pub async fn delete_media(&self, id: u64) -> Result<()> {
        self.prime().await?;
        let route = format!("media/{id}/file");
        let query = [("is4k", "false".to_owned())];
        let answer = self.delete(&route, &query, self.delete_timeout()).await;
        match answer {
            Ok(answer) => self.deleted(answer).await,
            Err(SeerrError::Unreachable) => Err(SeerrError::Unconfirmed),
            Err(error) => Err(error),
        }
    }

    /// What is left of the quotas of `account`.
    pub async fn quota(&self, account: &Account) -> Result<Quota> {
        let quotas: Quotas = self.get(&format!("user/{}/quota", account.id), &[]).await?;
        let left = |quota: KindQuota| {
            (quota.limit > 0).then(|| QuotaLeft {
                left: quota.limit.saturating_sub(quota.used),
                limit: quota.limit,
                days: quota.days,
            })
        };
        Ok(Quota {
            movies: left(quotas.movie),
            shows: left(quotas.tv),
        })
    }

    async fn deleted(&self, answer: Answer) -> Result<()> {
        match answer.status {
            200..300 => Ok(()),
            401 | 403 => Err(self.refused(SeerrError::NotAllowed).await),
            status => Err(SeerrError::Server(status)),
        }
    }
}
