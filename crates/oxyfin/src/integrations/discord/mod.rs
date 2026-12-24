//! The Discord integration: tells `oxyfin-discord` what plays, and presents its settings to the
//! `Discord` global of the interface.

// Only a build with mpv plays something to show.
#![cfg_attr(not(feature = "mpv"), allow(dead_code))]

use std::cell::{OnceCell, RefCell};
use std::rc::Weak;
use std::sync::Arc;
use std::time::Duration;

use oxyfin_api::{ItemId, Session};
use oxyfin_core::{PlaybackError, PlaybackEvent};
use oxyfin_discord::{Discord, Posters, Title, Update};
use slint::ComponentHandle;

use crate::app::App;
use crate::state::Screen;
use crate::{AppWindow, Message};

/// How long the exit waits for the activity to clear.
const GRACE: Duration = Duration::from_secs(1);

/// State of the integration.
#[derive(Default)]
pub(crate) struct DiscordController {
    /// The thread showing the activity, once started.
    activity: RefCell<Option<Discord>>,
    /// The Jellyfin session, to read the item behind a poster.
    jellyfin: RefCell<Option<Session>>,
    posters: OnceCell<Option<Arc<Posters>>>,
}

impl DiscordController {
    pub(crate) fn bind(&self, app: &Weak<App>, window: &AppWindow) {
        let discord = window.global::<crate::Discord>();
        let this = app.clone();
        discord.on_enabled_changed(move |on| {
            if let Some(app) = this.upgrade() {
                app.discord.set_enabled(&app, on);
            }
        });
        let this = app.clone();
        discord.on_link_changed(move |on| {
            if let Some(app) = this.upgrade() {
                app.discord.set_link(&app, on);
            }
        });
    }

    /// Shows what plays on Discord while the setting is on, until [`Self::shutdown`].
    pub(crate) fn start(&self, app: &App) {
        let manager = app.manager();
        match Discord::start(manager.discord()) {
            Ok(activity) => {
                activity.update(Update::Link(manager.discord_link()));
                activity.update(Update::Active(app.screen() == Screen::Player));
                *self.activity.borrow_mut() = Some(activity);
            }
            Err(error) => log::warn!("cannot start the Discord activity: {error}"),
        }
    }

    /// Clears the activity before the application exits.
    pub(crate) fn shutdown(&self) {
        let activity = self.activity.borrow_mut().take();
        if let Some(activity) = activity {
            activity.shutdown(GRACE);
        }
    }

    /// A Jellyfin session started.
    pub(crate) fn session_started(&self, session: Session) {
        *self.jellyfin.borrow_mut() = Some(session);
    }

    /// The Jellyfin session ended.
    pub(crate) fn session_ended(&self) {
        self.jellyfin.borrow_mut().take();
    }

    /// `screen` was shown.
    pub(crate) fn shown(&self, app: &App, screen: &Screen) {
        self.update(Update::Active(*screen == Screen::Player));
        if *screen == Screen::Settings
            && let Some(window) = app.window()
        {
            let discord = window.global::<crate::Discord>();
            discord.set_enabled(app.manager().discord());
            discord.set_link(app.manager().discord_link());
        }
    }

    /// The playback controller reported `event`.
    pub(crate) fn playback(&self, app: &App, event: &PlaybackEvent) {
        if let PlaybackEvent::Loading { item, .. } = event {
            self.find_poster(app, item);
        }
        if let Some(update) = update_for(event) {
            self.update(update);
        }
    }

    /// Looks for the public poster of `item` while Discord shows what plays,
    /// and hands it to the activity.
    fn find_poster(&self, app: &App, item: &ItemId) {
        if !app.manager().discord() {
            return;
        }
        let posters = self
            .posters
            .get_or_init(|| Posters::public(env!("CARGO_PKG_VERSION")).map(Arc::new));
        let (Some(posters), Some(session)) = (posters.clone(), self.jellyfin.borrow().clone())
        else {
            return;
        };
        let item = item.clone();
        app.spawn(
            async move {
                let url = posters.poster_of(&session, &item).await;
                (item, url)
            },
            |app, (item, url)| {
                if let Some(url) = url {
                    app.discord.update(Update::Poster { item, url });
                }
            },
        );
    }

