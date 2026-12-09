//! MPRIS service: shows the playback to the desktop on the D-Bus session bus,
//! so media keys, desktop media widgets and `playerctl` can control it.
//!
//! The service runs on the Tokio runtime and mirrors the playback events the
//! app forwards with [`Mpris::update`]. Calls from the bus come back as
//! [`Request`]s, which the app performs on the Slint thread with
//! [`crate::media::perform`]. The bus name is owned only while the player
//! screen shows an item.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::runtime::Handle;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use zbus::connection::Builder;
use zbus::names::InterfaceName;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, Value};
use zbus::{Connection, interface};

use crate::media::rate_range;
pub use crate::media::{MediaSession, PlayerState, Request, Track, Update};

/// Well-known name of the service on the session bus.
pub const BUS_NAME: &str = "org.mpris.MediaPlayer2.oxyfin";
/// Object path of the MPRIS interfaces.
pub const OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
/// Interface of the player properties.
pub const PLAYER_INTERFACE: &str = "org.mpris.MediaPlayer2.Player";
/// Track id meaning that no track is loaded.
pub const NO_TRACK: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";
/// Prefix of the track ids, followed by the item id.
const TRACK_PREFIX: &str = "/io/github/_0xsharkboy/Oxyfin/item/";

/// A property of the player interface that signals its changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Property {
    /// `PlaybackStatus`.
    PlaybackStatus,
    /// `Metadata`.
    Metadata,
    /// `Rate`.
    Rate,
    /// `Volume`.
    Volume,
    /// `CanGoNext`.
    CanGoNext,
    /// `CanGoPrevious`.
    CanGoPrevious,
    /// `CanPlay`.
    CanPlay,
    /// `CanPause`.
    CanPause,
    /// `CanSeek`.
    CanSeek,
}

impl Property {
    /// Every property, in a stable order.
    pub const ALL: [Property; 9] = [
        Property::PlaybackStatus,
        Property::Metadata,
        Property::Rate,
        Property::Volume,
        Property::CanGoNext,
        Property::CanGoPrevious,
        Property::CanPlay,
        Property::CanPause,
        Property::CanSeek,
    ];

    /// Name of the property on the bus.
    pub fn name(self) -> &'static str {
        match self {
            Property::PlaybackStatus => "PlaybackStatus",
            Property::Metadata => "Metadata",
            Property::Rate => "Rate",
            Property::Volume => "Volume",
            Property::CanGoNext => "CanGoNext",
            Property::CanGoPrevious => "CanGoPrevious",
            Property::CanPlay => "CanPlay",
            Property::CanPause => "CanPause",
            Property::CanSeek => "CanSeek",
        }
    }

    fn value(self, state: &PlayerState) -> Value<'static> {
        match self {
            Property::PlaybackStatus => Value::from(state.status()),
            Property::Metadata => Value::from(state.metadata()),
            Property::Rate => Value::from(state.rate),
            Property::Volume => Value::from(state.volume / 100.0),
            Property::CanGoNext => Value::from(state.can_go_next()),
            Property::CanGoPrevious => Value::from(state.can_go_previous()),
            Property::CanPlay => Value::from(state.can_play()),
            Property::CanPause => Value::from(state.can_play()),
            Property::CanSeek => Value::from(state.can_seek()),
        }
    }
}

impl PlayerState {
    /// `PlaybackStatus`: `Playing`, `Paused` or `Stopped`.
    pub fn status(&self) -> &'static str {
        match (&self.track, self.paused) {
            (None, _) => "Stopped",
            (Some(_), true) => "Paused",
            (Some(_), false) => "Playing",
        }
    }

    /// `mpris:trackid` of the item, or [`NO_TRACK`].
    pub fn track_id(&self) -> ObjectPath<'static> {
        self.track
            .as_ref()
            .and_then(|track| ObjectPath::try_from(track_path(&track.item)).ok())
            .unwrap_or_else(|| ObjectPath::from_static_str_unchecked(NO_TRACK))
    }

    /// `Metadata`: track id, titles, length and artwork.
    pub fn metadata(&self) -> HashMap<String, Value<'static>> {
        let mut metadata = HashMap::new();
        metadata.insert("mpris:trackid".to_owned(), Value::from(self.track_id()));
        let Some(track) = &self.track else {
            return metadata;
        };
        if let Some(title) = &track.title {
            let name = match &title.episode_label {
                Some(label) if title.series_name.is_some() => {
                    format!("{label} \u{b7} {}", title.title)
                }
                _ => title.title.clone(),
            };
            metadata.insert("xesam:title".to_owned(), Value::from(name));
            if let Some(series) = &title.series_name {
                metadata.insert("xesam:album".to_owned(), Value::from(series.clone()));
                metadata.insert("xesam:artist".to_owned(), Value::from(vec![series.clone()]));
            }
        }
        if let Some(length) = self.duration.and_then(micros) {
            metadata.insert("mpris:length".to_owned(), Value::from(length));
        }
        if let Some(art) = &track.art {
            metadata.insert("mpris:artUrl".to_owned(), Value::from(art.clone()));
        }
        metadata
    }

    /// `Position`, in microseconds.
    pub fn position_micros(&self) -> i64 {
        micros(self.position).unwrap_or(0)
    }
}

