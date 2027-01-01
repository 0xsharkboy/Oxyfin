//! Persisted configuration: device id, saved session and preferences. Never
//! holds a token.

use std::collections::BTreeMap;
use std::fs;

use serde::{Deserialize, Serialize};

use crate::files::write_atomically;
use crate::subtitles::lenient;
use crate::{
    AccentColor, CoreError, Paths, PlaybackPrefs, Quality, Result, SubtitleStyle, ThemeChoice,
    UpdateCheck,
};

const FILE_NAME: &str = "config.json";

/// A session remembered between launches. The token lives in the keyring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSession {
    /// Base URL of the server.
    pub server_url: String,
    /// Jellyfin user id.
    pub user_id: String,
    /// Display name of the user.
    pub user_name: String,
    /// Server id, when known.
    #[serde(default)]
    pub server_id: Option<String>,
    /// Display name of the server, when it published one.
    #[serde(default)]
    pub server_name: Option<String>,
}

/// The connection of an integration, remembered between launches. Its secret lives in the keyring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedIntegration {
    /// Address of the server of the integration.
    pub address: String,
    /// [`account_key`](crate::account_key) of the Jellyfin account that connected it.
    pub account: String,
}

/// Application configuration stored in `config_dir/config.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    /// Stable identifier of this installation.
    pub device_id: String,
    /// The remembered session, if any.
    #[serde(default)]
    pub session: Option<SavedSession>,
    /// Last server address typed by the user.
    #[serde(default)]
    pub last_server_url: Option<String>,
    /// Whether the plain-file token fallback warning was already shown.
    #[serde(default)]
    pub file_token_warning_shown: bool,
    /// How subtitles look. Unreadable content falls back to the default
    /// style, so the rest of the file still loads.
    #[serde(default, deserialize_with = "lenient")]
    pub subtitles: SubtitleStyle,
    /// Highest streaming quality the user picked. Unreadable content falls
    /// back to the original quality.
    #[serde(default, deserialize_with = "lenient")]
    pub quality: Quality,
    /// Whether the window opens fullscreen.
    #[serde(default)]
    pub start_fullscreen: bool,
    /// What the user chose for the end of an episode and for skippable
    /// segments. Unreadable content falls back to the defaults.
    #[serde(default, deserialize_with = "lenient")]
    pub playback: PlaybackPrefs,
    /// Whether Discord shows what plays.
    #[serde(default)]
    pub discord: bool,
    /// Whether the Discord activity offers a button to the Oxyfin page.
    #[serde(default = "on")]
    pub discord_link: bool,
    /// Whether the player shows the time left rather than the total duration.
    #[serde(default)]
    pub time_remaining: bool,
    /// Player volume the user last set, in percent; `None` before any change. Unreadable
    /// content counts as no change.
    #[serde(default, deserialize_with = "lenient")]
    pub volume: Option<u8>,
    /// Code of the interface language the user picked, such as `fr`; `None` follows the
    /// system. Unreadable content follows the system.
    #[serde(default, deserialize_with = "lenient")]
    pub language: Option<String>,
    /// Theme of the interface. Unreadable content gives the dark one.
    #[serde(default, deserialize_with = "lenient")]
    pub theme: ThemeChoice,
    /// Accent color of the interface. Unreadable content gives the default color.
    #[serde(default, deserialize_with = "lenient")]
    pub accent: AccentColor,
    /// Whether the user allowed checking for new releases. Unreadable content counts as
    /// not asked yet.
    #[serde(default, deserialize_with = "lenient")]
    pub update_check: UpdateCheck,
    /// Unix seconds of the last successful update check. Unreadable content counts as
    /// never checked.
    #[serde(default, deserialize_with = "lenient")]
    pub last_update_check: Option<u64>,
    /// Version whose announcement the user closed. Unreadable content counts as none.
    #[serde(default, deserialize_with = "lenient")]
    pub dismissed_update: Option<String>,
    /// Connected integrations, by name. Unreadable content counts as none.
    #[serde(default, deserialize_with = "lenient")]
    pub integrations: BTreeMap<String, SavedIntegration>,
}

fn on() -> bool {
    true
}

fn storage<E: std::fmt::Display>(error: E) -> CoreError {
    CoreError::Storage(error.to_string())
}