    /// Saves whether Discord shows what plays and applies it at once; the
    /// settings then show what is saved.
    fn set_enabled(&self, app: &App, on: bool) {
        let manager = app.manager();
        if let Err(error) = manager.set_discord(on) {
            log::error!("cannot save the Discord setting: {error}");
            app.notify(Message::StorageError);
        }
        let on = manager.discord();
        self.update(Update::Enabled(on));
        if let Some(window) = app.window() {
            window.global::<crate::Discord>().set_enabled(on);
        }
    }

    /// Saves whether the activity offers a button to the Oxyfin page and
    /// applies it at once; the settings then show what is saved.
    fn set_link(&self, app: &App, on: bool) {
        let manager = app.manager();
        if let Err(error) = manager.set_discord_link(on) {
            log::error!("cannot save the Discord button setting: {error}");
            app.notify(Message::StorageError);
        }
        let on = manager.discord_link();
        self.update(Update::Link(on));
        if let Some(window) = app.window() {
            window.global::<crate::Discord>().set_link(on);
        }
    }

    fn update(&self, update: Update) {
        if let Some(activity) = &*self.activity.borrow() {
            activity.update(update);
        }
    }
}

/// What `event` changes in the activity, if anything.
fn update_for(event: &PlaybackEvent) -> Option<Update> {
    Some(match event {
        PlaybackEvent::Loading { item, title } => Update::Loading {
            item: item.clone(),
            title: Title {
                title: title.title.clone(),
                series_name: title.series_name.clone(),
                episode_label: title.episode_label.clone(),
                year: title.year,
            },
        },
        PlaybackEvent::Ready { duration, .. } => Update::Ready {
            duration: *duration,
        },
        PlaybackEvent::Position(position) => Update::Position(*position),
        PlaybackEvent::Paused(paused) => Update::Paused(*paused),
        PlaybackEvent::Seeked => Update::Seeked,
        // The playback goes on after a command that failed.
        PlaybackEvent::Error(PlaybackError::Command { .. }) => return None,
        PlaybackEvent::Stopped | PlaybackEvent::SessionExpired | PlaybackEvent::Error(_) => {
            Update::Stopped
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxyfin_core::PlaybackTitle;

    #[test]
    fn loading_an_item_gives_its_titles() {
        let item = ItemId::from("0000000000000000000000000000000a");
        let event = PlaybackEvent::Loading {
            item: item.clone(),
            title: PlaybackTitle {
                title: "The Pact".into(),
                series_name: Some("Les Veilleurs".into()),
                episode_label: Some("S02E05".into()),
                year: Some(2024),
                artwork: None,
            },
        };
        let title = Title {
            title: "The Pact".into(),
            series_name: Some("Les Veilleurs".into()),
            episode_label: Some("S02E05".into()),
            year: Some(2024),
        };
        assert_eq!(update_for(&event), Some(Update::Loading { item, title }));
    }

    #[test]
    fn follows_the_course_of_the_playback() {
        let duration = Some(Duration::from_secs(2400));
        let ready = PlaybackEvent::Ready {
            duration,
            audio: Vec::new(),
            subtitles: Vec::new(),
            has_previous: true,
            has_next: false,
        };
        assert_eq!(update_for(&ready), Some(Update::Ready { duration }));
        let position = Duration::from_secs(60);
        assert_eq!(
            update_for(&PlaybackEvent::Position(position)),
            Some(Update::Position(position))
        );
        assert_eq!(
            update_for(&PlaybackEvent::Paused(true)),
            Some(Update::Paused(true))
        );
        assert_eq!(update_for(&PlaybackEvent::Seeked), Some(Update::Seeked));
        assert_eq!(update_for(&PlaybackEvent::StopReported), None);
    }

    #[test]
    fn only_a_failed_command_keeps_the_activity() {
        for event in [PlaybackEvent::Stopped, PlaybackEvent::SessionExpired] {
            assert_eq!(update_for(&event), Some(Update::Stopped));
        }
        let failed = PlaybackError::Command {
            detail: "failed".into(),
        };
        assert_eq!(update_for(&PlaybackEvent::Error(failed)), None);
    }
}
