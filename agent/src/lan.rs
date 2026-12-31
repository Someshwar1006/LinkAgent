//! The local-network door: an encrypted listener that exists only while a phone is paired or pairing.
use crate::agent::{Reply, Request};
use crate::devices::{Device, Devices};
use crate::paths::{append, Paths};
use crate::relay;
use crate::sound::{Player, Tap};
use jiff::Zoned;
use linkagent_core::chat::News;
use linkagent_core::{Channel, device_id, FILE, Handshake, Hello, Key, MAX_PLAIN, MODE_PAIR, MODE_SESSION, PairCode, PhoneAct, random, RelayAccess, SERVICE, SOUND, ToLaptop, ToPhone};
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::io;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot, Notify};
use tokio::time::timeout;
use zbus::{zvariant::OwnedObjectPath, Connection};

const PAIR_FOR: Duration = Duration::from_secs(120);
const HANDSHAKE: Duration = Duration::from_secs(10);
const IDLE: Duration = Duration::from_secs(60);
/// How long an answer about a ringing alarm is held back. Shorter than the phone's patience of 20 seconds.
const HOLD: Duration = Duration::from_secs(15);
/// A phone may ask for more patience than that, up to here.
const MAX_HOLD: u32 = 600;
/// Live sound that stays away this long is over.
const SOUND_GAP: Duration = Duration::from_secs(5);
const MAX_OPEN: usize = 16;
/// Failed attempts one address may make per minute before it is ignored.
const MAX_FAILS: u32 = 10;
/// Failed attempts logged per minute, from all addresses together, so nobody on the Wi-Fi can fill the disk.
const MAX_LINES: u32 = 60;

#[derive(Deserialize)]
#[serde(default)]
pub struct Config {
    pub lan_port: u16,
    /// Seconds a command may wait in the relay for the laptop before it is void.
    pub command_ttl: i64,
    pub ai: crate::ai::Settings,
    /// Whether to tell about a low battery, a full disk and heat.
    pub alerts: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config { lan_port: linkagent_core::DEFAULT_PORT, command_ttl: 600, ai: Default::default(), alerts: true }
    }
}

impl Config {
    pub fn load(p: &Paths) -> io::Result<Config> {
        match std::fs::read(p.root.join("data/config.json")) {
            Ok(b) => {
                let mut c: Config = serde_json::from_slice(&b).map_err(|e| io::Error::other(format!("data/config.json: {e}")))?;
                c.command_ttl = c.command_ttl.clamp(1, 3600);
                Ok(c)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e),
        }
    }
}

/// How a phone that is near reaches this laptop.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Via {
    Wifi,
    Cable,
    Bluetooth,
}

#[derive(Debug, Clone, Copy)]
pub struct Peer {
    pub ip: IpAddr,
    pub via: Via,
}

/// The screens: name, and where each begins.
pub type Places = Vec<(String, i32, i32)>;

pub enum Msg {
    /// What the small AI made of long conversations: with whom, and the sentence.
    Short(Vec<(String, String)>),
    Call(Request, String, oneshot::Sender<Reply>),
    /// A message from a phone that is near.
    Remote(Device, ToLaptop, Peer, oneshot::Sender<ToPhone>),
    /// A phone that waited for news is gone.
    Left,
    /// This laptop has another address.
    Moved,
    /// The phones that Android's debugging service reaches now.
    Adb(Vec<String>),
    /// How much each app on the phone is used.
    Used(HashMap<String, u32>),
    /// A drive came or went, maybe the one with the agent's folder.
    Drives,
    /// The laptop's own network changed.
    Net(crate::spot::Net),
    /// Whether the usual Wi-Fi is in the air.
    Air(bool),
    /// Whether the internet answers.
    Probed(bool),
    /// Nobody has been at the laptop since well before the screensaver.
    Nobody,
    /// The laptop goes to sleep, or is back.
    Sleep(bool),
    /// The Bluetooth door is open, at this address of the laptop. Empty when it is closed.
    Blue(String),
    Paired(Device),
    /// A phone wants to play live sound: its id, what it is. The answer is how to tell that it was stopped here.
    Sound(Device, String, String, oneshot::Sender<Result<Rc<Notify>, String>>),
    /// A phone wants to hear this laptop. Ends with SoundOver as well.
    Hear(Device, String, oneshot::Sender<Result<Rc<Notify>, String>>),
    SoundOver(Device, String, String),
    /// A sealed message from the relay: its number there, the claimed sender, the content.
    Mail(u64, String, Vec<u8>),
    /// The relay knows that no phone is left.
    RelayEmpty,
    /// A command has run.
    Done(crate::daemon::Work, crate::agent::Answer),
    /// A step of a request that has several was done.
    Step(crate::daemon::Work, crate::agent::Answer, Box<crate::steps::Run>, Result<crate::steps::Did, String>),
    /// A download can start: the server was asked how large it is.
    Fetch(crate::daemon::Work, crate::agent::Answer, crate::jobs::Start),
    /// An answer that took a moment.
    Reply(crate::daemon::Back, ToPhone),
    Glance(linkagent_core::chat::Laptop),
    /// A phone wants an offered file.
    Pull(Device, String, oneshot::Sender<Result<(std::fs::File, String, u64), String>>),
    /// A phone has sent a file in one go. Its answer comes back.
    Came(Device, Box<ToLaptop>, Result<std::path::PathBuf, String>, oneshot::Sender<ToPhone>),
    /// A phone wants a file opened on this laptop.
    Show(Device, std::path::PathBuf, oneshot::Sender<ToPhone>),
    /// The laptop was plugged in or runs on its battery now.
    Mains,
    /// A screen is on again after "lights out".
    Woke,
    /// Something was copied on this laptop.
    Copied,
    /// A program's message with a picture, which is ready now: text, who, name and size.
    Shown(String, String, Result<(String, u64), String>, oneshot::Sender<crate::agent::Reply>),
    /// A picture or a sound for the conversation: its name, the phone it came from, and what is shown.
    Shared(String, Option<String>, linkagent_core::chat::Card),
    /// The picture on the desktop.
    Paper(Option<(String, u64)>),
    /// Whether a game runs.
    Game(bool),
    /// A phone wants the live screen, or only to be the mouse. The answer is where each monitor stands, or why not.
    View(Device, bool, oneshot::Sender<Result<Places, String>>),
    ViewOver(Device, String),
    /// A player or a volume has changed, so it is time for another look.
    Look,
    /// A program here announced something: its name on the bus, and whether it writes over an earlier one.
    Notice(String, linkagent_core::chat::Notice, bool),
    /// Nobody has answered the question with this id in time.
    Late(String),
    /// A program that asked something has ended.
    Unasked,
}

