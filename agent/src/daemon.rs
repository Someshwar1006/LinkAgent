//! The background process. It sleeps until the socket, the reminder timer or D-Bus wakes it.
use crate::agent::{Agent, Answer, Next, Outcome, Reply, Request, Then, CHAT};
use crate::alerts::Alerts;
use crate::apps::App;
use crate::care::{Care, Deed};
use crate::bus::{self, Wish};
use crate::chat::{button, Chat};
use crate::devices::Device;
use crate::jobs::{self, describe, Event, Jobs};
use crate::lan::{host_name, Config, Lan, Msg, Peer, Via};
use crate::mirror::{Note, PhoneApps};
use crate::near::{self, Doors};
use crate::paths::Paths;
use crate::relay::{Relay, Setup};
use crate::reminders::pretty;
use crate::seen::Seen;
use crate::spot::{self, Spot};
use crate::steps::{Did, Run};
use crate::transfer::Transfers;
use futures_util::StreamExt;
use jiff::Zoned;
use linkagent_core::chat::{Button, Card, Job as Task, JobAct, Laptop, Line, News, Order, Phase, Phone, Signal, State};
use linkagent_core::intent::{self, Action, Goal, Intent, Look, Media, Power};
use linkagent_core::mail::{self, Age, Letter};
use linkagent_core::remind::{Change, Reminder, SNOOZE, SYNC_TTL};
use linkagent_core::{unhex, Ask, Kind, PhoneAct, ToLaptop, ToPhone};
use std::collections::HashMap;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::rc::Rc;
use std::time::{Duration, Instant};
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

/// How far a song is, is only known to the second. That alone is no news.
fn steady(new: &mut Laptop, old: &Laptop) {
    for p in &mut new.players {
        let was = old.players.iter().find(|o| o.name == p.name && o.title == p.title && o.playing == p.playing);
        if let Some(o) = was.filter(|o| o.at.abs_diff(p.at) <= 2) {
            p.at = o.at;
        }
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
    /// The user wrote an answer into it. Only KDE has this.
    Replied(u32, String),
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
        "NotificationReplied" => msg.body().deserialize::<(u32, String)>().ok().map(|(i, t)| Press::Replied(i, t)),
        "NotificationClosed" => msg.body().deserialize::<(u32, u32)>().ok().map(|(i, r)| Press::Closed(i, r)),
        _ => None,
    }
}

/// What a program on this laptop sends.
#[derive(serde::Deserialize)]
struct Local {
    /// It only wants to see what would happen.
    #[serde(default)]
    dry: bool,
    #[serde(flatten)]
    req: Request,
}

async fn serve(stream: UnixStream, tx: mpsc::Sender<Msg>, dry: bool) -> io::Result<()> {
    let (r, mut w) = stream.into_split();
    let mut line = String::new();
    let mut r = BufReader::new(r.take(MAX_REQUEST));
    r.read_line(&mut line).await?;
    let reply = match serde_json::from_str::<Local>(&line) {
        Ok(l) if l.dry && !dry && !matches!(l.req, Request::Status) => {
            let msg = "The agent is running and does everything for real, so nothing was done. To only try something, stop it first.";
            Reply { ask: None, ok: false, msg: msg.into() }
        }
        Ok(Local { req, .. }) => {
            let (otx, orx) = oneshot::channel();
            // Only a question takes so long that whoever asked it may be gone before the answer comes.
            let patient = matches!(req, Request::Ask { .. });
            let _ = tx.send(Msg::Call(req, "cli".into(), otx)).await;
            tokio::select! {
                reply = orx => reply.unwrap_or(Reply { ask: None, ok: false, msg: "The agent is stopping.".into() }),
                _ = r.read_u8(), if patient => {
                    let _ = tx.send(Msg::Unasked).await;
                    return Ok(());
                }
            }
        }
        Err(e) => Reply { ask: None, ok: false, msg: format!("Bad request: {e}") },
    };
    w.write_all(format!("{}\n", serde_json::to_string(&reply)?).as_bytes()).await
}

fn status(a: &Agent, lan: &Lan, relay: &str, since: Instant, phones: &str) -> String {
    let rss = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let rss = rss.lines().find_map(|l| l.strip_prefix("VmRSS:")).unwrap_or("?").trim().to_string();
    let next = a.store.borrow().next_due().map_or("none".into(), |d| pretty(d, &Zoned::now()));
    format!(
        "Running, pid {}, up {} min, memory {rss}\nReminders: {}, next: {next}\nPhones: {}, local network: {}{phones}\nRelay: {relay}\nFolder: {}",
        std::process::id(),
        since.elapsed().as_secs() / 60,
        a.store.borrow().list.len(),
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
    ring: bool,
}

/// The first app that knows how to call, to use WhatsApp and to share.
const NEW: u32 = 25;

fn turns(p: Power) -> &'static str {
    match p {
        Power::Sleep => "It goes to sleep",
        Power::Restart => "It restarts",
        _ => "It shuts down",
    }
}

/// Ends a ringing sound. It puts the volume back when it is asked to end.
fn silence(child: Option<tokio::process::Child>) {
    let Some(mut c) = child else { return };
    if let Some(id) = c.id() {
        // SAFETY: this process was started here, and it has not been waited for, so its number is still its own.
        unsafe { libc::kill(id as i32, libc::SIGTERM) };
    }
    tokio::task::spawn_local(async move { c.wait().await });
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
    /// The live sound goes to the phone, not from it.
    out: bool,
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

/// How often new names are looked for.
const VOICES: Duration = Duration::from_secs(30 * 60);
/// How often battery, disk and heat are looked at.
const ALERTS: Duration = Duration::from_secs(120);
/// How many of the phone's pictures the widget shows.
const PHOTOS: usize = 8;
/// The music goes on this long after a call.
const AFTER_CALL: Duration = Duration::from_secs(3);
/// Late news about ringing helps nobody.
const RING_TTL: i64 = 120;

/// Where an answer goes.
pub enum Back {
    /// Only into the conversation.
    None,
    /// Also as a notification here.
    Note,
    Cli(oneshot::Sender<Reply>),
    Widget(oneshot::Sender<(bool, String)>),
    /// With the id of the phone's message.
    Phone(oneshot::Sender<ToPhone>, String),
    /// Through the relay.
    Mail(Device, String),
}

/// A command on its way.
pub struct Work {
    source: String,
    device: Option<Device>,
    /// Its place in `seen`.
    key: Option<String>,
    /// The line of the conversation that waits for the answer.
    line: Option<String>,
    back: Back,
}

impl Work {
    /// From the conversation on the laptop itself.
    fn here() -> Work {
        Work { source: format!("{CHAT}laptop"), device: None, key: None, line: None, back: Back::None }
    }
}

/// A phone that waits for news.
struct Follow {
    device: Device,
    id: String,
    since: u64,
    /// Only wake it for what matters.
    calm: bool,
    back: oneshot::Sender<ToPhone>,
}

impl Follow {
    fn alive(&self) -> bool {
        !self.back.is_closed()
    }
}

/// A phone as it last spoke on a direct connection.
struct Heard {
    at: Instant,
    phone: Phone,
    via: Via,
}

/// A phone that said something directly this recently is around, even if it does not wait for news just now.
const HERE: Duration = Duration::from_secs(12);
/// Players say several things at once when one changes to the next song.
/// How often heat and load are measured while somebody looks at them.
const BEAT: Duration = Duration::from_secs(5);
const SOON: Duration = Duration::from_millis(150);
/// For how long after the widget was opened somebody is taken to look at it.
const OPEN: Duration = Duration::from_secs(180);
/// A phone that was woken and has not come by then does not hear.
const WAKES: Duration = Duration::from_secs(10);
/// How often a phone on the cable is looked for while none is connected.
const CABLE: Duration = Duration::from_secs(15);
/// Room for JSON in one message, also through the relay.
const MAX_NEWS: usize = 40_000;
/// Time to change one's mind before the laptop turns off by itself.
const COUNTDOWN: Duration = Duration::from_secs(60);
/// How often a phone far away hears about progress.
const PROGRESS: Duration = Duration::from_secs(180);

/// A question from another program on this laptop, which waits for what somebody taps.
struct Asked {
    id: String,
    /// Where it is in the conversation.
    line: String,
    from: String,
    back: oneshot::Sender<Reply>,
}

/// Who says something, and what.
fn said(from: &str, text: &str) -> String {
    if from.is_empty() {
        text.into()
    } else {
        format!("{from}: {text}")
    }
}

/// What automations can start from, as it was at the last look. None is not known yet.
#[derive(Debug, Default, Clone, PartialEq)]
struct Senses {
    charging: Option<bool>,
    low: Option<bool>,
    headphones: Option<bool>,
    home: Option<bool>,
    mains: Option<bool>,
    game: Option<bool>,
}

/// A phone that was not heard for so long has left. Shorter pauses are only sleep.
const LEFT: Duration = Duration::from_secs(900);

/// The parts of the agent that deal with phones.
/// How brightly the laptop's own keys were lit, while they are dark.
const KEYS: &str = "data/keys-were";

fn kept_keys(file: &std::path::Path) -> Option<u32> {
    std::fs::read_to_string(file).ok()?.trim().parse().ok()
}

/// Keys that are off count as off, unless lights out is what darkened them.
fn keys_were(kept: Option<u32>, now: Option<u32>) -> Option<u32> {
    now.map(|n| if n == 0 { kept.unwrap_or(0) } else { n })
}

/// How long to wait before screens that came on by themselves go off again. A monitor that wakes from going off must not flicker all night.
fn patience(times: u32) -> Duration {
    Duration::from_secs(if times < 3 { 1 } else { (15 << (times - 3).min(5)).min(300) })
}

/// Waits until somebody is back after all screens were switched off. Screens that come on without a key or a movement go off again.
async fn woken(agent: Rc<Agent>, tx: mpsc::Sender<Msg>) {
    let touched = crate::touched::Touched::watch(crate::touched::STILL).await;
    let lit = || crate::peek::lit().unwrap_or(false);
    // They take a moment to go off. If they never do, the lights are not left dark for nothing.
    for _ in 0..10 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if !lit() {
            break;
        }
    }
    // Without word from the desktop, a lit screen has to do as a sign of somebody.
    let here = |time| touched.as_ref().and_then(|t| t.within(time)).unwrap_or(true);
    let mut times = 0;
    loop {
        // They are also on for a picture, and then go off without help.
        let touch = || touched.as_ref().and_then(|t| t.within(Duration::from_secs(4))) == Some(true);
        while !lit() || agent.exec.peek.on() && !touch() {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        // The word of a key may come a moment after the light.
        tokio::time::sleep(Duration::from_millis(300)).await;
        let until = Instant::now() + patience(times);
        while !here(Duration::from_secs(4)) && Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        if here(Duration::from_secs(4)) {
            break;
        }
        times += 1;
        let done = agent.exec.screens_lit(false).await;
        agent.exec.key_light(Some(0)).await;
        agent.log("lights", "the screens came on by themselves and are off again", done.is_ok(), &done.err().unwrap_or_default());
        // They take a moment to go off.
        for _ in 0..5 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if !lit() || here(Duration::from_secs(4)) {
                break;
            }
        }
    }
    let _ = tx.send(Msg::Woke).await;
}

struct Phones {
    agent: Rc<Agent>,
    asked: Vec<Asked>,
    chat: Chat,
    /// The line about the small files a browser saved just now, how many, and when the last one came.
    saved: Option<(String, u32, i64)>,
    jobs: Jobs,
    /// The program that tells about KDE's jobs.
    desk: String,
    laptop: Laptop,
    /// When the look that is under way began.
    /// KWin tells which program is in front.
    fronts: bool,
    glancing: Option<Instant>,
    /// When to look again.
    soon: Option<tokio::time::Instant>,
    /// Hears about every change of a volume while somebody looks at them.
    ears: Option<tokio::task::JoinHandle<()>>,
    /// When the widget was opened last.
    opened: Option<Instant>,
    jobs_rev: u64,
    /// The home folder, if Steam is used here.
    steam: Option<std::path::PathBuf>,
    laptop_rev: u64,
    heard: HashMap<String, Heard>,
    follows: Vec<Follow>,
    /// The phones that are connected, and how, as everybody was last told.
    present: Vec<(String, Via)>,
    /// When to look again whether one of them left.
    fade: Option<tokio::time::Instant>,
    spot: Spot,
    /// What the last look for the usual Wi-Fi found, and whether the internet answered.
    spot_seen: (bool, Option<bool>),
    /// When the laptop was last seen on the mains.
    mains: Option<Instant>,
    /// When names were last given to whoever records them.
    voiced: Option<Instant>,
    /// The port that the phones were told about, where they were last heard.
    knocked: Option<u16>,
    doors: Doors,
    /// The phones that Android's debugging service reaches, also while the app there is asleep.
    adb: Vec<String>,
    /// When the phone was last asked how much each app is used. The number goes up when the list of apps changes.
    counted: Option<Instant>,
    apps_rev: u32,
    /// When a phone that is asleep was first woken, until it is heard.
    woken: HashMap<String, Instant>,
    /// There is something that phones should hear of even if they have to be woken for it.
    wake: bool,
    orders: Vec<(String, i64, Order)>,
    /// How far each phone was told through the relay, and when.
    pushed: HashMap<String, (u64, Instant)>,
    /// Something other than progress is new.
    urgent: bool,
    /// When something last was that even a phone in a pocket is woken for.
    matters: u64,
    /// When the reminders last changed, in any way a phone should know.
    rems: u64,
    rems_seen: (i64, usize),
    announced: u64,
    going: Option<(tokio::time::Instant, Power)>,
    /// Off or asleep at that second, because somebody said so.
    planned: Option<(i64, Power)>,
    look: Option<tokio::time::Instant>,
    widget: Option<Connection>,
    tx: mpsc::Sender<Msg>,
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
    /// The phone's notifications that are on the screen here.
    notes: Vec<Note>,
    notices: crate::notices::List,
    /// What the phone's messages and mails are about.
    inbox: crate::inbox::Inbox,
    /// The small AI is at work.
    thinking: bool,
    /// What rings here because of an alarm: the sound, and the notification with it.
    alarm: Option<(Option<tokio::process::Child>, u32)>,
    reports_rev: u64,
    /// Commands in a terminal that take long, and where the programs of this laptop are listed.
    chores: crate::chores::Chores,
    disks: crate::disks::Disks,
    proc: Option<std::path::PathBuf>,
    glance: Option<std::time::Instant>,
    triggers: crate::triggers::Triggers,
    senses: Senses,
    /// A game runs.
    gaming: Option<bool>,
    plugged: Option<bool>,
    /// Batteries somebody waits for: the phone's or the laptop's, at how many percent, and whether it has to rise to that.
    levels: Vec<(bool, u8, Option<bool>)>,
    /// The app for phones that is ready here.
    app: u64,
    care: Care,
    lights: crate::lights::Lights,
    /// While everything is dark: what keeps it from locking, from sleeping, and how the laptop's own keys were lit.
    blackout: Option<(Option<u32>, Option<std::os::fd::OwnedFd>, Option<u32>)>,
    /// Keeps the screens dark until somebody is back.
    guard: Option<tokio::task::JoinHandle<()>>,
    /// What it decided and what is still to be done.
    todo: Vec<Deed>,
    cared: (u64, bool, bool),
    auto_rev: u64,
    /// How bright the screen was before the power cut.
    bright: Option<u8>,
    /// The desktop's number for being quiet.
    muzzle: Option<u32>,
    ringer: Option<(Option<tokio::process::Child>, u32)>,
    /// The drive LinkAgent lives on is gone.
    away: bool,
    /// What was copied here last, and when.
    clip: (String, u64),
    /// The phone that shows the live screen or is the mouse.
    viewer: Option<String>,
    apps: PhoneApps,
    /// The newest pictures from the phone.
    photos: Vec<std::path::PathBuf>,
    alerts: Option<Alerts>,
    /// The music was paused for a call. It goes on at this time, once that is known.
    paused: Option<Option<tokio::time::Instant>>,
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

