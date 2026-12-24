//! The thread that keeps the Discord activity up to date.

use std::io;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::ipc::{Ipc, Stream, connect, socket_dirs};
use crate::presence::Presence;
use crate::watching::{Update, Watching, differs};

/// How often a missing Discord is looked for again, and the activity refreshed at most.
pub const RETRY: Duration = Duration::from_secs(15);
/// Wait after a change before sending it, so the position reported next is taken into account.
pub const SETTLE: Duration = Duration::from_millis(300);

/// Opens a stream to the Discord app.
pub type Connector = Box<dyn FnMut() -> io::Result<Box<dyn Stream>> + Send>;

enum Command {
    Update(Update),
    Quit(Sender<()>),
}

/// The thread showing the activity on Discord.
pub struct Discord {
    commands: Sender<Command>,
}

impl Discord {
    /// Starts the thread, reaching Discord in the usual places.
    pub fn start(enabled: bool) -> io::Result<Self> {
        let dirs = socket_dirs();
        Self::start_with(enabled, Box::new(move || connect(&dirs)), RETRY)
    }

    /// Starts the thread, reaching Discord with `connector` and looking for
    /// it again every `retry` while it is missing.
    pub fn start_with(enabled: bool, connector: Connector, retry: Duration) -> io::Result<Self> {
        let (commands, receiver) = mpsc::channel();
        let mut watching = Watching::default();
        watching.apply(&Update::Enabled(enabled));
        thread::Builder::new()
            .name("discord".into())
            .spawn(move || Worker::new(connector, retry).run(watching, &receiver))?;
        Ok(Self { commands })
    }

    /// Forwards a change; never blocks.
    pub fn update(&self, update: Update) {
        let _ = self.commands.send(Command::Update(update));
    }

    /// Clears the activity and stops the thread, waiting at most `grace`.
    pub fn shutdown(self, grace: Duration) {
        let (done, finished) = mpsc::channel();
        if self.commands.send(Command::Quit(done)).is_ok() && finished.recv_timeout(grace).is_err()
        {
            log::warn!("the Discord activity was not cleared before exit");
        }
    }
}

struct Worker {
    connector: Connector,
    retry: Duration,
    ipc: Option<Ipc>,
    shown: Option<Presence>,
    next_attempt: Instant,
}

impl Worker {
    fn new(connector: Connector, retry: Duration) -> Self {
        Self {
            connector,
            retry,
            ipc: None,
            shown: None,
            next_attempt: Instant::now(),
        }
    }