/// The properties whose value differs between `before` and `after`.
pub fn changed(before: &PlayerState, after: &PlayerState) -> Vec<Property> {
    Property::ALL
        .into_iter()
        .filter(|property| property.value(before) != property.value(after))
        .collect()
}

/// Track id of an item: an object path, whose elements only allow `[A-Za-z0-9_]`.
pub fn track_path(item: &str) -> String {
    let element: String = item
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let element = if element.is_empty() {
        "_".to_owned()
    } else {
        element
    };
    format!("{TRACK_PREFIX}{element}")
}

fn micros(duration: Duration) -> Option<i64> {
    i64::try_from(duration.as_micros()).ok()
}

/// The bus the service connects to.
#[derive(Clone, Debug)]
pub enum Bus {
    /// The user's session bus.
    Session,
    /// The bus at this D-Bus address, for tests.
    Address(String),
}

/// Handle on the MPRIS service running in the background.
pub struct Mpris {
    updates: UnboundedSender<Update>,
}

impl MediaSession for Mpris {
    fn update(&self, update: Update) {
        Mpris::update(self, update);
    }
}

impl Mpris {
    /// Starts the service on `bus` in the background, on `runtime`. Returns the
    /// handle and the calls from the bus. Failing to reach the bus only logs a
    /// warning: the app runs without the service.
    pub fn start(runtime: &Handle, bus: Bus) -> (Self, UnboundedReceiver<Request>) {
        let (updates, incoming) = unbounded_channel();
        let (requests, received) = unbounded_channel();
        runtime.spawn(async move {
            if let Err(error) = serve(bus, requests, incoming).await {
                log::warn!("media keys and MPRIS are unavailable: {error}");
            }
        });
        (Self { updates }, received)
    }

    /// Shows `update` to the desktop.
    pub fn update(&self, update: Update) {
        let _ = self.updates.send(update);
    }
}

type Shared = Arc<Mutex<PlayerState>>;

fn lock(state: &Shared) -> std::sync::MutexGuard<'_, PlayerState> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn serve(
    bus: Bus,
    requests: UnboundedSender<Request>,
    mut updates: UnboundedReceiver<Update>,
) -> zbus::Result<()> {
    let state = Shared::default();
    let builder = match bus {
        Bus::Session => Builder::session()?,
        Bus::Address(address) => Builder::address(address.as_str())?,
    };
    let connection = builder
        .serve_at(OBJECT_PATH, interfaces::Root)?
        .serve_at(
            OBJECT_PATH,
            interfaces::Player {
                state: Arc::clone(&state),
                requests,
            },
        )?
        .build()
        .await?;
    let emitter = SignalEmitter::new(&connection, OBJECT_PATH)?;
    let mut owned = false;
    while let Some(update) = updates.recv().await {
        let (before, after, seeked) = {
            let mut state = lock(&state);
            let before = state.clone();
            let seeked = state.apply(update);
            (before, state.clone(), seeked)
        };
        if after.present() != owned {
            owned = own_name(&connection, after.present()).await;
        }
        if !owned {
            continue;
        }
        let properties = changed(&before, &after);
        if !properties.is_empty() {
            let values: HashMap<&str, Value<'_>> = properties
                .iter()
                .map(|property| (property.name(), property.value(&after)))
                .collect();
            if let Err(error) = zbus::fdo::Properties::properties_changed(
                &emitter,
                InterfaceName::from_static_str_unchecked(PLAYER_INTERFACE),
                values,
                (&[] as &[&str]).into(),
            )
            .await
            {
                log::warn!("cannot signal the MPRIS changes: {error}");
            }
        }
        if seeked
            && let Err(error) = interfaces::Player::seeked(&emitter, after.position_micros()).await
        {
            log::warn!("cannot signal the MPRIS seek: {error}");
        }
    }
    Ok(())
}

/// Requests or releases the bus name; returns whether it is owned.
async fn own_name(connection: &Connection, own: bool) -> bool {
    if own {
        match connection.request_name(BUS_NAME).await {
            Ok(()) => true,
            Err(error) => {
                log::warn!("cannot own {BUS_NAME}: {error}");
                false
            }
        }
    } else {
        if let Err(error) = connection.release_name(BUS_NAME).await {
            log::warn!("cannot release {BUS_NAME}: {error}");
        }
        false
    }
}

mod interfaces {
    //! The D-Bus interfaces, private: their macro adds undocumented public helpers.