struct Pairing {
    secret: Key,
    until: Instant,
    tries: u8,
    waiter: Option<oneshot::Sender<Reply>>,
}

pub struct Shared {
    pub devices: Rc<RefCell<Devices>>,
    pairing: RefCell<Option<Pairing>>,
    fails: RefCell<HashMap<IpAddr, (u32, Instant)>>,
    logged: Cell<(u32, Instant)>,
    open: RefCell<usize>,
    log: PathBuf,
    root: PathBuf,
    name: String,
    relay: Option<relay::Setup>,
    pub port: Cell<u16>,
    ttl: i64,
    dry: bool,
    /// Held while the laptop's own sound goes to a phone.
    tap: tokio::sync::Mutex<()>,
    /// Ports on this laptop from which connections come that a phone made over Bluetooth.
    pub blue: RefCell<HashSet<u16>>,
}

pub struct Lan {
    pub shared: Rc<Shared>,
    listener: Option<TcpListener>,
    port: u16,
    /// Avahi withdraws the announcement when this connection closes.
    announced: Option<Connection>,
    complained: bool,
}

pub fn host_name() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname").map(|s| s.trim().to_string()).unwrap_or_else(|_| "Laptop".into())
}

/// IPv4 addresses of real network cards, so not those of containers or VPNs.
pub fn addresses() -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: the list is only read between a successful getifaddrs and freeifaddrs.
    unsafe {
        if libc::getifaddrs(&mut head) != 0 {
            return out;
        }
        let mut p = head;
        while let Some(i) = p.as_ref() {
            p = i.ifa_next;
            if i.ifa_addr.is_null() || (*i.ifa_addr).sa_family as i32 != libc::AF_INET {
                continue;
            }
            let name = std::ffi::CStr::from_ptr(i.ifa_name).to_string_lossy();
            let raw = (*(i.ifa_addr as *const libc::sockaddr_in)).sin_addr.s_addr;
            if std::path::Path::new(&format!("/sys/class/net/{name}/device")).exists() {
                out.push(Ipv4Addr::from(u32::from_be(raw)));
            }
        }
        libc::freeifaddrs(head);
    }
    out
}

fn is_local(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(a) if a.is_private() || a.is_loopback() || a.is_link_local())
}

impl Lan {
    pub fn new(paths: &Paths, config: &Config, devices: Rc<RefCell<Devices>>, relay: Option<relay::Setup>) -> io::Result<Lan> {
        let shared = Shared {
            devices,
            pairing: RefCell::new(None),
            fails: RefCell::new(HashMap::new()),
            logged: Cell::new((0, Instant::now())),
            open: RefCell::new(0),
            log: paths.actions(),
            root: paths.root.clone(),
            name: host_name(),
            relay,
            port: Cell::new(config.lan_port),
            ttl: config.command_ttl,
            dry: std::env::var_os("LINKAGENT_DRY_RUN").is_some_and(|v| v == "1"),
            tap: Default::default(),
            blue: Default::default(),
        };
        Ok(Lan { shared: Rc::new(shared), listener: None, port: config.lan_port, announced: None, complained: false })
    }

    pub fn state(&self) -> String {
        match &self.listener {
            Some(l) => format!("listening on port {}", l.local_addr().map(|a| a.port()).unwrap_or(0)),
            None if self.complained => {
                format!("closed, because port {} is taken. Is another copy of LinkAgent running?", self.port)
            }
            None => "closed (no phone paired)".into(),
        }
    }

