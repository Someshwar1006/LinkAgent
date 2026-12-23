//! The background process. It sleeps until the socket, the reminder timer or D-Bus wakes it.
use crate::agent::{Agent, Reply, Request};
use crate::devices::Device;
use crate::lan::{Config, Lan, Msg};
use crate::paths::Paths;
use crate::relay::{Relay, Setup};
use crate::reminders::pretty;
use crate::seen::Seen;
use crate::transfer::Transfers;
use futures_util::StreamExt;
use jiff::Zoned;
use linkagent_core::mail::{self, Age, Letter};
use linkagent_core::remind::{Change, Reminder, SNOOZE, SYNC_TTL};
use linkagent_core::{unhex, Kind, PhoneAct, ToLaptop, ToPhone};
use std::collections::HashMap;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::rc::Rc;
use std::time::Instant;
use tokio::io::unix::AsyncFd;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::signal::unix::{signal, SignalKind};
use tokio::sync::{mpsc, oneshot, Notify};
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

/// Tells when the time zone changes, by watching the file it comes from.
struct TzWatch(Option<(AsyncFd<OwnedFd>, String)>);

impl TzWatch {
    fn new() -> TzWatch {
        // TZ=/some/file is how tests use a zone of their own; normally it is /etc/localtime.
        let file = std::env::var("TZ").ok().filter(|t| t.starts_with('/')).unwrap_or("/etc/localtime".into());
        let file = std::path::Path::new(&file);
        let (Some(dir), Some(name)) = (file.parent(), file.file_name()) else { return TzWatch(None) };
        // SAFETY: a fresh descriptor, owned from here on; the path is a valid C string.
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            return TzWatch(None);
        }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let Ok(path) = std::ffi::CString::new(dir.as_os_str().as_encoded_bytes()) else { return TzWatch(None) };
        let mask = libc::IN_CREATE | libc::IN_MOVED_TO | libc::IN_CLOSE_WRITE | libc::IN_DELETE;
        if unsafe { libc::inotify_add_watch(fd.as_raw_fd(), path.as_ptr(), mask) } < 0 {
            return TzWatch(None);
        }
        // SAFETY: as for the alarm, the descriptor stays inside the AsyncFd.
        TzWatch(unsafe { AsyncFd::register(fd) }.ok().map(|f| (f, name.to_string_lossy().into_owned())))
    }

    /// Waits until the time zone file changes. Other files in its folder change too, and are skipped here.
    async fn changed(&self) {
        while !self.look().await {}
    }

    async fn look(&self) -> bool {
        let Some((fd, name)) = &self.0 else { return std::future::pending().await };
        let Ok(mut g) = fd.readable().await else { return std::future::pending().await };
        let mut b = [0u8; 4096];
        let mut hit = false;
        loop {
            // SAFETY: reads at most the buffer's size into it.
            let n = unsafe { libc::read(fd.get_ref().as_raw_fd(), b.as_mut_ptr().cast(), b.len()) };
            if n <= 0 {
                break;
            }
            let mut at = 0;
            while at + 16 <= n as usize {
                let len = u32::from_ne_bytes(b[at + 12..at + 16].try_into().unwrap()) as usize;
                let raw = &b[at + 16..(at + 16 + len).min(n as usize)];
                hit |= raw.split(|c| *c == 0).next() == Some(name.as_bytes());
                at += 16 + len;
            }
        }
        g.clear_ready();
        hit
    }
}

async fn signals(c: &Connection) -> zbus::Result<MessageStream> {
    let rule = MatchRule::builder().msg_type(Type::Signal).interface(NOTIFY)?.build();
    MessageStream::for_match_rule(rule, c, None).await
}

enum Press {
    Button(u32, String),
    /// With the reason: 2 means the user closed it.
    Closed(u32, u32),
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
        "NotificationClosed" => msg.body().deserialize::<(u32, u32)>().ok().map(|(i, r)| Press::Closed(i, r)),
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
            orx.await.unwrap_or(Reply { ask: None, ok: false, msg: "The agent is stopping.".into() })
        }
        Err(e) => Reply { ask: None, ok: false, msg: format!("Bad request: {e}") },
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

/// What a phone asked for.
enum Job {
    Text(String),
    Change(Change),
    Pick(String, Option<usize>),
    Clip(String),
}

