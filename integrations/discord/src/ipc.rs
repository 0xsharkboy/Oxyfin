//! The IPC protocol of the local Discord app.

use std::io::{self, Read, Write};
use std::path::PathBuf;
#[cfg(unix)]
use std::time::Duration;

use serde_json::{Value, json};

use crate::presence::{OXYFIN_PAGE, OXYFIN_PAGE_LABEL, PRESENCE_ASSET, Presence};

/// Public ID of the Oxyfin application on Discord.
pub const DISCORD_APP_ID: &str = "1573080372043055284";
/// Activity type "Watching".
pub(crate) const WATCHING: u8 = 3;
/// Status display type "Details": the status names the title rather than Oxyfin.
const STATUS_DETAILS: u8 = 2;

#[cfg(unix)]
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_FRAME: u32 = 64 * 1024;
pub(crate) const OP_HANDSHAKE: u32 = 0;
pub(crate) const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;

/// The `SET_ACTIVITY` command showing `presence`, or clearing the activity.
pub(crate) fn set_activity(presence: Option<&Presence>, pid: u32, nonce: &str) -> Value {
    let mut args = json!({ "pid": pid });
    if let Some(presence) = presence {
        // Discord rejects texts shorter than two characters.
        let text = |text: &str| (text.chars().count() >= 2).then(|| text.to_owned());
        let mut activity = json!({
            "type": WATCHING,
            "status_display_type": STATUS_DETAILS,
            "instance": false,
            "assets": { "large_image": presence.large_image },
        });
        if let Some(large_text) = text(&presence.large_text) {
            activity["assets"]["large_text"] = json!(large_text);
        }
        if presence.large_image != PRESENCE_ASSET {
            activity["assets"]["small_image"] = json!(PRESENCE_ASSET);
            activity["assets"]["small_text"] = json!("Oxyfin");
            if presence.link {
                activity["assets"]["small_url"] = json!(OXYFIN_PAGE);
            }
        }
        if presence.link {
            activity["buttons"] = json!([{ "label": OXYFIN_PAGE_LABEL, "url": OXYFIN_PAGE }]);
        }
        if let Some(details) = text(&presence.details) {
            activity["details"] = json!(details);
        }
        if let Some(state) = text(&presence.state) {
            activity["state"] = json!(state);
        }
        if let Some(start) = presence.start {
            activity["timestamps"] = json!({ "start": start.saturating_mul(1000) });
            if let Some(end) = presence.end {
                activity["timestamps"]["end"] = json!(end.saturating_mul(1000));
            }
        }
        args["activity"] = activity;
    }
    json!({ "cmd": "SET_ACTIVITY", "args": args, "nonce": nonce })
}

/// A byte stream to the Discord app.
pub trait Stream: Read + Write + Send {}

impl<T: Read + Write + Send> Stream for T {}

/// A connection to the Discord app, after the handshake.
pub(crate) struct Ipc {
    stream: Box<dyn Stream>,
    nonce: u64,
}

impl Ipc {
    /// Says hello to Discord on `stream` and waits until it is ready.
    pub(crate) fn handshake(stream: Box<dyn Stream>) -> io::Result<Self> {
        let mut ipc = Self { stream, nonce: 0 };
        let hello = json!({ "v": 1, "client_id": DISCORD_APP_ID });
        ipc.write(OP_HANDSHAKE, &hello)?;
        let answer = ipc.read()?;
        if answer["evt"] != "READY" {
            return Err(refused(&answer));
        }
        log::debug!("Discord is ready");
        Ok(ipc)
    }

    /// Shows `presence`, or clears the activity, and waits for Discord to accept it.
    pub(crate) fn set_activity(&mut self, presence: Option<&Presence>) -> io::Result<()> {
        self.nonce += 1;
        let nonce = self.nonce.to_string();
        self.write(
            OP_FRAME,
            &set_activity(presence, std::process::id(), &nonce),
        )?;
        loop {
            let answer = self.read()?;
            if answer["nonce"] != nonce.as_str() {
                continue;
            }
            if answer["evt"] == "ERROR" {
                return Err(refused(&answer));
            }
            log::debug!(
                "Discord accepted {}: cmd={} evt={}",
                if presence.is_some() {
                    "the activity"
                } else {
                    "clearing the activity"
                },
                answer["cmd"],
                answer["evt"],
            );
            return Ok(());
        }
    }