    /// Where phones can connect, once they can.
    pub fn port(&self) -> Option<u16> {
        self.listener.as_ref().map(|_| self.shared.port.get())
    }

    /// Opens or closes the listener to match whether anyone may use it.
    pub async fn sync(&mut self) {
        let wanted = !self.shared.devices.borrow().list.is_empty() || self.shared.pairing.borrow().is_some();
        if !wanted {
            self.listener = None;
            self.announced = None;
            self.complained = false;
        } else if self.listener.is_none() {
            match self.listen().await {
                Ok(()) => self.complained = false,
                Err(e) if !self.complained => {
                    eprintln!("local network: port {}: {e}", self.port);
                    self.complained = true;
                }
                Err(_) => {}
            }
        }
    }

    async fn listen(&mut self) -> io::Result<()> {
        let l = TcpListener::bind((Ipv4Addr::UNSPECIFIED, self.port)).await?;
        let port = l.local_addr()?.port();
        self.listener = Some(l);
        self.shared.port.set(port);
        let id = device_id(&self.shared.devices.borrow().own.public);
        // Without Avahi the phone still finds the laptop at its last address.
        match announce(&id, port).await {
            Ok(c) => self.announced = Some(c),
            Err(e) => eprintln!("local network: not announced over mDNS: {e}"),
        }
        Ok(())
    }

    pub async fn accept(&self, tx: &mpsc::Sender<Msg>) {
        let Some(l) = &self.listener else { return std::future::pending().await };
        match l.accept().await {
            Ok((s, peer)) => {
                let ip = peer.ip();
                if !is_local(ip) || self.shared.blocked(ip) || *self.shared.open.borrow() >= MAX_OPEN {
                    return;
                }
                let blue = ip.is_loopback() && self.shared.blue.borrow().contains(&peer.port());
                let via = if blue { Via::Bluetooth } else if ip.is_loopback() { Via::Cable } else { Via::Wifi };
                tokio::task::spawn_local(Shared::connection(self.shared.clone(), s, Peer { ip, via }, tx.clone()));
            }
            // For example out of file descriptors: do not spin.
            Err(_) => tokio::time::sleep(Duration::from_secs(1)).await,
        }
    }

    pub async fn start_pairing(&mut self) -> Result<String, String> {
        let secret = random();
        let old = self.shared.pairing.borrow_mut().replace(Pairing { secret, until: Instant::now() + PAIR_FOR, tries: 0, waiter: None });
        end(old, false, "A newer code was shown, so this one no longer works.");
        self.sync().await;
        let Some(port) = self.listener.as_ref().and_then(|l| l.local_addr().ok()).map(|a| a.port()) else {
            *self.shared.pairing.borrow_mut() = None;
            return Err(format!("Port {} is in use. Set another \"lan_port\" in data/config.json.", self.port));
        };
        let shared = self.shared.clone();
        tokio::task::spawn_local(async move {
            tokio::time::sleep(PAIR_FOR).await;
            let mut p = shared.pairing.borrow_mut();
            if p.as_ref().is_some_and(|p| p.secret == secret) {
                end(p.take(), false, "The code expired. Run ./linkagent pair again.");
            }
        });
        let laptop = self.shared.devices.borrow().own.public;
        Ok(PairCode { laptop, secret, port, addrs: addresses().iter().map(|a| a.to_string()).collect() }.encode())
    }

    pub fn wait_pairing(&self, back: oneshot::Sender<Reply>) {
        match self.shared.pairing.borrow_mut().as_mut() {
            Some(p) => p.waiter = Some(back),
            None => drop(back.send(Reply { ask: None, ok: false, msg: "No pairing is in progress.".into() })),
        }
    }
}

fn end(p: Option<Pairing>, ok: bool, msg: &str) {
    if let Some(w) = p.and_then(|p| p.waiter) {
        let _ = w.send(Reply { ask: None, ok, msg: msg.into() });
    }
}

async fn announce(id: &str, port: u16) -> zbus::Result<Connection> {
    const AVAHI: &str = "org.freedesktop.Avahi";
    const GROUP: &str = "org.freedesktop.Avahi.EntryGroup";
    let c = crate::exec::connect(true).await?;
    let m = c.call_method(Some(AVAHI), "/", Some("org.freedesktop.Avahi.Server"), "EntryGroupNew", &()).await?;
    let g: OwnedObjectPath = m.body().deserialize()?;
    // Any interface, IPv4. The name is the public id, not the computer's name.
    let name = format!("LinkAgent-{id}");
    let txt: Vec<Vec<u8>> = vec![];
    c.call_method(Some(AVAHI), &g, Some(GROUP), "AddService", &(-1i32, 0i32, 0u32, name.as_str(), SERVICE, "", "", port, txt))
        .await?;
    c.call_method(Some(AVAHI), &g, Some(GROUP), "Commit", &()).await?;
    Ok(c)
}