impl Job {
    /// For the action log.
    fn describe(&self) -> String {
        match self {
            Job::Text(t) => t.clone(),
            Job::Pick(ask, _) => format!("answer to question {ask}"),
            Job::Clip(_) => "set the clipboard".into(),
            Job::Change(Change::Add { r }) => format!("add reminder {}: {}", r.id, r.text),
            Job::Change(Change::Cancel { rid }) => format!("cancel reminder {rid}"),
            Job::Change(Change::Done { rid, .. }) => format!("dismiss reminder {rid}"),
            Job::Change(Change::Snooze { rid, .. }) => format!("snooze reminder {rid}"),
        }
    }
}

/// A reminder notification on the desktop.
struct Shown {
    rid: String,
    due: i64,
    text: String,
}

/// Something that rings on a phone.
struct Ring {
    device: Device,
    id: String,
    kind: Kind,
    name: String,
    snooze: bool,
    /// Its desktop notification.
    note: u32,
    /// The phone waiting on the local network for a decision.
    hold: Option<oneshot::Sender<ToPhone>>,
    /// A decision the phone has not picked up over the local network.
    todo: Option<ToPhone>,
    /// Ends live sound.
    stop: Option<Rc<Notify>>,
    at: i64,
}

/// A phone that never says it stopped, perhaps because its battery ran out.
const RING_FOR: i64 = 1200;
/// Calls can be long.
const TALK_FOR: i64 = 6 * 3600;

impl Ring {
    fn over(&self, now: i64) -> bool {
        self.at < now - if matches!(self.kind, Kind::Talking | Kind::Sound) { TALK_FOR } else { RING_FOR }
    }

    fn can(&self, what: PhoneAct) -> bool {
        match what {
            PhoneAct::Stop => self.kind == Kind::Alarm,
            PhoneAct::Snooze => self.kind == Kind::Alarm && self.snooze,
            PhoneAct::Answer | PhoneAct::Hush => self.kind == Kind::Call,
            PhoneAct::Reject => matches!(self.kind, Kind::Call | Kind::Talking),
            PhoneAct::Unlisten => self.kind == Kind::Sound,
            _ => false,
        }
    }
}

/// The names of the buttons on a Ring's notification.
fn pressed(button: &str) -> PhoneAct {
    match button {
        "snooze" => PhoneAct::Snooze,
        "answer" => PhoneAct::Answer,
        "reject" => PhoneAct::Reject,
        "hush" => PhoneAct::Hush,
        "unlisten" => PhoneAct::Unlisten,
        _ => PhoneAct::Stop,
    }
}

/// Late news about ringing helps nobody.
const RING_TTL: i64 = 120;

/// The parts of the agent that deal with phones.
struct Phones {
    agent: Agent,
    lan: Lan,
    relay: Option<Relay>,
    setup: Option<Setup>,
    seen: Seen,
    ttl: i64,
    shown: HashMap<u32, Shown>,
    rung: Vec<Reminder>,
    shared_rev: i64,
    files: Transfers,
    rings: Vec<Ring>,
}

fn act(what: PhoneAct, ring: &str) -> ToPhone {
    let mut id = linkagent_core::hex(&linkagent_core::random());
    id.truncate(32);
    ToPhone::Act { id, act: what, ring: ring.into() }
}

impl Phones {
    /// Whether a message with this id is new. What comes through the relay could be sent twice.
    fn first(&mut self, d: &Device, id: &str) -> bool {
        let key = format!("{}:{id}", d.id);
        let new =
            !id.is_empty() && id.len() <= 64 && matches!(self.seen.check(&key, Zoned::now().timestamp().as_second()), Ok(None));
        if new {
            self.seen.answered(&key, &Reply { ask: None, ok: true, msg: String::new() });
        }
        new
    }

