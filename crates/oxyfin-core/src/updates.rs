//! Opt-in check for new Oxyfin releases: consent, timing and decisions.

use oxyfin_api::{Release, ReleaseFeed, ServerVersion};
use serde::{Deserialize, Serialize};

use crate::Result;

/// What the user chose about checking for new releases.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateCheck {
    /// The user was not asked yet.
    #[default]
    NotAsked,
    /// Checking is allowed.
    On,
    /// Checking is refused.
    Off,
}

/// Minimum delay between two successful checks.
pub const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;

/// Whether a check should run now: only when allowed, and never checked, a day
/// elapsed, or the clock went back.
pub fn check_due(choice: UpdateCheck, last: Option<u64>, now: u64) -> bool {
    choice == UpdateCheck::On
        && last.is_none_or(|last| now < last || now >= last.saturating_add(CHECK_INTERVAL_SECS))
}

/// Whether `candidate` is a strictly newer plain version than `running`. Anything
/// that does not parse, such as a suffixed tag, is not newer.
pub fn is_newer(candidate: &str, running: &str) -> bool {
    let three_parts = |version: &str| version.split('.').count() == 3;
    if !three_parts(candidate) || !three_parts(running) {
        return false;
    }
    match (
        candidate.parse::<ServerVersion>(),
        running.parse::<ServerVersion>(),
    ) {
        (Ok(candidate), Ok(running)) => candidate > running,
        _ => false,
    }
}

/// Whether `release` is newer than `running` and was not dismissed by the user.
pub fn worth_announcing(release: &Release, running: &str, dismissed: Option<&str>) -> bool {
    is_newer(&release.version, running) && dismissed != Some(release.version.as_str())
}

/// Whether `running` is a `0.x` version, which is offered pre-releases too.
fn offered_prereleases(running: &str) -> bool {
    running
        .parse::<ServerVersion>()
        .is_ok_and(|version| version.major == 0)
}

/// Fetches the newest release and returns it only when newer than `running`. From
/// `1.0` on, pre-releases are skipped.
pub async fn newer_release(feed: &ReleaseFeed, running: &str) -> Result<Option<Release>> {
    Ok(feed
        .newest(offered_prereleases(running))
        .await?
        .filter(|release| is_newer(&release.version, running)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn release(version: &str) -> Release {
        Release {
            version: version.to_owned(),
            url: format!("https://example.test/{version}"),
        }
    }

    async fn feed(mock: &MockServer) -> ReleaseFeed {
        let base = url::Url::parse(&format!("{}/", mock.uri())).unwrap();
        ReleaseFeed::new(base, "0.2.2").unwrap()
    }

    async fn serve(mock: &MockServer, response: ResponseTemplate) {
        Mock::given(method("GET"))
            .and(path("/repos/0xsharkboy/Oxyfin/releases"))
            .respond_with(response)
            .mount(mock)
            .await;
    }

    #[test]
    fn check_due_only_when_on() {
        for choice in [UpdateCheck::NotAsked, UpdateCheck::Off] {
            assert!(!check_due(choice, None, 1_000_000));
            assert!(!check_due(choice, Some(0), 10_000_000));
        }
        assert!(check_due(UpdateCheck::On, None, 0));
    }

    #[test]
    fn check_due_after_a_day() {
        let last = Some(1000);
        assert!(!check_due(UpdateCheck::On, last, 1000 + 86_399));
        assert!(check_due(UpdateCheck::On, last, 1000 + 86_400));
    }

    #[test]
    fn check_due_when_the_clock_went_back() {
        assert!(check_due(UpdateCheck::On, Some(5000), 10));
    }

    #[test]
    fn is_newer_rejects_odd_and_older_tags() {
        assert!(is_newer("0.2.3", "0.2.2"));
        assert!(!is_newer("0.2.2", "0.2.2"));
        assert!(!is_newer("0.2.1", "0.2.2"));
        assert!(!is_newer("0.3.0-rc1", "0.2.2"));
        assert!(!is_newer("0.3.0.1", "0.2.2"));
        assert!(!is_newer("0.3.0.rc1", "0.2.2"));
        assert!(!is_newer("nightly", "0.2.2"));
        assert!(!is_newer("0.2.3", "dev"));
    }

    #[test]
    fn dismissed_version_is_not_announced() {
        let newer = release("0.2.3");
        assert!(worth_announcing(&newer, "0.2.2", None));
        assert!(worth_announcing(&newer, "0.2.2", Some("0.2.2")));
        assert!(!worth_announcing(&newer, "0.2.2", Some("0.2.3")));
        assert!(!worth_announcing(&release("0.2.2"), "0.2.2", None));
    }

    fn body(tag: &str) -> serde_json::Value {
        serde_json::json!([{
            "tag_name": tag,
            "html_url": format!("https://example.test/{tag}"),
            "draft": false,
        }])
    }

    #[tokio::test]
    async fn newer_release_returns_only_newer() {
        let mock = MockServer::start().await;
        serve(
            &mock,
            ResponseTemplate::new(200).set_body_json(body("v0.2.2")),
        )
        .await;
        assert_eq!(
            newer_release(&feed(&mock).await, "0.2.2").await.unwrap(),
            None
        );

        let mock = MockServer::start().await;
        serve(
            &mock,
            ResponseTemplate::new(200).set_body_json(body("v0.2.3")),
        )
        .await;
        assert_eq!(
            newer_release(&feed(&mock).await, "0.2.2").await.unwrap(),
            Some(Release {
                version: "0.2.3".to_owned(),
                url: "https://example.test/v0.2.3".to_owned(),
            })
        );
    }

    #[tokio::test]
    async fn stable_versions_skip_prereleases() {
        let mock = MockServer::start().await;
        let releases = serde_json::json!([
            {"tag_name": "v1.1.0", "html_url": "https://example.test/v1.1.0", "draft": false, "prerelease": true},
            {"tag_name": "v1.0.1", "html_url": "https://example.test/v1.0.1", "draft": false, "prerelease": false},
        ]);
        serve(&mock, ResponseTemplate::new(200).set_body_json(releases)).await;
        let feed = feed(&mock).await;
        assert_eq!(
            newer_release(&feed, "1.0.0").await.unwrap(),
            Some(Release {
                version: "1.0.1".to_owned(),
                url: "https://example.test/v1.0.1".to_owned(),
            })
        );
        assert_eq!(
            newer_release(&feed, "0.2.3").await.unwrap(),
            Some(Release {
                version: "1.1.0".to_owned(),
                url: "https://example.test/v1.1.0".to_owned(),
            })
        );
    }

    #[tokio::test]
    async fn failed_check_is_not_recorded() {
        let mock = MockServer::start().await;
        serve(&mock, ResponseTemplate::new(403)).await;
        assert!(newer_release(&feed(&mock).await, "0.2.2").await.is_err());
    }
}