    use super::*;

    pub(super) struct Root;

    #[interface(name = "org.mpris.MediaPlayer2")]
    impl Root {
        fn raise(&self) {}

        fn quit(&self) {}

        #[zbus(property)]
        fn can_quit(&self) -> bool {
            false
        }

        #[zbus(property)]
        fn can_raise(&self) -> bool {
            false
        }

        #[zbus(property)]
        fn has_track_list(&self) -> bool {
            false
        }

        #[zbus(property)]
        fn identity(&self) -> &str {
            "Oxyfin"
        }

        #[zbus(property)]
        fn desktop_entry(&self) -> &str {
            crate::APP_ID
        }

        #[zbus(property)]
        fn supported_uri_schemes(&self) -> Vec<String> {
            Vec::new()
        }

        #[zbus(property)]
        fn supported_mime_types(&self) -> Vec<String> {
            Vec::new()
        }
    }

    pub(super) struct Player {
        pub(super) state: Shared,
        pub(super) requests: UnboundedSender<Request>,
    }

    impl Player {
        fn send(&self, request: Request) {
            let _ = self.requests.send(request);
        }

        fn state(&self) -> PlayerState {
            lock(&self.state).clone()
        }
    }

    #[interface(name = "org.mpris.MediaPlayer2.Player")]
    impl Player {
        fn next(&self) {
            self.send(Request::Next);
        }

        fn previous(&self) {
            self.send(Request::Previous);
        }

        fn pause(&self) {
            self.send(Request::Pause);
        }

        fn play_pause(&self) {
            self.send(Request::PlayPause);
        }

        fn stop(&self) {
            self.send(Request::Stop);
        }

        fn play(&self) {
            self.send(Request::Play);
        }

        fn seek(&self, offset: i64) {
            self.send(Request::SeekBy(offset as f64 / 1e6));
        }

        fn set_position(&self, track_id: ObjectPath<'_>, position: i64) {
            let state = self.state();
            let within = state
                .duration
                .and_then(micros)
                .is_some_and(|length| (0..=length).contains(&position));
            if within && track_id == state.track_id() {
                self.send(Request::SeekTo(position as f64 / 1e6));
            }
        }

        fn open_uri(&self, _uri: &str) -> zbus::fdo::Result<()> {
            Err(zbus::fdo::Error::NotSupported(
                "opening URIs is not supported".to_owned(),
            ))
        }

        /// Tells the desktop that playback jumped to `position`, in microseconds.
        #[zbus(signal)]
        pub(super) async fn seeked(emitter: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;

        #[zbus(property)]
        fn playback_status(&self) -> &'static str {
            self.state().status()
        }

        #[zbus(property)]
        fn rate(&self) -> f64 {
            self.state().rate
        }

        #[zbus(property)]
        fn set_rate(&self, rate: f64) {
            if rate > 0.0 {
                self.send(Request::SetRate(rate));
            }
        }

        #[zbus(property)]
        fn metadata(&self) -> HashMap<String, Value<'static>> {
            self.state().metadata()
        }

        #[zbus(property)]
        fn volume(&self) -> f64 {
            self.state().volume / 100.0
        }

        #[zbus(property)]
        fn set_volume(&self, volume: f64) {
            self.send(Request::SetVolume(volume));
        }

        #[zbus(property(emits_changed_signal = "false"))]
        fn position(&self) -> i64 {
            self.state().position_micros()
        }

        #[zbus(property)]
        fn minimum_rate(&self) -> f64 {
            rate_range().0
        }

        #[zbus(property)]
        fn maximum_rate(&self) -> f64 {
            rate_range().1
        }

        #[zbus(property)]
        fn can_go_next(&self) -> bool {
            self.state().can_go_next()
        }

        #[zbus(property)]
        fn can_go_previous(&self) -> bool {
            self.state().can_go_previous()
        }

        #[zbus(property)]
        fn can_play(&self) -> bool {
            self.state().can_play()
        }

        #[zbus(property)]
        fn can_pause(&self) -> bool {
            self.state().can_play()
        }

        #[zbus(property)]
        fn can_seek(&self) -> bool {
            self.state().can_seek()
        }