/// A phone that walks away does not say so. This finds out, without waking it often.
fn notice_loss(s: &TcpStream) {
    use std::os::fd::AsRawFd;
    let set = |level, name, v: libc::c_int| {
        let size = std::mem::size_of_val(&v) as libc::socklen_t;
        // SAFETY: a valid socket, and a pointer to a value of the size given.
        unsafe { libc::setsockopt(s.as_raw_fd(), level, name, (&raw const v).cast(), size) };
    };
    set(libc::SOL_SOCKET, libc::SO_KEEPALIVE, 1);
    set(libc::IPPROTO_TCP, libc::TCP_KEEPIDLE, 120);
    set(libc::IPPROTO_TCP, libc::TCP_KEEPINTVL, 10);
    set(libc::IPPROTO_TCP, libc::TCP_KEEPCNT, 3);
    set(libc::IPPROTO_TCP, libc::TCP_USER_TIMEOUT, 25_000);
}

pub(crate) async fn recv(s: &mut (impl tokio::io::AsyncRead + Unpin)) -> io::Result<Vec<u8>> {
    let n = s.read_u16().await?;
    let mut b = vec![0; n as usize];
    s.read_exact(&mut b).await?;
    Ok(b)
}

pub(crate) async fn send(s: &mut (impl tokio::io::AsyncWrite + Unpin), frame: &[u8]) -> io::Result<()> {
    let mut b = (frame.len() as u16).to_be_bytes().to_vec();
    b.extend_from_slice(frame);
    s.write_all(&b).await
}

pub(crate) async fn tell(s: &mut TcpStream, ch: &mut Channel, m: &ToPhone) -> Result<(), String> {
    let f = ch.seal(m).map_err(|e| e.to_string())?;
    send(s, &f).await.map_err(|e| e.to_string())
}

impl Shared {
    fn blocked(&self, ip: IpAddr) -> bool {
        self.fails.borrow().get(&ip).is_some_and(|(n, t)| *n >= MAX_FAILS && t.elapsed() < Duration::from_secs(60))
    }

    fn failed(&self, ip: IpAddr, why: &str) {
        let mut f = self.fails.borrow_mut();
        f.retain(|_, (_, t)| t.elapsed() < Duration::from_secs(60));
        let e = f.entry(ip).or_insert((0, Instant::now()));
        e.0 += 1;
        e.1 = Instant::now();
        let (n, since) = match self.logged.get() {
            (_, t) if t.elapsed() >= Duration::from_secs(60) => (1, Instant::now()),
            (n, t) => (n.saturating_add(1), t),
        };
        self.logged.set((n, since));
        if n > MAX_LINES {
            return;
        }
        let more = if n == MAX_LINES { ". Further failures are not logged for a while" } else { "" };
        let line = serde_json::json!({
            "at": Zoned::now().timestamp().to_string(), "source": format!("lan:{ip}"), "input": "", "ok": false,
            "result": format!("rejected: {why}{more}"),
        });
        if let Err(e) = append(&self.log, &line.to_string()) {
            eprintln!("action log: {e}");
        }
    }

