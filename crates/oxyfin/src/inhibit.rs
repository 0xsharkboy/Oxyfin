//! Keeps the screen awake while a video plays.
//!
//! The screen saver and the idle actions of the desktop are inhibited through
//! the XDG desktop portal, which also works inside Flatpak, or through the
//! `org.freedesktop.ScreenSaver` service of the session when no portal
//! answers. libmpv cannot do it: its screen saver option needs a window of its
//! own, which the render API does not give it.
//!
//! The app forwards the player screen state and the playback events with
//! [`Inhibitor::update`]; a task on the Tokio runtime holds the inhibition
//! while an item plays, unpaused, on the player screen, keeps it through a
//! load and the next episode countdown, and releases it otherwise.

use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

use tokio::runtime::Handle;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use zbus::Connection;
use zbus::connection::Builder;
use zbus::zvariant::{OwnedObjectPath, Value};

pub use crate::awake::{Playing, Update, Want, concerns};
use crate::mpris::Bus;

/// Well-known name of the XDG desktop portal.
pub const PORTAL_NAME: &str = "org.freedesktop.portal.Desktop";
/// Object path of the XDG desktop portal.
pub const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
/// Interface of the portal that inhibits session actions.
pub const PORTAL_INHIBIT: &str = "org.freedesktop.portal.Inhibit";
/// Interface of the request a portal call returns; closing it ends the inhibition.
pub const PORTAL_REQUEST: &str = "org.freedesktop.portal.Request";
/// Portal flag that inhibits the idle actions, such as the screen saver and blanking.
pub const IDLE: u32 = 8;
/// Well-known name, object path and interface of the screen saver service.
pub const SCREEN_SAVER: &str = "org.freedesktop.ScreenSaver";
/// Object path of the screen saver service.
pub const SCREEN_SAVER_PATH: &str = "/org/freedesktop/ScreenSaver";
/// Why the screen is kept awake, as the desktop may show it.
pub const REASON: &str = "Playing a video";

// The bus may start a portal on demand; one that never answers must not hold back the fallback.
const CALL_TIMEOUT: Duration = Duration::from_secs(5);

enum Message {
    Update(Update),
    Release(oneshot::Sender<()>),
}

/// Handle on the task that keeps the screen awake.
pub struct Inhibitor {
    messages: UnboundedSender<Message>,
}

impl Inhibitor {
    /// Starts the task on `runtime`; it connects to `bus` the first time the
    /// screen must stay awake. Failing to inhibit only logs a warning, and is
    /// not tried again until the player screen opens anew.
    pub fn start(runtime: &Handle, bus: Bus) -> Self {
        let (messages, received) = unbounded_channel();
        runtime.spawn(run(bus, received));
        Self { messages }
    }

    /// Takes `update` into account.
    pub fn update(&self, update: Update) {
        let _ = self.messages.send(Message::Update(update));
    }

    /// Ends the inhibition, if held, and stops the task. The future resolves
    /// once the desktop was told, or right away when the task is gone.
    pub fn release(self) -> impl Future<Output = ()> {
        let (done, released) = oneshot::channel();
        let sent = self.messages.send(Message::Release(done)).is_ok();
        async move {
            if sent {
                let _ = released.await;
            }
        }
    }
}

/// An inhibition the desktop granted.
enum Held {
    /// The request handle the portal returned.
    Portal(OwnedObjectPath),
    /// The cookie the screen saver service returned.
    ScreenSaver(u32),
}

async fn run(bus: Bus, mut messages: UnboundedReceiver<Message>) {
    let mut playing = Playing::default();
    let mut connection = None;
    let mut held = None;
    // After a failure, asked again only once the player opens anew: every event would retry.
    let mut gave_up = false;
    while let Some(message) = messages.recv().await {
        let mut release = None;
        match message {
            Message::Update(update) => follow(&mut playing, &mut gave_up, &update),
            Message::Release(done) => release = Some(done),
        }
        // Only the latest state matters: quick play and pause changes never queue up calls.
        while release.is_none()
            && let Ok(message) = messages.try_recv()
        {
            match message {
                Message::Update(update) => follow(&mut playing, &mut gave_up, &update),
                Message::Release(done) => release = Some(done),
            }
        }
        if let Some(done) = release {
            if let (Some(connection), Some(held)) = (&connection, held.take()) {
                uninhibit(connection, held).await;
            }
            let _ = done.send(());
            return;
        }
        match (playing.wanted(), held.is_some()) {
            (Want::Hold, false) if !gave_up => {
                if connection.is_none() {
                    connection = connect(&bus).await;
                }
                if let Some(connection) = &connection {
                    held = inhibit(connection).await;
                }
                gave_up = held.is_none();
            }
            (Want::Release, true) => {
                if let (Some(connection), Some(held)) = (&connection, held.take()) {
                    uninhibit(connection, held).await;
                }
            }
            _ => {}
        }
    }
    if let (Some(connection), Some(held)) = (&connection, held) {
        uninhibit(connection, held).await;
    }
}