    /// News from a phone about ringing. `back` is there when the phone waits for a decision.
    async fn news(&mut self, d: &Device, m: ToLaptop, back: Option<oneshot::Sender<ToPhone>>) {
        let now = Zoned::now().timestamp().as_second();
        self.rings.retain(|r| !r.over(now));
        let source = format!("phone:{}", d.name);
        let short = |s: &str| s.chars().filter(|c| !c.is_control()).take(200).collect::<String>();
        match m {
            ToLaptop::Ringing { id, name, kind, snooze } => {
                let mut i = self.rings.iter().position(|r| r.device.id == d.id && r.id == id);
                if i.is_none() && self.rings.len() < 10 && self.first(d, &id) {
                    let name = short(&name);
                    let buttons: &[&str] = match kind {
                        Kind::Alarm if snooze => &["stop", "Stop", "snooze", "Snooze"],
                        Kind::Alarm => &["stop", "Stop"],
                        Kind::Call => &["answer", "Answer", "reject", "Reject", "hush", "Mute"],
                        Kind::Talking => &["reject", "Hang up"],
                        // Comes as its own message, not as news.
                        Kind::Sound => &[],
                    };
                    let title = match kind {
                        Kind::Alarm => format!("Ringing on {}", d.name),
                        Kind::Call => format!("Call on {}", d.name),
                        Kind::Talking => format!("On a call, on {}", d.name),
                        Kind::Sound => String::new(),
                    };
                    let mut text = name.clone();
                    if kind == Kind::Talking {
                        text += &format!(", since {}\n{}", Zoned::now().strftime("%H:%M"), self.agent.exec.call_sound().await);
                    }
                    let shown = self.agent.exec.notify(&title, &text, buttons, true).await;
                    self.agent.log(&source, "ringing", shown.is_ok(), shown.as_ref().map_or_else(|e| e.as_str(), |_| &name));
                    let note = shown.unwrap_or(0);
                    i = Some(self.rings.len());
                    self.rings.push(Ring {
                        device: d.clone(),
                        id: id.clone(),
                        kind,
                        name,
                        snooze,
                        note,
                        hold: None,
                        todo: None,
                        stop: None,
                        at: now,
                    });
                }
                let Some(back) = back else { return };
                match i.map(|i| &mut self.rings[i]) {
                    Some(r) => match r.todo.take() {
                        Some(m) => drop(back.send(m)),
                        None => r.hold = Some(back),
                    },
                    // Over already, as far as the laptop knows.
                    None => drop(back.send(ToPhone::Act { id: String::new(), act: PhoneAct::Wait, ring: id })),
                }
            }
            ToLaptop::Quiet { id } => {
                if let Some(i) = self.rings.iter().position(|r| r.device.id == d.id && r.id == id) {
                    let r = self.rings.remove(i);
                    self.agent.exec.close(r.note).await;
                    let how = match r.kind {
                        Kind::Talking => format!("call with {} ended after {} min", r.name, (now - r.at) / 60),
                        _ => format!("{} stopped", r.name),
                    };
                    self.agent.log(&source, "ringing", true, &how);
                }
                if let Some(b) = back {
                    let _ = b.send(ToPhone::Result { id, ok: true, msg: String::new(), ask: None });
                }
            }
            ToLaptop::Said { id, text } => {
                if self.first(d, &id) {
                    let text = short(&text);
                    self.agent.log(&source, "says", true, &text);
                    if let Err(e) = self.agent.exec.notify(&d.name, &text, &[], false).await {
                        eprintln!("{e}");
                    }
                }
                if let Some(b) = back {
                    let _ = b.send(ToPhone::Result { id, ok: true, msg: String::new(), ask: None });
                }
            }
            _ => unreachable!("only news comes here"),
        }
    }

    /// A phone wants to play live sound here. The notification stays as long as it does.
    async fn sound(&mut self, d: Device, id: String, name: String) -> Result<Rc<Notify>, String> {
        if self.rings.iter().any(|r| r.kind == Kind::Sound) {
            return Err("The laptop already plays sound from a phone.".into());
        }
        let name: String = name.chars().filter(|c| !c.is_control()).take(100).collect();
        let title = format!("Playing sound from {}", d.name);
        let note = self.agent.exec.notify(&title, &name, &["unlisten", "Stop"], true).await?;
        self.agent.log(&format!("phone:{}", d.name), "live sound", true, &format!("started: {name}"));
        let stop = Rc::new(Notify::new());
        let at = Zoned::now().timestamp().as_second();
        self.rings.push(Ring {
            device: d,
            id,
            kind: Kind::Sound,
            name,
            snooze: false,
            note,
            hold: None,
            todo: None,
            stop: Some(stop.clone()),
            at,
        });
        Ok(stop)
    }

    async fn sound_over(&mut self, d: Device, id: String, why: String) {
        if let Some(i) = self.rings.iter().position(|r| r.device.id == d.id && r.id == id) {
            let note = self.rings.remove(i).note;
            self.agent.exec.close(note).await;
        }
        self.agent.log(&format!("phone:{}", d.name), "live sound", true, &why);
        if !why.starts_with("Stopped") {
            if let Err(e) = self.agent.exec.notify(&format!("Sound from {} ended", d.name), &why, &[], false).await {
                eprintln!("{e}");
            }
        }
    }

