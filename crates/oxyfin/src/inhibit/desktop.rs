//! The screen inhibition of Linux desktops: the XDG desktop portal, which also
//! works inside Flatpak, or the `org.freedesktop.ScreenSaver` service of the
//! session when no portal answers.

use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

use zbus::Connection;
use zbus::connection::Builder;
use zbus::zvariant::{OwnedObjectPath, Value};

use super::REASON;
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

// The bus may start a portal on demand; one that never answers must not hold back the fallback.
const CALL_TIMEOUT: Duration = Duration::from_secs(5);

/// An inhibition the desktop granted.
pub enum Held {
    /// The request handle the portal returned.
    Portal(OwnedObjectPath),
    /// The cookie the screen saver service returned.
    ScreenSaver(u32),
}

/// The desktop of a bus, connected to the first time an inhibition is asked.
pub struct Screen {
    bus: Bus,
    connection: Option<Connection>,
}

impl Screen {
    /// The desktop of `bus`.
    pub fn new(bus: Bus) -> Self {
        Self {
            bus,
            connection: None,
        }
    }

    /// Keeps the screen awake until the result is given to [`Screen::uninhibit`].
    pub(super) async fn inhibit(&mut self) -> Option<Held> {
        if self.connection.is_none() {
            self.connection = connect(&self.bus).await;
        }
        inhibit(self.connection.as_ref()?).await
    }

    /// Lets the screen sleep again.
    pub(super) async fn uninhibit(&self, held: Held) {
        if let Some(connection) = &self.connection {
            uninhibit(connection, held).await;
        }
    }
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