    async fn connection(self: Rc<Shared>, mut s: TcpStream, peer: Peer, tx: mpsc::Sender<Msg>) {
        let ip = peer.ip;
        struct Open(Rc<Shared>);
        impl Drop for Open {
            fn drop(&mut self) {
                *self.0.open.borrow_mut() -= 1;
            }
        }
        *self.open.borrow_mut() += 1;
        let _open = Open(self.clone());
        let _ = s.set_nodelay(true);
        notice_loss(&s);
        let (mode, key, hello, mut ch) = match timeout(HANDSHAKE, self.handshake(&mut s)).await {
            Ok(Ok(x)) => x,
            Ok(Err(e)) => return self.failed(ip, &e),
            Err(_) => return self.failed(ip, "handshake took too long"),
        };
        if mode == MODE_PAIR {
            let r = self.finish_pairing(&key, &hello);
            let answer = match &r {
                Ok(d) => {
                    let _ = tx.send(Msg::Paired(d.clone())).await;
                    ToPhone::Paired { name: self.name.clone(), relay: self.access(d) }
                }
                Err(why) => ToPhone::Refused { why: why.clone() },
            };
            let _ = timeout(HANDSHAKE, tell(&mut s, &mut ch, &answer)).await;
            return;
        }
        if self.device(&key).is_none() {
            let why = "This phone is not paired with the laptop.".to_string();
            let _ = timeout(HANDSHAKE, tell(&mut s, &mut ch, &ToPhone::Refused { why })).await;
            return self.failed(ip, &format!("unknown device {}", device_id(&key)));
        }
        while let Ok(Ok(frame)) = timeout(IDLE, recv(&mut s)).await {
            let m: ToLaptop = match ch.open(&frame) {
                Ok(m) => m,
                Err(e) => return self.failed(ip, &e.to_string()),
            };
            if let (ToLaptop::Sound { id, .. } | ToLaptop::Hear { id }, Via::Bluetooth) = (&m, peer.via) {
                let msg = "This way is too slow for live sound. Connect the phone as a Bluetooth speaker, or use the same Wi-Fi.";
                let m = ToPhone::Result { id: id.clone(), ok: false, msg: msg.into(), ask: None };
                let _ = timeout(HANDSHAKE, tell(&mut s, &mut ch, &m)).await;
                return;
            }
            if let (ToLaptop::Sound { id, .. } | ToLaptop::Hear { id }, Some(d)) = (&m, self.device(&key)) {
                let (otx, orx) = oneshot::channel();
                let _ = tx
                    .send(match &m {
                        ToLaptop::Sound { name, .. } => Msg::Sound(d.clone(), id.clone(), name.clone(), otx),
                        _ => Msg::Hear(d.clone(), id.clone(), otx),
                    })
                    .await;
                let Ok(go) = orx.await else { return };
                let (ok, msg) = go.as_ref().map_or_else(|e| (false, e.clone()), |_| (true, String::new()));
                let told = tell(&mut s, &mut ch, &ToPhone::Result { id: id.clone(), ok, msg, ask: None }).await;
                if let Ok(stop) = go {
                    let why = match (told, &m) {
                        (Ok(()), ToLaptop::Sound { channels, .. }) => self.sound(&mut s, &mut ch, &key, *channels, &stop).await,
                        (Ok(()), _) => self.hear(&mut s, &mut ch, &key, &stop).await,
                        (Err(e), _) => e,
                    };
                    let _ = tx.send(Msg::SoundOver(d, id.clone(), why)).await;
                }
                return;
            }
            if let (ToLaptop::View { id, screen, picture }, Some(d)) = (&m, self.device(&key)) {
                let (otx, orx) = oneshot::channel();
                let _ = tx.send(Msg::View(d.clone(), *picture, otx)).await;
                let Ok(names) = orx.await else { return };
                let slow = "This way is too slow for a live picture. Use the same Wi-Fi or the cable.";
                let r = if peer.via == Via::Bluetooth && *picture { Err(slow.to_string()) } else { names };
                let (ok, msg) = r.as_ref().map_or_else(|e| (false, e.clone()), |_| (true, String::new()));
                let told = tell(&mut s, &mut ch, &ToPhone::Result { id: id.clone(), ok, msg, ask: None }).await;
                if let (Ok(names), Ok(())) = (r, told) {
                    let want = crate::live::Wanted { screen: screen.clone(), picture: *picture };
                    let why = crate::live::serve(&mut s, &mut ch, &self.root, self.dry, &names, want, || self.device(&key).is_some()).await;
                    let _ = tx.send(Msg::ViewOver(d, why)).await;
                }
                return;
            }
            if let (ToLaptop::Pull { .. } | ToLaptop::Push { .. } | ToLaptop::Folder { .. } | ToLaptop::Show { .. }, Some(d)) = (&m, self.device(&key)) {
                match self.files(&mut s, &mut ch, &key, &d, m, &tx).await {
                    Ok(()) => continue,
                    Err(_) => return,
                }
            }
            // Looked up for every message: a phone revoked mid-connection is out at once.
            let answer = match self.device(&key) {
                None => ToPhone::Refused { why: "This phone was removed from the laptop.".into() },
                // No answer because the agent is stopping. That must not look like a refusal, which means "locked
                // out" and makes the phone delete its reminders. A closed connection makes it try again.
                Some(d) => match self.answer(&s, m, &d, peer, &tx).await {
                    Some(a) => a,
                    None => return,
                },
            };
            let refused = matches!(answer, ToPhone::Refused { .. });
            if !matches!(timeout(HANDSHAKE, tell(&mut s, &mut ch, &answer)).await, Ok(Ok(()))) || refused {
                return;
            }
        }
    }