    fn write(&mut self, opcode: u32, payload: &Value) -> io::Result<()> {
        let body = serde_json::to_vec(payload).map_err(io::Error::other)?;
        let length = u32::try_from(body.len()).map_err(io::Error::other)?;
        let mut frame = Vec::with_capacity(8 + body.len());
        frame.extend_from_slice(&opcode.to_le_bytes());
        frame.extend_from_slice(&length.to_le_bytes());
        frame.extend_from_slice(&body);
        self.stream.write_all(&frame)?;
        self.stream.flush()
    }

    fn read(&mut self) -> io::Result<Value> {
        loop {
            let mut header = [0; 8];
            self.stream.read_exact(&mut header)?;
            let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
            let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
            if length > MAX_FRAME {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Discord sent a frame too large",
                ));
            }
            let mut body = vec![0; length as usize];
            self.stream.read_exact(&mut body)?;
            match opcode {
                OP_FRAME => {
                    return serde_json::from_slice(&body)
                        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error));
                }
                OP_PING => {
                    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                    self.write(OP_PONG, &body)?;
                }
                OP_CLOSE => {
                    return Err(io::Error::new(
                        io::ErrorKind::ConnectionAborted,
                        "Discord closed the connection",
                    ));
                }
                _ => {}
            }
        }
    }
}

// Only the code and the message of a refusal: other fields may describe the Discord user.
fn refused(answer: &Value) -> io::Error {
    io::Error::other(format!(
        "Discord refused: {} {}",
        answer["data"]["code"], answer["data"]["message"]
    ))
}

/// Where the Discord app may listen, most likely first.
#[cfg(unix)]
pub(crate) fn socket_dirs() -> Vec<PathBuf> {
    socket_dirs_in(|name| std::env::var_os(name))
}