    /// Stop or Snooze was chosen for a ringing.
    fn decide(&mut self, i: usize, what: PhoneAct) {
        let r = &mut self.rings[i];
        if let Some(s) = &r.stop {
            return s.notify_one();
        }
        let m = act(what, &r.id);
        if let Some(h) = r.hold.take() {
            if h.send(m.clone()).is_ok() {
                return;
            }
        }
        r.todo = Some(m.clone());
        let d = r.device.clone();
        if self.relay.is_some() {
            // The same id both ways, so it counts once.
            if let Err(e) = self.send(&d, RING_TTL as u32, m) {
                eprintln!("relay: {e}");
            }
        }
    }

    /// "find my phone", "stop alarm" and so on. The laptop cannot call a phone on the local network, so this needs
    /// the relay, unless the phone rings and is waiting for a decision.
    fn tell_to(&mut self, what: PhoneAct) -> Reply {
        let fail = |msg: &str| Reply { ask: None, ok: false, msg: msg.into() };
        let list = self.agent.devices.borrow().list.clone();
        let names = list.iter().map(|d| d.name.as_str()).collect::<Vec<_>>().join(", ");
        if list.is_empty() {
            return fail("No phone is paired. Pair one with: ./linkagent pair");
        }
        if !matches!(what, PhoneAct::Find | PhoneAct::Mute | PhoneAct::Unmute | PhoneAct::Listen) {
            let now = Zoned::now().timestamp().as_second();
            self.rings.retain(|r| !r.over(now));
            let hits: Vec<usize> = (0..self.rings.len()).filter(|i| self.rings[*i].can(what)).collect();
            if !hits.is_empty() {
                hits.iter().for_each(|i| self.decide(*i, what));
                if what == PhoneAct::Unlisten {
                    return Reply { ask: None, ok: true, msg: "Stopped.".into() };
                }
                let done = match what {
                    PhoneAct::Stop => "stop",
                    PhoneAct::Snooze => "snooze",
                    PhoneAct::Answer => "answer",
                    PhoneAct::Hush => "stop ringing",
                    _ => "end the call",
                };
                return Reply { ask: None, ok: true, msg: format!("Told the phone to {done}.") };
            }
        }
        if matches!(what, PhoneAct::Answer | PhoneAct::Reject | PhoneAct::Hush) {
            return fail("No phone has reported a call.");
        }
        if what == PhoneAct::Unlisten {
            return fail("No sound from a phone is playing.");
        }
        if self.relay.is_none() {
            return fail(match what {
                PhoneAct::Stop | PhoneAct::Snooze => "No phone has reported an alarm that can do that.",
                _ => "The laptop can only call the phone through the relay, which is not set up yet. See \"Away from home\" in README.md.",
            });
        }
        for d in &list {
            if let Err(e) = self.send(d, RING_TTL as u32, act(what, "")) {
                return fail(&e);
            }
        }
        let msg = match what {
            _ if self.relay_state() != "connected" => {
                format!("The relay cannot be reached now. {names} gets this if it is back within two minutes.")
            }
            PhoneAct::Find => format!("Asked {names} to ring. A notification appears here once it does."),
            PhoneAct::Listen => {
                format!("Asked {names}. Somebody has to allow it there each time, on the same network as the laptop.")
            }
            PhoneAct::Mute | PhoneAct::Unmute => format!("Asked {names}. A notification appears here once it is done."),
            _ => format!("No alarm was reported, but asked {names} anyway."),
        };
        Reply { ask: None, ok: true, msg }
    }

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

    /// Does `job` for a phone, at most once per id: a repeat gets the first answer again.
    async fn once(&mut self, d: &Device, id: &str, job: Job) -> Reply {
        let source = format!("phone:{}", d.name);
        if id.is_empty() || id.len() > 64 {
            return Reply { ask: None, ok: false, msg: "That message has no valid id.".into() };
        }
        let key = format!("{}:{id}", d.id);
        match self.seen.check(&key, Zoned::now().timestamp().as_second()) {
            Ok(None) => {}
            Ok(Some(earlier)) => {
                self.agent.log(&source, &job.describe(), false, "rejected: this id was already used");
                return earlier;
            }
            Err(e) => return Reply { ask: None, ok: false, msg: format!("Could not save: {e}") },
        }
        let mut r = match job {
            Job::Text(text) if text.len() > MAX_TEXT => Reply { ask: None, ok: false, msg: "That command is too long.".into() },
            Job::Text(text) => self.agent.handle(Request::Do { text }, &source).await,
            Job::Change(c) => self.change(d, c).await,
            Job::Pick(ask, n) => self.agent.handle(Request::Pick { ask, n }, &source).await,
            Job::Clip(text) => self.agent.handle(Request::Clip { text }, &source).await,
        };
        if let Some(p) = self.agent.outbox.take() {
            // Approved on this phone, which now comes and gets it.
            if let Err(e) = self.files.offer(&d.id, &p, true, Zoned::now().timestamp().as_second()) {
                r = Reply { ask: None, ok: false, msg: e };
            }
        }
        if let Some(a) = self.agent.for_phones.take() {
            r = self.tell_to(a);
        }
        self.seen.answered(&key, &r);
        r
    }