    /// The laptop's folders, and files that go either way in one go. Afterwards the connection is as before.
    async fn files(&self, s: &mut TcpStream, ch: &mut Channel, key: &Key, d: &Device, m: ToLaptop, tx: &mpsc::Sender<Msg>) -> Result<(), String> {
        let shelf = crate::files::Shelf::new(&self.root);
        let gone = |_| "The agent is stopping.".to_string();
        let no = |id: &str, msg: String| ToPhone::Result { id: id.into(), ok: false, msg, ask: None };
        let answer = match m {
            ToLaptop::Folder { id, path, from, deep } => {
                // Drives may have to wake up.
                let r = tokio::task::spawn_blocking(move || shelf.list(&path, from, deep)).await.map_err(|e| e.to_string())?;
                match r {
                    Ok((name, up, list, more)) => ToPhone::Folder { id, name, up, list, more },
                    Err(e) => no(&id, e),
                }
            }
            ToLaptop::Show { id, path } => match shelf.show(&path) {
                Err(e) => no(&id, e),
                Ok(p) => {
                    let (otx, orx) = oneshot::channel();
                    let _ = tx.send(Msg::Show(d.clone(), p, otx)).await;
                    match orx.await.map_err(gone)? {
                        ToPhone::Result { ok, msg, ask, .. } => ToPhone::Result { id, ok, msg, ask },
                        m => m,
                    }
                }
            },
            ToLaptop::Pull { id, path, at } => {
                let r = if path.is_empty() {
                    let (otx, orx) = oneshot::channel();
                    let _ = tx.send(Msg::Pull(d.clone(), id.clone(), otx)).await;
                    orx.await.map_err(gone)?
                } else if path == crate::files::APP {
                    // Android checks that it is signed with the same key as the one that is there.
                    let f = std::fs::File::open(self.root.join("bin/linkagent.apk")).and_then(|f| f.metadata().map(|m| (f, "linkagent.apk".to_string(), m.len())));
                    f.map_err(|_| "The laptop has no app to give.".to_string())
                } else {
                    tokio::task::spawn_blocking(move || shelf.open(&path)).await.map_err(|e| e.to_string())?
                };
                match r {
                    Ok((f, name, size)) if at <= size => {
                        tell(s, ch, &ToPhone::Flow { id: id.clone(), name, size, at }).await?;
                        match self.give(s, ch, key, f, at, size).await? {
                            None => return Ok(()),
                            Some(why) => no(&id, why),
                        }
                    }
                    Ok(_) => no(&id, "The file has changed. Get it again.".into()),
                    Err(e) => no(&id, e),
                }
            }
            ToLaptop::Push { ref id, ref name, ref folder, size, ref kind, .. } => {
                let dir = self.root.join("data/received");
                let r = match crate::transfer::begin(&dir, &d.id, id, size) {
                    Err(e) => return tell(s, ch, &no(id, e)).await,
                    Ok((f, at, part)) => {
                        tell(s, ch, &ToPhone::Flow { id: id.clone(), name: String::new(), size, at }).await?;
                        match self.take(s, ch, key, f, at, size).await? {
                            None => crate::transfer::name_it(&part, &crate::transfer::place(&dir, kind, folder), name),
                            Some(why) => Err(why),
                        }
                    }
                };
                let lost = r.is_err();
                let (otx, orx) = oneshot::channel();
                let _ = tx.send(Msg::Came(d.clone(), Box::new(m), r, otx)).await;
                let answer = orx.await.map_err(gone)?;
                if lost {
                    // The phone may be in the middle of sending. It reads this once it notices that nobody listens.
                    let _ = tell(s, ch, &answer).await;
                    let _ = timeout(Duration::from_secs(5), async { while recv(s).await.is_ok() {} }).await;
                    return Err("not saved".into());
                }
                answer
            }
            _ => unreachable!("only files come here"),
        };
        timeout(HANDSHAKE, tell(s, ch, &answer)).await.map_err(|e| e.to_string())?
    }