        #[zbus(property(emits_changed_signal = "const"))]
        fn can_control(&self) -> bool {
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxyfin_api::ItemId;
    use oxyfin_core::{PlaybackEvent, PlaybackTitle};

    fn episode() -> PlaybackEvent {
        PlaybackEvent::Loading {
            item: ItemId::from("6c1b-2f"),
            title: PlaybackTitle {
                title: "Pilot".to_owned(),
                series_name: Some("The Show".to_owned()),
                episode_label: Some("S01E01".to_owned()),
                year: None,
                artwork: None,
            },
        }
    }

    fn ready(has_next: bool) -> PlaybackEvent {
        PlaybackEvent::Ready {
            duration: Some(Duration::from_secs(90)),
            audio: Vec::new(),
            subtitles: Vec::new(),
            has_previous: true,
            has_next,
        }
    }

    fn playing() -> PlayerState {
        let mut state = PlayerState::default();
        state.apply(Update::Active(true));
        state.apply(Update::Event(episode()));
        state.apply(Update::Artwork(Some("http://localhost/art".to_owned())));
        state.apply(Update::Event(ready(true)));
        state
    }

    #[test]
    fn track_ids_are_valid_object_paths() {
        assert_eq!(
            track_path("6c1b-2f.x"),
            "/io/github/_0xsharkboy/Oxyfin/item/6c1b_2f_x"
        );
        assert!(ObjectPath::try_from(track_path("a/b c")).is_ok());
        assert!(ObjectPath::try_from(track_path("")).is_ok());
    }

    #[test]
    fn an_episode_shows_its_series_label_length_and_artwork() {
        let metadata = playing().metadata();
        assert_eq!(
            metadata["mpris:trackid"],
            Value::from(ObjectPath::try_from(track_path("6c1b-2f")).unwrap())
        );
        assert_eq!(
            metadata["xesam:title"],
            Value::from("S01E01 \u{b7} Pilot".to_owned())
        );
        assert_eq!(metadata["xesam:album"], Value::from("The Show".to_owned()));
        assert_eq!(
            metadata["xesam:artist"],
            Value::from(vec!["The Show".to_owned()])
        );
        assert_eq!(metadata["mpris:length"], Value::from(90_000_000i64));
        assert_eq!(
            metadata["mpris:artUrl"],
            Value::from("http://localhost/art".to_owned())
        );
    }

    #[test]
    fn a_movie_shows_its_title_alone() {
        let mut state = PlayerState::default();
        state.apply(Update::Event(PlaybackEvent::Loading {
            item: ItemId::from("m1"),
            title: PlaybackTitle {
                title: "Film".to_owned(),
                series_name: None,
                episode_label: None,
                year: None,
                artwork: None,
            },
        }));
        let metadata = state.metadata();
        assert_eq!(metadata["xesam:title"], Value::from("Film".to_owned()));
        assert!(!metadata.contains_key("xesam:album"));
        assert!(!metadata.contains_key("mpris:length"));
        assert!(!metadata.contains_key("mpris:artUrl"));
    }

    #[test]
    fn nothing_loaded_is_stopped_with_no_track() {
        let state = PlayerState::default();
        assert_eq!(state.status(), "Stopped");
        assert_eq!(state.track_id().as_str(), NO_TRACK);
        assert_eq!(state.metadata().len(), 1);
        assert!(!state.can_play() && !state.can_seek() && !state.can_go_next());
    }

    #[test]
    fn the_status_follows_pause_and_stop() {
        let mut state = playing();
        assert_eq!(state.status(), "Playing");
        state.apply(Update::Event(PlaybackEvent::Paused(true)));
        assert_eq!(state.status(), "Paused");
        state.apply(Update::Event(PlaybackEvent::Stopped));
        assert_eq!(state.status(), "Stopped");
        assert!(!state.present());
    }

    #[test]
    fn changes_list_only_the_properties_that_differ() {
        let before = playing();
        let mut after = before.clone();
        after.apply(Update::Event(PlaybackEvent::Position(Duration::from_secs(
            5,
        ))));
        assert_eq!(changed(&before, &after), Vec::new());
        after.apply(Update::Event(PlaybackEvent::Paused(true)));
        assert_eq!(changed(&before, &after), vec![Property::PlaybackStatus]);
        let mut next = before.clone();
        next.apply(Update::Event(PlaybackEvent::Loading {
            item: ItemId::from("other"),
            title: PlaybackTitle {
                title: "Second".to_owned(),
                series_name: Some("The Show".to_owned()),
                episode_label: Some("S01E02".to_owned()),
                year: None,
                artwork: None,
            },
        }));
        assert_eq!(
            changed(&before, &next),
            vec![
                Property::Metadata,
                Property::CanGoNext,
                Property::CanGoPrevious,
                Property::CanSeek
            ]
        );
    }

    #[test]
    fn position_and_rate_are_reported_in_mpris_units() {
        let mut state = playing();
        state.apply(Update::Event(PlaybackEvent::Position(
            Duration::from_millis(1500),
        )));
        state.apply(Update::Event(PlaybackEvent::Speed(1.5)));
        state.apply(Update::Event(PlaybackEvent::Volume(40.0)));
        assert_eq!(state.position_micros(), 1_500_000);
        assert_eq!(Property::Rate.value(&state), Value::from(1.5));
        assert_eq!(Property::Volume.value(&state), Value::from(0.4));
        assert_eq!(rate_range(), (0.5, 2.0));
    }
}