    /// Parts of files. Only over the local network, where the encrypted connection already rules out repeats.
    async fn transfer(&mut self, d: &Device, m: ToLaptop, now: i64) -> ToPhone {
        let source = format!("phone:{}", d.name);
        let (id, ok, msg) = match m {
            ToLaptop::Get { id, at } => match self.files.get(&d.id, &id, at, now) {
                Ok(data) => return ToPhone::Part { id, data },
                Err(e) => (id, false, e),
            },
            ToLaptop::Drop { id, got } => {
                if let Some(name) = self.files.take(&d.id, &id) {
                    self.agent.log(&source, &format!("receive {name}"), got, if got { "sent" } else { "declined" });
                }
                (id, true, String::new())
            }
            ToLaptop::Put { id, name, size, at, data } => match self.files.put(&d.id, &id, &name, size, at, &data, now) {
                Ok(None) => (id, true, String::new()),
                Ok(Some(p)) => {
                    let p = p.strip_prefix(&self.agent.paths.root).unwrap_or(&p).display().to_string();
                    let msg = format!("Saved on the laptop as {p}");
                    self.agent.log(&source, "send a file", true, &msg);
                    if let Err(e) = self.agent.exec.notify(&format!("File from {}", d.name), &p, &[], false).await {
                        eprintln!("{e}");
                    }
                    (id, true, msg)
                }
                Err(e) => {
                    self.agent.log(&source, "send a file", false, &e);
                    (id, false, e)
                }
            },
            _ => unreachable!("only parts of files come here"),
        };
        ToPhone::Result { id, ok, msg, ask: None }
    }

    /// Offers a file to all phones, or the one named. They are told through the relay if there is one.
    fn offer(&mut self, path: &std::path::Path, to: Option<&str>) -> Reply {
        let list = self.agent.devices.borrow().list.clone();
        let list: Vec<_> = list.into_iter().filter(|d| to.is_none_or(|t| d.id == t || d.name.eq_ignore_ascii_case(t))).collect();
        let r = if list.is_empty() {
            Err("No such phone is paired. See: ./linkagent devices".to_string())
        } else {
            let now = Zoned::now().timestamp().as_second();
            let offers: Result<Vec<_>, _> = list.iter().map(|d| self.files.offer(&d.id, path, false, now)).collect();
            offers.map(|o| {
                let what = format!("{} ({})", o[0].name, crate::transfer::size(o[0].size));
                for (d, o) in list.iter().zip(&o) {
                    let text = format!("{what}. To get it, open LinkAgent on the same network as the laptop within an hour.");
                    // Without a relay the phone finds out when the app is opened.
                    let _ = self.send(d, 3600, ToPhone::Notice { id: o.id.clone(), title: "File from your laptop".into(), text });
                }
                let names: Vec<_> = list.iter().map(|d| d.name.as_str()).collect();
                format!("Offered {what} to {}. Open the app on the same network within an hour to get it.", names.join(", "))
            })
        };
        let (ok, msg) = r.map_or_else(|e| (false, e), |m| (true, m));
        self.agent.log("cli", "send a file", ok, &msg);
        Reply { ask: None, ok, msg }
    }