    /// What a phone says about ringing. `back` is there when the phone waits for a decision.
    async fn ringing(&mut self, d: &Device, m: ToLaptop, back: Option<oneshot::Sender<ToPhone>>) {
        let now = Zoned::now().timestamp().as_second();
        self.rings.retain(|r| !r.over(now));
        let source = d.source();
        let short = |s: &str| s.chars().filter(|c| !c.is_control()).take(200).collect::<String>();
        match m {
            ToLaptop::Ringing { id, name, kind, snooze, pause } => {
                let mut i = self.rings.iter().position(|r| r.device.id == d.id && r.id == id);
                if i.is_none() && self.rings.len() < 10 && self.first(d, &id) {
                    if matches!(kind, Kind::Call | Kind::Talking) {
                        self.hold_music(pause).await;
                    }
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
                        out: false,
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
                    if matches!(r.kind, Kind::Call | Kind::Talking) && self.paused.is_some() {
                        // An answered call starts to talk right after it stopped ringing.
                        self.paused = Some(Some(tokio::time::Instant::now() + AFTER_CALL));
                    }
                    if r.kind == Kind::Talking && !self.agent.exec.dry {
                        tokio::task::spawn_local(crate::blue::spoken(self.lan.shared.clone()));
                    }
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
        self.one_sound(&d)?;
        let name: String = name.chars().filter(|c| !c.is_control()).take(100).collect();
        let title = format!("Playing sound from {}", d.name);
        let note = self.agent.exec.notify(&title, &name, &["unlisten", "Stop"], true).await?;
        self.agent.log(&d.source(), "live sound", true, &format!("started: {name}"));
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
            out: false,
            at,
        });
        self.chat.touch();
        Ok(stop)
    }

    /// Live sound goes one way at a time, or the two would feed each other. The same phone may change its mind.
    fn one_sound(&mut self, d: &Device) -> Result<(), String> {
        for r in self.rings.iter().filter(|r| r.kind == Kind::Sound) {
            if r.device.id != d.id {
                return Err(format!("The laptop already shares sound with {}.", r.device.name));
            }
            if let Some(s) = &r.stop {
                s.notify_one();
            }
        }
        Ok(())
    }

    /// A phone wants to hear this laptop. No notification: the desktop shows an output with the phone's name on it.
    fn hear(&mut self, d: Device, id: String) -> Result<Rc<Notify>, String> {
        self.one_sound(&d)?;
        self.agent.log(&d.source(), "live sound", true, "the phone plays this laptop's sound");
        let stop = Rc::new(Notify::new());
        self.rings.push(Ring {
            device: d,
            id,
            kind: Kind::Sound,
            name: "This laptop".into(),
            snooze: false,
            note: 0,
            hold: None,
            todo: None,
            stop: Some(stop.clone()),
            out: true,
            at: Zoned::now().timestamp().as_second(),
        });
        self.chat.touch();
        Ok(stop)
    }

    /// A phone wants to see this screen and use the mouse. One at a time, or two fingers would pull at the same pointer.
    async fn view(&mut self, d: &Device, picture: bool) -> Result<Vec<(String, i32, i32)>, String> {
        if let Some(name) = self.viewer.as_ref().filter(|n| **n != d.name) {
            return Err(format!("{name} is using the laptop's screen right now."));
        }
        self.agent.log(&d.source(), "live screen", true, if picture { "started" } else { "started, as mouse and keyboard" });
        self.viewer = Some(d.name.clone());
        self.chat.touch();
        Ok(self.agent.exec.places().await)
    }

    /// The laptop makes itself heard. A second time, or "stop", ends it.
    async fn ring_here(&mut self) -> Result<String, String> {
        self.hush_ring().await;
        self.ringer = Some((self.agent.exec.ring(true).await?, self.agent.exec.notify("The phone is looking for this laptop", "Here I am.", &["found", "Found it"], true).await?));
        Ok("The laptop is ringing.".into())
    }

    fn quiet_phones(&mut self, on: bool) {
        let phones: Vec<String> = self.agent.devices.borrow().list.iter().map(|d| d.id.clone()).collect();
        for d in phones {
            self.order(&d, if on { PhoneAct::QuietOn } else { PhoneAct::QuietOff }, "", "");
        }
    }

    /// Whether it was ringing.
    async fn hush_ring(&mut self) -> bool {
        let Some((child, note)) = self.ringer.take() else { return false };
        silence(child);
        self.agent.exec.close(note).await;
        true
    }

    /// Ends the sound of the alarm with this notification.
    fn calm(&mut self, n: u32) {
        if self.alarm.as_ref().is_some_and(|a| a.1 == n) {
            silence(self.alarm.take().and_then(|a| a.0));
        }
    }

    /// Whatever rings goes quiet: this laptop first, then the phone.
    async fn hush(&mut self) -> Result<String, String> {
        if self.hush_ring().await {
            return Ok("The laptop is quiet again.".into());
        }
        if let Some(n) = self.alarm.as_ref().map(|a| a.1) {
            let s = self.shown.get(&n).map(|s| (s.rid.clone(), s.due));
            self.calm(n);
            if let Some((rid, due)) = s {
                self.dismissed(&rid, due, None, &Zoned::now()).await;
            }
            return Ok("The alarm is off.".into());
        }
        let now = Zoned::now().timestamp().as_second();
        self.rings.retain(|r| !r.over(now));
        let what = [(PhoneAct::Stop, "Your phone is quiet again."), (PhoneAct::Hush, "The call is muted. It still shows on your phone.")];
        for (act, said) in what {
            if self.rings.iter().any(|r| r.can(act)) {
                let r = self.tell_to(act);
                return if r.ok { Ok(said.into()) } else { Err(r.msg) };
            }
        }
        // An alarm that is over here may still ring there.
        let old = self.rung.iter().rfind(|r| r.ring && now - r.due < RING_FOR).map(|r| (r.id.clone(), r.due));
        if let Some((rid, due)) = old {
            self.dismissed(&rid, due, None, &Zoned::now()).await;
            return Ok("The alarm is off.".into());
        }
        Err("Nothing rings here or on your phone right now.".into())
    }

    /// How far an agent or a script is.
    fn report(&mut self, r: linkagent_core::chat::Report) -> Reply {
        let said = crate::works::line(&r, r.at);
        let (from, state) = (r.from.clone(), if r.phase == linkagent_core::chat::Phase::Failed { State::Failed } else { State::Done });
        let over = match self.agent.works.borrow_mut().take(r) {
            Ok(over) => over,
            Err(e) => return Reply { ask: None, ok: false, msg: e },
        };
        self.reports_rev = self.chat.touch();
        if over {
            if state == State::Failed {
                self.signal(Signal::Failed);
            }
            self.agent.log("cli", "report", true, &from);
            let said = said.replacen(", just now", "", 1);
            let said = said.strip_prefix(&format!("{from}, ")).map(String::from).unwrap_or(said);
            self.put(&from, &said, state, None, Vec::new(), true);
        }
        Reply { ask: None, ok: true, msg: if over { "Told your phone and the widget.".into() } else { "Shown on your phone and in the widget.".into() } }
    }

    /// The version of the app on the first phone, if it is there.
    fn able(&self, version: u32) -> Result<String, String> {
        let d = self.agent.devices.borrow().list.first().map(|d| d.id.clone()).ok_or("No phone is paired.")?;
        if !self.hears(&d) {
            return Err("Your phone is not connected right now.".into());
        }
        match self.heard.get(&d) {
            Some(h) if h.phone.app < version && h.phone.app > 0 => Err("The app on your phone is too old for that. Open LinkAgent there and update it.".into()),
            _ => Ok(d),
        }
    }

    /// How the phone is connected.
    fn link(&self) -> String {
        let list = self.agent.devices.borrow().list.clone();
        let now = Zoned::now().timestamp().as_second();
        let one = |d: &Device| {
            let h = self.heard.get(&d.id);
            let way = |v: Via| match v {
                Via::Cable => "over the cable",
                Via::Wifi => "over the Wi-Fi",
                Via::Bluetooth => "over Bluetooth",
            };
            let mut s = match (self.here(&d.id), self.rope(&d.id)) {
                (Some(v), _) => format!("{} is connected {}.", d.name, way(v)),
                (None, Some(_)) => format!("{} is asleep. I can wake it when something comes.", d.name),
                _ => format!("{} is not connected.", d.name),
            };
            if let Some(h) = h {
                s.push_str(&format!(" I heard from it {}.", crate::reminders::pretty(now - h.at.elapsed().as_secs() as i64, &Zoned::now())));
                if let Some(n) = h.phone.signal {
                    s.push_str(&format!(" Its Wi-Fi signal is {n}%."));
                }
                if !h.phone.off.is_empty() {
                    s.push_str(&format!("\nSwitched off there: {}.", h.phone.off.join(", ")));
                }
            }
            s
        };
        if list.is_empty() { "No phone is paired. Pair one with: ./linkagent pair".into() } else { list.iter().map(one).collect::<Vec<_>>().join("\n") }
    }

    /// Looks for the phone anew, on every way there is.
    fn relink(&mut self) {
        self.woken.clear();
        self.wake = true;
        self.knock();
        self.follows.retain(Follow::alive);
        self.chat.touch();
    }

    /// The next step of a request that has several, or its end.
    fn step(&mut self, w: Work, mut a: Answer, run: Box<Run>) -> Option<(Work, Answer)> {
        if let Some(line) = &w.line {
            let (card, ended) = (run.card(false), run.step().is_none());
            let text = if ended { run.say(false) } else { format!("{}\u{2026}", run.steps[run.at].describe()) };
            self.chat.change(line, |l| {
                (l.text, l.card) = (text, Some(card));
                l.state = State::Working;
            });
            self.urgent = true;
        }
        let Some(step) = run.step().cloned() else {
            (a.reply.ok, a.reply.msg) = (run.ok(), run.say(w.line.is_none() && run.steps.len() > 1));
            a.card = (run.steps.len() > 1).then(|| run.card(false));
            if run.it.is_some() {
                self.agent.it.replace(run.it.clone());
            }
            return Some((w, a));
        };
        let (agent, tx) = (self.agent.clone(), self.tx.clone());
        tokio::task::spawn_local(async move {
            let r = crate::steps::act(&agent, &step, run.it.clone(), run.agreed, &w.source, &Zoned::now()).await;
            let _ = tx.send(Msg::Step(w, a, run, r)).await;
        });
        None
    }

    /// A step was done, or needs something.
    async fn stepped(&mut self, w: Work, a: Answer, mut run: Box<Run>, r: Result<Did, String>) {
        let ask = match r {
            Err(e) => {
                run.fail(e);
                None
            }
            Ok(Did::Over(note, it)) => {
                run.it = it.or(run.it.take());
                run.over(note);
                None
            }
            Ok(Did::Next(n, note)) => {
                let mut one = Answer::new(true, note, "");
                one.next = Some(n);
                let quiet = Work { source: w.source.clone(), device: w.device.clone(), key: None, line: None, back: Back::None };
                match Box::pin(self.go_on(quiet, one)).await {
                    Some((_, one)) if one.reply.ok => run.over(one.reply.msg),
                    Some((_, one)) => run.fail(one.reply.msg),
                    None => run.over("On it".into()),
                }
                None
            }
            Ok(Did::Choose(l)) => Some(("Which one?".to_string(), l)),
            Ok(Did::Agree(q)) => Some((q, Vec::new())),
        };
        let mut a = a;
        match ask {
            None => a.next = Some(Next::Plan(run)),
            Some((q, l)) => {
                let now = Zoned::now();
                let options = if l.is_empty() { vec!["Yes".into()] } else { l.iter().map(|t| t.label(&now)).collect() };
                let card = (run.steps.len() > 1).then(|| run.card(true));
                let input = std::mem::take(&mut a.input);
                a = self.agent.answer(Ok(Outcome::Ask(q, options, Then::Steps(run, l))), input, &w.source, &now);
                a.card = card;
            }
        }
        self.finish(w, a).await;
    }

    /// Lets the phone give a file to somebody.
    fn give(&mut self, path: &std::path::Path, who: &str) -> Result<String, String> {
        let d = self.able(NEW)?;
        let o = self.files.offer(&d, path, true, Zoned::now().timestamp().as_second())?;
        self.order(&d, PhoneAct::Share, who, &o.id);
        Ok(format!("Your phone has it and opens WhatsApp with {who}"))
    }

    /// Notices what automations wait for, and starts them.
    fn feel(&mut self) {
        use crate::triggers::Event::*;
        let old = self.senses.clone();
        let ids: Vec<String> = self.agent.devices.borrow().list.iter().map(|d| d.id.clone()).collect();
        let near = ids.iter().any(|id| self.hears(id));
        let phone = ids.iter().find_map(|id| self.heard.get(id)).filter(|_| near).and_then(|h| h.phone.battery.map(|b| (b, h.phone.charging)));
        let last = self.heard.values().map(|h| h.at.elapsed()).min();
        let new = Senses {
            charging: phone.map(|p| p.1).or(old.charging),
            low: phone.map(|p| p.0 <= 15 && !p.1).or(old.low),
            headphones: if self.laptop.name.is_empty() { old.headphones } else { Some(!self.laptop.headphones.is_empty()) },
            home: if near { Some(true) } else if last.is_some_and(|t| t > LEFT) { Some(false) } else { old.home },
            mains: self.plugged,
            game: self.gaming,
        };
        if new == old {
            return;
        }
        let turned = |a: Option<bool>, b: Option<bool>| if a.is_some() && a != b { b } else { None };
        let pick = |b: Option<bool>, yes, no| b.map(|b| if b { yes } else { no });
        let events = [
            pick(turned(old.charging, new.charging), Charging, Unplugged),
            turned(old.low, new.low).filter(|b| *b).map(|_| PhoneLow),
            pick(turned(old.headphones, new.headphones), Headphones, NoHeadphones),
            pick(turned(old.home, new.home), Home, Away),
            pick(turned(old.mains, new.mains), PowerBack, PowerCut),
            pick(turned(old.game, new.game), Game, GameOver),
        ];
        self.senses = new;
        let now = Zoned::now().timestamp().as_second();
        for e in events.into_iter().flatten() {
            let l = self.triggers.happened(&e, now);
            self.fire(l);
        }
    }

    /// Each shows in the conversation, with what came of it.
    fn fire(&mut self, l: Vec<crate::triggers::Trigger>) {
        for t in l {
            self.agent.log("automation", &t.text(), true, "");
            let id = self.new_id();
            self.converse(&id, "Automation", Request::Do { text: t.say }, Work::here());
        }
    }

    /// What LinkAgent does by itself.
    async fn care(&mut self) {
        self.feel();
        let now = Zoned::now().timestamp().as_second();
        if self.agent.works.borrow_mut().tidy(now) {
            self.reports_rev = self.chat.touch();
        }
        let key = (self.jobs_rev, self.spot.metered(), self.spot.net.up);
        if key != self.cared {
            self.cared = key;
            let l = self.care.downloads(key.1, key.2 && !key.1, &self.jobs.list());
            self.todo.extend(l);
        }
        let hushed = self.care.hushed();
        self.todo.extend(self.care.settle(now));
        if hushed && !self.care.hushed() {
            self.quiet_phones(false);
        }
        if self.laptop.quiet != self.care.hushed() {
            self.laptop.quiet = self.care.hushed();
            self.laptop_rev = self.chat.touch();
            self.urgent = true;
        }
        while !self.todo.is_empty() {
            for d in std::mem::take(&mut self.todo) {
                self.deed(d).await;
            }
        }
    }

    /// The laptop's own power, looked at whenever something about it may have changed.
    fn power(&mut self) {
        let sys = std::path::Path::new("/sys/class/power_supply");
        let Some((percent, plugged)) = crate::desktop::charge(sys).filter(|_| !self.agent.exec.dry) else { return };
        let left = if plugged { None } else { crate::care::left(sys) };
        let p = crate::care::Power { plugged, percent, left, net: self.spot.net.up, drive_gone: self.away };
        self.plugged = Some(plugged);
        self.todo.extend(self.care.power(p, Zoned::now().timestamp().as_second()));
        self.reached(false, percent, plugged);
    }

    /// The battery that charges, or the one that was named: whether it is the phone's, its level, and whether it charges.
    fn cell(&self, who: &str) -> Option<(bool, Option<u8>, bool)> {
        let phone = self.agent.devices.borrow().list.iter().find_map(|d| self.heard.get(&d.id).map(|h| (h.phone.battery, h.phone.charging)));
        let laptop = crate::desktop::charge(std::path::Path::new("/sys/class/power_supply")).filter(|_| !self.agent.exec.dry);
        let phone = phone.map(|(n, on)| (true, n, on));
        let laptop = laptop.map(|(n, on)| (false, Some(n), on));
        let busy = |x: &(bool, Option<u8>, bool)| x.2 && x.1.is_none_or(|n| n < 100);
        match who {
            "phone" => phone.or(Some((true, None, false))),
            "laptop" => laptop,
            _ => phone.filter(busy).or(laptop.filter(busy)).or(laptop.filter(|x| !x.2)).or(phone).or(laptop),
        }
    }

    fn wait_level(&mut self, who: &str, n: u8) -> Result<String, String> {
        let (phone, now, charging) = self.cell(who).ok_or("I cannot see a battery in this laptop.")?;
        let name = if phone { "your phone" } else { "the laptop" };
        if now.is_some_and(|x| x == n || n == 100 && x >= 99 && !charging) {
            return Err(format!("{} is at {}% already.", if phone { "Your phone" } else { "The laptop" }, now.unwrap_or(n)));
        }
        self.levels.retain(|l| l.0 != phone || l.1 != n);
        self.levels.push((phone, n, now.map(|x| x < n)));
        let what = if n == 100 { "full".into() } else { format!("at {n}%") };
        let note = match now {
            Some(x) if x < n && !charging => format!(" It is at {x}% and not charging right now."),
            Some(x) => format!(" It is at {x}%."),
            None => String::new(),
        };
        Ok(format!("I will tell you when {name} is {what}.{note}"))
    }

    /// A battery is at so many percent now. Tells whoever waits for that.
    fn reached(&mut self, phone: bool, now: u8, charging: bool) {
        let mut hit = Vec::new();
        self.levels.retain_mut(|l| {
            if l.0 != phone {
                return true;
            }
            let up = *l.2.get_or_insert(now < l.1);
            let there = if up { now >= l.1 } else { now <= l.1 };
            hit.extend(there.then_some(up));
            !there
        });
        for up in hit {
            let who = if phone { "Your phone" } else { "The laptop" };
            let then = if up && charging { " You can unplug it." } else if !up && !charging { " It is not charging." } else { "" };
            self.todo.push(Deed::Ping(format!("{who} is at {now}%.{then}")));
        }
    }

    async fn deed(&mut self, d: Deed) {
        let r = match d {
            Deed::Say(text, b) => {
                self.agent.log("by itself", "", true, &text);
                self.announce(&text, State::Done, None, b.iter().map(|(l, s)| button(l, s)).collect());
                let r = self.agent.exec.notify("LinkAgent", &text, &[], false).await;
                r.map(|_| ())
            }
            Deed::Ping(text) => {
                self.alert(&text, State::Done, Vec::new());
                self.agent.exec.notify("LinkAgent", &text, &[], false).await.map(|_| ())
            }
            Deed::Show(title, text) => self.agent.exec.notify(&title, &text, &[], false).await.map(|_| ()),
            Deed::Dim => match self.laptop.brightness {
                Some(n) if n > 25 => {
                    self.bright = Some(n);
                    self.agent.exec.brightness(Some((20, false))).await.map(|_| ())
                }
                _ => Ok(()),
            },
            Deed::Bright => match self.bright.take() {
                // Unless somebody has set it since.
                Some(n) if self.laptop.brightness.is_none_or(|b| b <= 25) => self.agent.exec.brightness(Some((n as i32, false))).await.map(|_| ()),
                _ => Ok(()),
            },
            Deed::Sleep => self.agent.exec.power(Power::Sleep, true).await.map(|_| ()),
            Deed::Pause(id) => self.job(&id, JobAct::Pause).await,
            Deed::Resume(id) => self.job(&id, JobAct::Resume).await,
            Deed::Quiet(true) => match self.agent.exec.quiet().await {
                Ok(n) => {
                    self.muzzle = Some(n);
                    Ok(())
                }
                Err(e) => Err(e),
            },
            Deed::Quiet(false) => match self.muzzle.take() {
                Some(n) => self.agent.exec.loud(n).await,
                None => Ok(()),
            },
        };
        if let Err(e) = r {
            self.agent.log("by itself", "", false, &e);
        }
    }

    /// Pauses the music when a call comes in.
    async fn hold_music(&mut self, pause: bool) {
        if let Some(until) = &mut self.paused {
            *until = None;
            return;
        }
        if !pause {
            return;
        }
        // A player that hangs must not keep the call from showing.
        let r = tokio::time::timeout(Duration::from_millis(1500), self.agent.exec.media(Media::Pause)).await;
        if matches!(r, Ok(Ok(m)) if !m.starts_with("Nothing")) {
            self.agent.log("calls", "pause the music for a call", true, "");
            self.paused = Some(None);
        }
    }

    /// A notification of the phone, shown here with the app's own icon.
    async fn note(&mut self, d: &Device, m: ToLaptop) -> Result<(), String> {
        let ToLaptop::Note { id, app, name, title, text, reply, code, at } = m else { unreachable!("only notes come here") };
        let short = |s: &str, n| s.chars().filter(|c| !c.is_control() || *c == '\n').take(n).collect::<String>().trim().to_string();
        let (name, mut title, text) = (short(&name, 60).replace('\n', " "), short(&title, 120).replace('\n', " "), short(&text, 1000));
        if id.is_empty() || id.len() > 64 {
            return Err("That notification has no valid id.".into());
        }
        if title.is_empty() {
            title.clone_from(&name);
        }
        let now = Zoned::now().timestamp().as_second();
        if let Some(was) = self.inbox.same(&id, &app, &title, &text) {
            if let Some(n) = self.notes.iter_mut().find(|n| n.device == d.id && n.id == was) {
                n.id = id;
            }
            return Ok(());
        }
        // One-time codes are for this moment only.
        if code.is_none() {
            self.inbox.take(&id, &app, &name, &title, &text, reply, if at > 0 { at.min(now) } else { now });
            self.known();
        }
        if at > 0 {
            return Ok(());
        }
        let code = code.filter(|c| (4..=10).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_alphanumeric()));
        let copy = code.as_ref().map(|c| format!("Copy {c}"));
        let mut buttons = vec!["default", "Open"];
        if let Some(c) = &copy {
            buttons.extend(["code", c]);
        }
        if reply {
            buttons.extend(["inline-reply", "Reply"]);
        }
        buttons.extend(["open", "Open here"]);
        let old = self.notes.iter().position(|n| n.device == d.id && n.id == id).map(|i| self.notes.remove(i).number);
        if let (Some(c), None, true) = (&code, old, self.care.on("codes")) {
            self.clip.0.clone_from(c);
            let r = self.agent.exec.set_clipboard(c).await;
            self.agent.log("notification", "copy a code by itself", r.is_ok(), "");
            if r.is_ok() {
                title = format!("{title}. Code {c} is copied");
            }
        }
        if reply && old.is_none() {
            self.signal(Signal::Message);
        }
        let icon = self.apps.icon(&app);
        let number = self.agent.exec.phone_note(old.unwrap_or(0), &name, &title, &text, &buttons, icon.as_deref()).await?;
        // The desktop forgets old ones too.
        if self.notes.len() >= 50 {
            self.notes.remove(0);
        }
        self.notes.push(Note { number, device: d.id.clone(), id, app, name, code });
        Ok(())
    }

    fn known(&mut self) {
        *self.agent.people.borrow_mut() = self.inbox.people();
    }

    /// Reminders that are due before the day ends.
    fn today(&self, now: &Zoned) -> Vec<String> {
        let end = now.end_of_day().map_or(0, |e| e.timestamp().as_second());
        let store = self.agent.store.borrow();
        let mut l: Vec<_> = store.list.iter().filter(|r| r.due <= end).collect();
        l.sort_by_key(|r| r.due);
        l.iter().take(8).map(|r| format!("{}: {}", pretty(r.due, now), r.text)).collect()
    }

    /// The morning overview, and somebody who has waited too long for an answer.
    fn look_after(&mut self) {
        let now = Zoned::now();
        if !self.care.hushed() {
            let nudge = if self.care.on("nudges") { self.inbox.nudge(&now) } else { None };
            if let Some((title, text)) = nudge {
                self.announce(&format!("{title}: {text}"), State::Done, None, Vec::new());
                self.todo.push(Deed::Show(title, text));
            }
            if self.care.on("brief") && (7..12).contains(&now.hour()) {
                let more = self.today(&now);
                if let Some(text) = self.inbox.brief(&now, more, false) {
                    self.announce(&text, State::Done, None, Vec::new());
                    let (title, rest) = text.split_once('\n').unwrap_or(("LinkAgent", &text));
                    self.todo.push(Deed::Show(title.into(), rest.into()));
                }
            }
        }
        self.inbox.save();
    }

    /// Has long conversations told in a sentence. The answer comes a few seconds later, by itself.
    fn shorten(&mut self, l: Vec<crate::inbox::Long>) {
        if l.is_empty() || self.thinking || self.agent.exec.dry || !self.care.on("summaries") {
            return;
        }
        let Some(mind) = crate::mind::Mind::find(&self.agent.paths.root) else { return };
        self.thinking = true;
        let tx = self.tx.clone();
        tokio::task::spawn_local(async move {
            let r = mind.shorten(l).await;
            let _ = tx.send(Msg::Short(r)).await;
        });
    }

    /// The phone goes on with the video that plays here, at the same place, or else with the address that was copied last.
    async fn handoff(&mut self) -> Result<String, String> {
        let Some(d) = self.agent.devices.borrow().list.first().map(|d| d.id.clone()) else { return Err("No phone is paired.".into()) };
        if !self.hears(&d) {
            return Err("Your phone is not connected right now.".into());
        }
        let (title, url) = match self.agent.exec.playing_page().await {
            Some(p) => p,
            None => {
                let clip = self.agent.exec.clipboard().await.unwrap_or_default();
                let clip = clip.trim();
                if !(clip.starts_with("https://") || clip.starts_with("http://")) || clip.contains(char::is_whitespace) || clip.len() > 2000 {
                    return Err("Nothing in the browser plays right now. For a page, copy its address first (Ctrl+L, Ctrl+C), then ask again.".into());
                }
                (String::new(), clip.to_string())
            }
        };
        self.order(&d, PhoneAct::Link, &title, &url);
        Ok(if title.is_empty() { "Your phone has the page you copied. Tap the notification there.".into() } else { format!("Paused here. Tap the notification on your phone to go on with {title}.") })
    }