    /// Sends a file from `at` on. Some if something is wrong with it, an error if the connection is gone.
    async fn give(&self, s: &mut TcpStream, ch: &mut Channel, key: &Key, f: std::fs::File, mut at: u64, size: u64) -> Result<Option<String>, String> {
        use std::os::unix::fs::FileExt;
        let f = std::sync::Arc::new(f);
        while at < size {
            if self.device(key).is_none() {
                return Ok(Some("This phone was removed.".into()));
            }
            let (g, n) = (f.clone(), (size - at).min(1 << 20) as usize);
            // Away from the thread that does everything else, because drives can be slow.
            let read = tokio::task::spawn_blocking(move || {
                let mut b = vec![0; n];
                g.read_exact_at(&mut b, at).map(|()| b)
            });
            let Ok(b) = read.await.map_err(|e| e.to_string())? else { return Ok(Some("The file changed while it was being sent.".into())) };
            let mut out = Vec::with_capacity(n + n / 500 + 100);
            for piece in b.chunks(MAX_PLAIN - 1) {
                let mut plain = Vec::with_capacity(piece.len() + 1);
                plain.push(FILE);
                plain.extend_from_slice(piece);
                let sealed = ch.seal_raw(&plain).map_err(|e| e.to_string())?;
                out.extend((sealed.len() as u16).to_be_bytes());
                out.extend(sealed);
            }
            timeout(Duration::from_secs(40), s.write_all(&out)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
            at += n as u64;
        }
        Ok(None)
    }

    /// Writes what the phone sends to the end of `f`. Some if that is not possible, an error if the connection is gone.
    async fn take(&self, s: &mut TcpStream, ch: &mut Channel, key: &Key, f: std::fs::File, mut at: u64, size: u64) -> Result<Option<String>, String> {
        let f = std::sync::Arc::new(f);
        const MUCH: usize = 1 << 20;
        let mut have = Vec::with_capacity(MUCH + MAX_PLAIN);
        let mut lost = None;
        while at < size || !have.is_empty() {
            if at < size && lost.is_none() {
                let more = match timeout(Duration::from_secs(20), recv(s)).await {
                    Ok(Ok(frame)) => ch.open_raw(&frame).map_err(|e| e.to_string()),
                    Ok(Err(e)) => Err(e.to_string()),
                    Err(e) => Err(e.to_string()),
                };
                match more {
                    Err(e) => lost = Some(e),
                    Ok(p) => match p.split_first() {
                        Some((&FILE, d)) if !d.is_empty() && at + d.len() as u64 <= size => {
                            have.extend_from_slice(d);
                            at += d.len() as u64;
                        }
                        _ => return Ok(Some("The parts of the file do not fit together. Send it again.".into())),
                    },
                }
            }
            if have.len() >= MUCH || at == size || lost.is_some() {
                let (g, b) = (f.clone(), std::mem::take(&mut have));
                let wrote = tokio::task::spawn_blocking(move || std::io::Write::write_all(&mut &*g, &b));
                if let Err(e) = wrote.await.map_err(|e| e.to_string())? {
                    return Ok(Some(format!("The laptop could not save the file: {e}")));
                }
                if let Some(e) = lost {
                    // What came so far stays, for the next try.
                    return Err(e);
                }
                if self.device(key).is_none() {
                    return Ok(Some("This phone was removed.".into()));
                }
            }
        }
        Ok(None)
    }

    /// Plays live sound until either side stops it. Returns how it ended.
    async fn sound(&self, s: &mut TcpStream, ch: &mut Channel, key: &Key, channels: u8, stop: &Notify) -> String {
        let (ok, why, told) = match Player::start(channels, self.dry) {
            Err(e) => (false, e, false),
            Ok(mut player) => {
                let r = self.listen_to(s, ch, key, &mut player, stop).await;
                player.finish().await;
                r
            }
        };
        if !told {
            let m = ToPhone::Result { id: String::new(), ok, msg: why.clone(), ask: None };
            let _ = timeout(HANDSHAKE, tell(s, ch, &m)).await;
        }
        why
    }

    /// Sends this laptop's sound until either side stops it. Returns how it ended.
    async fn hear(&self, s: &mut TcpStream, ch: &mut Channel, key: &Key, stop: &Notify) -> String {
        const LOST: &str = "The connection to the phone was lost.";
        // An older one has to put the laptop's output back first.
        let turn = timeout(Duration::from_secs(4), self.tap.lock()).await;
        let (ok, why, told) = match if turn.is_ok() { Tap::start(self.dry).await } else { Err("The laptop is still busy with other sound.".into()) } {
            Err(e) => (false, e, false),
            Ok(mut tap) => {
                let mut any = [0u8];
                let r = loop {
                    let piece = tokio::select! {
                        p = tap.next() => p,
                        _ = stop.notified() => break (true, "Stopped on the laptop.", false),
                        // The phone only speaks to say that it has enough.
                        r = s.peek(&mut any) => break match r {
                            Ok(n) if n > 0 => (true, "Stopped on the phone.", true),
                            _ => (false, LOST, true),
                        },
                    };
                    let Some(piece) = piece else { break (false, "The laptop's sound system ended it.", false) };
                    if self.device(key).is_none() {
                        break (false, "This phone was removed.", true);
                    }
                    let mut plain = vec![SOUND; 1 + piece.len()];
                    plain[1..].copy_from_slice(&piece);
                    let Ok(sealed) = ch.seal_raw(&plain) else { break (false, LOST, true) };
                    // Sound that is seconds late is worthless.
                    if !matches!(timeout(Duration::from_secs(3), send(s, &sealed)).await, Ok(Ok(()))) {
                        break (false, LOST, true);
                    }
                };
                tap.finish().await;
                (r.0, r.1.to_string(), r.2)
            }
        };
        if !told {
            let m = ToPhone::Result { id: String::new(), ok, msg: why.clone(), ask: None };
            let _ = timeout(HANDSHAKE, tell(s, ch, &m)).await;
        }
        why
    }

    /// How it ended: whether that is fine, why, and whether the phone knows already or cannot be told.
    async fn listen_to(
        &self,
        s: &mut TcpStream,
        ch: &mut Channel,
        key: &Key,
        player: &mut Player,
        stop: &Notify,
    ) -> (bool, String, bool) {
        loop {
            let frame = tokio::select! {
                f = timeout(SOUND_GAP, recv(s)) => f,
                _ = stop.notified() => return (true, "Stopped on the laptop.".into(), false),
            };
            let Ok(Ok(frame)) = frame else { return (false, "The connection to the phone was lost.".into(), true) };
            let Ok(plain) = ch.open_raw(&frame) else { return (false, "The connection to the phone was damaged.".into(), true) };
            match plain.split_first() {
                Some((&SOUND, _)) if self.device(key).is_none() => return (false, "This phone was removed.".into(), true),
                Some((&SOUND, packet)) => {
                    if !player.play(packet).await {
                        return (false, "The laptop could not play the sound any more.".into(), false);
                    }
                }
                _ => return (true, "Stopped on the phone.".into(), true),
            }
        }
    }

    fn access(&self, d: &Device) -> Option<RelayAccess> {
        let room = device_id(&self.devices.borrow().own.public);
        self.relay.as_ref().map(|r| RelayAccess { url: r.url.clone(), room, token: d.relay_token.clone(), ttl: self.ttl })
    }

    pub fn pong(&self, id: String, d: &Device, status: String, offers: Vec<linkagent_core::Offer>) -> ToPhone {
        let addrs = addresses().iter().map(|a| a.to_string()).collect();
        ToPhone::Pong { id, name: self.name.clone(), relay: self.access(d), addrs, port: self.port.get(), status, offers }
    }

    fn device(&self, key: &Key) -> Option<Device> {
        self.devices.borrow().find(key).cloned()
    }

    async fn answer(&self, s: &TcpStream, m: ToLaptop, d: &Device, peer: Peer, tx: &mpsc::Sender<Msg>) -> Option<ToPhone> {
        let (otx, mut orx) = oneshot::channel();
        let hold = match &m {
            ToLaptop::Chat { hold, .. } if *hold > 0 => Duration::from_secs((*hold).min(MAX_HOLD).into()),
            _ => HOLD,
        };
        // What to say if nothing happens while the phone waits. It then asks again.
        let quiet = match &m {
            ToLaptop::Ringing { id, .. } => Some(ToPhone::Act { id: String::new(), act: PhoneAct::Wait, ring: id.clone() }),
            ToLaptop::Chat { id, since, wait: true, .. } => {
                Some(ToPhone::Chat { id: id.clone(), news: News { rev: *since, ..Default::default() } })
            }
            _ => None,
        };
        let _ = tx.send(Msg::Remote(d.clone(), m, peer, otx)).await;
        let Some(quiet) = quiet else { return orx.await.ok() };
        let (mut any, mut talks) = ([0u8], false);
        let end = tokio::time::sleep(hold);
        tokio::pin!(end);
        loop {
            tokio::select! {
                biased;
                r = &mut orx => return r.ok(),
                _ = &mut end => return Some(quiet),
                // A phone says nothing while it waits, so this mostly means that it is gone.
                r = s.peek(&mut any), if !talks => match r {
                    Ok(n) if n > 0 => talks = true,
                    _ => {
                        drop(orx);
                        let _ = tx.send(Msg::Left).await;
                        return None;
                    }
                },
            }
        }
    }

    async fn handshake(&self, s: &mut TcpStream) -> Result<(u8, Key, Vec<u8>, Channel), String> {
        let io = |e: io::Error| format!("connection lost: {e}");
        let mode = s.read_u8().await.map_err(io)?;
        let secret = match mode {
            MODE_SESSION => None,
            MODE_PAIR => match self.pairing.borrow().as_ref().filter(|p| p.until > Instant::now()) {
                Some(p) => Some(p.secret),
                None => return Err("pairing attempt while no code is shown".into()),
            },
            _ => return Err("not a LinkAgent connection".into()),
        };
        let private = self.devices.borrow().own.private;
        let r = async {
            let bad = |_| "wrong key or secret".to_string();
            let mut h = Handshake::laptop(mode, &private, secret.as_ref()).map_err(bad)?;
            h.read(&recv(s).await.map_err(io)?).map_err(bad)?;
            send(s, &h.write(&[]).map_err(bad)?).await.map_err(io)?;
            let hello = h.read(&recv(s).await.map_err(io)?).map_err(bad)?;
            let (key, ch) = h.finish().map_err(bad)?;
            Ok((mode, key, hello, ch))
        }
        .await;
        if r.is_err() && mode == MODE_PAIR {
            let mut p = self.pairing.borrow_mut();
            let spent = p.as_mut().is_some_and(|p| {
                p.tries += 1;
                p.tries >= 5
            });
            if spent {
                end(p.take(), false, "Too many failed attempts, so the code was cancelled.");
            }
        }
        r
    }

    fn finish_pairing(&self, key: &Key, hello: &[u8]) -> Result<Device, String> {
        let hello: Hello = serde_json::from_slice(hello).map_err(|_| "Bad pairing message.".to_string())?;
        // Taking it here makes the secret single-use even if two phones race.
        let p = self.pairing.borrow_mut().take().ok_or("This code was already used.")?;
        match self.devices.borrow_mut().add(key, &hello.name) {
            Ok(d) => {
                end(Some(p), true, &format!("Paired with {} [{}]", d.name, d.id));
                Ok(d)
            }
            Err(e) => {
                let why = format!("The laptop could not save the pairing: {e}");
                end(Some(p), false, &why);
                Err(why)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_cannot_fill_the_disk() {
        let root = std::env::temp_dir().join(format!("linkagent-test-{}-fails", std::process::id()));
        for d in ["data", "logs"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        let paths = Paths { root: root.clone() };
        let devices = Rc::new(RefCell::new(Devices::load(&root.join("data")).unwrap()));
        let lan = Lan::new(&paths, &Config::load(&paths).unwrap(), devices, None).unwrap();
        for i in 0..2000u32 {
            lan.shared.failed(IpAddr::from((0x0a00_0000 + i).to_be_bytes()), "test");
        }
        let log = std::fs::read_to_string(paths.actions()).unwrap();
        assert_eq!(log.lines().count(), MAX_LINES as usize);
        assert!(log.lines().last().unwrap().contains("not logged for a while"));
        std::fs::remove_dir_all(root).unwrap();
    }
}
