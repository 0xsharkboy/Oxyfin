//! Integration tests for the session manager.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{FailingStore, fixture, manager, memory_vault};
use oxyfin_core::{
    AccentColor, BufferSize, CoreError, MemoryStore, Paths, PlaybackPrefs, QUALITIES, Quality,
    SecretStore, SessionManager, SignedIn, SubtitleBackground, SubtitleSize, SubtitleStyle,
    ThemeChoice, TokenStorage, TokenVault, UpdateCheck, account_key,
};
use serde_json::json;
use tempfile::TempDir;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn mount_public_info(mock: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/System/Info/Public"))
        .respond_with(ResponseTemplate::new(200).set_body_json(fixture("system_info_public")))
        .mount(mock)
        .await;
}

async fn mount_sign_in(mock: &MockServer) {
    Mock::given(method("POST"))
        .and(path("/Users/AuthenticateByName"))
        .respond_with(ResponseTemplate::new(200).set_body_json(fixture("authenticate_by_name")))
        .mount(mock)
        .await;
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(fixture("users_me")))
        .mount(mock)
        .await;
}

fn assert_token_gone(primary: &MemoryStore, fallback: &MemoryStore, signed: &SignedIn) {
    let account = account_key(&signed.server_url, signed.session.user_id().as_str());
    assert_eq!(primary.get(&account), Ok(None));
    assert_eq!(fallback.get(&account), Ok(None));
}

#[tokio::test]
async fn connect_reports_name_and_version() {
    let mock = MockServer::start().await;
    mount_public_info(&mock).await;
    let dir = TempDir::new().unwrap();
    let handle = manager(&mock, &dir, memory_vault())
        .connect(&mock.uri())
        .await
        .unwrap();
    assert_eq!(handle.name.as_deref(), Some("49667124a8b5"));
    assert_eq!(handle.version, "12.4.0");
}