    /// Sends a message that was approved: as an answer to a notification if there is one, or else with WhatsApp. As an SMS if
    /// that was asked for, or if they have no WhatsApp.
    fn send_text(&mut self, who: &str, text: &str, sms: bool) -> Result<String, String> {
        let open = if sms { None } else { self.inbox.answerable(who) };
        let sms = sms || self.agent.contacts.borrow().get(who).is_some_and(|p| !p.whats);
        let of = open.as_ref().and_then(|o| self.notes.iter().find(|n| n.id == o.0)).map(|n| n.device.clone());
        let Some(d) = of.or_else(|| self.agent.devices.borrow().list.first().map(|d| d.id.clone())) else { return Err("No phone is paired.".into()) };
        if !self.hears(&d) {
            return Err("Your phone is not connected right now, so nothing was sent.".into());
        }
        Ok(match open {
            Some((id, who, app)) => {
                self.order(&d, PhoneAct::Reply, &id, text);
                self.inbox.gone(&id);
                self.known();
                format!("Your phone sends it to {who} in {app}.")
            }
            None if !sms && self.heard.get(&d).is_some_and(|h| h.phone.app >= NEW) => {
                self.order(&d, PhoneAct::Whats, who, text);
                format!("Your phone sends it to {who} in WhatsApp. It tells you here how that went.")
            }
            None => {
                self.order(&d, PhoneAct::Text, who, text);
                format!("Your phone looks for {who} in your contacts and sends the SMS. It tells you here how that went.")
            }
        })
    }

    /// Something was done with a notification on the desktop. Gives it back if it is not one of the phone's.
    async fn noted(&mut self, b: Press) -> Option<Press> {
        let (Press::Button(number, _) | Press::Closed(number, _) | Press::Replied(number, _)) = &b;
        let Some(i) = self.notes.iter().position(|n| n.number == *number) else { return Some(b) };
        // One that only left the screen by itself is still in the desktop's list, where its buttons work.
        if matches!(b, Press::Closed(_, 1)) {
            return None;
        }
        let n = self.notes.remove(i);
        let r = match b {
            Press::Replied(_, text) => {
                let text: String = text.trim().chars().take(MAX_TEXT).collect();
                if text.is_empty() {
                    return None;
                }
                let r = match self.hears(&n.device) {
                    true => {
                        self.order(&n.device, PhoneAct::Reply, &n.id, &text);
                        self.inbox.gone(&n.id);
                        self.known();
                        Ok(())
                    }
                    false => Err(format!("The phone does not listen right now, so this was not sent:\n{text}")),
                };
                self.agent.log("notification", &format!("answer in {}", n.name), r.is_ok(), "");
                r
            }
            Press::Button(_, a) if a == "code" => {
                let r = self.agent.exec.set_clipboard(n.code.as_deref().unwrap_or_default()).await;
                self.agent.log("notification", "copy a code", r.is_ok(), "");
                r.map(|_| ())
            }
            Press::Button(..) => {
                let app = App::new(n.name.clone(), vec![self.bin(), "app".into(), n.app.clone()]);
                self.agent.exec.open(&app).map(|_| ())
            }
            Press::Closed(_, 2) => {
                self.order(&n.device, PhoneAct::Dismiss, &n.id, "");
                self.inbox.gone(&n.id);
                self.known();
                Ok(())
            }
            Press::Closed(..) => Ok(()),
        };
        if let Err(e) = r {
            if let Err(e) = self.agent.exec.notify(&n.name, &e, &[], false).await {
                eprintln!("{e}");
            }
        }
        None
    }

    fn bin(&self) -> String {
        self.agent.paths.root.join("linkagent").display().to_string()
    }

    /// For a phone that listens: it goes along with the next news.
    fn order(&mut self, device: &str, act: PhoneAct, ring: &str, text: &str) {
        let at = Zoned::now().timestamp().as_second();
        let o = Order { id: self.new_id(), act, ring: ring.into(), text: text.into() };
        self.orders.push((device.into(), at, o));
        self.chat.touch();
        (self.urgent, self.wake) = (true, true);
    }

    /// One of the phone's apps is in a window here, so the phone must not go to sleep for a while.
    fn awake(&mut self, secs: u64) -> Reply {
        let d = self.agent.devices.borrow().list.first().map(|d| d.id.clone());
        let knows = |d: &String| self.here(d).is_some() && self.heard.get(d).is_some_and(|h| h.phone.app >= 25);
        let d = d.filter(knows);
        if let Some(d) = &d {
            self.order(d, PhoneAct::Awake, "", &secs.min(600).to_string());
        }
        Reply { ask: None, ok: d.is_some(), msg: String::new() }
    }

    /// How a phone is connected right now, if it is.
    fn here(&self, id: &str) -> Option<Via> {
        let h = self.heard.get(id)?;
        let waits = self.follows.iter().any(|f| f.device.id == id && f.alive());
        (waits || h.at.elapsed() < HERE).then_some(h.via)
    }

    /// The way to a phone whose app Android has put to sleep: its debugging service still answers and can wake it.
    fn rope(&self, id: &str) -> Option<&str> {
        if self.woken.get(id).is_some_and(|t| t.elapsed() > WAKES) {
            return None;
        }
        let ip = self.doors.ip(id).map(|ip| format!("{ip}:"));
        let mine = self.adb.iter().find(|s| ip.as_ref().is_some_and(|ip| s.starts_with(ip)));
        // These are the ways to the paired phone only. With a single one there is no doubt which it is.
        let only = self.agent.devices.borrow().list.len() == 1;
        mine.or(self.adb.first().filter(|_| only)).map(String::as_str)
    }

    /// Whether something said now gets to the phone at once, awake or not.
    fn hears(&self, id: &str) -> bool {
        self.here(id).is_some() || self.rope(id).is_some()
    }

    /// Wakes the phones that are not listening, if there is a way.
    fn rouse(&mut self) {
        let ids: Vec<String> = self.agent.devices.borrow().list.iter().map(|d| d.id.clone()).collect();
        for id in ids {
            if self.here(&id).is_some() {
                continue;
            }
            let Some(serial) = self.rope(&id).map(String::from) else { continue };
            if let std::collections::hash_map::Entry::Vacant(e) = self.woken.entry(id) {
                e.insert(Instant::now());
                tokio::task::spawn_local(crate::adb::wake(serial));
            }
        }
    }

    /// Asks the phone from time to time which apps are used the most.
    fn count_apps(&mut self) {
        const OLD: Duration = Duration::from_secs(3 * 3600);
        let Some(serial) = self.adb.first() else { return };
        if self.counted.is_none_or(|t| t.elapsed() > OLD) && self.apps.any() {
            self.counted = Some(Instant::now());
            tokio::task::spawn_local(crate::adb::used(serial.clone(), self.tx.clone()));
        }
    }

    /// Android's debugging service reaches other phones than before.
    fn ropes(&mut self, now: Vec<String>) {
        for s in now.iter().filter(|s| !self.adb.contains(s)) {
            if let (false, Some(port)) = (crate::adb::wireless(s), self.lan.port()) {
                let s = s.clone();
                tokio::task::spawn_local(async move {
                    crate::adb::reverse(&s, port).await;
                });
            }
        }
        // One that just came is worth a new try.
        if now.iter().any(|s| !self.adb.contains(s)) {
            self.woken.clear();
            self.wake = true;
        }
        self.adb = now;
        self.count_apps();
        self.chat.touch();
    }

    /// A line for each phone, for "status".
    fn ways(&self) -> String {
        let line = |d: &Device| {
            let battery = self.heard.get(&d.id).and_then(|h| h.phone.battery).map_or(String::new(), |b| format!(", battery {b}%"));
            match self.here(&d.id) {
                Some(Via::Wifi) => format!("\n  {}: connected over the network{battery}", d.name),
                Some(Via::Cable) => format!("\n  {}: connected over the cable{battery}", d.name),
                Some(Via::Bluetooth) => format!("\n  {}: connected over Bluetooth{battery}", d.name),
                None if self.rope(&d.id).is_some() => format!("\n  {}: connected, asleep until there is something for it{battery}", d.name),
                None => format!("\n  {}: not connected", d.name),
            }
        };
        self.agent.devices.borrow().list.iter().map(line).collect()
    }

    /// Notices phones that come and go. Those that go do not say so.
    fn presence(&mut self) {
        let ids: Vec<String> = self.agent.devices.borrow().list.iter().map(|d| d.id.clone()).collect();
        let now: Vec<(String, Via)> = ids.into_iter().filter_map(|id| self.here(&id).map(|v| (id, v))).collect();
        let last = self.heard.values().map(|h| h.at + HERE + Duration::from_millis(20)).filter(|t| *t > Instant::now()).min();
        self.fade = last.map(tokio::time::Instant::from_std);
        if now == self.present {
            return;
        }
        // Perhaps it only lost its way here.
        if self.present.iter().any(|(id, _)| !now.iter().any(|n| n.0 == *id)) {
            self.knock();
        }
        self.present = now;
        self.chat.touch();
    }

    fn knock(&self) {
        if let Some(port) = self.lan.port() {
            let id = linkagent_core::device_id(&self.agent.devices.borrow().own.public);
            self.doors.knock(&id, port);
        }
    }