/// Applies `update` to `playing`; opening the player clears `gave_up`.
fn follow(playing: &mut Playing, gave_up: &mut bool, update: &Update) {
    if *update == Update::Active(true) && !playing.is_active() {
        *gave_up = false;
    }
    playing.apply(update);
}

async fn connect(bus: &Bus) -> Option<Connection> {
    let connection = match bus {
        Bus::Session => Builder::session(),
        Bus::Address(address) => Builder::address(address.as_str()),
    };
    match connection {
        Ok(builder) => match builder.build().await {
            Ok(connection) => Some(connection),
            Err(error) => {
                log::warn!("cannot keep the screen awake: {error}");
                None
            }
        },
        Err(error) => {
            log::warn!("cannot keep the screen awake: {error}");
            None
        }
    }
}

async fn inhibit(connection: &Connection) -> Option<Held> {
    let portal = match ask(connection, portal_inhibit(connection.clone()), Held::Portal).await {
        Ok(handle) => {
            log::debug!("screen kept awake through the portal ({handle})");
            return Some(Held::Portal(handle));
        }
        Err(error) => error,
    };
    let screen_saver = screen_saver_inhibit(connection.clone());
    match ask(connection, screen_saver, Held::ScreenSaver).await {
        Ok(cookie) => {
            log::debug!("screen kept awake through the screen saver ({cookie})");
            Some(Held::ScreenSaver(cookie))
        }
        Err(error) => {
            log::warn!("cannot keep the screen awake: portal: {portal}; screen saver: {error}");
            None
        }
    }
}

/// Waits at most [`CALL_TIMEOUT`] for an inhibition; one granted later is
/// released as soon as it comes, so it never keeps the screen awake.
async fn ask<T: Send + 'static>(
    connection: &Connection,
    call: impl Future<Output = zbus::Result<T>> + Send + 'static,
    held: fn(T) -> Held,
) -> zbus::Result<T> {
    let mut call = tokio::spawn(call);
    match tokio::time::timeout(CALL_TIMEOUT, &mut call).await {
        Ok(Ok(result)) => result,
        Ok(Err(error)) => Err(zbus::Error::Failure(error.to_string())),
        Err(_) => {
            let connection = connection.clone();
            tokio::spawn(async move {
                if let Ok(Ok(granted)) = call.await {
                    log::warn!("an inhibition came after its timeout; releasing it");
                    uninhibit(&connection, held(granted)).await;
                }
            });
            Err(zbus::Error::Failure("no answer in time".to_owned()))
        }
    }
}

async fn timed<T>(call: impl Future<Output = zbus::Result<T>>) -> zbus::Result<T> {
    tokio::time::timeout(CALL_TIMEOUT, call)
        .await
        .unwrap_or_else(|_| Err(zbus::Error::Failure("no answer in time".to_owned())))
}

async fn portal_inhibit(connection: Connection) -> zbus::Result<OwnedObjectPath> {
    let options = HashMap::from([("reason", Value::from(REASON))]);
    let reply = connection
        .call_method(
            Some(PORTAL_NAME),
            PORTAL_PATH,
            Some(PORTAL_INHIBIT),
            "Inhibit",
            &("", IDLE, options),
        )
        .await?;
    reply.body().deserialize()
}

async fn screen_saver_inhibit(connection: Connection) -> zbus::Result<u32> {
    let reply = connection
        .call_method(
            Some(SCREEN_SAVER),
            SCREEN_SAVER_PATH,
            Some(SCREEN_SAVER),
            "Inhibit",
            &("Oxyfin", REASON),
        )
        .await?;
    reply.body().deserialize()
}

async fn uninhibit(connection: &Connection, held: Held) {
    let result = match &held {
        Held::Portal(handle) => timed(connection.call_method(
            Some(PORTAL_NAME),
            handle,
            Some(PORTAL_REQUEST),
            "Close",
            &(),
        ))
        .await
        .map(drop),
        Held::ScreenSaver(cookie) => timed(connection.call_method(
            Some(SCREEN_SAVER),
            SCREEN_SAVER_PATH,
            Some(SCREEN_SAVER),
            "UnInhibit",
            &(*cookie,),
        ))
        .await
        .map(drop),
    };
    match result {
        Ok(()) => log::debug!("screen no longer kept awake"),
        Err(error) => log::warn!("cannot let the screen sleep again: {error}"),
    }
}