#[tokio::test]
async fn connect_rejects_old_server() {
    let mock = MockServer::start().await;
    let mut body = fixture("system_info_public");
    body["Version"] = json!("10.9.0");
    Mock::given(method("GET"))
        .and(path("/System/Info/Public"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(&mock)
        .await;
    let dir = TempDir::new().unwrap();
    let error = manager(&mock, &dir, memory_vault())
        .connect(&mock.uri())
        .await
        .unwrap_err();
    assert_eq!(
        error,
        CoreError::UnsupportedServer {
            found: "10.9.0".into(),
            minimum: "10.10.0".into()
        }
    );
}

#[tokio::test]
async fn sign_in_persists_and_restores() {
    let mock = MockServer::start().await;
    mount_public_info(&mock).await;
    mount_sign_in(&mock).await;
    let dir = TempDir::new().unwrap();
    let primary = Arc::new(MemoryStore::default());
    let fallback = Arc::new(MemoryStore::default());
    let vault = || TokenVault::new(primary.clone(), fallback.clone());

    let first = manager(&mock, &dir, vault());
    let handle = first.connect(&mock.uri()).await.unwrap();
    let signed = first.sign_in(&handle, "oxyfin", "pw").await.unwrap();
    assert_eq!(signed.user_name, "oxyfin");
    assert_eq!(signed.token_storage, TokenStorage::Keyring);
    assert!(!signed.show_file_token_warning);
    assert!(!format!("{signed:?}").contains(signed.session.token()));

    mock.reset().await;
    let second = manager(&mock, &dir, vault());
    let restored = second.restore().await.unwrap().unwrap();
    assert_eq!(restored.session.token(), signed.session.token());
    assert_eq!(restored.session.user_id(), signed.session.user_id());
    assert_eq!(restored.user_name, "oxyfin");
    assert_eq!(restored.server_url, signed.server_url);
    assert!(mock.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn sign_in_remembers_the_server_name() {
    let mock = MockServer::start().await;
    mount_public_info(&mock).await;
    mount_sign_in(&mock).await;
    let dir = TempDir::new().unwrap();
    let manager = manager(&mock, &dir, memory_vault());
    let handle = manager.connect(&mock.uri()).await.unwrap();
    let signed = manager.sign_in(&handle, "oxyfin", "pw").await.unwrap();
    assert_eq!(signed.server_name.as_deref(), Some("49667124a8b5"));
    let restored = manager.restore().await.unwrap().unwrap();
    assert_eq!(restored.server_name.as_deref(), Some("49667124a8b5"));
}

#[tokio::test]
async fn wrong_password_is_invalid_credentials() {
    let mock = MockServer::start().await;
    mount_public_info(&mock).await;
    Mock::given(method("POST"))
        .and(path("/Users/AuthenticateByName"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&mock)
        .await;
    let dir = TempDir::new().unwrap();
    let manager = manager(&mock, &dir, memory_vault());
    let handle = manager.connect(&mock.uri()).await.unwrap();
    let error = manager.sign_in(&handle, "oxyfin", "bad").await.unwrap_err();
    assert_eq!(error, CoreError::InvalidCredentials);
}

#[tokio::test]
async fn validate_401_expires_the_session() {
    let mock = MockServer::start().await;
    mount_public_info(&mock).await;
    mount_sign_in(&mock).await;
    let dir = TempDir::new().unwrap();
    let primary = Arc::new(MemoryStore::default());
    let fallback = Arc::new(MemoryStore::default());
    let manager = manager(
        &mock,
        &dir,
        TokenVault::new(primary.clone(), fallback.clone()),
    );
    let handle = manager.connect(&mock.uri()).await.unwrap();
    let signed = manager.sign_in(&handle, "oxyfin", "pw").await.unwrap();

    mock.reset().await;
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&mock)
        .await;
    let error = manager.validate(&signed.session).await.unwrap_err();
    assert_eq!(error, CoreError::SessionExpired);
    assert!(manager.restore().await.unwrap().is_none());
    assert_eq!(manager.last_server_url(), Some(signed.server_url.clone()));
    assert_token_gone(&primary, &fallback, &signed);
}

#[tokio::test]
async fn sign_out_clears_even_if_logout_fails() {
    let mock = MockServer::start().await;
    mount_public_info(&mock).await;
    mount_sign_in(&mock).await;
    Mock::given(method("POST"))
        .and(path("/Sessions/Logout"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&mock)
        .await;
    let dir = TempDir::new().unwrap();
    let primary = Arc::new(MemoryStore::default());
    let fallback = Arc::new(MemoryStore::default());
    let manager = manager(
        &mock,
        &dir,
        TokenVault::new(primary.clone(), fallback.clone()),
    );
    let handle = manager.connect(&mock.uri()).await.unwrap();
    let signed = manager.sign_in(&handle, "oxyfin", "pw").await.unwrap();
    manager.sign_out(&signed.session).await.unwrap();
    assert!(manager.restore().await.unwrap().is_none());
    assert_token_gone(&primary, &fallback, &signed);
}

#[tokio::test]
async fn sign_out_forgets_before_a_hanging_logout() {
    let mock = MockServer::start().await;
    mount_public_info(&mock).await;
    mount_sign_in(&mock).await;
    Mock::given(method("POST"))
        .and(path("/Sessions/Logout"))
        .respond_with(ResponseTemplate::new(500).set_delay(Duration::from_secs(30)))
        .mount(&mock)
        .await;
    let dir = TempDir::new().unwrap();
    let primary = Arc::new(MemoryStore::default());
    let fallback = Arc::new(MemoryStore::default());
    let manager = manager(
        &mock,
        &dir,
        TokenVault::new(primary.clone(), fallback.clone()),
    );
    let handle = manager.connect(&mock.uri()).await.unwrap();
    let signed = manager.sign_in(&handle, "oxyfin", "pw").await.unwrap();
    let pending =
        tokio::time::timeout(Duration::from_secs(1), manager.sign_out(&signed.session)).await;
    assert!(pending.is_err(), "the logout should still be pending");
    assert!(manager.restore().await.unwrap().is_none());
    assert_token_gone(&primary, &fallback, &signed);
}

async fn sign_in_as(
    mock: &MockServer,
    manager: &SessionManager,
    user_id: &str,
    token: &str,
) -> SignedIn {
    let mut body = fixture("authenticate_by_name");
    body["User"]["Id"] = json!(user_id);
    body["AccessToken"] = json!(token);
    mock.reset().await;
    mount_public_info(mock).await;
    Mock::given(method("POST"))
        .and(path("/Users/AuthenticateByName"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(mock)
        .await;
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(fixture("users_me")))
        .mount(mock)
        .await;
    Mock::given(method("POST"))
        .and(path("/Sessions/Logout"))
        .respond_with(ResponseTemplate::new(204))
        .mount(mock)
        .await;
    let handle = manager
        .connect(&mock.uri())
        .await
        .unwrap_or_else(|err| panic!("cannot connect: {err}"));
    manager
        .sign_in(&handle, "oxyfin", "pw")
        .await
        .unwrap_or_else(|err| panic!("cannot sign in as {user_id}: {err}"))
}

#[tokio::test]
async fn late_sign_out_keeps_a_newer_session() {
    let mock = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let primary = Arc::new(MemoryStore::default());
    let fallback = Arc::new(MemoryStore::default());
    let manager = manager(&mock, &dir, TokenVault::new(primary.clone(), fallback));
    let first = sign_in_as(&mock, &manager, ACCOUNT_A, "token-a").await;

    for (user_id, token) in [(ACCOUNT_B, "token-b"), (ACCOUNT_A, "token-c")] {
        let newer = sign_in_as(&mock, &manager, user_id, token).await;
        manager.sign_out(&first.session).await.unwrap();
        let restored = manager.restore().await.unwrap().unwrap();
        assert_eq!(restored.session.user_id(), newer.session.user_id());
        assert_eq!(restored.session.token(), token);
        let account = account_key(&newer.server_url, user_id);
        assert_eq!(primary.get(&account).unwrap().as_deref(), Some(token));
    }
}

#[tokio::test]
async fn late_expire_keeps_a_newer_sign_in() {
    let mock = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let primary = Arc::new(MemoryStore::default());
    let fallback = Arc::new(MemoryStore::default());
    let manager = manager(&mock, &dir, TokenVault::new(primary.clone(), fallback));
    let first = sign_in_as(&mock, &manager, ACCOUNT_A, "token-a").await;
    let newer = sign_in_as(&mock, &manager, ACCOUNT_A, "token-b").await;

    manager.expire(&first.session).await.unwrap();

    let restored = manager.restore().await.unwrap().unwrap();
    assert_eq!(restored.session.token(), "token-b");
    let account = account_key(&newer.server_url, ACCOUNT_A);
    assert_eq!(primary.get(&account).unwrap().as_deref(), Some("token-b"));
}

#[tokio::test]
async fn expire_forgets_its_own_session() {
    let mock = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let primary = Arc::new(MemoryStore::default());
    let fallback = Arc::new(MemoryStore::default());
    let manager = manager(
        &mock,
        &dir,
        TokenVault::new(primary.clone(), fallback.clone()),
    );
    let signed = sign_in_as(&mock, &manager, ACCOUNT_A, "token-a").await;

    manager.expire(&signed.session).await.unwrap();

    assert!(manager.restore().await.unwrap().is_none());
    assert_eq!(manager.last_server_url(), Some(signed.server_url.clone()));
    assert_token_gone(&primary, &fallback, &signed);
}

const ACCOUNT_A: &str = "0123456789abcdef0123456789abcdef";
const ACCOUNT_B: &str = "ffffffffffffffffffffffffffffffff";

#[tokio::test]
async fn a_locked_keyring_fails_the_restore_and_keeps_the_session() {
    let mock = MockServer::start().await;
    mount_public_info(&mock).await;
    mount_sign_in(&mock).await;
    let dir = TempDir::new().unwrap();
    let keyring = Arc::new(MemoryStore::default());
    let file = Arc::new(MemoryStore::default());
    let first = manager(&mock, &dir, TokenVault::new(keyring.clone(), file.clone()));
    let handle = first.connect(&mock.uri()).await.unwrap();
    first.sign_in(&handle, "oxyfin", "pw").await.unwrap();

    let locked = manager(
        &mock,
        &dir,
        TokenVault::new(Arc::new(FailingStore), file.clone()),
    );
    assert!(matches!(locked.restore().await, Err(CoreError::Storage(_))));

    let unlocked = manager(&mock, &dir, TokenVault::new(keyring, file));
    assert!(unlocked.restore().await.unwrap().is_some());
}

#[tokio::test]
async fn file_fallback_warns_once() {
    let mock = MockServer::start().await;
    mount_public_info(&mock).await;
    mount_sign_in(&mock).await;
    let dir = TempDir::new().unwrap();
    let fallback = Arc::new(MemoryStore::default());
    let vault = || TokenVault::new(Arc::new(FailingStore), fallback.clone());

    let first = manager(&mock, &dir, vault());
    let handle = first.connect(&mock.uri()).await.unwrap();
    let signed = first.sign_in(&handle, "oxyfin", "pw").await.unwrap();
    assert_eq!(signed.token_storage, TokenStorage::File);
    assert!(signed.show_file_token_warning);

    first.acknowledge_file_token_warning().unwrap();
    let second = SessionManager::new(Paths::under(dir.path()), vault(), "Test Device").unwrap();
    let restored = second.restore().await.unwrap().unwrap();
    assert_eq!(restored.token_storage, TokenStorage::File);
    assert!(!restored.show_file_token_warning);
}

mod quick_connect {
    use std::time::Duration;

    use super::*;
    use wiremock::matchers::query_param;

    async fn mount_enabled(mock: &MockServer, enabled: bool) {
        Mock::given(method("GET"))
            .and(path("/QuickConnect/Enabled"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!(enabled)))
            .mount(mock)
            .await;
    }

    async fn mount_initiate(mock: &MockServer) {
        Mock::given(method("POST"))
            .and(path("/QuickConnect/Initiate"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(fixture("quick_connect_initiate")),
            )
            .mount(mock)
            .await;
    }

    fn state(authenticated: bool) -> serde_json::Value {
        let mut body = fixture("quick_connect_connect");
        body["Authenticated"] = json!(authenticated);
        body
    }

    async fn poll_count(mock: &MockServer) -> usize {
        mock.received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|request| request.url.path() == "/QuickConnect/Connect")
            .count()
    }

    #[tokio::test]
    async fn quick_connect_waits_for_approval() {
        let mock = MockServer::start().await;
        mount_public_info(&mock).await;
        mount_sign_in(&mock).await;
        mount_enabled(&mock, true).await;
        mount_initiate(&mock).await;
        for (body, times) in [(state(false), 2), (state(true), 1)] {
            Mock::given(method("GET"))
                .and(path("/QuickConnect/Connect"))
                .and(query_param(
                    "secret",
                    fixture("quick_connect_connect")["Secret"].as_str().unwrap(),
                ))
                .respond_with(ResponseTemplate::new(200).set_body_json(body))
                .up_to_n_times(times)
                .expect(times)
                .mount(&mock)
                .await;
        }
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateWithQuickConnect"))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture("authenticate_by_name")))
            .mount(&mock)
            .await;
        let dir = TempDir::new().unwrap();
        let manager = manager(&mock, &dir, memory_vault());
        let handle = manager.connect(&mock.uri()).await.unwrap();
        let flow = manager.start_quick_connect(&handle).await.unwrap();
        assert_eq!(flow.code, "668908");
        let signed = manager.finish_quick_connect(&handle, flow).await.unwrap();
        assert_eq!(signed.server_name.as_deref(), Some("49667124a8b5"));
        assert_eq!(signed.user_name, "oxyfin");
        assert_eq!(poll_count(&mock).await, 3);
        assert!(manager.restore().await.unwrap().is_some());
    }

    #[tokio::test]
    async fn quick_connect_disabled() {
        let mock = MockServer::start().await;
        mount_public_info(&mock).await;
        mount_enabled(&mock, false).await;
        let dir = TempDir::new().unwrap();
        let manager = manager(&mock, &dir, memory_vault());
        let handle = manager.connect(&mock.uri()).await.unwrap();
        let error = manager.start_quick_connect(&handle).await.unwrap_err();
        assert_eq!(error, CoreError::QuickConnectDisabled);
    }

    #[tokio::test]
    async fn quick_connect_initiate_401_is_disabled() {
        let mock = MockServer::start().await;
        mount_public_info(&mock).await;
        mount_enabled(&mock, true).await;
        Mock::given(method("POST"))
            .and(path("/QuickConnect/Initiate"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&mock)
            .await;
        let dir = TempDir::new().unwrap();
        let manager = manager(&mock, &dir, memory_vault());
        let handle = manager.connect(&mock.uri()).await.unwrap();
        let error = manager.start_quick_connect(&handle).await.unwrap_err();
        assert_eq!(error, CoreError::QuickConnectDisabled);
    }

    #[tokio::test]
    async fn quick_connect_expired() {
        for status in [401, 404] {
            let mock = MockServer::start().await;
            mount_public_info(&mock).await;
            mount_enabled(&mock, true).await;
            mount_initiate(&mock).await;
            Mock::given(method("GET"))
                .and(path("/QuickConnect/Connect"))
                .respond_with(ResponseTemplate::new(status))
                .mount(&mock)
                .await;
            let dir = TempDir::new().unwrap();
            let manager = manager(&mock, &dir, memory_vault());
            let handle = manager.connect(&mock.uri()).await.unwrap();
            let flow = manager.start_quick_connect(&handle).await.unwrap();
            let error = manager
                .finish_quick_connect(&handle, flow)
                .await
                .unwrap_err();
            assert_eq!(error, CoreError::QuickConnectExpired, "status {status}");
        }
    }

    #[tokio::test]
    async fn dropping_the_flow_stops_polling() {
        let mock = MockServer::start().await;
        mount_public_info(&mock).await;
        mount_enabled(&mock, true).await;
        mount_initiate(&mock).await;
        Mock::given(method("GET"))
            .and(path("/QuickConnect/Connect"))
            .respond_with(ResponseTemplate::new(200).set_body_json(state(false)))
            .mount(&mock)
            .await;
        let dir = TempDir::new().unwrap();
        let manager = manager(&mock, &dir, memory_vault())
            .with_quick_connect_interval(Duration::from_secs(1));
        let handle = manager.connect(&mock.uri()).await.unwrap();
        let flow = manager.start_quick_connect(&handle).await.unwrap();
        let first_poll_seen = async {
            while poll_count(&mock).await < 1 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        tokio::select! {
            _ = manager.finish_quick_connect(&handle, flow) => panic!("the flow ended"),
            seen = tokio::time::timeout(Duration::from_secs(10), first_poll_seen) => {
                assert!(seen.is_ok(), "no poll reached the server");
            }
        }
        tokio::time::sleep(Duration::from_millis(3500)).await;
        assert_eq!(poll_count(&mock).await, 1);
    }
}

#[cfg(unix)]
#[tokio::test]
async fn failed_config_save_keeps_the_previous_token() {
    use std::os::unix::fs::PermissionsExt;

    let mock = MockServer::start().await;
    mount_public_info(&mock).await;
    mount_sign_in(&mock).await;
    let dir = TempDir::new().unwrap();
    let primary = Arc::new(MemoryStore::default());
    let fallback = Arc::new(MemoryStore::default());
    let manager = manager(&mock, &dir, TokenVault::new(primary.clone(), fallback));
    let handle = manager.connect(&mock.uri()).await.unwrap();
    let first = manager.sign_in(&handle, "oxyfin", "pw").await.unwrap();
    let old_account = account_key(&first.server_url, first.session.user_id().as_str());

    let mut other = fixture("authenticate_by_name");
    other["User"]["Id"] = json!("ffffffffffffffffffffffffffffffff");
    mock.reset().await;
    Mock::given(method("POST"))
        .and(path("/Users/AuthenticateByName"))
        .respond_with(ResponseTemplate::new(200).set_body_json(other))
        .mount(&mock)
        .await;
    Mock::given(method("GET"))
        .and(path("/Users/Me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(fixture("users_me")))
        .mount(&mock)
        .await;
    let config_dir = Paths::under(dir.path()).config_dir;
    std::fs::set_permissions(&config_dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    let result = manager.sign_in(&handle, "other", "pw").await;
    std::fs::set_permissions(&config_dir, std::fs::Permissions::from_mode(0o700)).unwrap();

    assert!(matches!(result, Err(CoreError::Storage(_))));
    let restored = manager.restore().await.unwrap().unwrap();
    assert_eq!(restored.session.user_id(), first.session.user_id());
    assert!(primary.get(&old_account).unwrap().is_some());
}

#[tokio::test]
async fn subtitle_style_is_saved_across_launches() {
    let mock = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let first = manager(&mock, &dir, memory_vault());
    assert_eq!(first.subtitle_style(), SubtitleStyle::default());
    let style = SubtitleStyle {
        size: SubtitleSize::Large,
        background: SubtitleBackground::Box,
        ..SubtitleStyle::default()
    };
    first.set_subtitle_style(style).unwrap();
    assert_eq!(first.subtitle_style(), style);

    let next = manager(&mock, &dir, memory_vault());
    assert_eq!(next.subtitle_style(), style);
}

#[tokio::test]
async fn quality_is_saved_across_launches() {
    let mock = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let first = manager(&mock, &dir, memory_vault());
    assert_eq!(first.quality(), Quality::Original);
    first.set_quality(QUALITIES[3]).unwrap();
    assert_eq!(first.quality(), QUALITIES[3]);

    let next = manager(&mock, &dir, memory_vault());
    assert_eq!(next.quality(), QUALITIES[3]);
}

#[tokio::test]
async fn start_fullscreen_is_saved_across_launches() {
    let mock = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let first = manager(&mock, &dir, memory_vault());
    assert!(!first.start_fullscreen());
    first.set_start_fullscreen(true).unwrap();
    assert!(first.start_fullscreen());

    let next = manager(&mock, &dir, memory_vault());
    assert!(next.start_fullscreen());
}

#[tokio::test]
async fn theme_is_saved_across_launches() {
    let mock = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let first = manager(&mock, &dir, memory_vault());
    assert_eq!(first.theme(), ThemeChoice::Dark);
    first.set_theme(ThemeChoice::Light).unwrap();
    assert_eq!(first.theme(), ThemeChoice::Light);

    let next = manager(&mock, &dir, memory_vault());
    assert_eq!(next.theme(), ThemeChoice::Light);
}

#[tokio::test]
async fn accent_is_saved_across_launches() {
    let mock = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let first = manager(&mock, &dir, memory_vault());
    assert_eq!(first.accent(), AccentColor::Cyan);
    first.set_accent(AccentColor::Peach).unwrap();
    assert_eq!(first.accent(), AccentColor::Peach);

    let next = manager(&mock, &dir, memory_vault());
    assert_eq!(next.accent(), AccentColor::Peach);
}

#[tokio::test]
async fn update_check_state_is_saved_across_launches() {
    let mock = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let first = manager(&mock, &dir, memory_vault());
    assert_eq!(first.update_check(), UpdateCheck::NotAsked);
    assert_eq!(first.last_update_check(), None);
    assert_eq!(first.dismissed_update(), None);
    first.set_update_check(UpdateCheck::On).unwrap();
    first.set_last_update_check(1_700_000_000).unwrap();
    first.set_dismissed_update("0.2.3").unwrap();
    assert_eq!(first.update_check(), UpdateCheck::On);

    let next = manager(&mock, &dir, memory_vault());
    assert_eq!(next.update_check(), UpdateCheck::On);
    assert_eq!(next.last_update_check(), Some(1_700_000_000));
    assert_eq!(next.dismissed_update().as_deref(), Some("0.2.3"));
    next.set_update_check(UpdateCheck::Off).unwrap();
    assert_eq!(
        manager(&mock, &dir, memory_vault()).update_check(),
        UpdateCheck::Off
    );
}

#[tokio::test]
async fn the_interface_language_is_saved_across_launches() {
    let mock = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let first = manager(&mock, &dir, memory_vault());
    assert_eq!(first.language(), None);
    first.set_language(Some("fr")).unwrap();
    assert_eq!(first.language().as_deref(), Some("fr"));

    let next = manager(&mock, &dir, memory_vault());
    assert_eq!(next.language().as_deref(), Some("fr"));
    next.set_language(None).unwrap();
    assert_eq!(manager(&mock, &dir, memory_vault()).language(), None);
}

#[tokio::test]
async fn playback_prefs_persist() {
    let mock = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let first = manager(&mock, &dir, memory_vault());
    assert_eq!(first.playback_prefs(), PlaybackPrefs::default());
    let prefs = PlaybackPrefs {
        autoplay_next: false,
        countdown: Duration::from_secs(30),
        skip_intros: true,
        skip_recaps: true,
        remember_tracks: false,
        buffer: BufferSize::Large,
    };
    first.set_playback_prefs(prefs).unwrap();
    assert_eq!(first.playback_prefs(), prefs);

    let next = manager(&mock, &dir, memory_vault());
    assert_eq!(next.playback_prefs(), prefs);
}

#[tokio::test]
async fn unreadable_prefs_fall_back() {
    let mock = MockServer::start().await;
    for (playback, expected) in [
        (r#""fast""#, PlaybackPrefs::default()),
        (r#"{"autoplay_next":"no"}"#, PlaybackPrefs::default()),
        (
            r#"{"countdown":7,"skip_intros":true}"#,
            PlaybackPrefs {
                skip_intros: true,
                ..PlaybackPrefs::default()
            },
        ),
        (r#"{"countdown":0}"#, PlaybackPrefs::default()),
        (
            r#"{"countdown":15}"#,
            PlaybackPrefs {
                countdown: Duration::from_secs(15),
                ..PlaybackPrefs::default()
            },
        ),
    ] {
        let dir = TempDir::new().unwrap();
        let paths = Paths::under(dir.path());
        std::fs::create_dir_all(&paths.config_dir).unwrap();
        std::fs::write(
            paths.config_dir.join("config.json"),
            format!(r#"{{"device_id":"abc","quality":"Original","playback":{playback}}}"#),
        )
        .unwrap();
        let manager = manager(&mock, &dir, memory_vault());
        assert_eq!(manager.playback_prefs(), expected, "with {playback}");
        assert_eq!(manager.quality(), Quality::Original, "with {playback}");
        assert!(!paths.config_dir.join("config.json.bad").exists());
    }
}

async fn discovery_responder(address: String) -> std::net::SocketAddr {
    let socket = tokio::net::UdpSocket::bind("127.0.0.1:0")
        .await
        .unwrap_or_else(|err| panic!("bind: {err}"));
    let local = socket
        .local_addr()
        .unwrap_or_else(|err| panic!("local address: {err}"));
    tokio::spawn(async move {
        let mut buffer = [0u8; 256];
        while let Ok((_, from)) = socket.recv_from(&mut buffer).await {
            let reply = json!({ "Address": address, "Id": "server-1", "Name": "Maison" });
            let _ = socket.send_to(reply.to_string().as_bytes(), from).await;
        }
    });
    local
}

#[tokio::test]
async fn discover_lists_servers_answering_on_the_targets() {
    let mock = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let manager = manager(&mock, &dir, memory_vault());
    let target = discovery_responder(mock.uri()).await;
    manager.set_discovery_targets(vec![target]);

    let servers = manager.discover().await;

    assert_eq!(servers.len(), 1, "{servers:?}");
    assert_eq!(servers[0].name, "Maison");
    assert_eq!(servers[0].address, mock.uri());
}

#[tokio::test]
async fn discover_without_targets_finds_nothing_at_once() {
    let mock = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let manager = manager(&mock, &dir, memory_vault());
    manager.set_discovery_targets(Vec::new());
    let start = std::time::Instant::now();

    assert!(manager.discover().await.is_empty());
    assert!(start.elapsed() < Duration::from_millis(500));
}

fn discovered(address: &str) -> oxyfin_core::DiscoveredServer {
    oxyfin_core::DiscoveredServer {
        id: "server-1".to_owned(),
        name: "Maison".to_owned(),
        address: address.to_owned(),
    }
}

#[tokio::test]
async fn discovered_version_reads_the_public_info_anonymously() {
    let mock = MockServer::start().await;
    mount_public_info(&mock).await;
    let dir = TempDir::new().unwrap();
    let manager = manager(&mock, &dir, memory_vault());

    assert_eq!(
        manager
            .discovered_version(&discovered(&mock.uri()))
            .await
            .as_deref(),
        Some("12.4.0")
    );
    let requests = mock.received_requests().await.unwrap();
    assert!(!requests[0].headers.contains_key("authorization"));
}

#[tokio::test]
async fn discovered_version_is_none_when_the_server_does_not_answer() {
    let mock = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/System/Info/Public"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&mock)
        .await;
    let dir = TempDir::new().unwrap();
    let manager = manager(&mock, &dir, memory_vault());

    assert_eq!(
        manager.discovered_version(&discovered(&mock.uri())).await,
        None
    );
    assert_eq!(
        manager.discovered_version(&discovered("not a url")).await,
        None
    );
}

#[tokio::test]
async fn a_launch_without_a_session_removes_the_saved_pages() {
    let mock = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let paths = Paths::under(dir.path());
    let pages = paths.cache_dir.join("pages.json");
    std::fs::create_dir_all(&paths.cache_dir).unwrap();
    std::fs::write(&pages, b"{}").unwrap();
    let manager = manager(&mock, &dir, memory_vault());
    assert!(manager.restore().await.unwrap().is_none());
    assert!(!pages.exists());
}

const ADDRESS: &str = "https://requests.example.com/";

/// A manager with the connection of an integration saved for [`ACCOUNT_A`].
async fn with_integration(
    mock: &MockServer,
    dir: &TempDir,
    secrets: &Arc<MemoryStore>,
) -> (SessionManager, SignedIn) {
    let vault = TokenVault::new(secrets.clone(), Arc::new(MemoryStore::default()));
    let manager = manager(mock, dir, vault);
    let signed = sign_in_as(mock, &manager, ACCOUNT_A, "token-a").await;
    manager
        .save_integration("requests", &signed.session, ADDRESS, "cookie")
        .await
        .unwrap_or_else(|err| panic!("cannot save the integration: {err}"));
    (manager, signed)
}

fn integration_key(signed: &SignedIn) -> String {
    let account = account_key(&signed.server_url, signed.session.user_id().as_str());
    format!("requests:{account}")
}

#[tokio::test]
async fn an_integration_belongs_to_one_account() {
    let mock = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let secrets = Arc::new(MemoryStore::default());
    let (first, signed) = with_integration(&mock, &dir, &secrets).await;
    drop(first);
    let vault = TokenVault::new(secrets, Arc::new(MemoryStore::default()));
    let manager = manager(&mock, &dir, vault);
    let saved = manager.integration("requests", &signed.session).unwrap();
    assert_eq!(saved.address, ADDRESS);
    let secret = manager.integration_secret("requests", &signed.session);
    assert_eq!(secret.await.unwrap().as_deref(), Some("cookie"));
    let config = std::fs::read_to_string(Paths::under(dir.path()).config_dir.join("config.json"));
    assert!(!config.unwrap().contains("cookie"));

    let other = common::session(&mock).server().restore_session(
        "token-b",
        oxyfin_api::UserId::from(ACCOUNT_B),
        None,
    );
    assert_eq!(manager.integration("requests", &other), None);
    assert_eq!(manager.integration("other", &signed.session), None);
}

#[tokio::test]
async fn forgetting_an_integration_removes_its_secret() {
    let mock = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let secrets = Arc::new(MemoryStore::default());
    let (manager, signed) = with_integration(&mock, &dir, &secrets).await;
    manager.forget_integration("requests").await.unwrap();
    assert_eq!(manager.integration("requests", &signed.session), None);
    assert_eq!(secrets.get(&integration_key(&signed)), Ok(None));
}

#[tokio::test]
async fn signing_out_forgets_the_integrations() {
    let mock = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let secrets = Arc::new(MemoryStore::default());
    let (manager, signed) = with_integration(&mock, &dir, &secrets).await;
    manager.sign_out(&signed.session).await.unwrap();
    assert_eq!(manager.integration("requests", &signed.session), None);
    assert_eq!(secrets.get(&integration_key(&signed)), Ok(None));

    let late = manager.save_integration("requests", &signed.session, ADDRESS, "cookie");
    assert_eq!(late.await, Err(CoreError::SessionExpired));
    assert_eq!(secrets.get(&integration_key(&signed)), Ok(None));
}

#[tokio::test]
async fn an_expired_session_keeps_the_integrations() {
    let mock = MockServer::start().await;
    let dir = TempDir::new().unwrap();
    let secrets = Arc::new(MemoryStore::default());
    let (manager, signed) = with_integration(&mock, &dir, &secrets).await;
    manager.expire(&signed.session).await.unwrap();
    let again = sign_in_as(&mock, &manager, ACCOUNT_A, "token-b").await;
    assert!(manager.integration("requests", &again.session).is_some());
    let secret = manager.integration_secret("requests", &again.session);
    assert_eq!(secret.await.unwrap().as_deref(), Some("cookie"));
}

#[tokio::test]
async fn signing_in_as_someone_else_forgets_the_integrations() {
    for expired in [false, true] {
        let mock = MockServer::start().await;
        let dir = TempDir::new().unwrap();
        let secrets = Arc::new(MemoryStore::default());
        let (manager, signed) = with_integration(&mock, &dir, &secrets).await;
        if expired {
            manager.expire(&signed.session).await.unwrap();
        }
        sign_in_as(&mock, &manager, ACCOUNT_B, "token-b").await;
        assert_eq!(manager.integration("requests", &signed.session), None);
        assert_eq!(secrets.get(&integration_key(&signed)), Ok(None));
    }
}
