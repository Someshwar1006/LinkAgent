//! The background process. It sleeps until the socket, the reminder timer or D-Bus wakes it.
use crate::agent::{Agent, Reply, Request};
use crate::devices::Device;
use crate::lan::{Config, Lan, Msg};
use crate::paths::Paths;
use crate::relay::{Relay, Setup};
use crate::reminders::{pretty, zoned};
use crate::seen::Seen;
use crate::timeparse::When;
use futures_util::StreamExt;
use jiff::{ToSpan, Zoned};
use linkagent_core::mail::{self, Age, Letter};
use linkagent_core::{unhex, ToLaptop, ToPhone};
use std::collections::HashMap;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::time::Instant;
use tokio::io::unix::AsyncFd;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::signal::unix::{signal, SignalKind};
use tokio::sync::{mpsc, oneshot};
use zbus::{message::Type, Connection, MatchRule, MessageStream};

const NOTIFY: &str = "org.freedesktop.Notifications";
const MAX_REQUEST: u64 = 16 * 1024;
const MAX_TEXT: usize = 2000;
const DAY: u32 = 86400;

/// Wall-clock timer. It also wakes when the clock is changed, and right after resume if overdue.
struct Alarm(AsyncFd<OwnedFd>);

impl Alarm {
    fn new() -> io::Result<Alarm> {
        // SAFETY: timerfd_create returns a fresh descriptor that we own from here on.
        let fd = unsafe { libc::timerfd_create(libc::CLOCK_REALTIME, libc::TFD_NONBLOCK | libc::TFD_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the OwnedFd stays inside the AsyncFd and is never closed or swapped before it.
        Ok(Alarm(unsafe { AsyncFd::register(OwnedFd::from_raw_fd(fd)) }?))
    }

    fn set(&self, at: Option<i64>) -> io::Result<()> {
        // SAFETY: zeroed itimerspec is valid and the descriptor is ours.
        let mut spec: libc::itimerspec = unsafe { std::mem::zeroed() };
        // Zero would disarm the timer. Far in the future still reports clock changes.
        spec.it_value.tv_sec = at.unwrap_or(i32::MAX as i64 * 4).max(1);
        let flags = libc::TFD_TIMER_ABSTIME | libc::TFD_TIMER_CANCEL_ON_SET;
        let r = unsafe { libc::timerfd_settime(self.0.get_ref().as_raw_fd(), flags, &spec, std::ptr::null_mut()) };
        // ECANCELED only says the clock was set since the last read; the timer is armed.
        match io::Error::last_os_error() {
            e if r < 0 && e.raw_os_error() != Some(libc::ECANCELED) => Err(e),
            _ => Ok(()),
        }
    }

    async fn ring(&self) {
        let Ok(mut g) = self.0.readable().await else { return };
        let mut b = [0u8; 8];
        // Both a normal expiry and ECANCELED (clock changed) mean "look again".
        // SAFETY: reads 8 bytes into an 8-byte buffer.
        unsafe { libc::read(self.0.get_ref().as_raw_fd(), b.as_mut_ptr().cast(), 8) };
        g.clear_ready();
    }
}

async fn signals(c: &Connection) -> zbus::Result<MessageStream> {
    let rule = MatchRule::builder().msg_type(Type::Signal).interface(NOTIFY)?.build();
    MessageStream::for_match_rule(rule, c, None).await
}

enum Press {
    Button(u32, String),
    Closed(u32),
}

async fn press(s: &mut Option<MessageStream>) -> Option<Press> {
    let Some(stream) = s else { return std::future::pending().await };
    let Some(msg) = stream.next().await else {
        *s = None;
        return None;
    };
    let msg = msg.ok()?;
    let h = msg.header();
    match h.member()?.as_str() {
        "ActionInvoked" => msg.body().deserialize::<(u32, String)>().ok().map(|(i, a)| Press::Button(i, a)),
        "NotificationClosed" => msg.body().deserialize::<(u32, u32)>().ok().map(|(i, _)| Press::Closed(i)),
        _ => None,
    }
}

async fn serve(stream: UnixStream, tx: mpsc::Sender<Msg>) -> io::Result<()> {
    let (r, mut w) = stream.into_split();
    let mut line = String::new();
    BufReader::new(r.take(MAX_REQUEST)).read_line(&mut line).await?;
    let reply = match serde_json::from_str::<Request>(&line) {
        Ok(req) => {
            let (otx, orx) = oneshot::channel();
            let _ = tx.send(Msg::Call(req, "cli".into(), otx)).await;
            orx.await.unwrap_or(Reply { ok: false, msg: "The agent is stopping.".into() })
        }
        Err(e) => Reply { ok: false, msg: format!("Bad request: {e}") },
    };
    w.write_all(format!("{}\n", serde_json::to_string(&reply)?).as_bytes()).await
}

fn status(a: &Agent, lan: &Lan, relay: &str, since: Instant) -> String {
    let rss = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let rss = rss.lines().find_map(|l| l.strip_prefix("VmRSS:")).unwrap_or("?").trim().to_string();
    let next = a.store.next_due().map_or("none".into(), |d| pretty(d, &Zoned::now()));
    format!(
        "Running, pid {}, up {} min, memory {rss}\nReminders: {}, next: {next}\nPhones: {}, local network: {}\nRelay: {relay}\nFolder: {}",
        std::process::id(),
        since.elapsed().as_secs() / 60,
        a.store.list.len(),
        a.devices.borrow().list.len(),
        lan.state(),
        a.paths.root.display()
    )
}

/// The parts of the agent that deal with phones.
struct Phones {
    agent: Agent,
    lan: Lan,
    relay: Option<Relay>,
    setup: Option<Setup>,
    seen: Seen,
    ttl: i64,
}

impl Phones {
    /// Connected to the relay only while there is a phone to talk to.
    fn sync_relay(&mut self, tx: &mpsc::Sender<Msg>) {
        let d = self.agent.devices.borrow();
        match (&self.relay, &self.setup) {
            // Stays connected after the last phone is removed until the relay has locked it out as well.
            (Some(r), _) => r.sync(&d),
            (None, Some(s)) if !d.list.is_empty() => self.relay = Some(Relay::start(s.clone(), &d, tx.clone())),
            _ => {}
        }
    }

    fn relay_state(&self) -> &'static str {
        match (&self.relay, &self.setup) {
            (Some(r), _) => r.state(),
            (None, Some(_)) => "off (no phone paired)",
            _ => "not set up, so phones only work on the same network",
        }
    }

    /// Runs a phone's command, at most once per id.
    async fn command(&mut self, d: &Device, id: &str, text: String) -> Reply {
        let source = format!("phone:{}", d.name);
        if id.is_empty() || id.len() > 64 || text.len() > MAX_TEXT {
            return Reply { ok: false, msg: "That command is too long.".into() };
        }
        let key = format!("{}:{id}", d.id);
        match self.seen.check(&key, Zoned::now().timestamp().as_second()) {
            Ok(None) => {}
            Ok(Some(earlier)) => {
                self.agent.log(&source, &text, false, "rejected: this command id was already used");
                return earlier;
            }
            Err(e) => return Reply { ok: false, msg: format!("Could not save: {e}") },
        }
        let r = self.agent.handle(Request::Do { text }, &source).await;
        self.seen.answered(&key, &r);
        r
    }

    fn send(&self, d: &Device, ttl: u32, msg: ToPhone) -> Result<(), String> {
        let relay = self.relay.as_ref().ok_or("The relay is not set up. See README.md.")?;
        let to = unhex(&d.key).map_err(|e| e.to_string())?;
        let letter = Letter { at: Zoned::now().timestamp().as_second(), ttl: ttl as i64, msg };
        let sealed = mail::seal(&self.agent.devices.borrow().own.private, &to, &letter).map_err(|e| e.to_string())?;
        relay.mail(&d.id, ttl, &sealed);
        Ok(())
    }

    async fn mail(&mut self, from: &str, sealed: &[u8]) {
        let source = format!("relay:{from}");
        let d = self.agent.devices.borrow().list.iter().find(|d| d.id == from).cloned();
        let Some(d) = d else { return self.agent.log(&source, "", false, "rejected: unknown device") };
        let letter = unhex(&d.key).and_then(|k| mail::open::<ToLaptop>(&self.agent.devices.borrow().own.private, &k, sealed));
        let letter = match letter {
            Ok(l) => l,
            Err(_) => return self.agent.log(&source, "", false, "rejected: not sealed by that phone"),
        };
        let age = letter.age(Zoned::now().timestamp().as_second(), self.ttl);
        let answer = match (letter.msg, age) {
            (ToLaptop::Ping { id }, _) => self.lan.shared.pong(id, &d),
            (ToLaptop::Do { id, text, .. }, Age::Fresh) => {
                let r = self.command(&d, &id, text).await;
                ToPhone::Result { id, ok: r.ok, msg: r.msg }
            }
            (ToLaptop::Do { id, text, .. }, age) => {
                let (why, msg) = match age {
                    Age::Expired => ("expired", "Expired: the laptop got this too late, so it did not run."),
                    _ => {
                        ("sent in the future", "Not run: the phone's clock is ahead of the laptop's. Set both to automatic time.")
                    }
                };
                self.agent.log(&format!("phone:{}", d.name), &text, false, &format!("rejected: {why}"));
                ToPhone::Result { id, ok: false, msg: msg.into() }
            }
        };
        if let Err(e) = self.send(&d, DAY, answer) {
            eprintln!("relay: {e}");
        }
    }

    fn tell(&self, text: &str) -> Reply {
        let list = self.agent.devices.borrow().list.clone();
        if list.is_empty() {
            return Reply { ok: false, msg: "No phone is paired. Pair one with: ./linkagent pair".into() };
        }
        let mut id = linkagent_core::hex(&linkagent_core::random());
        id.truncate(32);
        for d in &list {
            let m = ToPhone::Notice { id: id.clone(), title: "Message from your laptop".into(), text: text.into() };
            if let Err(msg) = self.send(d, DAY, m) {
                return Reply { ok: false, msg };
            }
        }
        let names: Vec<_> = list.iter().map(|d| d.name.as_str()).collect();
        let msg = match self.relay_state() {
            "connected" => format!("Sent to {}", names.join(", ")),
            _ => format!("Will be sent to {} when the relay is reachable", names.join(", ")),
        };
        self.agent.log("cli", "tell", true, &msg);
        Reply { ok: true, msg }
    }
}

/// `ready` is called once the socket accepts connections.
pub async fn run(paths: Paths, ready: impl FnOnce()) -> io::Result<()> {
    let since = Instant::now();
    let sock = paths.socket();
    let _ = std::fs::remove_file(&sock);
    let listener = UnixListener::bind(crate::short_path(&sock)?.1)?;
    std::fs::set_permissions(&sock, PermissionsExt::from_mode(0o600))?;
    let config = Config::load(&paths)?;
    let setup = Setup::load(&paths)?;
    let seen = Seen::load(paths.root.join("data/seen.jsonl"), Zoned::now().timestamp().as_second())?;
    let agent = Agent::new(paths)?;
    let lan = Lan::new(&agent.paths, &config, agent.devices.clone(), setup.clone())?;
    let mut p = Phones { agent, lan, relay: None, setup, seen, ttl: config.command_ttl };
    let alarm = Alarm::new()?;
    let (mut term, mut int) = (signal(SignalKind::terminate())?, signal(SignalKind::interrupt())?);
    let (tx, mut rx) = mpsc::channel::<Msg>(8);
    let mut shown: HashMap<u32, String> = HashMap::new();
    let mut presses: Option<MessageStream> = None;
    let mut retry_at: Option<i64> = None;
    ready();

    loop {
        p.lan.sync().await;
        p.sync_relay(&tx);
        let Phones { agent, lan, .. } = &mut p;
        let now = Zoned::now();
        let secs = now.timestamp().as_second();
        if retry_at.is_none_or(|t| secs >= t) {
            retry_at = None;
            for f in agent.store.due(secs) {
                if presses.is_none() && !agent.exec.dry {
                    if let Ok(b) = agent.exec.bus().await {
                        presses = signals(&b).await.ok();
                    }
                }
                let title = if f.missed { format!("Missed reminder ({})", pretty(f.due, &now)) } else { "Reminder".into() };
                let buttons = ["done", "Done", "snooze", "Snooze 10 min"];
                match agent.exec.notify(&title, &f.text, &buttons, true).await {
                    Ok(n) => {
                        shown.insert(n, f.text.clone());
                        agent.log("timer", &f.text, true, if f.missed { "missed, shown late" } else { "fired" });
                        if let Err(e) = agent.store.done(&f.id, &now) {
                            eprintln!("reminders: {e}");
                            retry_at = Some(secs + 60);
                        }
                    }
                    Err(e) => {
                        // Keep the reminder and try again: it must not get lost because the desktop is not up yet.
                        agent.log("timer", &f.text, false, &e);
                        retry_at = Some(secs + 60);
                        presses = None;
                        break;
                    }
                }
            }
        }
        alarm.set(match (retry_at, agent.store.next_due()) {
            (Some(r), Some(d)) => Some(r.max(d)),
            (None, d) => d,
            (r, None) => r,
        })?;

        tokio::select! {
            _ = alarm.ring() => {}
            c = listener.accept() => {
                if let Ok((stream, _)) = c {
                    tokio::task::spawn_local(serve(stream, tx.clone()));
                }
            }
            _ = lan.accept(&tx) => {}
            Some(msg) = rx.recv() => {
                let (req, source, back) = match msg {
                    Msg::RelayEmpty => {
                        if agent.devices.borrow().list.is_empty() {
                            p.relay = None;
                        }
                        continue;
                    }
                    Msg::Call(r, s, b) => (r, s, b),
                    Msg::Remote(d, id, text, back) => {
                        let _ = back.send(p.command(&d, &id, text).await);
                        continue;
                    }
                    Msg::Mail(seq, from, sealed) => {
                        p.mail(&from, &sealed).await;
                        if let Some(r) = &p.relay {
                            r.done(seq);
                        }
                        continue;
                    }
                    Msg::Paired(d) => {
                        agent.log("pairing", &d.name, true, &format!("paired as {}", d.id));
                        // Seen on the desktop too, so a pairing never happens unnoticed.
                        let text = format!("{} can now control this laptop.", d.name);
                        if let Err(e) = agent.exec.notify("Phone paired", &text, &[], false).await {
                            eprintln!("{e}");
                        }
                        continue;
                    }
                };
                let stop = matches!(req, Request::Stop);
                let reply = match req {
                    Request::Status => Reply { ok: true, msg: status(&p.agent, &p.lan, p.relay_state(), since) },
                    Request::Stop => Reply { ok: true, msg: "Stopped".into() },
                    Request::Tell { text } => p.tell(&text),
                    Request::Pair => match lan.start_pairing().await {
                        Ok(msg) => Reply { ok: true, msg },
                        Err(msg) => Reply { ok: false, msg },
                    },
                    Request::PairWait => {
                        lan.wait_pairing(back);
                        continue;
                    }
                    r => agent.handle(r, &source).await,
                };
                let _ = back.send(reply);
                if stop {
                    tokio::task::yield_now().await;
                    break;
                }
            }
            b = press(&mut presses) => match b {
                Some(Press::Button(n, a)) => {
                    if let Some(text) = shown.remove(&n) {
                        if a == "snooze" {
                            let at = Zoned::now().checked_add(10.minutes()).unwrap_or_else(|_| zoned(secs + 600));
                            let r = agent.store.add(When::At(at), text.clone(), &now);
                            agent.log("notification", &text, r.is_ok(), "snoozed 10 min");
                        } else {
                            agent.log("notification", &text, true, "dismissed");
                        }
                    }
                }
                Some(Press::Closed(n)) => {
                    shown.remove(&n);
                }
                None => {}
            },
            _ = term.recv() => break,
            _ = int.recv() => break,
        }
    }
    let _ = std::fs::remove_file(sock);
    Ok(())
}