/// Where the Discord app may listen, reading the environment with `var`.
///
/// Only the runtime directory when there is one: shared directories such as
/// `/tmp` would let another user pose as Discord.
#[cfg(unix)]
pub(crate) fn socket_dirs_in(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Vec<PathBuf> {
    let set = |name: &str| {
        var(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let bases = match set("XDG_RUNTIME_DIR") {
        Some(runtime) => vec![runtime],
        None => {
            let mut bases: Vec<PathBuf> = ["TMPDIR", "TMP", "TEMP"]
                .iter()
                .filter_map(|name| set(name))
                .collect();
            bases.push(PathBuf::from("/tmp"));
            bases
        }
    };
    let mut dirs = Vec::new();
    for base in bases {
        for sub in ["", "app/com.discordapp.Discord", "snap.discord"] {
            let dir = base.join(sub);
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    dirs
}

/// Opens a stream to the first Discord app listening in `dirs`.
#[cfg(unix)]
pub(crate) fn connect(dirs: &[PathBuf]) -> io::Result<Box<dyn Stream>> {
    for dir in dirs {
        for index in 0..10 {
            let path = dir.join(format!("discord-ipc-{index}"));
            if let Ok(stream) = std::os::unix::net::UnixStream::connect(&path) {
                stream.set_read_timeout(Some(IO_TIMEOUT))?;
                stream.set_write_timeout(Some(IO_TIMEOUT))?;
                return Ok(Box::new(stream));
            }
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "Discord is not running",
    ))
}

/// Where the Discord app may listen.
#[cfg(windows)]
pub(crate) fn socket_dirs() -> Vec<PathBuf> {
    vec![PathBuf::from(r"\\.\pipe")]
}

/// Opens a stream to the first Discord app listening in `dirs`.
///
/// The pipe has no timeout: a Discord that stops answering holds the Discord
/// thread until it closes the pipe, never the interface.
#[cfg(windows)]
pub(crate) fn connect(dirs: &[PathBuf]) -> io::Result<Box<dyn Stream>> {
    for dir in dirs {
        for index in 0..10 {
            let path = dir.join(format!("discord-ipc-{index}"));
            if let Ok(pipe) = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
            {
                return Ok(Box::new(pipe));
            }
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "Discord is not running",
    ))
}

/// Where the Discord app may listen: nowhere known on this system.
#[cfg(not(any(unix, windows)))]
pub(crate) fn socket_dirs() -> Vec<PathBuf> {
    Vec::new()
}

/// Opens a stream to the Discord app: not supported on this system.
#[cfg(not(any(unix, windows)))]
pub(crate) fn connect(_dirs: &[PathBuf]) -> io::Result<Box<dyn Stream>> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Discord is not supported",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Update;
    use crate::fixtures::{loading, playing, ready};
    use crate::watching::differs;

    #[test]
    fn the_command_shows_titles_and_times_only() {
        let presence = playing().presence(1000).unwrap();
        let command = set_activity(Some(&presence), 42, "7");
        assert_eq!(command["cmd"], "SET_ACTIVITY");
        assert_eq!(command["nonce"], "7");
        assert_eq!(command["args"]["pid"], 42);
        let activity = &command["args"]["activity"];
        assert_eq!(activity["type"], 3);
        assert_eq!(activity["status_display_type"], 2);
        assert_eq!(activity["details"], "Les Veilleurs");
        assert_eq!(activity["state"], "S02E05 · The Pact");
        assert_eq!(activity["timestamps"]["start"], 1_000_000);
        assert_eq!(activity["timestamps"]["end"], 2_400_000 + 1_000_000);
        assert_eq!(activity["assets"]["large_image"], "oxyfin");
        assert!(!command.to_string().contains("http"));

        let clear = set_activity(None, 42, "8");
        assert!(clear["args"].get("activity").is_none());
    }

    fn activity(presence: &Presence) -> Value {
        set_activity(Some(presence), 1, "1")["args"]["activity"].clone()
    }

    #[test]
    fn the_button_follows_its_setting() {
        let mut watching = playing();
        let shown = watching.presence(1000);
        assert!(activity(shown.as_ref().unwrap()).get("buttons").is_none());

        watching.apply(&Update::Link(true));
        let linked = watching.presence(1000).unwrap();
        assert!(differs(shown.as_ref(), Some(&linked)));
        let buttons = &activity(&linked)["buttons"];
        assert_eq!(buttons.as_array().map(Vec::len), Some(1));
        assert_eq!(buttons[0]["label"], "Get Oxyfin");
        assert_eq!(buttons[0]["url"], "https://github.com/0xsharkboy/Oxyfin");

        watching.apply(&Update::Stopped);
        watching.apply(&loading());
        watching.apply(&ready());
        assert!(watching.presence(1000).unwrap().link);
    }

    #[test]
    fn a_poster_keeps_the_oxyfin_art_as_a_badge() {
        let mut presence = playing().presence(1000).unwrap();
        assert!(activity(&presence)["assets"].get("small_image").is_none());
        presence.large_image = "https://image.tmdb.org/t/p/w500/abc.jpg".into();
        let assets = &activity(&presence)["assets"];
        assert_eq!(assets["small_image"], "oxyfin");
        assert_eq!(assets["small_text"], "Oxyfin");
        assert!(assets.get("small_url").is_none());

        presence.link = true;
        let assets = &activity(&presence)["assets"];
        assert_eq!(assets["small_url"], "https://github.com/0xsharkboy/Oxyfin");
    }

    #[test]
    fn short_texts_and_missing_times_are_left_out() {
        let presence = Presence {
            details: "M".into(),
            state: String::new(),
            start: None,
            end: None,
            large_image: "oxyfin".into(),
            large_text: "Oxyfin".into(),
            link: false,
        };
        let activity = set_activity(Some(&presence), 1, "1")["args"]["activity"].clone();
        assert!(activity.get("details").is_none());
        assert!(activity.get("state").is_none());
        assert!(activity.get("timestamps").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_runtime_dir_is_the_only_place_looked_at() {
        let env = |runtime: Option<&'static str>| {
            move |name: &str| {
                match name {
                    "XDG_RUNTIME_DIR" => runtime,
                    "TMPDIR" => Some("/tmp"),
                    _ => None,
                }
                .map(std::ffi::OsString::from)
            }
        };
        assert_eq!(
            socket_dirs_in(env(Some("/run/user/1000"))),
            vec![
                PathBuf::from("/run/user/1000"),
                PathBuf::from("/run/user/1000/app/com.discordapp.Discord"),
                PathBuf::from("/run/user/1000/snap.discord"),
            ]
        );
        let shared = socket_dirs_in(env(None));
        assert_eq!(shared[0], PathBuf::from("/tmp"));
        assert_eq!(shared.len(), 3);
    }
}