    fn run(mut self, mut watching: Watching, commands: &Receiver<Command>) {
        let mut due: Option<Instant> = None;
        let mut refresh = Instant::now() + self.retry;
        loop {
            let deadline = due.map_or(refresh, |due| due.min(refresh));
            match commands.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(Command::Update(update)) => {
                    if watching.apply(&update) && due.is_none() {
                        due = Some(Instant::now() + SETTLE);
                    }
                }
                Ok(Command::Quit(done)) => {
                    self.leave();
                    let _ = done.send(());
                    return;
                }
                Err(RecvTimeoutError::Disconnected) => {
                    self.leave();
                    return;
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            let now = Instant::now();
            let tick = refresh <= now;
            if due.is_some_and(|due| due <= now) || tick {
                due = None;
                refresh = now + self.retry;
                self.sync(&watching, tick);
            }
        }
    }

    /// Shows what `watching` calls for. On a refresh `tick`, the activity
    /// shown is sent again even unchanged, so a Discord that restarted since
    /// gets it back.
    fn sync(&mut self, watching: &Watching, tick: bool) {
        let Some(presence) = watching.presence(unix_now()) else {
            self.leave();
            self.disconnect();
            return;
        };
        let resend = tick && self.shown.is_some();
        if !resend && !differs(self.shown.as_ref(), Some(&presence)) {
            return;
        }
        if self.ipc.is_none() {
            if Instant::now() < self.next_attempt {
                return;
            }
            self.next_attempt = Instant::now() + self.retry;
            match (self.connector)().and_then(Ipc::handshake) {
                Ok(ipc) => self.ipc = Some(ipc),
                Err(error) => {
                    log::debug!("cannot reach Discord: {error}");
                    return;
                }
            }
        }
        let Some(ipc) = self.ipc.as_mut() else { return };
        match ipc.set_activity(Some(&presence)) {
            Ok(()) => self.shown = Some(presence),
            Err(error) => {
                log::warn!("Discord did not take the activity: {error}");
                self.ipc = None;
                self.shown = None;
            }
        }
    }

    /// Closes the connection while nothing is shown; the next activity
    /// connects again at once.
    fn disconnect(&mut self) {
        if self.ipc.take().is_some() {
            self.next_attempt = Instant::now();
        }
    }

    /// Clears the activity shown, if any.
    fn leave(&mut self) {
        if self.shown.take().is_none() {
            return;
        }
        if let Some(ipc) = self.ipc.as_mut()
            && let Err(error) = ipc.set_activity(None)
        {
            log::debug!("cannot clear the Discord activity: {error}");
            self.ipc = None;
        }
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
}

// The fakes listen on Unix sockets.
#[cfg(unix)]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::DISCORD_APP_ID;
    use crate::fixtures::{loading, ready};
    use crate::ipc::{OP_FRAME, OP_HANDSHAKE, WATCHING};
    use serde_json::{Value, json};
    use std::io::{Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const WAIT: Duration = Duration::from_secs(5);
    /// Forwarded by the fakes when the app closes the connection.
    const HUNG_UP: u32 = u32::MAX;

    fn read_frame(stream: &mut UnixStream) -> Option<(u32, Value)> {
        let mut header = [0; 8];
        stream.read_exact(&mut header).ok()?;
        let opcode = u32::from_le_bytes(header[..4].try_into().ok()?);
        let length = u32::from_le_bytes(header[4..].try_into().ok()?);
        let mut body = vec![0; length as usize];
        stream.read_exact(&mut body).ok()?;
        Some((opcode, serde_json::from_slice(&body).ok()?))
    }

    fn write_frame(stream: &mut UnixStream, opcode: u32, payload: &Value) {
        let body = serde_json::to_vec(payload).unwrap();
        let mut frame = opcode.to_le_bytes().to_vec();
        frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
        frame.extend_from_slice(&body);
        stream.write_all(&frame).unwrap();
    }

    /// A fake Discord: forwards every frame received, answers as Discord does.
    fn fake_discord(dir: &Path, refuse: bool) -> Receiver<(u32, Value)> {
        let listener = UnixListener::bind(dir.join("discord-ipc-0")).unwrap();
        let (frames, received) = mpsc::channel();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                while let Some((opcode, payload)) = read_frame(&mut stream) {
                    let answer = if opcode == OP_HANDSHAKE {
                        json!({ "cmd": "DISPATCH", "evt": "READY", "data": { "v": 1 } })
                    } else if refuse {
                        json!({ "cmd": payload["cmd"], "evt": "ERROR", "nonce": payload["nonce"],
                                "data": { "code": 4000, "message": "bad" } })
                    } else {
                        json!({ "cmd": payload["cmd"], "evt": null, "nonce": payload["nonce"] })
                    };
                    write_frame(&mut stream, OP_FRAME, &answer);
                    if frames.send((opcode, payload)).is_err() {
                        return;
                    }
                }
                if frames.send((HUNG_UP, Value::Null)).is_err() {
                    return;
                }
            }
        });
        received
    }

    /// A fake Discord that quits after showing the first activity, as when the user closes it.
    fn short_lived_discord(dir: &Path) -> Receiver<(u32, Value)> {
        let socket = dir.join("discord-ipc-0");
        let listener = UnixListener::bind(&socket).unwrap();
        let (frames, received) = mpsc::channel();
        thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            while let Some((opcode, payload)) = read_frame(&mut stream) {
                let answer = if opcode == OP_HANDSHAKE {
                    json!({ "cmd": "DISPATCH", "evt": "READY", "data": { "v": 1 } })
                } else {
                    json!({ "cmd": payload["cmd"], "evt": null, "nonce": payload["nonce"] })
                };
                write_frame(&mut stream, OP_FRAME, &answer);
                let shown = opcode == OP_FRAME;
                let _ = frames.send((opcode, payload));
                if shown {
                    break;
                }
            }
            drop(listener);
            let _ = std::fs::remove_file(&socket);
            let _ = stream.shutdown(std::net::Shutdown::Both);
            let _ = frames.send((HUNG_UP, Value::Null));
        });
        received
    }

    fn start(dir: &Path, enabled: bool, retry: Duration) -> (Discord, Arc<AtomicUsize>) {
        let attempts = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&attempts);
        let dirs = vec![dir.to_path_buf()];
        let connector: Connector = Box::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
            connect(&dirs)
        });
        (
            Discord::start_with(enabled, connector, retry).unwrap(),
            attempts,
        )
    }

    fn play(discord: &Discord) {
        for update in [Update::Active(true), loading(), ready()] {
            discord.update(update);
        }
    }

    #[test]
    fn shows_then_clears_the_activity() {
        let dir = tempfile::tempdir().unwrap();
        let frames = fake_discord(dir.path(), false);
        let (discord, _) = start(dir.path(), true, RETRY);
        play(&discord);

        let (opcode, hello) = frames.recv_timeout(WAIT).unwrap();
        assert_eq!(opcode, OP_HANDSHAKE);
        assert_eq!(hello["client_id"], DISCORD_APP_ID);
        let (_, set) = frames.recv_timeout(WAIT).unwrap();
        assert_eq!(set["cmd"], "SET_ACTIVITY");
        assert_eq!(set["args"]["activity"]["details"], "Les Veilleurs");
        assert_eq!(set["args"]["activity"]["type"], WATCHING);

        discord.update(Update::Paused(true));
        let (_, paused) = frames.recv_timeout(WAIT).unwrap();
        assert_eq!(
            paused["args"]["activity"]["state"],
            "S02E05 · The Pact · Paused"
        );

        discord.update(Update::Active(false));
        let (_, clear) = frames.recv_timeout(WAIT).unwrap();
        assert_eq!(clear["cmd"], "SET_ACTIVITY");
        assert!(clear["args"].get("activity").is_none());
        discord.shutdown(WAIT);
    }

    #[test]
    fn a_resume_point_is_sent_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let frames = fake_discord(dir.path(), false);
        let (discord, _) = start(dir.path(), true, RETRY);
        play(&discord);
        frames.recv_timeout(WAIT).unwrap();
        frames.recv_timeout(WAIT).unwrap();

        discord.update(Update::Position(Duration::from_secs(600)));
        let (_, resumed) = frames.recv_timeout(Duration::from_secs(3)).unwrap();
        let start = resumed["args"]["activity"]["timestamps"]["start"]
            .as_i64()
            .unwrap();
        let elapsed = unix_now() * 1000 - start;
        assert!(
            (598_000..=603_000).contains(&elapsed),
            "{elapsed} ms elapsed"
        );
        discord.shutdown(WAIT);
    }

    #[test]
    fn turning_off_clears_the_activity() {
        let dir = tempfile::tempdir().unwrap();
        let frames = fake_discord(dir.path(), false);
        let (discord, _) = start(dir.path(), true, RETRY);
        play(&discord);
        frames.recv_timeout(WAIT).unwrap();
        frames.recv_timeout(WAIT).unwrap();

        discord.update(Update::Enabled(false));
        let (_, clear) = frames.recv_timeout(WAIT).unwrap();
        assert!(clear["args"].get("activity").is_none());
        discord.shutdown(WAIT);
    }

    #[test]
    fn exiting_clears_the_activity() {
        let dir = tempfile::tempdir().unwrap();
        let frames = fake_discord(dir.path(), false);
        let (discord, _) = start(dir.path(), true, RETRY);
        play(&discord);
        frames.recv_timeout(WAIT).unwrap();
        frames.recv_timeout(WAIT).unwrap();

        discord.shutdown(WAIT);
        let (_, clear) = frames.recv_timeout(WAIT).unwrap();
        assert!(clear["args"].get("activity").is_none());
    }

    #[test]
    fn off_never_connects() {
        let dir = tempfile::tempdir().unwrap();
        let frames = fake_discord(dir.path(), false);
        let (discord, attempts) = start(dir.path(), false, Duration::from_millis(50));
        play(&discord);
        thread::sleep(Duration::from_millis(500));
        assert_eq!(attempts.load(Ordering::SeqCst), 0);
        assert!(frames.try_recv().is_err());
        discord.shutdown(WAIT);
    }

    #[test]
    fn a_missing_discord_is_looked_for_quietly_at_each_retry() {
        let dir = tempfile::tempdir().unwrap();
        let (discord, attempts) = start(dir.path(), true, Duration::from_millis(200));
        play(&discord);
        thread::sleep(Duration::from_millis(1100));
        let tried = attempts.load(Ordering::SeqCst);
        assert!((3..=7).contains(&tried), "{tried} attempts");

        let frames = fake_discord(dir.path(), false);
        let (opcode, _) = frames.recv_timeout(WAIT).unwrap();
        assert_eq!(opcode, OP_HANDSHAKE);
        let (_, set) = frames.recv_timeout(WAIT).unwrap();
        assert_eq!(set["cmd"], "SET_ACTIVITY");
        discord.shutdown(WAIT);
    }

    #[test]
    fn the_activity_comes_back_after_discord_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let frames = short_lived_discord(dir.path());
        let (discord, _) = start(dir.path(), true, Duration::from_millis(200));
        play(&discord);
        // Paused, the activity has no times that drift and would be sent again anyway.
        discord.update(Update::Paused(true));
        assert_eq!(frames.recv_timeout(WAIT).unwrap().0, OP_HANDSHAKE);
        assert_eq!(frames.recv_timeout(WAIT).unwrap().0, OP_FRAME);
        assert_eq!(frames.recv_timeout(WAIT).unwrap().0, HUNG_UP);

        let frames = fake_discord(dir.path(), false);
        let (opcode, _) = frames.recv_timeout(WAIT).unwrap();
        assert_eq!(opcode, OP_HANDSHAKE);
        let (_, set) = frames.recv_timeout(WAIT).unwrap();
        assert_eq!(
            set["args"]["activity"]["state"],
            "S02E05 · The Pact · Paused"
        );
        discord.shutdown(WAIT);
    }

    #[test]
    fn the_connection_closes_while_nothing_plays() {
        let dir = tempfile::tempdir().unwrap();
        let frames = fake_discord(dir.path(), false);
        let (discord, attempts) = start(dir.path(), true, RETRY);
        play(&discord);
        frames.recv_timeout(WAIT).unwrap();
        frames.recv_timeout(WAIT).unwrap();

        discord.update(Update::Stopped);
        let (_, clear) = frames.recv_timeout(WAIT).unwrap();
        assert!(clear["args"].get("activity").is_none());
        assert_eq!(frames.recv_timeout(WAIT).unwrap().0, HUNG_UP);

        discord.update(loading());
        discord.update(ready());
        let (opcode, _) = frames.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(opcode, OP_HANDSHAKE);
        let (_, set) = frames.recv_timeout(WAIT).unwrap();
        assert_eq!(set["cmd"], "SET_ACTIVITY");
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        discord.shutdown(WAIT);
    }

    #[test]
    fn a_refused_activity_is_tried_again_later() {
        let dir = tempfile::tempdir().unwrap();
        let frames = fake_discord(dir.path(), true);
        let (discord, attempts) = start(dir.path(), true, Duration::from_millis(200));
        play(&discord);
        frames.recv_timeout(WAIT).unwrap();
        frames.recv_timeout(WAIT).unwrap();
        thread::sleep(Duration::from_millis(700));
        assert!(attempts.load(Ordering::SeqCst) >= 2);
        discord.shutdown(WAIT);
    }
}