    /// Answers one message from a phone. `letter` is (sent at, lifetime) when it came through the relay.
    async fn handle(&mut self, d: &Device, msg: ToLaptop, letter: Option<(i64, i64)>) -> ToPhone {
        let now = Zoned::now().timestamp().as_second();
        let age = |max| letter.map_or(Age::Fresh, |(at, ttl)| Letter { at, ttl, msg: () }.age(now, max));
        let (id, job, max) = match msg {
            ToLaptop::Ping { id } => {
                let status = self.agent.status_line().await;
                return self.lan.shared.pong(id, d, status, self.files.offers(&d.id, now));
            }
            ToLaptop::Ringing { .. } | ToLaptop::Quiet { .. } | ToLaptop::Said { .. } => unreachable!("goes to news()"),
            // Only means something at the start of a direct connection.
            ToLaptop::Sound { .. } => return ToPhone::Refused { why: "Sound only goes over the local network.".into() },
            m @ (ToLaptop::Put { .. } | ToLaptop::Get { .. } | ToLaptop::Drop { .. }) => {
                return match letter {
                    None => self.transfer(d, m, now).await,
                    Some(_) => ToPhone::Refused { why: "Files only go over the local network.".into() },
                }
            }
            ToLaptop::Sync { .. } => return self.snapshot(),
            ToLaptop::Do { id, text, .. } => (id, Job::Text(text), self.ttl),
            ToLaptop::Pick { id, ask, n } => (id, Job::Pick(ask, n), self.ttl),
            ToLaptop::Clip { id, text } => (id, Job::Clip(text), self.ttl),
            ToLaptop::Rem { id, change } => (id, Job::Change(change), SYNC_TTL),
        };
        let r = match age(max) {
            Age::Fresh => self.once(d, &id, job).await,
            age => {
                let (why, msg) = match age {
                    Age::Expired => ("expired", "Expired: the laptop got this too late, so it did not run."),
                    _ => {
                        ("sent in the future", "Not run: the phone's clock is ahead of the laptop's. Set both to automatic time.")
                    }
                };
                self.agent.log(&format!("phone:{}", d.name), &job.describe(), false, &format!("rejected: {why}"));
                Reply { ask: None, ok: false, msg: msg.into() }
            }
        };
        ToPhone::Result { id, ok: r.ok, msg: r.msg, ask: r.ask }
    }

    /// A change to the reminders made on a phone.
    async fn change(&mut self, d: &Device, c: Change) -> Reply {
        let now = Zoned::now();
        let input = Job::Change(c.clone()).describe();
        let (ok, msg) = match c {
            Change::Add { r } if !r.valid() => (false, "That reminder is not valid.".to_string()),
            Change::Add { r } => match self.agent.store.insert(r, &now) {
                Ok(Some(r)) => (true, format!("Reminder set for {}", r.describe(&now))),
                Ok(None) => (true, "Already known here.".into()),
                Err(e) => (false, format!("Could not save: {e}")),
            },
            Change::Cancel { rid } => {
                self.close(|s| s.rid == rid).await;
                self.rung.retain(|r| r.id != rid);
                match self.agent.store.list.iter().find(|r| r.id == rid).map(|r| r.text.clone()) {
                    Some(text) => match self.agent.store.remove(&rid, "cancelled") {
                        Ok(()) => (true, format!("Cancelled: {text}")),
                        Err(e) => (false, format!("Could not save: {e}")),
                    },
                    None => (true, "Already gone.".into()),
                }
            }
            Change::Done { rid, due } => self.dismissed(&rid, due, None, &now).await,
            Change::Snooze { until, .. } if !(0..now.timestamp().as_second() + 366 * 86400).contains(&until) => {
                (false, "That time is not valid.".into())
            }
            Change::Snooze { rid, due, until } => self.dismissed(&rid, due, Some(until), &now).await,
        };
        self.agent.log(&format!("phone:{}", d.name), &input, ok, &msg);
        Reply { ask: None, ok, msg }
    }

    /// A reminder was dismissed or snoozed on a phone: stop showing it here, and do not show it later.
    async fn dismissed(&mut self, rid: &str, due: i64, snooze: Option<i64>, now: &Zoned) -> (bool, String) {
        let mut text = self.close(|s| s.rid == rid && s.due == due).await;
        self.settled(rid, due);
        let store = &mut self.agent.store;
        if let Some(r) = store.list.iter().find(|r| r.id == rid && r.due <= due) {
            text.get_or_insert_with(|| r.text.clone());
            if let Err(e) = store.done(rid, now) {
                return (false, format!("Could not save: {e}"));
            }
        }
        let Some(text) = text else { return (true, "Already gone.".into()) };
        match snooze {
            None => (true, format!("Dismissed: {text}")),
            Some(until) => {
                let r = Reminder { id: rid.into(), text, due, rule: None }.snoozed(due, until);
                match store.insert(r, now) {
                    Ok(_) => (true, format!("Snoozed until {}", pretty(until, now))),
                    Err(e) => (false, format!("Could not save: {e}")),
                }
            }
        }
    }