impl Config {
    fn fresh() -> Self {
        Self {
            device_id: uuid::Uuid::new_v4().to_string(),
            session: None,
            last_server_url: None,
            file_token_warning_shown: false,
            subtitles: SubtitleStyle::default(),
            quality: Quality::Original,
            start_fullscreen: false,
            playback: PlaybackPrefs::default(),
            discord: false,
            discord_link: true,
            time_remaining: false,
            volume: None,
            language: None,
            theme: ThemeChoice::default(),
            accent: AccentColor::default(),
            update_check: UpdateCheck::default(),
            last_update_check: None,
            dismissed_update: None,
            integrations: BTreeMap::new(),
        }
    }

    /// Loads the configuration, creating it with a new device id when absent.
    ///
    /// An unreadable file is moved to `config.json.bad` and replaced.
    pub fn load_or_create(paths: &Paths) -> Result<Self> {
        let file = paths.config_dir.join(FILE_NAME);
        match fs::read(&file) {
            Ok(bytes) => match serde_json::from_slice::<Self>(&bytes) {
                Ok(config) if !config.device_id.is_empty() => return Ok(config),
                _ => {
                    fs::rename(&file, paths.config_dir.join("config.json.bad")).map_err(storage)?
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(storage(error)),
        }
        let config = Self::fresh();
        config.save(paths)?;
        Ok(config)
    }

    /// Writes the configuration atomically.
    pub fn save(&self, paths: &Paths) -> Result<()> {
        let json = serde_json::to_vec_pretty(self).map_err(storage)?;
        write_atomically(&paths.config_dir.join(FILE_NAME), &json).map_err(storage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::under(dir.path());
        (dir, paths)
    }

    fn load(text: &str) -> Config {
        let (_dir, paths) = temp();
        fs::create_dir_all(&paths.config_dir).unwrap();
        fs::write(paths.config_dir.join("config.json"), text).unwrap();
        Config::load_or_create(&paths).unwrap()
    }

    fn defaults() -> Config {
        Config {
            device_id: "abc".into(),
            ..Config::fresh()
        }
    }

    // Every field is listed, so that a new setting does not compile until it is added here.
    #[test]
    fn every_setting_round_trips() {
        let (_dir, paths) = temp();
        let config = Config {
            device_id: "abc".into(),
            session: Some(SavedSession {
                server_url: "https://jf.example".into(),
                user_id: "u1".into(),
                user_name: "Ana".into(),
                server_id: Some("s1".into()),
                server_name: Some("Home".into()),
            }),
            last_server_url: Some("https://jf.example".into()),
            file_token_warning_shown: true,
            subtitles: SubtitleStyle {
                size: crate::SubtitleSize::Large,
                color: crate::SubtitleColor::Yellow,
                background: crate::SubtitleBackground::Box,
                position: crate::SubtitlePosition::Raised,
            },
            quality: crate::QUALITIES[3],
            start_fullscreen: true,
            playback: PlaybackPrefs {
                skip_intros: !PlaybackPrefs::default().skip_intros,
                ..PlaybackPrefs::default()
            },
            discord: true,
            discord_link: false,
            time_remaining: true,
            volume: Some(40),
            language: Some("fr".into()),
            theme: crate::ThemeChoice::Light,
            accent: crate::AccentColor::Peach,
            update_check: UpdateCheck::On,
            last_update_check: Some(1_700_000_000),
            dismissed_update: Some("0.2.3".into()),
            integrations: BTreeMap::from([(
                "seerr".into(),
                SavedIntegration {
                    address: "https://seerr.example".into(),
                    account: "u1@https://jf.example".into(),
                },
            )]),
        };
        config.save(&paths).unwrap();
        assert_eq!(Config::load_or_create(&paths).unwrap(), config);
        let json = fs::read_to_string(paths.config_dir.join("config.json")).unwrap();
        assert!(json.contains(r#""update_check": "on""#));
    }

    #[test]
    fn missing_settings_take_their_defaults() {
        let config = load(r#"{"device_id":"abc"}"#);
        assert_eq!(config, defaults());
        assert_eq!(config.quality, Quality::Original);
        assert_eq!(config.update_check, UpdateCheck::NotAsked);
        assert!(config.discord_link);
        assert!(!config.discord && !config.start_fullscreen && !config.time_remaining);
        assert_eq!((config.volume, config.language), (None, None));
    }

    #[test]
    fn an_unreadable_setting_takes_its_default_and_keeps_the_rest() {
        for setting in [
            r#""quality":{"Limited":{"bitrate":"fast"}}"#,
            r#""volume":"loud""#,
            r#""language":7"#,
            r#""theme":7"#,
            r#""accent":7"#,
            r#""update_check":42"#,
            r#""last_update_check":"soon""#,
            r#""dismissed_update":7"#,
            r#""integrations":[1]"#,
        ] {
            let config = load(&format!(r#"{{"device_id":"abc",{setting}}}"#));
            assert_eq!(config, defaults(), "with {setting}");
        }
    }

    #[test]
    fn an_unknown_theme_is_dark() {
        let config = load(r#"{"device_id":"abc","start_fullscreen":true,"theme":"sepia"}"#);
        assert_eq!(config.theme, crate::ThemeChoice::Dark);
        assert!(config.start_fullscreen);
        assert_eq!(config.device_id, "abc");
    }

    #[test]
    fn an_unknown_accent_is_cyan() {
        let config = load(r#"{"device_id":"abc","theme":"light","accent":"gold"}"#);
        assert_eq!(config.accent, crate::AccentColor::Cyan);
        assert_eq!(config.theme, crate::ThemeChoice::Light);
    }

    #[test]
    fn creates_a_device_id_once() {
        let (_dir, paths) = temp();
        let first = Config::load_or_create(&paths).unwrap();
        let second = Config::load_or_create(&paths).unwrap();
        assert!(!first.device_id.is_empty());
        assert_eq!(first.device_id, second.device_id);
    }

    #[test]
    fn corrupt_file_is_moved_aside() {
        let (_dir, paths) = temp();
        fs::create_dir_all(&paths.config_dir).unwrap();
        fs::write(paths.config_dir.join("config.json"), "{\"device").unwrap();
        let config = Config::load_or_create(&paths).unwrap();
        assert!(paths.config_dir.join("config.json.bad").exists());
        assert!(config.session.is_none());
        assert!(!config.device_id.is_empty());
    }

    #[test]
    fn config_without_server_name_still_loads() {
        let (_dir, paths) = temp();
        fs::create_dir_all(&paths.config_dir).unwrap();
        fs::write(
            paths.config_dir.join("config.json"),
            r#"{"device_id":"abc","session":{"server_url":"https://jf.example","user_id":"u1","user_name":"Ana","server_id":"s1"}}"#,
        )
        .unwrap();
        let config = Config::load_or_create(&paths).unwrap();
        assert_eq!(config.session.unwrap().server_name, None);
    }

    #[test]
    fn unreadable_subtitle_style_keeps_the_rest_of_the_file() {
        let session =
            r#""session":{"server_url":"https://jf.example","user_id":"u1","user_name":"Ana"}"#;
        for subtitles in [
            "",
            r#","subtitles":{"size":"gigantic","color":"yellow"}"#,
            r#","subtitles":"large""#,
            r#","subtitles":null"#,
        ] {
            let (_dir, paths) = temp();
            fs::create_dir_all(&paths.config_dir).unwrap();
            fs::write(
                paths.config_dir.join("config.json"),
                format!(r#"{{"device_id":"abc",{session}{subtitles}}}"#),
            )
            .unwrap();
            let config = Config::load_or_create(&paths).unwrap();
            assert_eq!(config.device_id, "abc", "with {subtitles}");
            assert_eq!(config.session.unwrap().user_id, "u1", "with {subtitles}");
            assert!(!paths.config_dir.join("config.json.bad").exists());
            let expected = if subtitles.contains("yellow") {
                SubtitleStyle {
                    color: crate::SubtitleColor::Yellow,
                    ..SubtitleStyle::default()
                }
            } else {
                SubtitleStyle::default()
            };
            assert_eq!(config.subtitles, expected, "with {subtitles}");
        }
    }

    #[test]
    fn config_never_contains_a_token() {
        let (_dir, paths) = temp();
        let mut config = Config::load_or_create(&paths).unwrap();
        config.session = Some(SavedSession {
            server_url: "https://jf.example".into(),
            user_id: "u1".into(),
            user_name: "Ana".into(),
            server_id: None,
            server_name: None,
        });
        let value = serde_json::to_value(&config).unwrap();
        for object in [&value, &value["session"]] {
            assert!(object.as_object().unwrap().keys().all(|key| key != "token"));
        }
    }
}