    async fn sound_over(&mut self, d: Device, id: String, why: String) {
        let mut out = false;
        if let Some(i) = self.rings.iter().position(|r| r.device.id == d.id && r.id == id) {
            let r = self.rings.remove(i);
            out = r.out;
            if !out {
                self.agent.exec.close(r.note).await;
            }
            self.chat.touch();
        }
        self.agent.log(&d.source(), "live sound", true, &why);
        if !why.starts_with("Stopped") {
            let title = if out { format!("{} stopped playing this laptop's sound", d.name) } else { format!("Sound from {} ended", d.name) };
            if let Err(e) = self.agent.exec.notify(&title, &why, &[], false).await {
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

    /// The phone that lies near, as far as its hotspot goes: the first one that hears the laptop.
    fn near_phone(&self) -> spot::Phone {
        let l = self.agent.devices.borrow();
        let some = l.list.iter().find(|d| self.here(&d.id).is_some());
        some.map_or_else(Default::default, |d| {
            let p = self.heard.get(&d.id).map(|h| h.phone.clone()).unwrap_or_default();
            spot::Phone { here: true, spot: p.spot, dead: p.dead, battery: p.battery }
        })
    }

    /// Has the hotspot's next step done.
    fn spot_do(&mut self, l: Vec<spot::Do>) {
        for d in l {
            match d {
                spot::Do::Phone(on) => {
                    let id = self.agent.devices.borrow().list.iter().find(|d| self.here(&d.id).is_some()).map(|d| d.id.clone());
                    self.agent.log("hotspot", if on { "turn it on" } else { "turn it off" }, id.is_some(), "");
                    if let Some(id) = id {
                        self.order(&id, if on { PhoneAct::SpotOn } else { PhoneAct::SpotOff }, "", "");
                    }
                }
                spot::Do::Join(id) => {
                    if !self.agent.exec.dry {
                        tokio::task::spawn_local(spot::join(id));
                    }
                }
                spot::Do::Scan => {
                    let (tx, id) = (self.tx.clone(), self.spot.home().to_string());
                    tokio::task::spawn_local(async move { tx.send(Msg::Air(spot::near(id).await)).await });
                }
                spot::Do::Probe => {
                    let tx = self.tx.clone();
                    tokio::task::spawn_local(async move { tx.send(Msg::Probed(spot::probe().await)).await });
                }
                spot::Do::Say(text, b) => {
                    let failed = b.iter().any(|b| b.0 == "Try again");
                    self.announce(&text, if failed { State::Failed } else { State::Done }, None, b.into_iter().map(|(l, s)| button(l, s)).collect());
                }
            }
        }
    }

    /// Looks whether the phone's hotspot has to step in, or can go.
    fn hotspot(&mut self) {
        let phone = self.near_phone();
        // The laptop is a guest of the phone if the phone is its router.
        if self.spot.net.up && phone.spot == Some(true) {
            let l: Vec<String> = self.agent.devices.borrow().list.iter().map(|d| d.id.clone()).collect();
            if near::gateway().is_some_and(|g| l.iter().any(|id| self.doors.ip(id) == Some(g))) {
                self.spot.guest();
            }
        }
        let (air, probed) = self.spot_seen;
        let l = self.spot.step(phone, air, probed, Zoned::now().timestamp().as_second());
        if !l.is_empty() {
            self.spot_seen = (false, None);
        }
        self.spot_do(l);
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
            return fail("No sound is shared right now.");
        }
        if matches!(what, PhoneAct::Hear | PhoneAct::Unhear) {
            return match self.able(NEW) {
                Err(e) => fail(&e),
                Ok(d) => {
                    if what == PhoneAct::Hear && !self.agent.exec.dry {
                        // The phone's own sound goes back first, or the laptop's would come right back here.
                        tokio::task::spawn_local(async { drop(crate::blue::tune("", false).await) });
                    }
                    self.order(&d, what, "", "");
                    let msg = if what == PhoneAct::Hear { "Your phone plays the laptop's sound now, in your headphones if they are connected." } else { "The laptop's sound no longer goes to your phone." };
                    Reply { ask: None, ok: true, msg: msg.into() }
                }
            };
        }
        let near: Vec<&Device> = list.iter().filter(|d| self.follows.iter().any(|f| f.device.id == d.id) || self.hears(&d.id)).collect();
        if !near.is_empty() {
            let names = near.iter().map(|d| d.name.as_str()).collect::<Vec<_>>().join(", ");
            let near: Vec<String> = near.iter().map(|d| d.id.clone()).collect();
            near.iter().for_each(|d| self.order(d, what, "", ""));
            let msg = match what {
                PhoneAct::Find => format!("{names} is ringing at full volume. It stops when you pick it up."),
                PhoneAct::Listen => format!("Asked {names}. Somebody has to allow it there each time."),
                PhoneAct::Mute => format!("Muted {names}."),
                PhoneAct::Unmute => format!("{names} rings again."),
                _ => format!("Told {names}."),
            };
            return Reply { ask: None, ok: true, msg };
        }
        if self.relay.is_none() {
            return fail(match what {
                PhoneAct::Stop | PhoneAct::Snooze => "No phone has reported an alarm that can do that.",
                _ => "I cannot reach your phone right now. Open LinkAgent on it, or set up the relay. See \"Away from home\" in README.md.",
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

    /// Whether a phone's message with this id still has to be done. Otherwise the answer it gets.
    fn fresh(&mut self, source: &str, d: &Device, id: &str, what: &str) -> Result<String, Reply> {
        let no = |msg: String| Err(Reply { ask: None, ok: false, msg });
        if id.is_empty() || id.len() > 64 {
            return no("That message has no valid id.".into());
        }
        let key = format!("{}:{id}", d.id);
        match self.seen.check(&key, Zoned::now().timestamp().as_second()) {
            Ok(None) => Ok(key),
            Ok(Some(earlier)) => {
                self.agent.log(source, what, false, "rejected: this id was already used");
                Err(earlier)
            }
            Err(e) => no(format!("Could not save: {e}")),
        }
    }

    /// Starts a command. It runs beside everything else, and `finish` gets what came of it.
    fn begin(&mut self, work: Work, req: Request) {
        if let Request::Pick { ask, n } = &req {
            if let Some(r) = self.answered(ask, *n, "Not now") {
                if let Some(key) = &work.key {
                    self.seen.answered(key, &r);
                }
                return self.hand_back(work.back, r);
            }
        }
        let (agent, tx) = (self.agent.clone(), self.tx.clone());
        tokio::task::spawn_local(async move {
            let a = agent.handle(req, &work.source).await;
            let _ = tx.send(Msg::Done(work, a)).await;
        });
    }

    /// A sentence or an answer in the conversation: shown as received at once, and with what is being done.
    fn converse(&mut self, id: &str, from: &str, req: Request, work: Work) {
        if matches!(&req, Request::Pick { ask, .. } if self.asked.iter().any(|a| a.id == *ask)) {
            return self.begin(work, req);
        }
        let at = Zoned::now().timestamp().as_second();
        let blank = Line {
            id: id.into(),
            rev: 0,
            at,
            me: true,
            from: from.into(),
            text: String::new(),
            state: State::Done,
            ask: None,
            picked: None,
            card: None,
            buttons: Vec::new(),
            ping: false,
        };
        match &req {
            Request::Do { text } => self.chat.put(Line { text: text.clone(), ..blank.clone() }),
            Request::Pick { ask, n } => {
                let line = self.chat.lines.iter().find(|l| l.ask.as_ref().is_some_and(|a| a.id == *ask)).map(|l| l.id.clone());
                if let Some(line) = line {
                    self.chat.change(&line, |l| {
                        let picked = l.ask.take().and_then(|a| a.options.get((*n)?).cloned());
                        l.picked = Some(picked.unwrap_or_else(|| "Not now".into()));
                    });
                }
            }
            _ => {}
        }
        let answer = format!("{id}-a");
        let text = self.agent.doing(&req).to_string();
        self.chat.put(Line { id: answer.clone(), me: false, from: String::new(), text, state: State::Working, ..blank });
        self.urgent = true;
        self.begin(Work { line: Some(answer), ..work }, req);
    }

    /// Says something in the conversation that nobody asked for just now.
    fn announce(&mut self, text: &str, state: State, card: Option<Card>, buttons: Vec<Button>) {
        self.put("", text, state, card, buttons, false);
    }

    /// Like `announce`, and a notification on the phone even while the app is open there: somebody waits for this.
    fn alert(&mut self, text: &str, state: State, buttons: Vec<Button>) {
        self.put("", text, state, None, buttons, true);
    }

    /// [from] is the program that says it, or nobody for LinkAgent itself.
    fn put(&mut self, from: &str, text: &str, state: State, card: Option<Card>, buttons: Vec<Button>, ping: bool) {
        self.line(false, from, text, state, card, buttons, ping);
    }

    #[allow(clippy::too_many_arguments)]
    fn line(&mut self, me: bool, from: &str, text: &str, state: State, card: Option<Card>, buttons: Vec<Button>, ping: bool) {
        let mut id = linkagent_core::hex(&linkagent_core::random());
        id.truncate(16);
        self.chat.put(Line {
            id,
            rev: 0,
            at: Zoned::now().timestamp().as_second(),
            me,
            from: from.into(),
            text: text.into(),
            state,
            ask: None,
            picked: None,
            card,
            buttons,
            ping,
        });
        (self.urgent, self.wake) = (true, true);
    }

    /// What a command leaves for the daemon to do. None when it takes longer: then `finish` is called again.
    async fn go_on(&mut self, w: Work, mut a: Answer) -> Option<(Work, Answer)> {
        let Some(next) = a.next.take() else { return Some((w, a)) };
        let set = |a: &mut Answer, r: Result<String, String>| {
            (a.reply.ok, a.reply.msg) = r.map_or_else(|e| (false, e), |m| (true, m));
        };
        let now = Zoned::now().timestamp().as_second();
        match next {
            Next::Send(p) => match &w.device {
                // Approved on this phone, which now comes and gets it.
                Some(d) => {
                    match self.files.offer(&d.id, &p, true, now) {
                        Ok(_) => self.show_file(&p, None),
                        Err(e) => set(&mut a, Err(e)),
                    }
                }
                None => a.reply = self.offer(&p, None),
            },
            Next::Phones(PhoneAct::Stop) if self.ringer.is_some() => {
                self.hush_ring().await;
                set(&mut a, Ok("The laptop is quiet again.".into()));
            }
            Next::Phones(act) => a.reply = self.tell_to(act),
            Next::Hush => {
                let r = self.hush().await;
                if r.is_err() && !self.laptop.players.is_empty() {
                    a.buttons = vec![button("Pause the music", "pause")];
                }
                set(&mut a, r);
            }
            Next::Ping(text, to) => a.reply = self.ping(&text, to, w.device.as_ref()).await,
            Next::Link(anew) => {
                if anew {
                    self.relink();
                }
                let s = self.link();
                a.buttons = if anew { Vec::new() } else { vec![button("Reconnect", "reconnect my phone")] };
                set(&mut a, Ok(if anew { format!("I am looking for your phone on every way there is.\n{s}") } else { s }));
            }
            Next::Plan(run) => return self.step(w, a, run),
            Next::Give(path, who) => {
                let r = self.give(&path, &who);
                set(&mut a, r);
            }
            Next::Spot(None) => {
                a.reply.msg = self.spot.how(self.near_phone());
                a.buttons = vec![button("Turn on", "hotspot on"), button("Turn off", "hotspot off")];
            }
            Next::Spot(Some(on)) => {
                let (r, l) = self.spot.want(on, self.near_phone(), now);
                self.spot_do(l);
                set(&mut a, r);
            }
            Next::SpotAuto(on) => {
                self.spot.set_auto(on);
                let r = if on { "Okay. When the Wi-Fi goes and your phone is near, its hotspot turns on by itself." } else { "Okay, your phone's hotspot only turns on when you say so." };
                a.buttons = vec![if on { button("Undo", "hotspot auto off") } else { button("Undo", "hotspot auto on") }];
                set(&mut a, Ok(r.into()));
            }
            Next::Rule(s) => {
                let changes = s != crate::triggers::Said::List;
                let r = self.triggers.change(s, &Zoned::now());
                if changes && r.is_ok() {
                    self.auto_rev = self.chat.touch();
                    if let Some(t) = self.triggers.list.last().filter(|_| r.as_ref().is_ok_and(|m| m.starts_with("Okay."))) {
                        a.buttons = vec![button("Undo", &format!("delete automation {}", t.id))];
                    }
                }
                set(&mut a, r);
            }
            Next::Tune(on) => {
                // "Off" is meant for both directions.
                if let (false, Ok(d)) = (on, self.able(NEW)) {
                    self.order(&d, PhoneAct::Unhear, "", "");
                }
                let r = if self.agent.exec.dry { Ok(format!("would play the phone's sound here: {on}")) } else { crate::blue::tune("", on).await };
                set(&mut a, r);
            }
            Next::Launch(package, name) => {
                let d = w.device.as_ref().map(|d| d.id.clone());
                let r = d.map_or(Err("No phone is paired.".to_string()), |d| {
                    self.order(&d, PhoneAct::Launch, &package, &name);
                    Ok(format!("Opening {name} on your phone."))
                });
                set(&mut a, r);
            }
            Next::Call(who, true) => {
                if let Err(e) = self.able(NEW) {
                    set(&mut a, Err(e));
                    return Some((w, a));
                }
                let (tx, dry) = (self.tx.clone(), self.agent.exec.dry);
                tokio::task::spawn_local(async move {
                    let r = if dry { Ok(()) } else { crate::blue::speak("").await };
                    a.next = Some(Next::Speak(who, r));
                    let _ = tx.send(Msg::Done(w, a)).await;
                });
                return None;
            }
            Next::Call(who, false) => {
                let r = self.able(NEW).map(|d| {
                    self.order(&d, PhoneAct::Call, &who, "");
                    format!("Calling {who}. Speak on your phone.")
                });
                a.buttons = vec![button("Hang up", "hang up")];
                set(&mut a, r);
            }
            Next::Speak(who, Err(e)) => {
                a.buttons = vec![button("Call on the phone", &format!("call {who} on my phone"))];
                set(&mut a, Err(format!("I did not call, because you could not speak here. {e}")));
            }
            Next::Speak(who, Ok(())) => {
                let r = self.able(NEW).map(|d| {
                    self.order(&d, PhoneAct::Call, &who, "laptop");
                    format!("Calling {who}. Speak here, the laptop is your phone's headset now.")
                });
                a.buttons = vec![button("Hang up", "hang up")];
                set(&mut a, r);
            }
            Next::PhoneBattery => {
                let l: Vec<String> = self.agent.devices.borrow().list.iter().filter_map(|d| {
                    let p = &self.heard.get(&d.id)?.phone;
                    let n = p.battery?;
                    let far = if self.hears(&d.id) { "" } else { ", when I last heard from it" };
                    Some(format!("{} is at {n}%{}{far}.", d.name, if p.charging { " and charging" } else { "" }))
                }).collect();
                set(&mut a, if l.is_empty() { Err("Your phone has not told me yet. Open LinkAgent on it once.".into()) } else { Ok(l.join("\n")) });
            }
            Next::Later(p, at) => {
                self.planned = Some((at.timestamp().as_second(), p));
                a.buttons = vec![button("Undo", "keep it on")];
                let what = match p {
                    Power::Sleep => "goes to sleep",
                    Power::Shutdown => "shuts down",
                    Power::Restart => "restarts",
                };
                set(&mut a, Ok(format!("Okay. The laptop {what} {}. I tell you a minute before.", crate::reminders::pretty(at.timestamp().as_second(), &Zoned::now()))));
            }
            Next::Auto(None) => a.reply.msg = self.care.list(),
            Next::Auto(Some((part, on))) => {
                let r = self.care.switch(&part, on);
                self.auto_rev = self.chat.touch();
                self.urgent = true;
                a.buttons = vec![button("Undo", &format!("auto {part} {}", if on { "off" } else { "on" }))];
                set(&mut a, r);
            }
            Next::Light(l) => {
                let r = self.light(l).await;
                if self.lights.out || self.lights.dark {
                    a.buttons = vec![button("Lights on", "lights on")];
                }
                set(&mut a, r);
            }
            Next::Quiet(secs) => {
                self.todo.extend(self.care.hush(secs, now));
                self.quiet_phones(secs.is_some());
                let r = match secs {
                    Some(s) if s < 12 * 3600 => format!("Do not disturb for {}, here and on the phone.", crate::care::long(s)),
                    Some(_) => "Do not disturb is on, here and on the phone.".into(),
                    None => "Notifications show again, here and on the phone.".into(),
                };
                if secs.is_some() {
                    a.buttons = vec![button("End it", "do not disturb off")];
                }
                set(&mut a, Ok(r));
            }
            Next::Ring => {
                let r = self.ring_here().await;
                a.buttons = vec![button("Stop", "stop ringing")];
                set(&mut a, r);
            }
            Next::Look(l) => {
                let z = Zoned::now();
                let long = if l == Look::Brief {
                    let more = self.today(&z);
                    a.reply.msg = self.inbox.brief(&z, more, true).unwrap_or_default();
                    Vec::new()
                } else {
                    let (text, long) = self.inbox.look(l, &z);
                    a.reply.msg = text;
                    long
                };
                self.known();
                self.shorten(long);
                a.hide("the phone's messages");
            }
            Next::Handoff => {
                let r = self.handoff().await;
                set(&mut a, r);
            }
            Next::Text(who, text, sms) => {
                let r = self.send_text(&who, &text, sms);
                set(&mut a, r);
            }
            Next::Notices(false) => {
                a.reply.msg = self.notices.say();
                a.hide("the laptop's notifications");
            }
            Next::Notices(true) => {
                let rev = self.chat.touch();
                self.notices.clear(rev);
                set(&mut a, Ok("The laptop's notifications are gone from the app.".into()));
            }
            Next::Jobs => {
                let l = self.jobs.list();
                let some: Vec<&Task> = l.iter().filter(|j| j.active()).collect();
                let shown: Vec<&Task> = if some.is_empty() { l.iter().take(3).collect() } else { some };
                let msg = match shown.as_slice() {
                    [] => "Nothing is downloading right now.".to_string(),
                    [j, ..] if !j.active() => format!("Nothing is running. The last one: {}", describe(j)),
                    [j] => describe(j),
                    l => format!("{} are running.\n{}", l.len(), l.iter().map(|j| describe(j)).collect::<Vec<_>>().join("\n")),
                };
                // Those in a terminal have no buttons, only words.
                let typed = self.chores.downloads().join("\n");
                let msg = match (typed.is_empty(), shown.iter().any(|j| j.active())) {
                    (true, _) => msg,
                    (_, true) => format!("{msg}\n{typed}"),
                    _ => typed,
                };
                a.card = (!shown.is_empty()).then(|| Card::Jobs { ids: shown.iter().map(|j| j.id.clone()).collect() });
                if a.card.is_some() && w.line.is_some() && shown.len() > 1 {
                    // The card has the rest.
                    a.reply.msg = format!("{} are running.", shown.len());
                } else {
                    a.reply.msg = msg;
                }
            }
            Next::Job(what, words) => {
                let l = self.jobs.find(&words, what);
                let word = match what {
                    JobAct::Pause => "Paused",
                    JobAct::Resume => "Going on with",
                    JobAct::Cancel => "Cancelled",
                };
                let r = match l.as_slice() {
                    [] if words.is_empty() => Err("Nothing is running that I could do that to.".to_string()),
                    [] if words == "render" => Err(match crate::works::find(std::path::Path::new("/proc"), "render") {
                        Some(r) => format!("I only stop downloads and copies. \"{}\" is running, but only you can end that.", r.name),
                        None => "No render is running that I know of.".into(),
                    }),
                    [] => Err(format!("No download matches \"{words}\".")),
                    l => {
                        let mut r = Ok(());
                        for j in l {
                            r = r.and(self.job(&j.id, what).await);
                        }
                        r.map(|()| format!("{word} {}.", l.iter().map(|j| j.name.as_str()).collect::<Vec<_>>().join(", ")))
                    }
                };
                set(&mut a, r);
            }
            Next::After(None) => {
                let stays = self.care.stay();
                let r = match (self.jobs.after.take(), self.going.take().map(|_| ()).or(self.planned.take().map(|_| ()))) {
                    (None, None) if stays => "Okay, it stays on until the battery is empty.",
                    (None, None) => "It stays on anyway.",
                    _ => "Okay, it stays on.",
                };
                self.jobs_rev = self.chat.touch();
                set(&mut a, Ok(r.into()));
            }
            Next::After(Some(p)) => {
                let what = turns(p);
                let n = self.jobs.list().iter().filter(|j| j.active()).count();
                // No download, but perhaps a render or a build.
                let other = if n == 0 { self.wait_for("", Some(p)).ok() } else { None };
                let r = match n {
                    0 => match other {
                        Some(said) => {
                            a.buttons = vec![button("Undo", "keep it on")];
                            Ok(said)
                        }
                        None => Err("Nothing is downloading right now, so there is nothing to wait for.".into()),
                    },
                    n => {
                        self.jobs.after = Some(p);
                        self.jobs_rev = self.chat.touch();
                        a.buttons = vec![button("Undo", "keep it on")];
                        Ok(format!("Okay. {what} once {} finished.", if n == 1 { "that is" } else { "all of them are" }))
                    }
                };
                set(&mut a, r);
            }
            Next::Fetch(url) if url.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("magnet:")) => {
                let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
                let dir = crate::files::locate(&home, "Downloads");
                let r = crate::torrent::link(&url).ok_or("That magnet link is not complete. Copy it again as a whole.".to_string());
                let r = r.and_then(|l| self.jobs.magnet(&l, &dir)).map(|j| {
                    a.card = Some(Card::Jobs { ids: vec![j.id] });
                    format!("Looking for {}. It starts once I know how large it is.", j.name)
                });
                self.jobs_rev = self.chat.touch();
                set(&mut a, r);
            }
            Next::Game(id, name) => {
                let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
                if crate::steam::state(&home, id).is_some_and(|s| s.ready) {
                    a.buttons = vec![button("Open it", &format!("open {name}"))];
                    set(&mut a, Ok(format!("{name} is installed already.")));
                } else {
                    let app = crate::apps::App::new("Steam".into(), crate::steam::command(&home, id));
                    let r = self.agent.exec.open(&app).map(|_| {
                        let j = self.jobs.steam(&home, id, &name);
                        self.jobs_rev = self.chat.touch();
                        a.card = Some(Card::Jobs { ids: vec![j.id] });
                        a.buttons = vec![button("Show my screen", "show my screen")];
                        format!("Steam is asking on the laptop where to install {name}. Press Install there, and I follow the download.")
                    });
                    set(&mut a, r);
                }
            }
            Next::Place(name) => {
                let r = self.place(&name).map(|j| {
                    let said = format!("Downloading {} to {name}.", j.name);
                    a.card = Some(Card::Jobs { ids: vec![j.id] });
                    said
                });
                set(&mut a, r);
            }
            Next::Fetch(url) => {
                let tx = self.tx.clone();
                tokio::task::spawn_local(async move {
                    let s = jobs::prepare(&url).await;
                    let _ = tx.send(Msg::Fetch(w, a, s)).await;
                });
                return None;
            }
            Next::Level(who, n) => {
                let r = self.wait_level(&who, n);
                set(&mut a, r);
            }
            Next::Watch(name, p) => {
                let r = self.wait_for(&name, p);
                if r.is_ok() && p.is_some() {
                    a.buttons = vec![button("Undo", "keep it on")];
                }
                set(&mut a, r);
            }
        }
        Some((w, a))
    }

    /// A command has run: does the rest, writes it down and tells whoever asked.
    async fn finish(&mut self, w: Work, a: Answer) {
        let Some((w, a)) = self.go_on(w, a).await else { return };
        self.agent.note(&w.source, &a);
        if let Some(key) = &w.key {
            self.seen.answered(key, &a.reply);
        }
        if let Some(line) = &w.line {
            let private = a.private();
            let (x, ok, msg) = (a.extra(), a.reply.ok, a.reply.msg.clone());
            self.chat.change(line, |l| {
                l.text = if private { "The clipboard went to the device that asked for it.".into() } else { msg };
                l.state = if ok { State::Done } else { State::Failed };
                (l.ask, l.card, l.buttons) = (x.ask, x.card, x.buttons);
            });
            self.urgent = true;
        }
        self.hand_back(w.back, a.reply);
        self.glance();
    }

    fn hand_back(&self, to: Back, r: Reply) {
        match to {
            Back::None => {}
            Back::Note => {
                let agent = self.agent.clone();
                let msg = if r.ask.is_some() { format!("{}\nAnswer in the LinkAgent widget or on the phone.", r.msg) } else { r.msg };
                tokio::task::spawn_local(async move {
                    if let Err(e) = agent.exec.notify("LinkAgent", &msg, &[], false).await {
                        eprintln!("{e}");
                    }
                });
            }
            Back::Cli(b) => drop(b.send(r)),
            Back::Widget(b) => drop(b.send((r.ok, r.msg))),
            b => {
                let id = match &b {
                    Back::Phone(_, id) | Back::Mail(_, id) => id.clone(),
                    _ => String::new(),
                };
                self.reply(b, ToPhone::Result { id, ok: r.ok, msg: r.msg, ask: r.ask });
            }
        }
    }

    /// Puts another program's question into the conversation. The answer goes to `back`, perhaps much later.
    fn ask(&mut self, text: &str, options: Vec<String>, from: &str, wait: u64, back: oneshot::Sender<Reply>) {
        let why = if self.agent.devices.borrow().list.is_empty() && self.widget.is_none() {
            "No phone is paired. Pair one with: ./linkagent pair"
        } else if text.trim().is_empty() || text.len() > 2000 {
            "The question is empty or too long."
        } else if !(1..=6).contains(&options.len()) || options.iter().any(|o| o.trim().is_empty() || o.chars().count() > 60) {
            "Give one to six answers to choose from, each up to 60 characters."
        } else if self.asked.len() >= 10 {
            "Ten questions are open already. Wait until they are answered."
        } else {
            ""
        };
        if !why.is_empty() {
            let _ = back.send(Reply { ask: None, ok: false, msg: why.into() });
            return;
        }
        let (id, now) = (self.new_id(), Zoned::now().timestamp().as_second());
        let wait = wait.clamp(10, 86_400);
        self.put(from, text, State::Done, None, Vec::new(), false);
        let line = self.chat.lines.last().map(|l| l.id.clone()).unwrap_or_default();
        let ask = Ask { id: id.clone(), options, until: now + wait as i64 };
        self.chat.change(&line, |l| l.ask = Some(ask));
        self.agent.log("cli", &format!("ask: {}", said(from, text)), true, "waiting for an answer");
        self.asked.push(Asked { id: id.clone(), line, from: from.into(), back });
        self.signal(Signal::Claude);
        let tx = self.tx.clone();
        tokio::task::spawn_local(async move {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            let _ = tx.send(Msg::Late(id)).await;
        });
    }

    /// Closes the questions of programs that have ended.
    fn unasked(&mut self) {
        let gone: Vec<String> = self.asked.iter().filter(|a| a.back.is_closed()).map(|a| a.id.clone()).collect();
        for id in gone {
            self.answered(&id, None, "No longer needed");
        }
    }

    /// Somebody tapped an answer, or it ends for another reason. Returns what to say to who tapped it, or nothing if the
    /// question is not from another program.
    fn answered(&mut self, ask: &str, n: Option<usize>, otherwise: &str) -> Option<Reply> {
        let i = self.asked.iter().position(|a| a.id == ask)?;
        let a = self.asked.remove(i);
        if self.asked.is_empty() {
            self.lights.signals.end(Signal::Claude);
        }
        let mut picked = None;
        self.chat.change(&a.line, |l| {
            picked = l.ask.take().and_then(|q| q.options.get(n?).cloned());
            l.picked = Some(picked.clone().unwrap_or_else(|| otherwise.into()));
        });
        self.urgent = true;
        let ok = picked.is_some();
        let msg = picked.unwrap_or_else(|| otherwise.into());
        self.agent.log("cli", "answer to a question", ok, &msg);
        let there = a.back.send(Reply { ask: None, ok, msg }).is_ok();
        let who = if a.from.is_empty() { "The program that asked" } else { &a.from };
        Some(Reply { ask: None, ok: there, msg: format!("{who} {}", if there { "has your answer." } else { "is no longer waiting for it." }) })
    }

    fn reply(&self, b: Back, m: ToPhone) {
        match b {
            Back::Phone(b, _) => drop(b.send(m)),
            Back::Mail(d, _) => {
                if let Err(e) = self.send(&d, DAY, m) {
                    eprintln!("relay: {e}");
                }
            }
            _ => {}
        }
    }

    /// Looks at volume, brightness and the like, if somebody is there to see them.
    fn glance(&mut self) {
        if self.follows.is_empty() && self.widget.is_none() && !self.heard.values().any(|h| h.at.elapsed() < HERE) {
            return;
        }
        // One look at a time. What changes meanwhile is worth another one.
        if self.glancing.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
            self.soon = Some(tokio::time::Instant::now() + SOON);
            return;
        }
        self.glancing = Some(Instant::now());
        let (agent, tx, name) = (self.agent.clone(), self.tx.clone(), host_name());
        let follow = self.watched() && !self.fronts;
        self.fronts |= follow;
        tokio::task::spawn_local(async move {
            if follow {
                crate::front::watch(&agent.exec, &agent.paths.root).await;
            }
            let vitals = crate::vitals::look(std::path::Path::new("/"));
            let (mut l, mut v) = tokio::join!(agent.exec.glance(&name), vitals);
            // Only worth asking while something has to be done about it.
            v.closes = v.hot() && !agent.exec.dry && crate::vitals::own(&v.top) && !agent.exec.windows(&v.top).await.is_empty();
            l.vitals = Some(v);
            let _ = tx.send(Msg::Glance(l)).await;
        });
    }

    /// A phone is in somebody's hand, or the widget was just opened.
    fn watched(&self) -> bool {
        self.follows.iter().any(|f| !f.calm) || self.opened.is_some_and(|t| t.elapsed() < OPEN)
    }

    /// Follows the volumes while somebody looks.
    fn prick_up(&mut self) {
        if !self.watched() || self.agent.exec.dry {
            if let Some(e) = self.ears.take() {
                e.abort();
            }
        } else if self.ears.as_ref().is_none_or(|e| e.is_finished()) {
            self.ears = Some(tokio::task::spawn_local(crate::players::listen(self.tx.clone())));
        }
    }

    async fn job(&mut self, id: &str, what: JobAct) -> Result<(), String> {
        if let Some(n) = self.jobs.act(id, what)? {
            let c = self.widget.as_ref().ok_or("The widget that could do this is not there.")?;
            bus::wanted(c, n, what).await;
        }
        self.jobs_rev = self.chat.touch();
        self.urgent = true;
        Ok(())
    }

    /// Waits for a download, a render, a build, a program or Claude, and says so. Then the laptop may turn itself off.
    fn wait_for(&mut self, name: &str, then: Option<Power>) -> Result<String, String> {
        let names = |l: &[linkagent_core::chat::Job]| l.iter().map(|j| j.name.clone()).collect::<Vec<_>>().join(" and ");
        let busy: Vec<_> = self.jobs.list().into_iter().filter(|j| j.active() && j.by != "Program" && j.by != "Claude").collect();
        let l = match name {
            "download" if busy.is_empty() => return Err("Nothing is downloading right now, so there is nothing to wait for.".into()),
            "download" => busy,
            // "when it's done": the download, if there is one.
            "" if !busy.is_empty() => busy,
            _ => {
                let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
                self.jobs.watch(name, &home, Zoned::now().timestamp().as_second())?
            }
        };
        self.jobs_rev = self.chat.touch();
        let are = if l.len() == 1 { "is" } else { "are" };
        Ok(match then {
            Some(p) => {
                self.jobs.after = Some(p);
                format!("Okay. {} once {} {are} done.", turns(p), names(&l))
            }
            None => format!("I will tell you when {} {are} done.", names(&l)),
        })
    }

    /// Tells about finished jobs, and turns the laptop off after the last one if that was asked for.
    /// Puts the download that waits for room on the drive with this name.
    fn place(&mut self, name: &str) -> Result<Task, String> {
        let (id, need) = self.jobs.homeless().ok_or("No download is waiting for a drive.")?;
        let words = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !matches!(*w, "" | "the" | "this" | "my" | "drive")).map(String::from).collect::<Vec<_>>();
        let want = words(name);
        let rooms = crate::files::Shelf::new(&self.agent.paths.root).rooms();
        let r = rooms.iter().find(|r| {
            let has = words(&r.name);
            !want.is_empty() && want.iter().all(|w| has.contains(w))
        });
        let r = r.ok_or_else(|| format!("I see no drive \"{name}\". There is {}.", rooms.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ")))?;
        if !crate::torrent::fits(&r.dir.parent().unwrap_or(&r.dir), need).0 {
            return Err(format!("There is not enough room on {} either.", r.name));
        }
        std::fs::create_dir_all(&r.dir).map_err(|e| format!("I cannot save on {}: {e}", r.name))?;
        let j = self.jobs.place(&id, &r.dir)?;
        self.jobs_rev = self.chat.touch();
        Ok(j)
    }

    /// Says that a download does not fit, and on which drives it would.
    fn full(&mut self, j: &Task, free: u64, need: u64) {
        use crate::transfer::size;
        let rooms = crate::files::Shelf::new(&self.agent.paths.root).rooms();
        let good: Vec<_> = rooms.iter().filter(|r| crate::torrent::fits(r.dir.parent().unwrap_or(&r.dir), need).0).collect();
        let mut text = format!("{} needs {}, but only {} is free where it would go.", j.name, size(need), size(free));
        let mut buttons: Vec<Button> = good.iter().take(3).map(|r| button(&format!("{} ({} free)", r.name, size(r.free)), &format!("save it on {}", r.name))).collect();
        if good.is_empty() {
            let l: Vec<_> = rooms.iter().map(|r| format!("{}: {} free", r.name, size(r.free))).collect();
            text += &format!(" No connected drive has enough room.\n{}\nMake room or connect another drive, then try again.", l.join("\n"));
            buttons.push(button("Try again", &format!("resume the download {}", j.name)));
        } else {
            text += " Where do you want it?";
        }
        buttons.push(button("Forget it", &format!("cancel the download {}", j.name)));
        self.alert(&text, State::Failed, buttons);
    }

    async fn events(&mut self, l: Vec<Event>) {
        for e in &l {
            let (j, ok) = match e {
                Event::Full(j, free, need) => {
                    self.full(j, *free, *need);
                    continue;
                }
                Event::Done(j) => (j, true),
                Event::Failed(j) => (j, false),
            };
            let text = describe(j);
            self.agent.log("jobs", &j.name, ok, &text);
            // A browser that saves a hundred pictures is one piece of news, not a hundred.
            if ok && j.total < 200 << 20 && !matches!(j.by.as_str(), "LinkAgent" | "Steam" | "Program" | "Claude") {
                let now = Zoned::now().timestamp().as_second();
                if let Some((id, n, at)) = self.saved.as_mut().filter(|s| now - s.2 < 600) {
                    (*n, *at) = (*n + 1, now);
                    let words = format!("{n} downloads are finished. The last one: {}", j.name);
                    self.chat.change(id, |l| (l.text, l.ping, l.buttons) = (words, false, Vec::new()));
                    continue;
                }
                let send = (j.total > 0).then(|| button("Send to phone", &format!("send {} to my phone", j.name)));
                self.alert(&text, State::Done, send.into_iter().collect());
                self.saved = self.chat.lines.last().map(|l| (l.id.clone(), 1, now));
                continue;
            }
            let state = if ok { State::Done } else { State::Failed };
            if !ok {
                self.signal(Signal::Failed);
            }
            let mut buttons = Vec::new();
            if ok && j.by != "Program" && j.total > 0 && !std::path::Path::new(&j.note).is_dir() {
                buttons.push(button("Send to phone", &format!("send {} to my phone", j.name)));
            }
            if !ok && j.by == "LinkAgent" {
                buttons.push(button("Try again", &format!("resume the download {}", j.name)));
            }
            self.alert(&text, state, buttons);
            if matches!(j.by.as_str(), "LinkAgent" | "Program" | "Claude") {
                // KDE tells about its own.
                if let Err(e) = self.agent.exec.notify(&text, &j.note, &[], false).await {
                    eprintln!("{e}");
                }
            }
        }
        if l.is_empty() || self.jobs.active() {
            return;
        }
        let Some(p) = self.jobs.after.take() else { return };
        self.jobs_rev = self.chat.touch();
        if l.iter().any(|e| matches!(e, Event::Failed(_))) {
            return self.announce("The laptop stays on, because that did not finish.", State::Failed, None, Vec::new());
        }
        self.going = Some((tokio::time::Instant::now() + COUNTDOWN, p));
        let what = match p {
            Power::Sleep => "going to sleep",
            Power::Restart => "restarting",
            _ => "shutting down",
        };
        self.announce(
            &format!("Everything is done. I am {what} in one minute."),
            State::Done,
            None,
            vec![button("Keep it on", "keep it on")],
        );
    }

    /// Our own downloads, programs somebody waits for, and whether the desktop is still there.
    async fn look_at_jobs(&mut self) {
        let now = Zoned::now().timestamp().as_second();
        if self.lights.out && self.lights.wish.heat && !self.agent.exec.dry {
            let h = crate::vitals::heat(std::path::Path::new("/")).await;
            self.lights.gauge.look(h, self.lights.wish.limits, std::time::Instant::now());
        }
        if let Some(home) = &self.steam {
            if self.jobs.steam_scan(home) {
                self.jobs_rev = self.chat.touch();
            }
        }
        if let Some(proc) = &self.proc {
            // Switched off, there is nothing to see.
            let on = self.care.on("commands");
            if !on && (!self.chores.list().is_empty() || self.disks.list().is_some()) {
                (self.chores, self.disks) = Default::default();
                self.reports_rev = self.chat.touch();
            } else if on && self.glance.is_none_or(|t| t.elapsed() >= Duration::from_secs(4)) {
                self.glance = Some(std::time::Instant::now());
                if self.chores.look(proc, &self.agent.works.borrow(), now) {
                    self.reports_rev = self.chat.touch();
                }
                // Without an answer it stays as it was.
                let titles = if self.chores.parts { self.agent.exec.titles("partitionmanager").await } else { Some(Vec::new()) };
                if let Some(l) = titles {
                    let up = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
                    let (changed, over) = self.disks.look(&l, std::path::Path::new("/sys"), now, up);
                    if changed {
                        self.reports_rev = self.chat.touch();
                    }
                    if let Some((ok, what)) = over {
                        let (text, state) = if ok { (format!("Partition Manager is done: {what}."), State::Done) } else { (format!("Partition Manager stopped before the end: {what}. Look at the laptop."), State::Failed) };
                        if !ok {
                            self.signal(Signal::Failed);
                        }
                        self.announce(&text, state, None, Vec::new());
                    }
                }
            }
        }
        if self.jobs.watching() {
            let l = self.jobs.look(now).await;
            self.jobs_rev = self.chat.touch();
            self.events(l).await;
        }
        if self.jobs.desk_busy() {
            if let Some(c) = &self.widget {
                if !bus::alive(c, &self.desk).await {
                    let l = self.jobs.desk_gone(now);
                    self.jobs_rev = self.chat.touch();
                    self.events(l).await;
                }
            }
        }
    }

    /// When to look at the jobs again.
    fn next_look(&mut self) {
        let every = if self.jobs.watching() {
            Duration::from_secs(1)
        } else if self.chores.busy() || self.disks.busy() {
            Duration::from_secs(5)
        } else if self.jobs.desk_busy() || self.proc.is_some() || self.lights.out {
            Duration::from_secs(10)
        } else if self.steam.is_some() {
            // Something may be started there. A look at an empty folder costs next to nothing.
            Duration::from_secs(15)
        } else {
            self.look = None;
            return;
        };
        let at = tokio::time::Instant::now() + every;
        self.look = Some(self.look.map_or(at, |t| t.min(at)));
    }

    /// Every light and screen off. The laptop goes on, and if the user asked for it, awake and unlocked.
    async fn blackout(&mut self, total: bool, asked: bool) -> Result<String, String> {
        let holds = self.blackout.as_ref().is_some_and(|b| b.0.is_some());
        let (mut open, mut awake) = (None, None);
        if asked && !holds {
            // A dark laptop that locks itself is not what was asked for.
            open = Some(self.agent.exec.stay_open().await.map_err(|e| format!("I left the lights on, because I could not keep the laptop from locking: {e}"))?);
            awake = if self.agent.exec.dry { None } else { crate::exec::stay_awake().await };
        }
        if let Some(b) = self.blackout.as_mut() {
            if asked && !holds {
                (b.0, b.1) = (open, awake);
            }
        } else {
            // On disk before it goes dark: a restart in the dark must not take "off" for how it was.
            let file = self.agent.paths.root.join(KEYS);
            let keys = keys_were(kept_keys(&file), self.agent.exec.key_light(None).await);
            if let Some(n) = keys.filter(|n| *n > 0) {
                let _ = std::fs::write(&file, n.to_string());
            }
            self.agent.exec.key_light(Some(0)).await;
            self.blackout = Some((open, awake, keys));
        }
        (self.lights.out, self.lights.total) = (true, total);
        self.glint();
        if let Err(e) = self.agent.exec.screens_lit(false).await {
            self.lit().await;
            return Err(e);
        }
        if !self.agent.exec.dry {
            self.unguard();
            self.guard = Some(tokio::task::spawn_local(woken(self.agent.clone(), self.tx.clone())));
        }
        Ok("Lights out. The laptop is still on and unlocked. Moving its mouse or saying \"lights on\" brings everything back.".into())
    }

    /// Lights the laptop's own keys as they were. What could not be done stays on disk for the next start.
    async fn keys_back(&self, keys: Option<u32>) {
        let Some(n) = keys.filter(|n| *n > 0) else { return };
        for _ in 0..3 {
            self.agent.exec.key_light(Some(n)).await;
            if self.agent.exec.key_light(None).await == Some(n) {
                let _ = std::fs::remove_file(self.agent.paths.root.join(KEYS));
                return;
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        self.agent.log("lights", "the laptop's own keys did not light up again", false, "");
    }

    fn unguard(&mut self) {
        if let Some(g) = self.guard.take() {
            g.abort();
        }
    }

    /// Ends "lights out".
    async fn lit(&mut self) {
        self.unguard();
        (self.lights.out, self.lights.total, self.lights.dark) = (false, false, false);
        if let Some((open, _, keys)) = self.blackout.take() {
            if let Some(n) = open {
                self.agent.exec.may_lock(n).await;
            }
            self.keys_back(keys).await;
        }
        self.glint();
    }

    async fn light(&mut self, l: linkagent_core::glow::Light) -> Result<String, String> {
        use linkagent_core::chat::BarStyle;
        use linkagent_core::glow::Light::*;
        let rule = if self.mouse_asks() { " The mouse stays lit until you allow it once: see \"Lights out\" in the app's guide." } else { "" };
        match l {
            Out => {
                let s = self.blackout(false, true).await?;
                Ok(s + self.mouse_word(rule).await)
            }
            Total => {
                self.blackout(true, true).await?;
                Ok(format!("No lights at all, not even progress or heat. The laptop is still on and unlocked. Moving its mouse or saying \"lights on\" brings everything back.{}", self.mouse_word(rule).await))
            }
            Screens => self.agent.exec.screens_lit(false).await.map(|_| "The screens are off. Moving the mouse wakes them.".into()),
            On => {
                self.unguard();
                self.agent.exec.screens_lit(true).await?;
                self.lit().await;
                Ok("Everything is lit again.".into())
            }
            See => {
                self.lights.plugged();
                self.lights.look().await;
                self.glint();
                let l = self.lights.seen();
                Ok(match (l.keyboard, l.mouse, l.dpi) {
                    (false, None, _) => "I see no keyboard or mouse whose lights I can set.".into(),
                    (k, m, d) => [k.then(|| format!("The keyboard is at {}% brightness.", l.bright)), m.map(|m| format!("The mouse's light is at {m}%.")), d.map(|d| format!("Its speed is {d} dpi."))].into_iter().flatten().collect::<Vec<_>>().join(" "),
                })
            }
            Bar(on) => self.prefer(|w| w.bar = on, if on { "In lights out the keyboard now shows how far things are." } else { "In lights out the keyboard stays dark." }),
            BarColour(c) => self.prefer(|w| (w.colour, w.bar) = (c, true), "The progress on the keyboard has that colour now."),
            BarShape(s) => self.prefer(|w| (w.style, w.bar) = (s, true), match s {
                BarStyle::Row => "The progress goes along F1 to F12.",
                BarStyle::Fill => "The progress fills the whole keyboard.",
                BarStyle::Middle => "The progress grows from the middle.",
                BarStyle::Rise => "The progress rises from the space bar.",
            }),
            Heat(on) => self.prefer(|w| w.heat = on, if on { "In lights out the number pad shows how hot the laptop is." } else { "The number pad stays dark in lights out." }),
            Limit(i, n) => self.prefer(|w| w.limits[i] = n, "The number pad is red from there on."),
            Tell(s, on) => self.prefer(|w| w.tell(s, |t| t.on = on), if on { "The keyboard shows that in lights out." } else { "The keyboard no longer shows that." }),
            TellColour(s, c) => self.prefer(|w| w.tell(s, |t| (t.colour, t.on) = (c, true)), "That signal has a new colour."),
            MouseTells(on) => self.prefer(|w| w.mouse_tells = on, if on { "The mouse glows while something waits." } else { "The mouse stays dark in lights out." }),
            Glow(n) => self.prefer(|w| w.glow = n, "That is how bright the keyboard is in lights out."),
            Show => {
                if self.lights.dark {
                    return Err("The lights are off. Say \"lights on\" first.".into());
                }
                self.lights.show();
                Ok("Look at your keyboard: progress, cold and hot, then a call, a failure, Claude and a message.".into())
            }
            MouseStays(lit) => self.prefer(|w| w.mouse_lit = lit, if lit { "The mouse keeps its light in lights out." } else { "The mouse goes dark in lights out." }),
            Mine | All(_) | Keys(..) | Theme(_) | Blend(_) | Wallpaper | Mode(_) | Bright(_) | MouseLight(_) | Dpi(_) => {
                if let Dpi(n) = l {
                    let r = crate::keyboard::DPI;
                    if !r.contains(&n) {
                        return Err(format!("This mouse goes from {} to {} dpi.", r.start(), r.end()));
                    }
                } else if self.lights.out || self.lights.dark {
                    return Err("The lights are off. Say \"lights on\" first.".into());
                }
                if matches!(l, MouseLight(_) | Dpi(_)) && !rule.is_empty() {
                    return Err("The mouse needs your permission once: see \"Lights out\" in the app's guide.".into());
                }
                let said = match &l {
                    Mine => "The keyboard looks as it did before.".into(),
                    MouseLight(n) => format!("The mouse's light is at {n}%."),
                    Dpi(n) => format!("The mouse is at {n} dpi."),
                    Bright(n) => format!("The keyboard is at {n}% brightness."),
                    _ => "Done, look at your keyboard.".to_string(),
                };
                let l = match l {
                    Wallpaper => {
                        let (root, home) = (self.agent.paths.root.clone(), std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default());
                        let c = tokio::task::spawn_blocking(move || crate::paper::colours(&root, &home)).await.ok().flatten();
                        Blend(c.ok_or("I could not read the wallpaper's colours.")?)
                    }
                    l => l,
                };
                self.lights.own(l).await?;
                self.glint();
                Ok(said)
            }
            Dark => {
                self.lights.dark = true;
                self.glint();
                Ok(match self.mouse_word(rule).await {
                    "" => "The keyboard's and the mouse's lights are off.".into(),
                    w => format!("The keyboard's lights are off.{w}"),
                })
            }
        }
    }

    /// Keeps a choice for "lights out", and shows it if it is dark right now.
    fn prefer(&mut self, f: impl FnOnce(&mut crate::lights::Wish), said: &str) -> Result<String, String> {
        self.lights.choose(f)?;
        self.glint();
        Ok(said.into())
    }

    /// What to add if the mouse is still lit.
    async fn mouse_word(&self, rule: &'static str) -> &'static str {
        if !rule.is_empty() {
            rule
        } else if self.lights.mouse_lit().await {
            " The mouse did not switch its light off."
        } else {
            ""
        }
    }

    /// There is a mouse whose lights only the administrator may switch.
    fn mouse_asks(&self) -> bool {
        !self.agent.exec.dry && crate::keyboard::mouse(std::path::Path::new("/sys")).is_some_and(|f| f.is_err())
    }

    /// Does what the user asked for, and tells the app and the widget.
    fn glint(&mut self) {
        self.lights.settle();
        let l = self.lights.seen();
        if self.laptop.lights.as_ref() != Some(&l) {
            self.laptop.lights = Some(l);
            self.laptop_rev = self.chat.touch();
            self.urgent = true;
        }
    }

    /// Something the dark keyboard may show.
    fn signal(&mut self, s: Signal) {
        if self.lights.out {
            self.lights.signals.add(s, std::time::Instant::now());
        }
    }

    /// In "lights out" the keyboard shows how far it is, whatever runs: the one that needs longest.
    fn keys_tell(&mut self) {
        if !self.lights.out {
            return;
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let jobs = self.jobs.list().into_iter().filter(|j| j.phase == Phase::Running).map(|j| j.percent);
        let works = self.agent.works.borrow();
        let runs: Vec<Option<u8>> = jobs.chain(works.0.iter().filter(|r| r.phase == Phase::Running && now - r.at < 3600).map(|r| r.percent))
            .chain(self.disks.list().into_iter().chain(self.chores.list()).filter(|r| r.phase == Phase::Running).map(|r| r.percent)).collect();
        drop(works);
        let far = runs.iter().flatten().min().copied();
        let now = std::time::Instant::now();
        if self.rings.iter().any(|r| r.kind == Kind::Call) { self.lights.signals.add(Signal::Call, now) } else { self.lights.signals.end(Signal::Call) }
        // Read on the phone meanwhile.
        if self.inbox.fresh(Zoned::now().timestamp().as_second()).0 == 0 {
            self.lights.signals.end(Signal::Message);
        }
        self.lights.tell((!runs.is_empty()).then_some(far));
    }

    /// Keeps the laptop from sleeping on its own while something runs.
    async fn stay_awake(&mut self) {
        match (self.jobs.running() || self.disks.busy(), self.jobs.awake.is_some()) {
            (true, false) if !self.agent.exec.dry => {
                self.jobs.awake = tokio::time::timeout(Duration::from_secs(1), crate::exec::stay_awake()).await.ok().flatten();
            }
            (false, true) => self.jobs.awake = None,
            _ => {}
        }
    }

    fn news(&mut self, since: u64, device: &str, most: usize) -> News {
        let since = if since > self.chat.rev { 0 } else { since };
        let mut n = News { rev: self.chat.rev, lines: self.chat.since(since, 60), ..Default::default() };
        let fresh = since == 0 || self.heard.get(device).is_some_and(|h| h.phone.fresh);
        if self.jobs_rev > since || fresh {
            n.jobs = Some(self.jobs.list());
            n.after = match self.jobs.after {
                Some(Power::Sleep) => "Sleep when all are done".into(),
                Some(_) => "Shut down when all are done".into(),
                None => String::new(),
            };
        }
        if self.laptop_rev > since || since == 0 {
            n.laptop = Some(Box::new(self.laptop.clone()));
        }
        let now = Zoned::now().timestamp().as_second();
        self.orders.retain(|(_, at, _)| *at > now - RING_TTL);
        let mine = |(d, _, o): &(String, i64, Order)| (d == device).then(|| o.clone());
        n.orders = self.orders.iter().filter_map(mine).collect();
        n.notices = if device.is_empty() { None } else { self.notices.since(since) };
        if !device.is_empty() && (fresh || self.auto_rev > since) {
            let rules = self.triggers.list.iter().map(|t| linkagent_core::chat::Auto { name: format!("rule {}", t.id), text: t.text(), on: !t.off });
            n.auto = Some(self.care.parts().into_iter().chain(rules).collect());
        }
        // Not what was copied before the phone was ever here.
        if !device.is_empty() && since > 0 && self.clip.1 > since && self.care.on("clipboard") {
            n.clip = Some(self.clip.0.clone());
        }
        n.files = !device.is_empty() && !self.files.offers(device, now).is_empty();
        n.reminders = self.rems;
        // The widget says 0 the first time, a phone comes with a number from before.
        if self.reports_rev > since || fresh || since == 0 {
            n.reports = Some(self.agent.works.borrow().0.iter().cloned().chain(self.disks.list()).chain(self.chores.list()).collect());
        }
        if !device.is_empty() {
            n.app = if self.care.on("updates") { self.app } else { 0 };
        }
        self.orders.retain(|(d, ..)| d != device);
        // The newest lines are the ones to keep if it is too much.
        while n.lines.len() > 1 && serde_json::to_vec(&n).map_or(0, |v| v.len()) > most {
            n.lines.remove(0);
        }
        n
    }

    /// Passes on what is new: to waiting phones, the widget, and phones that are away.
    async fn spread(&mut self) {
        self.presence();
        let rems = (self.agent.store.borrow().rev, self.rung.len());
        if rems != self.rems_seen {
            self.rems_seen = rems;
            self.rems = self.chat.touch();
            (self.urgent, self.wake) = (true, true);
        }
        if std::mem::take(&mut self.wake) {
            self.rouse();
        }
        let rev = self.chat.rev;
        let urgent = std::mem::take(&mut self.urgent);
        if urgent {
            self.matters = rev;
        }
        self.follows.retain(Follow::alive);
        let matters = self.matters;
        while let Some(i) = self.follows.iter().position(|f| f.since > rev || f.since < if f.calm { matters } else { rev }) {
            let f = self.follows.remove(i);
            let news = self.news(f.since, &f.device.id, MAX_NEWS);
            let _ = f.back.send(ToPhone::Chat { id: f.id, news });
        }
        if self.announced == rev {
            return;
        }
        self.announced = rev;
        if let Some(c) = &self.widget {
            bus::changed(c, rev).await;
        }
        if self.relay.is_none() {
            return;
        }
        let list = self.agent.devices.borrow().list.clone();
        for d in list {
            if self.here(&d.id).is_some() {
                continue;
            }
            let (since, at) = self.pushed.get(&d.id).copied().unwrap_or((rev.saturating_sub(1), Instant::now()));
            if !urgent && at.elapsed() < PROGRESS {
                continue;
            }
            let news = self.news(since, &d.id, MAX_NEWS);
            if let Err(e) = self.send(&d, DAY, ToPhone::Chat { id: String::new(), news }) {
                eprintln!("relay: {e}");
            }
            self.pushed.insert(d.id.clone(), (rev, Instant::now()));
        }
    }

    /// For the search bar: only what is certainly meant for LinkAgent, or what is addressed to it.
    fn guess(&self, text: &str) -> Option<(String, bool)> {
        let text = text.trim();
        let low = text.to_lowercase();
        let own = ["la ", "linkagent "].iter().find(|p| low.starts_with(**p)).and_then(|p| text.get(p.len()..)).map(str::trim).filter(|t| t.len() > 2);
        if let Some(t) = own {
            return Some((t.to_string(), true));
        }
        if text.len() < 4 {
            return None;
        }
        let now = Zoned::now();
        // KDE opens programs and finds files itself, and single words are searches.
        let sure = match intent::parse(text, &now) {
            Intent::Do(Action::Open(_) | Action::SendFile(_) | Action::Fetch(_) | Action::Power(_) | Action::Forget(_)) => false,
            Intent::Do(_) => true,
            _ => self.agent.knows(text, &now),
        };
        sure.then(|| (text.to_string(), text.contains(' ')))
    }

    async fn wish(&mut self, w: Wish) {
        match w {
            Wish::State(since, back) => {
                let news = self.news(since, "", 1_000_000);
                let list = self.agent.devices.borrow().list.clone();
                let phones: Vec<_> = list
                    .iter()
                    .map(|d| {
                        let (via, rope) = (self.here(&d.id), self.rope(&d.id));
                        let p = self.heard.get(&d.id).map(|h| h.phone.clone()).unwrap_or_default();
                        let asleep = via.is_none() && rope.is_some();
                        let via = via.or(rope.map(|s| if crate::adb::wireless(s) { Via::Wifi } else { Via::Cable }));
                        serde_json::json!({"name": d.name, "here": via.is_some(), "via": via, "asleep": asleep, "nap": p.nap, "battery": p.battery, "charging": p.charging, "locked": p.locked, "spot": p.spot, "signal": p.signal, "off": p.off, "alarm": p.alarm, "app": p.app,
                            "seen": self.heard.get(&d.id).map(|h| Zoned::now().timestamp().as_second() - h.at.elapsed().as_secs() as i64)})
                    })
                    .collect();
                let sound = self.rings.iter().rfind(|r| r.kind == Kind::Sound);
                let sound = sound.map(|r| serde_json::json!({"phone": r.device.name, "name": r.name, "out": r.out}));
                let now = Zoned::now().timestamp().as_second();
                let next = self.agent.store.borrow().next(now, now + 43_200).map(|(text, due)| serde_json::json!({"text": text, "due": due}));
                let (n, apps) = self.inbox.fresh(now);
                let all = serde_json::json!({"next": next, "missed": {"n": n, "apps": apps}, "news": news, "phones": phones, "pictures": self.agent.paths.root.join("data/screenshots"), "away": self.relay_state() == "connected", "photos": self.photos, "sound": sound, "apps": self.apps_rev, "spot_auto": self.spot.auto(), "spot_busy": self.spot.busy(), "viewer": self.viewer});
                let _ = back.send(all.to_string());
                if since == 0 {
                    self.opened = Some(Instant::now());
                    self.glance();
                }
            }
            Wish::Apps(back) => {
                let _ = back.send(self.apps.list());
                self.count_apps();
            }
            Wish::App(package) => {
                let app = App::new(self.apps.name(&package).unwrap_or_default(), vec![self.bin(), "app".into(), package]);
                if app.name.is_empty() {
                    return;
                }
                if let Err(e) = self.agent.exec.open(&app) {
                    self.announce(&e, State::Failed, None, Vec::new());
                }
            }
            Wish::Say(text) if text.trim().is_empty() || text.len() > MAX_TEXT => {}
            Wish::Say(text) => {
                let id = self.new_id();
                self.converse(&id, "Laptop", Request::Do { text }, Work::here());
            }
            Wish::Guess(text, back) => {
                let _ = back.send(self.guess(&text));
            }
            Wish::Quick(text) => {
                let id = self.new_id();
                self.converse(&id, "Laptop", Request::Do { text }, Work { back: Back::Note, ..Work::here() });
            }
            Wish::File(path) => {
                let r = self.offer(&path, None);
                self.announce(&r.msg, if r.ok { State::Done } else { State::Failed }, None, Vec::new());
            }
            Wish::Front(id) => {
                let name = crate::front::title(&id);
                if name != self.laptop.front {
                    self.laptop.front = name;
                    self.laptop_rev = self.chat.touch();
                }
            }
            Wish::Pick(ask, n) => {
                let id = self.new_id();
                let req = Request::Pick { ask, n: usize::try_from(n).ok() };
                self.converse(&id, "Laptop", req, Work::here());
            }
            Wish::Run(text, back) => {
                let w = Work { source: "widget".into(), device: None, key: None, line: None, back: Back::Widget(back) };
                self.begin(w, Request::Do { text });
            }
            Wish::Jobs(from, list) => {
                #[derive(serde::Deserialize)]
                struct One {
                    n: u32,
                    #[serde(flatten)]
                    job: Task,
                }
                let Ok(list) = serde_json::from_str::<Vec<One>>(&list) else { return };
                self.desk = from;
                let was: Vec<(String, Phase)> = self.jobs.list().into_iter().map(|j| (j.id, j.phase)).collect();
                let now = Zoned::now().timestamp().as_second();
                let l = self.jobs.desk(list.into_iter().map(|o| (o.n, o.job)).collect(), now);
                let is: Vec<(String, Phase)> = self.jobs.list().into_iter().map(|j| (j.id, j.phase)).collect();
                self.urgent |= was != is;
                self.jobs_rev = self.chat.touch();
                self.events(l).await;
            }
            Wish::Job(id, what) => {
                if let Err(e) = self.job(&id, what).await {
                    self.announce(&e, State::Failed, None, Vec::new());
                }
            }
        }
    }

    fn new_id(&self) -> String {
        let mut id = linkagent_core::hex(&linkagent_core::random());
        id.truncate(32);
        id
    }

    /// Has new names recorded, now and then or right away, and tells the phone about a new file with them.
    fn voices(&mut self, now: bool) {
        if self.agent.exec.dry {
            return;
        }
        let l = crate::voices::look(&self.agent.paths.root);
        if self.laptop.voices != l {
            self.laptop.voices = l;
            self.laptop_rev = self.chat.touch();
        }
        if !on_mains() || self.voiced.is_some_and(|t| t.elapsed() < if now { VOICES / 60 } else { VOICES }) {
            return;
        }
        self.voiced = Some(Instant::now());
        let heard = self.inbox.people().into_iter().map(|p| p.0).collect();
        tokio::task::spawn_local(crate::voices::record(self.agent.paths.root.clone(), heard));
    }

    /// Part of a picture of the screen that is in the conversation.
    /// Looks which picture is on the desktop. Making it small takes a moment.
    fn paper(&self) {
        let Some(home) = std::env::var_os("HOME").filter(|_| !self.agent.exec.dry) else { return };
        let (root, tx) = (self.agent.paths.root.clone(), self.tx.clone());
        tokio::task::spawn_local(async move {
            if let Ok(l) = tokio::task::spawn_blocking(move || crate::paper::look(&root, home.as_ref())).await {
                let _ = tx.send(Msg::Paper(l)).await;
            }
        });
    }

    fn picture(&self, id: String, name: &str, at: u64) -> ToPhone {
        let shown = self.chat.lines.iter().any(|l| matches!(&l.card, Some(Card::Picture { name: n, .. }) if n == name));
        let root = &self.agent.paths.root;
        let paper = crate::paper::known(root, name).or_else(|| crate::voices::known(root, name));
        let known = shown || paper.is_some() || crate::desktop::live(name).is_some();
        let read = || -> io::Result<Vec<u8>> {
            use std::os::unix::fs::FileExt;
            let f = std::fs::File::open(paper.unwrap_or_else(|| self.agent.paths.root.join("data/screenshots").join(name)))?;
            let mut b = vec![0; linkagent_core::PART];
            let n = f.read_at(&mut b, at.min(1 << 40))?;
            b.truncate(n);
            Ok(b)
        };
        // Only names this program made up itself, so they lead nowhere else.
        match known.then(read) {
            Some(Ok(b)) => ToPhone::Part { id, data: linkagent_core::base64(&b) },
            _ => ToPhone::Result { id, ok: false, msg: "That picture is gone.".into(), ask: None },
        }
    }

    /// Parts of files. Only over the local network, where the encrypted connection already rules out repeats.
    async fn transfer(&mut self, d: &Device, m: ToLaptop, now: i64) -> ToPhone {
        let source = d.source();
        let (id, ok, msg) = match m {
            ToLaptop::Get { id, at } => match self.files.get(&d.id, &id, at, now) {
                Ok(data) => return ToPhone::Part { id, data },
                Err(e) => (id, false, e),
            },
            ToLaptop::Drop { id, got } => {
                self.files.forget(&d.id, &id);
                if let Some(name) = self.files.take(&d.id, &id) {
                    self.agent.log(&source, &format!("receive {name}"), got, if got { "sent" } else { "declined" });
                }
                (id, true, String::new())
            }
            ToLaptop::Put { id, name, size, at, data, kind } => match self.files.put_as(kind == "photo", &d.id, &id, &name, size, at, &data, now) {
                Ok(None) => (id, true, String::new()),
                Ok(Some(p)) if kind == "photo" => {
                    let msg = format!("Saved on the laptop as {}", p.strip_prefix(&self.agent.paths.root).unwrap_or(&p).display());
                    self.photos = self.files.photos(PHOTOS);
                    self.chat.touch();
                    (id, true, msg)
                }
                Ok(Some(p)) => {
                    self.show_file(&p, Some(&d.name));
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

    /// A phone has sent a file in one go.
    async fn came(&mut self, d: &Device, m: ToLaptop, r: Result<std::path::PathBuf, String>) -> ToPhone {
        let ToLaptop::Push { id, kind, folder, nth, of, .. } = m else { unreachable!("only files come here") };
        let (ok, msg) = match r {
            Err(e) => {
                self.agent.log(&d.source(), "send a file", false, &e);
                (false, e)
            }
            Ok(p) => {
                let dir = self.files.dir().to_path_buf();
                // A whole folder of them would bury the conversation.
                if kind != "photo" && folder.is_empty() && of <= 12 {
                    self.show_file(&p, Some(&d.name));
                }
                let p = p.strip_prefix(&self.agent.paths.root).unwrap_or(&p).display().to_string();
                if kind == "photo" {
                    self.photos = self.files.photos(PHOTOS);
                    self.chat.touch();
                } else {
                    self.agent.log(&d.source(), "send a file", true, &p);
                }
                // One notification for all that belong together, with the last one.
                if kind != "photo" && nth >= of {
                    let (title, text) = match (of, folder.split('/').next()) {
                        (..=1, _) => (format!("File from {}", d.name), p.clone()),
                        (n, Some(f)) if !f.is_empty() => (format!("{n} files from {}", d.name), crate::transfer::place(&dir, "", f).strip_prefix(&self.agent.paths.root).unwrap_or(&dir).display().to_string()),
                        (n, _) => (format!("{n} files from {}", d.name), "They are in data/received.".into()),
                    };
                    if let Err(e) = self.agent.exec.notify(&title, &text, &[], false).await {
                        eprintln!("{e}");
                    }
                }
                (true, format!("Saved on the laptop as {p}"))
            }
        };
        ToPhone::Result { id, ok, msg, ask: None }
    }

    /// What the laptop shows of the phone: its notifications and its apps.
    async fn mirrored(&mut self, d: &Device, m: ToLaptop) -> (String, Result<(), String>) {
        match m {
            ToLaptop::Gone { id } => {
                self.inbox.gone(&id);
                self.known();
                if let Some(i) = self.notes.iter().position(|n| n.device == d.id && n.id == id) {
                    let n = self.notes.remove(i).number;
                    self.agent.exec.close(n).await;
                }
                (id, Ok(()))
            }
            ToLaptop::Apps { id, first, last, list } => {
                let r = self.apps.take(first, last, list);
                if let Ok(Some(n)) = r {
                    self.apps_rev += 1;
                    self.chat.touch();
                    self.agent.log(&d.source(), "phone apps", true, &format!("{n} apps are in the menu under Phone"));
                }
                (id, r.map(|_| ()))
            }
            ToLaptop::People { id, first, last, list } => {
                let r = self.agent.contacts.borrow_mut().take(first, last, list);
                if let Ok(Some(n)) = r {
                    self.agent.log(&d.source(), "contacts", true, &format!("{n} names"));
                    self.voices(true);
                }
                (id, r.map(|_| ()))
            }
            ToLaptop::Note { ref id, .. } => (id.clone(), self.note(d, m).await),
            _ => unreachable!("only these come here"),
        }
    }

    /// Offers a file to all phones, or the one named. They are told through the relay if there is one.
    /// The names of all pictures and sounds in the conversation.
    fn pictures(&self) -> std::collections::HashSet<String> {
        self.chat.lines.iter().filter_map(|l| match &l.card { Some(Card::Picture { name, .. }) => Some(name.clone()), _ => None }).collect()
    }

    /// Shows a picture or a sound in the conversation too. `from` is the phone it came from, or nothing if it goes to one.
    fn show_file(&self, path: &std::path::Path, from: Option<&str>) {
        let Some(kind) = crate::paper::media(path) else { return };
        let (root, tx, used) = (self.agent.paths.root.clone(), self.tx.clone(), self.pictures());
        let (path, from) = (root.join(path), from.map(str::to_string));
        tokio::task::spawn_local(async move {
            let title = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let made = tokio::task::spawn_blocking(move || match kind {
                crate::paper::Media::Picture => crate::paper::keep(&root, &path, used).map(|(name, size)| Card::Picture { name, size, screens: Vec::new(), secs: 0.0, wave: Vec::new() }),
                crate::paper::Media::Sound => crate::paper::sound(&root, &path, used).map(|(name, size, secs, wave)| Card::Picture { name, size, screens: Vec::new(), secs, wave }),
            });
            // One that cannot be read is still there as a file.
            if let Ok(Ok(card)) = made.await {
                let _ = tx.send(Msg::Shared(title, from, card)).await;
            }
        });
    }

    fn offer(&mut self, path: &std::path::Path, to: Option<&str>) -> Reply {
        let list = self.agent.devices.borrow().list.clone();
        let list: Vec<_> = list.into_iter().filter(|d| to.is_none_or(|t| d.id == t || d.name.eq_ignore_ascii_case(t))).collect();
        let r = if list.is_empty() {
            Err("No such phone is paired. See: ./linkagent devices".to_string())
        } else {
            let now = Zoned::now().timestamp().as_second();
            let offers: Result<Vec<_>, _> = list.iter().map(|d| self.files.offer(&d.id, path, false, now)).collect();
            if offers.is_ok() {
                self.show_file(path, None);
            }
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
        // A phone that listens hears of it at once.
        self.chat.touch();
        (self.urgent, self.wake) = (true, true);
        Reply { ask: None, ok, msg }
    }

    /// Takes one message from a phone. `letter` is (sent at, lifetime) when it came through the relay. The answer goes
    /// to `back`, perhaps later.
    async fn handle(&mut self, d: &Device, msg: ToLaptop, from: Result<Peer, (i64, i64)>, back: impl FnOnce(String) -> Back) {
        let letter = from.err();
        let now = Zoned::now().timestamp().as_second();
        let age = |max| letter.map_or(Age::Fresh, |(at, ttl)| Letter { at, ttl, msg: () }.age(now, max));
        if let Ok(p) = from {
            let phone = self.heard.remove(&d.id).map(|h| h.phone).unwrap_or_default();
            self.heard.insert(d.id.clone(), Heard { at: Instant::now(), phone, via: p.via });
            self.woken.remove(&d.id);
        }
        let (id, job, max, chat) = match msg {
            ToLaptop::Ping { id } => {
                let (agent, shared, tx, d) = (self.agent.clone(), self.lan.shared.clone(), self.tx.clone(), d.clone());
                let (offers, back) = (self.files.offers(&d.id, now), back(id.clone()));
                tokio::task::spawn_local(async move {
                    let status = agent.status_line().await;
                    let _ = tx.send(Msg::Reply(back, shared.pong(id, &d, status, offers))).await;
                });
                return;
            }
            ToLaptop::Chat { id, since, wait, calm, phone, .. } => {
                let mut level = None;
                if let (Ok(p), Some(h)) = (from, self.heard.get_mut(&d.id)) {
                    if let (std::net::IpAddr::V4(ip), Some(door)) = (p.ip, phone.door) {
                        self.doors.heard(&d.id, ip, door);
                    }
                    self.agent.clock.set(phone.alarm);
                    if h.phone != phone {
                        self.todo.extend(self.care.phone(&d.id, &d.name, phone.battery, phone.charging));
                        level = phone.battery.map(|n| (n, phone.charging));
                        h.phone = phone;
                        // The widget shows it.
                        self.chat.touch();
                    }
                }
                if let Some((n, charging)) = level {
                    self.reached(true, n, charging);
                }
                match back(id.clone()) {
                    // The next turn of the loop answers if there is news already.
                    Back::Phone(back, _) if wait => {
                        self.follows.retain(|f| f.device.id != d.id);
                        self.follows.push(Follow { device: d.clone(), id, since, calm, back });
                    }
                    back => {
                        let news = self.news(since, &d.id, MAX_NEWS);
                        self.reply(back, ToPhone::Chat { id, news });
                        self.glance();
                    }
                }
                return;
            }
            ToLaptop::Look { id } => {
                let (agent, tx, back) = (self.agent.clone(), self.tx.clone(), back(id.clone()));
                tokio::task::spawn_local(async move {
                    let m = match agent.exec.look(&agent.paths.root).await {
                        Ok((name, size, screens)) => ToPhone::Look { id, name, size, screens },
                        Err(msg) => ToPhone::Result { id, ok: false, msg, ask: None },
                    };
                    let _ = tx.send(Msg::Reply(back, m)).await;
                });
                return;
            }
            ToLaptop::Kernel { id, all } => {
                let (tx, back) = (self.tx.clone(), back(id.clone()));
                tokio::task::spawn_local(async move {
                    let m = match crate::kernel::read(all).await {
                        Ok((list, firewall)) => ToPhone::Kernel { id, list, firewall },
                        Err(msg) => ToPhone::Result { id, ok: false, msg, ask: None },
                    };
                    let _ = tx.send(Msg::Reply(back, m)).await;
                });
                return;
            }
            ToLaptop::Picture { id, name, at } => {
                let m = self.picture(id.clone(), &name, at);
                return self.reply(back(id), m);
            }
            ToLaptop::Job { id, job, act } => {
                // Doing it twice does no harm, so it needs no protection against that. But not from yesterday's mail.
                let r = if age(self.ttl) == Age::Fresh { self.job(&job, act).await } else { Err("That came too late.".into()) };
                let (ok, msg) = r.map_or_else(|e| (false, e), |()| (true, String::new()));
                return self.reply(back(id.clone()), ToPhone::Result { id, ok, msg, ask: None });
            }
            ToLaptop::Blue { id } => {
                let (tx, back, near, dry) = (self.tx.clone(), back(id.clone()), letter.is_none(), self.agent.exec.dry);
                self.agent.log(&d.source(), "pair over Bluetooth", near, "");
                let name = d.name.clone();
                tokio::task::spawn_local(async move {
                    let r = match near {
                        true if dry => Ok("00:00:5E:00:53:01".into()),
                        true => crate::blue::invite(&name).await,
                        false => Err("That only works next to the laptop.".into()),
                    };
                    let (ok, msg) = r.map_or_else(|e| (false, e), |a| (true, a));
                    let _ = tx.send(Msg::Reply(back, ToPhone::Result { id, ok, msg, ask: None })).await;
                });
                return;
            }
            ToLaptop::Tune { id, on, name } => {
                let (tx, back, near, dry) = (self.tx.clone(), back(id.clone()), letter.is_none(), self.agent.exec.dry);
                self.agent.log(&d.source(), "sound over Bluetooth", near, if on { "on" } else { "off" });
                tokio::task::spawn_local(async move {
                    let r = match near {
                        true if dry => Ok(format!("would play {name}: {on}")),
                        true => crate::blue::tune(&name, on).await,
                        false => Err("That only works next to the laptop.".into()),
                    };
                    let (ok, msg) = r.map_or_else(|e| (false, e), |m| (true, m));
                    let _ = tx.send(Msg::Reply(back, ToPhone::Result { id, ok, msg, ask: None })).await;
                });
                return;
            }
            m @ (ToLaptop::Note { .. } | ToLaptop::Gone { .. } | ToLaptop::Apps { .. } | ToLaptop::People { .. }) => {
                if letter.is_some() {
                    return self.reply(back(String::new()), ToPhone::Refused { why: "That only goes over the local network.".into() });
                }
                let (id, r) = self.mirrored(d, m).await;
                let (ok, msg) = r.map_or_else(|e| (false, e), |()| (true, String::new()));
                return self.reply(back(id.clone()), ToPhone::Result { id, ok, msg, ask: None });
            }
            ToLaptop::Ringing { .. } | ToLaptop::Quiet { .. } | ToLaptop::Said { .. } => unreachable!("goes to ringing()"),
            ToLaptop::Install { id } => {
                if letter.is_some() || self.agent.exec.dry {
                    return self.reply(back(String::new()), ToPhone::Result { id, ok: false, msg: "Not from here.".into(), ask: None });
                }
                let (back, tx, root) = (back(id.clone()), self.tx.clone(), self.agent.paths.root.clone());
                self.agent.log(&d.source(), "update the app", true, "started");
                tokio::task::spawn_local(async move {
                    let r = tokio::task::spawn_blocking(move || crate::mirror::install(&root)).await.unwrap_or_else(|e| Err(e.to_string()));
                    let (ok, msg) = r.map_or_else(|e| (false, e), |()| (true, String::new()));
                    let _ = tx.send(Msg::Reply(back, ToPhone::Result { id, ok, msg, ask: None })).await;
                });
                return;
            }
            // Only means something at the start of a direct connection.
            ToLaptop::Sound { .. } | ToLaptop::Hear { .. } | ToLaptop::View { .. } => {
                return self
                    .reply(back(String::new()), ToPhone::Refused { why: "Sound only goes over the local network.".into() })
            }
            // Over the local network they never come this far.
            ToLaptop::Pull { .. } | ToLaptop::Push { .. } | ToLaptop::Folder { .. } | ToLaptop::Show { .. } => {
                return self.reply(back(String::new()), ToPhone::Refused { why: "Files only go over the local network.".into() });
            }
            m @ (ToLaptop::Put { .. } | ToLaptop::Get { .. } | ToLaptop::Drop { .. }) => {
                let m = match letter {
                    None => self.transfer(d, m, now).await,
                    Some(_) => ToPhone::Refused { why: "Files only go over the local network.".into() },
                };
                return self.reply(back(String::new()), m);
            }
            ToLaptop::Sync { .. } => return self.reply(back(String::new()), self.snapshot()),
            ToLaptop::Do { id, text, chat, .. } => (id, Job::Text(text), self.ttl, chat),
            ToLaptop::Pick { id, ask, n, chat } => (id, Job::Pick(ask, n), self.ttl, chat),
            ToLaptop::Clip { id, text } => (id, Job::Clip(text), self.ttl, false),
            ToLaptop::Rem { id, change } => (id, Job::Change(change), SYNC_TTL, false),
        };
        let source = if chat { format!("{CHAT}{}", d.source()) } else { d.source() };
        let fail = |msg: &str| Reply { ask: None, ok: false, msg: msg.into() };
        let r = match age(max) {
            Age::Fresh => match self.fresh(&source, d, &id, &job.describe()) {
                Err(r) => r,
                Ok(key) => {
                    let req = match job {
                        Job::Text(text) if text.len() > MAX_TEXT => Err(fail("That command is too long.")),
                        Job::Text(text) => Ok(Request::Do { text }),
                        Job::Pick(ask, n) => Ok(Request::Pick { ask, n }),
                        Job::Clip(text) => {
                            self.clip.0.clone_from(&text);
                            Ok(Request::Clip { text })
                        }
                        Job::Change(c) => Err(self.change(d, c).await),
                    };
                    match req {
                        Ok(req) => {
                            let (back, device, key) = (back(id.clone()), Some(d.clone()), Some(key));
                            let work = Work { source, device, key, line: None, back };
                            return match chat {
                                true => self.converse(&id, &d.name, req, work),
                                false => self.begin(work, req),
                            };
                        }
                        Err(r) => {
                            self.seen.answered(&key, &r);
                            r
                        }
                    }
                }
            },
            age => {
                let (why, msg) = match age {
                    Age::Expired => ("expired", "Expired: the laptop got this too late, so it did not run."),
                    _ => {
                        ("sent in the future", "Not run: the phone's clock is ahead of the laptop's. Set both to automatic time.")
                    }
                };
                self.agent.log(&source, &job.describe(), false, &format!("rejected: {why}"));
                fail(msg)
            }
        };
        self.reply(back(id.clone()), ToPhone::Result { id, ok: r.ok, msg: r.msg, ask: r.ask });
    }

    /// A change to the reminders made on a phone.
    async fn change(&mut self, d: &Device, c: Change) -> Reply {
        let now = Zoned::now();
        let input = Job::Change(c.clone()).describe();
        let (ok, msg) = match c {
            Change::Add { r } if !r.valid() => (false, "That reminder is not valid.".to_string()),
            Change::Add { r } => match self.agent.store.borrow_mut().insert(r, &now) {
                Ok(Some(r)) => (true, format!("Reminder set for {}", r.describe(&now))),
                Ok(None) => (true, "Already known here.".into()),
                Err(e) => (false, format!("Could not save: {e}")),
            },
            Change::Cancel { rid } => {
                self.close(|s| s.rid == rid).await;
                self.rung.retain(|r| r.id != rid);
                let text = self.agent.store.borrow().list.iter().find(|r| r.id == rid).map(|r| r.text.clone());
                match text {
                    Some(text) => match self.agent.store.borrow_mut().remove(&rid, "cancelled") {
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
        self.agent.log(&d.source(), &input, ok, &msg);
        Reply { ask: None, ok, msg }
    }

    /// A reminder was dismissed or snoozed on a phone: stop showing it here, and do not show it later.
    async fn dismissed(&mut self, rid: &str, due: i64, snooze: Option<i64>, now: &Zoned) -> (bool, String) {
        let ring = self.shown.values().any(|s| s.rid == rid && s.ring) || self.rung.iter().any(|r| r.id == rid && r.ring) || self.agent.store.borrow().list.iter().any(|r| r.id == rid && r.ring);
        let mut text = self.close(|s| s.rid == rid && s.due == due).await;
        self.settled(rid, due);
        let mut store = self.agent.store.borrow_mut();
        let found = store.list.iter().find(|r| r.id == rid && r.due <= due).map(|r| r.text.clone());
        if let Some(t) = found {
            text.get_or_insert(t);
            if let Err(e) = store.done(rid, now) {
                return (false, format!("Could not save: {e}"));
            }
        }
        let Some(text) = text else { return (true, "Already gone.".into()) };
        match snooze {
            None => (true, format!("Dismissed: {text}")),
            Some(until) => {
                let r = Reminder { id: rid.into(), text, due, rule: None, ring }.snoozed(due, until);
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
                self.calm(n);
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
        ToPhone::Reminders {
            rev: self.agent.store.borrow().rev,
            list: self.agent.store.borrow().list.clone(),
            rung: self.rung.clone(),
            tz,
        }
    }

    /// Sends the reminders to every phone through the relay when they changed. Phones on the local
    /// network without a relay ask for them when the app opens.
    fn share(&mut self) {
        if self.relay.is_none() || self.agent.store.borrow().rev == self.shared_rev {
            return;
        }
        self.shared_rev = self.agent.store.borrow().rev;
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
                self.ringing(&d, letter.msg, None).await;
            }
            return;
        }
        let to = d.clone();
        self.handle(&d, letter.msg, Err((letter.at, letter.ttl)), |id| Back::Mail(to, id)).await;
    }

    /// Shows [text] as a notification on the device it is for. `from` is the phone it was written on.
    async fn ping(&mut self, text: &str, to: Goal, from: Option<&Device>) -> Reply {
        let here = matches!(to, Goal::Laptop | Goal::Both) || to == Goal::Other && from.is_some();
        let there = matches!(to, Goal::Phone | Goal::Both) || to == Goal::Other && from.is_none();
        let whose = from.map_or("your laptop", |d| &d.name);
        let text = if text.is_empty() { format!("Ping from {whose}.") } else { text.to_string() };
        let mut l = Vec::new();
        if here {
            // Stays until it is closed: whoever wrote it wants it to be seen.
            let r = self.agent.exec.notify(&from.map_or("Ping".to_string(), |d| format!("Ping from {}", d.name)), &text, &[], true).await;
            l.push(r.map_or_else(|e| Reply { ask: None, ok: false, msg: e }, |_| Reply { ask: None, ok: true, msg: "It shows on the laptop now.".into() }));
        }
        if there {
            l.push(self.tell(&text, "", None));
        }
        let msg: Vec<_> = l.iter().map(|r| r.msg.trim_end_matches('.')).collect();
        Reply { ask: None, ok: l.iter().all(|r| r.ok), msg: format!("{}.", msg.join(". ")) }
    }

    fn tell(&mut self, words: &str, from: &str, card: Option<Card>) -> Reply {
        if !from.is_empty() {
            self.signal(Signal::Claude);
        }
        let text = &said(from, words);
        let list = self.agent.devices.borrow().list.clone();
        if list.is_empty() {
            return Reply { ask: None, ok: false, msg: "No phone is paired. Pair one with: ./linkagent pair".into() };
        }
        let (near, list): (Vec<_>, Vec<_>) = list.into_iter().partition(|d| self.hears(&d.id));
        let mut near: Vec<_> = near.into_iter().map(|d| d.name).collect();
        if !near.is_empty() {
            self.put(from, words, State::Done, card.clone(), Vec::new(), true);
            if list.is_empty() || self.relay.is_none() {
                let msg = format!("Sent to {}", near.join(", "));
                self.agent.log("cli", "tell", true, &msg);
                return Reply { ask: None, ok: true, msg };
            }
        }
        if self.relay.is_none() {
            // It is in the conversation, which the phone asks for as soon as it is back.
            self.put(from, words, State::Done, card, Vec::new(), true);
            let msg = "Your phone is not connected right now. It shows there as soon as it is back.";
            self.agent.log("cli", "tell", true, msg);
            return Reply { ask: None, ok: true, msg: msg.into() };
        }
        // The picture waits in the conversation, which the phone gets when somebody opens the app.
        if near.is_empty() && card.is_some() {
            self.put(from, words, State::Done, card, Vec::new(), false);
        }
        let mut id = linkagent_core::hex(&linkagent_core::random());
        id.truncate(32);
        for d in &list {
            let m = ToPhone::Notice { id: id.clone(), title: "Message from your laptop".into(), text: text.into() };
            if let Err(msg) = self.send(d, DAY, m) {
                return Reply { ask: None, ok: false, msg };
            }
        }
        near.extend(list.iter().map(|d| d.name.clone()));
        let msg = match self.relay_state() {
            "connected" => format!("Sent to {}", near.join(", ")),
            _ => format!("Will be sent to {} when the relay is reachable", near.join(", ")),
        };
        self.agent.log("cli", "tell", true, &msg);
        Reply { ask: None, ok: true, msg }
    }
}

/// `ready` is called once the socket accepts connections.
/// Where the short commands reach the agent.
fn listen(paths: &Paths) -> io::Result<UnixListener> {
    let sock = paths.socket();
    let _ = std::fs::remove_file(&sock);
    let l = UnixListener::bind(crate::short_path(&sock)?.1)?;
    std::fs::set_permissions(&sock, PermissionsExt::from_mode(0o600))?;
    Ok(l)
}

/// Whether the laptop is plugged in. One without a battery always is.
fn on_mains() -> bool {
    crate::desktop::charge(std::path::Path::new("/sys/class/power_supply")).is_none_or(|(_, plugged)| plugged)
}

pub async fn run(paths: Paths, lock: std::fs::File, ready: impl FnOnce()) -> io::Result<()> {
    let since = Instant::now();
    let (mut listener, mut lock, mut away) = (listen(&paths)?, Some(lock), None);
    let config = Config::load(&paths)?;
    let setup = Setup::load(&paths)?;
    let seen = Seen::load(paths.root.join("data/seen.jsonl"), Zoned::now().timestamp().as_second())?;
    let chat = Chat::load(paths.root.join("data/chat.jsonl"))?;
    let (tx, mut rx) = mpsc::channel::<Msg>(64);
    let (wish_tx, mut wishes) = mpsc::channel::<Wish>(16);
    let widget = bus::start(wish_tx).await;
    let doors = Doors::load(paths.root.join("data/phones.json"));
    let spot = Spot::load(paths.root.join("data/hotspot.json"));
    let care = Care::load(paths.root.join("data/care.json"));
    let lights = if std::env::var_os("LINKAGENT_DRY_RUN").is_some_and(|v| v == "1") {
        crate::lights::Lights::default()
    } else {
        crate::lights::Lights::start(&paths.root)
    };
    // From here on a drive that goes away stops nothing.
    crate::paths::keep_late();
    let chat_rev = chat.rev;
    let agent = Rc::new(Agent::new(paths)?);
    if !agent.exec.dry {
        tokio::task::spawn_local(crate::nobody::watch(agent.clone(), tx.clone()));
    }
    // The parser learns what is installed, once the start is over.
    tokio::task::spawn_local(async {
        tokio::time::sleep(Duration::from_secs(4)).await;
        crate::apps::teach(&crate::apps::all().await);
    });
    let files = Transfers::new(agent.paths.root.join("data/received"));
    let lan = Lan::new(&agent.paths, &config, agent.devices.clone(), setup.clone())?;
    let apps = PhoneApps::new(&agent.paths.root, agent.exec.dry);
    if let Err(e) = apps.moved() {
        eprintln!("phone apps in the menu: {e}");
    }
    let mut p = Phones {
        photos: files.photos(PHOTOS),
        apps,
        notes: Vec::new(),
        notices: Default::default(),
        viewer: None,
        inbox: crate::inbox::Inbox::load(agent.paths.root.join("data/inbox.json")),
        thinking: false,
        alarm: None,
        reports_rev: 0,
        chores: Default::default(),
        disks: Default::default(),
        glance: None,
        // Tests have programs of their own to look at, or none.
        proc: std::env::var_os("LINKAGENT_PROC").map(Into::into).or_else(|| (!agent.exec.dry).then(|| "/proc".into())),
        triggers: crate::triggers::Triggers::load(agent.paths.root.join("data/triggers.json"), &Zoned::now()),
        senses: Senses::default(),
        gaming: None,
        plugged: None,
        levels: Vec::new(),
        app: crate::files::app(&agent.paths.root),
        care,
        lights,
        blackout: None,
        guard: None,
        todo: Vec::new(),
        cared: Default::default(),
        auto_rev: 0,
        bright: None,
        muzzle: None,
        ringer: None,
        away: false,
        clip: Default::default(),
        paused: None,
        alerts: (config.alerts && !agent.exec.dry).then(|| Alerts::new(std::path::Path::new("/sys"))),
        agent,
        jobs: Jobs::default(),
        desk: String::new(),
        laptop: Laptop { name: host_name(), ..Default::default() },
        fronts: false,
        glancing: None,
        soon: None,
        ears: None,
        opened: None,
        jobs_rev: chat.rev,
        steam: std::env::var_os("HOME").map(std::path::PathBuf::from).filter(|h| h.join(".local/share/Steam").exists() || h.join(".var/app/com.valvesoftware.Steam").exists()),
        laptop_rev: chat.rev,
        announced: chat.rev,
        chat,
        saved: None,
        asked: Vec::new(),
        heard: HashMap::new(),
        follows: Vec::new(),
        orders: Vec::new(),
        pushed: HashMap::new(),
        present: Vec::new(),
        fade: None,
        knocked: None,
        doors,
        spot,
        spot_seen: (false, None),
        mains: None,
        voiced: None,
        adb: Vec::new(),
        counted: None,
        apps_rev: 0,
        woken: HashMap::new(),
        wake: false,
        urgent: false,
        matters: chat_rev,
        rems: chat_rev,
        rems_seen: (0, 0),
        going: None,
        planned: None,
        look: None,
        widget,
        tx: tx.clone(),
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
    // An app that was updated asks only for what is new, and may not know the switches yet.
    p.auto_rev = p.chat.touch();
    p.jobs.restore(p.agent.paths.root.join("data/torrents.json"));
    let tz = TzWatch::new();
    let alarm = Alarm::new()?;
    let (mut term, mut int) = (signal(SignalKind::terminate())?, signal(SignalKind::interrupt())?);
    let mut presses: Option<MessageStream> = None;
    let mut retry_at: Option<i64> = None;
    let mut watch = tokio::time::Instant::now() + Duration::from_secs(20);
    let mut plugged = tokio::time::Instant::now();
    if !p.agent.exec.dry {
        // It was stopped during lights out, which ends with it.
        if let kept @ Some(_) = kept_keys(&p.agent.paths.root.join(KEYS)) {
            p.keys_back(keys_were(kept, p.agent.exec.key_light(None).await)).await;
        }
        tokio::task::spawn_local(near::addresses_change(tx.clone()));
        tokio::task::spawn_local(near::sleeping(tx.clone()));
        tokio::task::spawn_local(spot::watch(tx.clone()));
        tokio::task::spawn_local(crate::players::watch(tx.clone()));
        tokio::task::spawn_local(crate::notices::watch(tx.clone()));
        tokio::task::spawn_local(near::mains_change(tx.clone()));
        tokio::task::spawn_local(near::copies(tx.clone()));
        let games = tx.clone();
        tokio::task::spawn_local(async move {
            let mut was = false;
            loop {
                let now = crate::care::playing(std::path::Path::new("/proc"));
                if now != std::mem::replace(&mut was, now) && games.send(Msg::Game(now)).await.is_err() {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
        });
        tokio::task::spawn_local(crate::blue::serve(p.lan.shared.clone(), tx.clone()));
        tokio::task::spawn_local(crate::tray::serve());
        tokio::task::spawn_local(crate::blue::guard(p.lan.shared.clone()));
    }
    tokio::task::spawn_local(crate::paths::drives_change(tx.clone()));
    // Tests pretend to be this service, at a port of their own.
    if !p.agent.exec.dry || std::env::var_os("ANDROID_ADB_SERVER_PORT").is_some() {
        tokio::task::spawn_local(crate::adb::watch(p.agent.paths.root.clone(), tx.clone()));
    }
    ready();
    p.paper();

    loop {
        p.lan.sync().await;
        if p.knocked != p.lan.port() {
            p.knocked = p.lan.port();
            let agent = p.agent.clone();
            p.doors.forget(|id| agent.devices.borrow().list.iter().any(|d| d.id == id));
            p.knock();
        }
        p.sync_relay(&tx);
        p.share();
        p.stay_awake().await;
        p.keys_tell();
        p.next_look();
        p.spread().await;
        if presses.is_none() && !(p.rings.is_empty() && p.notes.is_empty()) {
            if let Ok(b) = p.agent.exec.bus().await {
                presses = signals(&b).await.ok();
            }
        }
        p.prick_up();
        p.hotspot();
        p.care().await;
        p.glint();
        let quiet = p.care.due().map(|t| tokio::time::Instant::now() + Duration::from_secs((t - Zoned::now().timestamp().as_second()).max(1) as u64));
        let planned = p.planned.map(|(t, _)| tokio::time::Instant::now() + Duration::from_secs((t - 60 - Zoned::now().timestamp().as_second()).clamp(0, 600) as u64));
        let spot = p.spot.due().map(|t| tokio::time::Instant::now() + Duration::from_secs((t - Zoned::now().timestamp().as_second()).max(1) as u64));
        let (look, going, music, alerts, fade, soon) = (p.look, p.going, p.paused.flatten(), p.alerts.is_some(), p.fade, p.soon);
        let l = p.triggers.due(&Zoned::now());
        p.fire(l);
        let next_rule = p.triggers.next();
        let lonely = !p.agent.exec.dry && p.present.is_empty() && p.lan.port().is_some();
        let Phones { agent, lan, shown, rung, alarm: ringing, .. } = &mut p;
        let now = Zoned::now();
        let secs = now.timestamp().as_second();
        if retry_at.is_none_or(|t| secs >= t) {
            retry_at = None;
            let due = agent.store.borrow_mut().due(secs);
            for f in due {
                if presses.is_none() {
                    if let Ok(b) = agent.exec.bus().await {
                        presses = signals(&b).await.ok();
                    }
                }
                let kind = if f.ring { "alarm" } else { "reminder" };
                let title = match (f.missed, f.ring) {
                    (true, _) => format!("Missed {kind} ({})", pretty(f.due, &now)),
                    (_, true) => "Alarm".into(),
                    _ => "Reminder".into(),
                };
                let buttons = ["done", "Done", "snooze", "Snooze 10 min"];
                match agent.exec.notify(&title, &f.text, &buttons, true).await {
                    Ok(n) => {
                        shown.insert(n, Shown { rid: f.id.clone(), due: f.due, text: f.text.clone(), ring: f.ring });
                        rung.retain(|r| r.due > secs - DAY as i64 && r.id != f.id);
                        rung.push(Reminder { id: f.id.clone(), text: f.text.clone(), due: f.due, rule: None, ring: f.ring });
                        // An old one is only told, or the laptop would ring as soon as it wakes up.
                        if f.ring && !f.missed && ringing.is_none() {
                            match agent.exec.ring(false).await {
                                Ok(c) => *ringing = Some((c, n)),
                                Err(e) => eprintln!("alarm: {e}"),
                            }
                        }
                        agent.log("timer", &f.text, true, if f.missed { "missed, shown late" } else { "fired" });
                        let kept = agent.store.borrow_mut().done(&f.id, &now);
                        if let Err(e) = kept {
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
        let next_due = agent.store.borrow().next_due();
        let next_due = [next_due, next_rule].into_iter().flatten().min();
        alarm.set(match (retry_at, next_due) {
            (Some(r), Some(d)) => Some(r.max(d)),
            (None, d) => d,
            (r, None) => r,
        })?;

        tokio::select! {
            _ = alarm.ring() => {}
            c = listener.accept() => {
                if let Ok((stream, _)) = c {
                    tokio::task::spawn_local(serve(stream, tx.clone(), agent.exec.dry));
                }
            }
            _ = lan.accept(&tx) => {}
            // The next turn of the loop has a look.
            _ = tokio::time::sleep_until(spot.unwrap_or_else(tokio::time::Instant::now)), if spot.is_some() => {}
            _ = tokio::time::sleep_until(quiet.unwrap_or_else(tokio::time::Instant::now)), if quiet.is_some() => {}
            _ = tokio::time::sleep_until(fade.unwrap_or_else(tokio::time::Instant::now)), if fade.is_some() => {}
            _ = tokio::time::sleep_until(plugged), if lonely => {
                plugged = tokio::time::Instant::now() + CABLE;
                if let (Some(port), true) = (p.lan.port(), near::on_cable(std::path::Path::new("/sys"))) {
                    tokio::task::spawn_local(near::cable(port));
                }
            }
            _ = tokio::time::sleep_until(soon.unwrap_or_else(tokio::time::Instant::now)), if soon.is_some() => {
                p.soon = None;
                p.glance();
            }
            _ = tokio::time::sleep_until(look.unwrap_or_else(tokio::time::Instant::now)), if look.is_some() => {
                p.look = None;
                p.look_at_jobs().await;
            }
            _ = tokio::time::sleep_until(planned.unwrap_or_else(tokio::time::Instant::now)), if planned.is_some() => {
                let now = Zoned::now().timestamp().as_second();
                let Some((t, power)) = p.planned.filter(|(t, _)| t - 60 <= now) else { continue };
                p.planned = None;
                // It slept through it.
                if now - t > 300 {
                    continue;
                }
                p.going = Some((tokio::time::Instant::now() + COUNTDOWN, power));
                let what = match power {
                    Power::Sleep => "goes to sleep",
                    Power::Shutdown => "shuts down",
                    Power::Restart => "restarts",
                };
                p.announce(&format!("The laptop {what} in one minute, as you said."), State::Done, None, vec![button("Keep it on", "keep it on")]);
                if let Err(e) = p.agent.exec.notify(&format!("The laptop {what} in one minute"), "Say \"keep it on\" to stop that.", &[], true).await {
                    eprintln!("{e}");
                }
            }
            _ = tokio::time::sleep_until(going.map_or_else(tokio::time::Instant::now, |g| g.0)), if going.is_some() => {
                p.going = None;
                let r = p.agent.exec.power(going.unwrap().1, true).await;
                p.agent.log("jobs", "turn off after the last download", r.is_ok(), r.as_ref().unwrap_or_else(|e| e));
                if let Err(e) = r {
                    p.announce(&e, State::Failed, None, Vec::new());
                }
            }
            _ = tokio::time::sleep_until(watch), if alerts => {
                watch = tokio::time::Instant::now() + ALERTS;
                if on_mains() {
                    p.mains = Some(Instant::now());
                }
                p.power();
                p.look_after();
                p.agent.ear.rest();
                p.paper();
                p.voices(false);
                p.app = crate::files::app(&p.agent.paths.root);
                // Headphones come and go without a word.
                p.glance();
                let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or("/".into());
                let l = p.alerts.as_mut().map(|a| a.look(&home)).unwrap_or_default();
                for a in l {
                    p.agent.log("alert", "", true, &a.text);
                    p.announce(&a.text, State::Done, None, a.buttons);
                }
            }
            _ = tokio::time::sleep_until(music.unwrap_or_else(tokio::time::Instant::now)), if music.is_some() => {
                p.paused = None;
                let _ = tokio::time::timeout(Duration::from_millis(1500), p.agent.exec.media(Media::Play)).await;
                p.agent.log("calls", "the music goes on", true, "");
            }
            Some(w) = wishes.recv() => p.wish(w).await,
            Some(msg) = rx.recv() => {
                // Listens before it shows something with buttons, or a quick answer to it would get lost.
                let shows = matches!(msg, Msg::Remote(_, ToLaptop::Note { .. } | ToLaptop::Ringing { .. }, ..) | Msg::Mail(..) | Msg::Sound(..));
                if shows && presses.is_none() {
                    if let Ok(b) = agent.exec.bus().await {
                        presses = signals(&b).await.ok();
                    }
                }
                let (req, source, back) = match msg {
                    Msg::RelayEmpty => {
                        if agent.devices.borrow().list.is_empty() {
                            p.relay = None;
                        }
                        continue;
                    }
                    Msg::Call(r, s, b) => (r, s, b),
                    // The next turn of the loop finds out what changed.
                    Msg::Left => continue,
                    Msg::Moved => {
                        p.knock();
                        continue;
                    }
                    Msg::Adb(l) => {
                        p.ropes(l);
                        continue;
                    }
                    Msg::Used(l) => {
                        if p.apps.count(&l) {
                            p.apps_rev += 1;
                            p.chat.touch();
                        }
                        continue;
                    }
                    Msg::Net(net) => {
                        // Unplugged by hand the laptop keeps its Wi-Fi, so only both at once is a power cut.
                        let cut = !on_mains() && p.mains.is_some_and(|t| t.elapsed() < ALERTS * 2);
                        p.spot.network(net, cut, Zoned::now().timestamp().as_second());
                        p.power();
                        continue;
                    }
                    Msg::Air(near) => {
                        p.spot_seen.0 = near;
                        continue;
                    }
                    Msg::Probed(good) => {
                        p.spot_seen.1 = Some(good);
                        continue;
                    }
                    Msg::Drives => {
                        use crate::paths::Folder;
                        match lock.as_ref().map_or(Folder::Back, |l| agent.paths.folder(l)) {
                            Folder::Away if away.is_none() => {
                                away = Some(Instant::now());
                                p.away = true;
                                p.announce("The drive that LinkAgent lives on is gone. I keep going from memory, and save everything once it is back.", State::Done, None, Vec::new());
                            }
                            Folder::Back => {
                                // The old lock is on the mount that is gone.
                                lock = None;
                                match agent.paths.lock() {
                                    Ok(Some(l)) => lock = Some(l),
                                    // Somebody has started another one meanwhile.
                                    Ok(None) => return Ok(()),
                                    Err(e) => eprintln!("folder: {e}"),
                                }
                                match listen(&agent.paths) {
                                    Ok(l) => listener = l,
                                    Err(e) => eprintln!("folder: {e}"),
                                }
                                agent.paths.reopen_log();
                                let left = crate::paths::write_late();
                                agent.log("folder", "the drive is back", left == 0, &if left == 0 { String::new() } else { format!("{left} lines still wait") });
                                away = None;
                                p.away = false;
                            }
                            _ => {}
                        }
                        p.power();
                        continue;
                    }
                    Msg::Sleep(down) => {
                        if down {
                            for f in std::mem::take(&mut p.follows) {
                                let news = News { rev: f.since, asleep: true, reminders: p.rems, ..Default::default() };
                                let _ = f.back.send(ToPhone::Chat { id: f.id, news });
                            }
                        } else {
                            p.woken.clear();
                            p.spot.woke();
                            p.wake = true;
                            p.knock();
                        }
                        continue;
                    }
                    Msg::Blue(address) => {
                        if p.laptop.blue != address {
                            p.laptop.blue = address;
                            p.laptop_rev = p.chat.touch();
                        }
                        continue;
                    }
                    Msg::Remote(d, m @ (ToLaptop::Ringing { .. } | ToLaptop::Quiet { .. } | ToLaptop::Said { .. }), _, back) => {
                        p.ringing(&d, m, Some(back)).await;
                        continue;
                    }
                    Msg::Remote(d, m, peer, back) => {
                        p.handle(&d, m, Ok(peer), |id| Back::Phone(back, id)).await;
                        continue;
                    }
                    Msg::Mail(seq, from, sealed) => {
                        p.mail(&from, &sealed).await;
                        if let Some(r) = &p.relay {
                            r.done(seq);
                        }
                        continue;
                    }
                    Msg::Done(w, a) => {
                        p.finish(w, a).await;
                        continue;
                    }
                    Msg::Step(w, a, run, r) => {
                        p.stepped(w, a, run, r).await;
                        continue;
                    }
                    Msg::Fetch(w, mut a, s) => {
                        let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
                        let r = p.jobs.fetch(s, &crate::files::locate(&home, "Downloads"));
                        p.jobs_rev = p.chat.touch();
                        match r {
                            Ok(j) => {
                                a.reply.msg = format!("Downloading {} to the laptop.", j.name);
                                if j.phase == Phase::Paused {
                                    a.reply.msg = format!("{} does not fit there.", j.name);
                                    let free = crate::torrent::fits(&crate::files::locate(&home, "Downloads"), 0).1;
                                    p.full(&j, free, j.total);
                                }
                                a.card = Some(Card::Jobs { ids: vec![j.id] });
                            }
                            Err(e) => (a.reply.ok, a.reply.msg) = (false, e),
                        }
                        p.finish(w, a).await;
                        continue;
                    }
                    Msg::Reply(b, m) => {
                        p.reply(b, m);
                        continue;
                    }
                    Msg::Late(id) => {
                        p.answered(&id, None, "No answer in time");
                        continue;
                    }
                    Msg::Unasked => {
                        p.unasked();
                        continue;
                    }
                    Msg::Notice(from, n, old) => {
                        // Not what this agent itself shows: reminders and messages come to the phone anyway.
                        let own = match agent.exec.bus().await {
                            Ok(b) => b.unique_name().is_some_and(|u| u.as_str() == from),
                            Err(_) => false,
                        };
                        if !own && p.care.on("notices") {
                            let rev = p.chat.touch();
                            p.notices.add(n, old, rev);
                        }
                        continue;
                    }
                    Msg::Look => {
                        p.soon = p.soon.or(Some(tokio::time::Instant::now() + SOON));
                        continue;
                    }
                    Msg::Glance(mut l) => {
                        p.glancing = None;
                        steady(&mut l, &p.laptop);
                        linkagent_core::programs::here(l.players.iter().map(|p| p.name.clone()));
                        l.blue = p.laptop.blue.clone();
                        l.paper = p.laptop.paper.clone();
                        l.voices = p.laptop.voices.clone();
                        l.quiet = p.laptop.quiet;
                        l.front = p.laptop.front.clone();
                        p.lights.plugged();
                        l.lights = Some(p.lights.seen());
                        if l != p.laptop {
                            p.laptop = l;
                            p.laptop_rev = p.chat.touch();
                        }
                        // Heat and load move on their own, for as long as somebody watches them.
                        if p.watched() && !p.agent.exec.dry {
                            p.soon = p.soon.or(Some(tokio::time::Instant::now() + BEAT));
                        }
                        continue;
                    }
                    Msg::Woke => {
                        if p.lights.out {
                            p.lit().await;
                            p.agent.log("lights", "somebody is here, everything is lit again", true, "");
                        }
                        continue;
                    }
                    Msg::Nobody => {
                        // Somebody who looks at the screen from the phone is there, too.
                        if p.care.on("saver") && !p.lights.out && p.viewer.is_none() {
                            let r = p.blackout(false, false).await;
                            p.agent.log("lights", "nobody is here, lights out", r.is_ok(), &r.err().unwrap_or_default());
                        }
                        continue;
                    }
                    Msg::Mains => {
                        p.power();
                        continue;
                    }
                    Msg::Pull(d, id, back) => {
                        let _ = back.send(p.files.pull(&d.id, &id, Zoned::now().timestamp().as_second()));
                        continue;
                    }
                    Msg::Short(l) => {
                        p.thinking = false;
                        if !l.is_empty() {
                            let l = l.iter().map(|(who, s)| format!("• {who}: {s}")).collect::<Vec<_>>().join("\n");
                            p.announce(&format!("In short, by the small AI on this laptop:\n{l}"), State::Done, None, Vec::new());
                        }
                        continue;
                    }
                    Msg::Came(d, m, r, back) => {
                        let _ = back.send(p.came(&d, *m, r).await);
                        continue;
                    }
                    Msg::Show(d, path, back) => {
                        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        let r = agent.exec.open(&App::new(name.clone(), vec!["xdg-open".into(), path.to_string_lossy().into_owned()]));
                        agent.log(&d.source(), &format!("open {name}"), r.is_ok(), r.as_ref().map_or_else(|e| e.as_str(), |_| ""));
                        let (ok, msg) = r.map_or_else(|e| (false, e), |_| (true, format!("{name} is open on the laptop.")));
                        let _ = back.send(ToPhone::Result { id: String::new(), ok, msg, ask: None });
                        continue;
                    }
                    Msg::Game(on) => {
                        p.gaming = Some(on);
                        p.todo.extend(p.care.game(on, Zoned::now().timestamp().as_second()));
                        continue;
                    }
                    Msg::Paper(l) => {
                        if p.laptop.paper != l {
                            p.laptop.paper = l;
                            p.laptop_rev = p.chat.touch();
                        }
                        continue;
                    }
                    Msg::Copied => {
                        // Not what came from the phone, and nothing that is too long to be useful there.
                        if let Ok(t) = agent.exec.clipboard().await {
                            if t != p.clip.0 && t.len() <= 8000 && !t.trim().is_empty() {
                                p.clip = (t, p.chat.touch());
                                // To be there when somebody takes the phone out to paste it.
                                (p.urgent, p.wake) = (true, true);
                            }
                        }
                        continue;
                    }
                    Msg::Shared(title, from, card) => {
                        let me = from.is_some();
                        p.line(me, from.as_deref().unwrap_or_default(), &title, State::Done, Some(card), Vec::new(), false);
                        continue;
                    }
                    Msg::Shown(text, from, r, back) => {
                        let _ = back.send(match r {
                            Ok((name, size)) => p.tell(&text, &from, Some(Card::Picture { name, size, screens: Vec::new(), secs: 0.0, wave: Vec::new() })),
                            Err(msg) => Reply { ask: None, ok: false, msg },
                        });
                        continue;
                    }
                    Msg::View(d, picture, back) => {
                        let r = p.view(&d, picture).await;
                        let _ = back.send(r);
                        continue;
                    }
                    Msg::ViewOver(d, why) => {
                        agent.log(&d.source(), "live screen", true, &why);
                        p.viewer = None;
                        p.chat.touch();
                        continue;
                    }
                    Msg::Sound(d, id, name, back) => {
                        let _ = back.send(p.sound(d, id, name).await);
                        continue;
                    }
                    Msg::Hear(d, id, back) => {
                        let _ = back.send(p.hear(d, id));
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
                    Request::Status => Reply { ask: None, ok: true, msg: status(&p.agent, &p.lan, p.relay_state(), since, &p.ways()) },
                    Request::Stop => Reply { ask: None, ok: true, msg: "Stopped".into() },
                    Request::Tell { text, from, image: None } => p.tell(&text, &from, None),
                    Request::Tell { text, from, image: Some(file) } => {
                        let used = p.pictures();
                        let (root, tx) = (p.agent.paths.root.clone(), p.tx.clone());
                        tokio::task::spawn_local(async move {
                            let r = tokio::task::spawn_blocking(move || crate::paper::keep(&root, &file, used)).await;
                            let _ = tx.send(Msg::Shown(text, from, r.unwrap_or_else(|e| Err(e.to_string())), back)).await;
                        });
                        continue;
                    }
                    Request::Awake { secs } => p.awake(secs),
                    Request::Report { from, task, text, phase, percent } => p.report(linkagent_core::chat::Report { from, task, text, phase, percent, at: Zoned::now().timestamp().as_second() }),
                    Request::Ask { text, options, from, wait } => {
                        p.ask(&text, options, &from, wait, back);
                        continue;
                    }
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
                        p.begin(Work { source, device: None, key: None, line: None, back: Back::Cli(back) }, r);
                        continue;
                    }
                };
                let _ = back.send(reply);
                if stop {
                    if p.fronts {
                        crate::front::leave(&p.agent.exec).await;
                    }
                    tokio::task::yield_now().await;
                    break;
                }
            }
            b = press(&mut presses) => {
                let b = match b {
                    Some(b) => p.noted(b).await,
                    None => None,
                };
                if let Some(Press::Button(n, _) | Press::Closed(n, _)) = &b {
                    if p.ringer.as_ref().is_some_and(|r| r.1 == *n) {
                        p.hush_ring().await;
                        continue;
                    }
                }
                if let Some(Press::Button(n, a)) = &b {
                    if let Some(i) = p.rings.iter().position(|r| r.note == *n) {
                        // Only a button that this one has.
                        if p.rings[i].can(pressed(a)) {
                            p.decide(i, pressed(a));
                        }
                        continue;
                    }
                }
                // Done, Snooze, or closed with its X: the phones stop showing it too.
                let (n, snooze) = match b {
                    Some(Press::Button(n, a)) => (n, a == "snooze"),
                    Some(Press::Closed(n, 2)) => (n, false),
                    Some(Press::Closed(n, _)) => {
                        p.calm(n);
                        p.shown.remove(&n);
                        continue;
                    }
                    Some(Press::Replied(..)) | None => continue,
                };
                let Some(s) = p.shown.remove(&n) else { continue };
                p.calm(n);
                let now = Zoned::now();
                if snooze {
                    let at = now.timestamp().as_second() + SNOOZE;
                    let r = Reminder { id: s.rid.clone(), text: s.text.clone(), due: s.due, rule: None, ring: s.ring }.snoozed(s.due, at);
                    let r = p.agent.store.borrow_mut().insert(r, &now);
                    p.agent.log("notification", &s.text, r.is_ok(), "snoozed 10 min");
                } else {
                    p.agent.log("notification", &s.text, true, "dismissed");
                }
                p.settled(&s.rid, s.due);
            }
            _ = tz.changed() => {
                jiff::tz::reset_system_time_zone_cache();
                let now = Zoned::now();
                let r = p.agent.store.borrow_mut().retime(&now);
                p.triggers.retime(&now);
                let msg = format!("now {}, {} repeating reminders moved", now.time_zone().iana_name().unwrap_or("?"), r.as_ref().unwrap_or(&0));
                p.agent.log("system", "time zone changed", r.is_ok(), &msg);
            }
            _ = term.recv() => break,
            _ = int.recv() => break,
        }
    }
    p.inbox.save();
    let _ = std::fs::remove_file(p.agent.paths.socket());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_darkened_by_lights_out_do_not_count_as_off() {
        assert_eq!(keys_were(Some(2), Some(0)), Some(2));
        assert_eq!(keys_were(None, Some(0)), Some(0));
        assert_eq!(keys_were(Some(2), Some(1)), Some(1));
        assert_eq!(keys_were(Some(2), None), None);
    }

    #[test]
    fn a_monitor_that_keeps_waking_is_not_chased() {
        let l: Vec<u64> = [0, 2, 3, 4, 7, 8, 50].iter().map(|n| patience(*n).as_secs()).collect();
        assert_eq!(l, [1, 1, 15, 30, 240, 300, 300]);
    }

    /// What a program gets back, and what reached the agent's loop.
    async fn sent(line: &str, dry: bool) -> (Reply, bool) {
        let (mut here, there) = UnixStream::pair().unwrap();
        let (tx, mut rx) = mpsc::channel(4);
        here.write_all(line.as_bytes()).await.unwrap();
        let (_, reply, asked) = tokio::join!(
            serve(there, tx, dry),
            async {
                let mut s = String::new();
                here.read_to_string(&mut s).await.unwrap();
                serde_json::from_str(&s).unwrap()
            },
            async {
                let Some(Msg::Call(_, _, back)) = rx.recv().await else { return false };
                back.send(Reply { ask: None, ok: true, msg: "Done".into() }).is_ok()
            }
        );
        (reply, asked)
    }

    #[tokio::test(flavor = "current_thread")]
    async fn trying_out_is_never_for_real() {
        let (just, trying) = ("{\"cmd\":\"do\",\"text\":\"lock\"}\n", "{\"cmd\":\"do\",\"text\":\"lock\",\"dry\":true}\n");
        for (line, dry, done) in [(just, false, true), (trying, true, true), (trying, false, false), ("{\"cmd\":\"status\",\"dry\":true}\n", false, true)] {
            let (reply, asked) = sent(line, dry).await;
            assert_eq!((reply.ok, asked), (done, done), "{line} {}", reply.msg);
        }
    }
}