    /// Closes the notifications that match. Returns the text of one of them.
    async fn close(&mut self, which: impl Fn(&Shown) -> bool) -> Option<String> {
        let ids: Vec<u32> = self.shown.iter().filter(|(_, s)| which(s)).map(|(n, _)| *n).collect();
        let mut text = None;
        for n in ids {
            if let Some(s) = self.shown.remove(&n) {
                self.agent.exec.close(n).await;
                text = Some(s.text);
            }
        }
        text
    }

    /// A time was dismissed or snoozed somewhere: tells every phone to stop showing it.
    fn settled(&mut self, rid: &str, due: i64) {
        self.rung.retain(|r| r.id != rid || r.due > due);
        self.to_all(ToPhone::Dismiss { rid: rid.into(), due });
    }

    fn snapshot(&self) -> ToPhone {
        let tz = Zoned::now().time_zone().iana_name().unwrap_or_default().to_string();
        ToPhone::Reminders { rev: self.agent.store.rev, list: self.agent.store.list.clone(), rung: self.rung.clone(), tz }
    }

    /// Sends the reminders to every phone through the relay when they changed. Phones on the local
    /// network without a relay ask for them when the app opens.
    fn share(&mut self) {
        if self.relay.is_none() || self.agent.store.rev == self.shared_rev {
            return;
        }
        self.shared_rev = self.agent.store.rev;
        self.to_all(self.snapshot());
    }

    fn to_all(&self, m: ToPhone) {
        if self.relay.is_none() {
            return;
        }
        for d in self.agent.devices.borrow().list.iter() {
            if let Err(e) = self.send(d, DAY, m.clone()) {
                eprintln!("relay: {e}");
            }
        }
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
        if matches!(letter.msg, ToLaptop::Rem { .. }) {
            // The phone keeps its change until it has seen a list that takes it into account.
            self.shared_rev = 0;
        }
        if matches!(letter.msg, ToLaptop::Ringing { .. } | ToLaptop::Quiet { .. } | ToLaptop::Said { .. }) {
            // Not answered: that would only wake the phone again.
            if letter.age(Zoned::now().timestamp().as_second(), RING_TTL) == Age::Fresh {
                self.news(&d, letter.msg, None).await;
            }
            return;
        }
        let answer = self.handle(&d, letter.msg, Some((letter.at, letter.ttl))).await;
        if let Err(e) = self.send(&d, DAY, answer) {
            eprintln!("relay: {e}");
        }
    }

    fn tell(&self, text: &str) -> Reply {
        let list = self.agent.devices.borrow().list.clone();
        if list.is_empty() {
            return Reply { ask: None, ok: false, msg: "No phone is paired. Pair one with: ./linkagent pair".into() };
        }
        let mut id = linkagent_core::hex(&linkagent_core::random());
        id.truncate(32);
        for d in &list {
            let m = ToPhone::Notice { id: id.clone(), title: "Message from your laptop".into(), text: text.into() };
            if let Err(msg) = self.send(d, DAY, m) {
                return Reply { ask: None, ok: false, msg };
            }
        }
        let names: Vec<_> = list.iter().map(|d| d.name.as_str()).collect();
        let msg = match self.relay_state() {
            "connected" => format!("Sent to {}", names.join(", ")),
            _ => format!("Will be sent to {} when the relay is reachable", names.join(", ")),
        };
        self.agent.log("cli", "tell", true, &msg);
        Reply { ask: None, ok: true, msg }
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
    let files = Transfers::new(agent.paths.root.join("data/received"));
    let lan = Lan::new(&agent.paths, &config, agent.devices.clone(), setup.clone())?;
    let mut p = Phones {
        agent,
        lan,
        relay: None,
        setup,
        seen,
        ttl: config.command_ttl,
        shown: HashMap::new(),
        rung: Vec::new(),
        shared_rev: 0,
        files,
        rings: Vec::new(),
    };
    let tz = TzWatch::new();
    let alarm = Alarm::new()?;
    let (mut term, mut int) = (signal(SignalKind::terminate())?, signal(SignalKind::interrupt())?);
    let (tx, mut rx) = mpsc::channel::<Msg>(8);
    let mut presses: Option<MessageStream> = None;
    let mut retry_at: Option<i64> = None;
    ready();

    loop {
        p.lan.sync().await;
        p.sync_relay(&tx);
        p.share();
        if presses.is_none() && !p.rings.is_empty() {
            if let Ok(b) = p.agent.exec.bus().await {
                presses = signals(&b).await.ok();
            }
        }
        let Phones { agent, lan, shown, rung, .. } = &mut p;
        let now = Zoned::now();
        let secs = now.timestamp().as_second();
        if retry_at.is_none_or(|t| secs >= t) {
            retry_at = None;
            for f in agent.store.due(secs) {
                if presses.is_none() {
                    if let Ok(b) = agent.exec.bus().await {
                        presses = signals(&b).await.ok();
                    }
                }
                let title = if f.missed { format!("Missed reminder ({})", pretty(f.due, &now)) } else { "Reminder".into() };
                let buttons = ["done", "Done", "snooze", "Snooze 10 min"];
                match agent.exec.notify(&title, &f.text, &buttons, true).await {
                    Ok(n) => {
                        shown.insert(n, Shown { rid: f.id.clone(), due: f.due, text: f.text.clone() });
                        rung.retain(|r| r.due > secs - DAY as i64 && r.id != f.id);
                        rung.push(Reminder { id: f.id.clone(), text: f.text.clone(), due: f.due, rule: None });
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
                    Msg::Remote(d, m @ (ToLaptop::Ringing { .. } | ToLaptop::Quiet { .. } | ToLaptop::Said { .. }), back) => {
                        p.news(&d, m, Some(back)).await;
                        continue;
                    }
                    Msg::Remote(d, m, back) => {
                        let _ = back.send(p.handle(&d, m, None).await);
                        continue;
                    }
                    Msg::Mail(seq, from, sealed) => {
                        p.mail(&from, &sealed).await;
                        if let Some(r) = &p.relay {
                            r.done(seq);
                        }
                        continue;
                    }
                    Msg::Sound(d, id, name, back) => {
                        let _ = back.send(p.sound(d, id, name).await);
                        continue;
                    }
                    Msg::SoundOver(d, id, why) => {
                        p.sound_over(d, id, why).await;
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
                    Request::Status => Reply { ask: None, ok: true, msg: status(&p.agent, &p.lan, p.relay_state(), since) },
                    Request::Stop => Reply { ask: None, ok: true, msg: "Stopped".into() },
                    Request::Tell { text } => p.tell(&text),
                    Request::Pair => match lan.start_pairing().await {
                        Ok(msg) => Reply { ask: None, ok: true, msg },
                        Err(msg) => Reply { ask: None, ok: false, msg },
                    },
                    Request::PairWait => {
                        lan.wait_pairing(back);
                        continue;
                    }
                    Request::SendFile { path, to } => p.offer(&path, to.as_deref()),
                    r => {
                        let r = agent.handle(r, &source).await;
                        match (agent.outbox.take(), agent.for_phones.take()) {
                            (Some(path), _) => p.offer(&path, None),
                            (_, Some(a)) => p.tell_to(a),
                            _ => r,
                        }
                    }
                };
                let _ = back.send(reply);
                if stop {
                    tokio::task::yield_now().await;
                    break;
                }
            }
            b = press(&mut presses) => {
                if let Some(Press::Button(n, a)) = &b {
                    if let Some(i) = p.rings.iter().position(|r| r.note == *n) {
                        p.decide(i, pressed(a));
                        continue;
                    }
                }
                // Done, Snooze, or closed with its X: the phones stop showing it too.
                let (n, snooze) = match b {
                    Some(Press::Button(n, a)) => (n, a == "snooze"),
                    Some(Press::Closed(n, 2)) => (n, false),
                    Some(Press::Closed(n, _)) => {
                        p.shown.remove(&n);
                        continue;
                    }
                    None => continue,
                };
                let Some(s) = p.shown.remove(&n) else { continue };
                let now = Zoned::now();
                if snooze {
                    let at = now.timestamp().as_second() + SNOOZE;
                    let r = Reminder { id: s.rid.clone(), text: s.text.clone(), due: s.due, rule: None }.snoozed(s.due, at);
                    let r = p.agent.store.insert(r, &now);
                    p.agent.log("notification", &s.text, r.is_ok(), "snoozed 10 min");
                } else {
                    p.agent.log("notification", &s.text, true, "dismissed");
                }
                p.settled(&s.rid, s.due);
            }
            _ = tz.changed() => {
                jiff::tz::reset_system_time_zone_cache();
                let now = Zoned::now();
                let r = p.agent.store.retime(&now);
                let msg = format!("now {}, {} repeating reminders moved", now.time_zone().iana_name().unwrap_or("?"), r.as_ref().unwrap_or(&0));
                p.agent.log("system", "time zone changed", r.is_ok(), &msg);
            }
            _ = term.recv() => break,
            _ = int.recv() => break,
        }
    }
    let _ = std::fs::remove_file(sock);
    Ok(())
}
