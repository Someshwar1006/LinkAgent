//! The phone's hotspot steps in when the laptop loses its network: a power cut takes the router with it, and the phone
//! that lies next to the laptop still has mobile internet. Once the usual Wi-Fi is back, it ends by itself.
//! What to do next is decided in `step`, without touching anything, so that it can be tried out in tests.
use crate::lan::Msg;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::sleep;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{message::Type, Connection, MatchRule, MessageStream};

/// A router that restarts is back within this time, and then nobody needs the phone.
const PATIENCE: i64 = 20;
/// How long the phone may take to switch it on, and the laptop to get in.
const START: i64 = 45;
const JOIN: i64 = 100;
/// How often the laptop looks whether the usual Wi-Fi is back.
pub const LOOK: i64 = 40;
/// The usual Wi-Fi has to bring the internet within this time, or the laptop goes back to the phone.
const RETURN: i64 = 45;
/// The next try after the usual Wi-Fi was there without internet.
const AGAIN: i64 = 600;
/// Below this the phone keeps its battery for itself, unless somebody asks for it.
const LOW: u8 = 15;

/// The laptop's network right now.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Net {
    pub up: bool,
    /// The profile in use, as the desktop names it, and its unchanging id.
    pub name: String,
    pub id: String,
    pub wifi: bool,
}

/// What the phone last said about itself.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Phone {
    /// It hears the laptop at once.
    pub here: bool,
    /// Whether its hotspot is on. None as long as LinkAgent may not switch it.
    pub spot: Option<bool>,
    /// It is on Wi-Fi, and that has no internet.
    pub dead: bool,
    pub battery: Option<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    /// Tell the phone to switch its hotspot on or off.
    Phone(bool),
    /// Connect with the profile that has this id.
    Join(String),
    /// Look which Wi-Fis are there.
    Scan,
    /// Find out whether the internet answers.
    Probe,
    /// Tell the user. The buttons are sentences.
    Say(String, Vec<(&'static str, &'static str)>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    Rest,
    /// The phone was asked to switch it on.
    Asked,
    /// It is on, and the laptop is getting in.
    Joining,
    On,
    /// Trying the usual Wi-Fi again.
    Returning,
    /// It did not work out. Nothing more until the network is back.
    GaveUp,
}

/// Kept in data/hotspot.json.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// Steps in by itself.
    auto: bool,
    /// The profile of the phone's hotspot, once the laptop has been in it.
    spot: String,
    /// The network the laptop was in before.
    home: String,
    home_name: String,
}

impl Default for Kept {
    fn default() -> Self {
        Kept { auto: true, spot: String::new(), home: String::new(), home_name: String::new() }
    }
}

pub struct Spot {
    path: PathBuf,
    kept: Kept,
    pub net: Net,
    stage: Stage,
    since: i64,
    /// Since when there is no network.
    lost: Option<i64>,
    /// The laptop was in a network since it was last switched on or woken up. One that wakes up somewhere else has not
    /// lost anything.
    had: bool,
    /// A person asked for it, so only a person ends it.
    asked: bool,
    /// The usual Wi-Fi was seen in this many looks in a row.
    seen: u8,
    /// Not before this time.
    next: i64,
    /// The mains were gone when the network went.
    cut: bool,
    said: bool,
}

impl Spot {
    pub fn load(path: PathBuf) -> Spot {
        let kept = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let net = Net { up: true, ..Default::default() };
        Spot { path, kept, net, stage: Stage::Rest, since: 0, lost: None, had: false, asked: false, seen: 0, next: 0, cut: false, said: false }
    }

    fn save(&self) {
        let r = serde_json::to_vec_pretty(&self.kept).map_err(Into::into).and_then(|b| crate::paths::replace(&self.path, &b));
        if let Err(e) = r {
            eprintln!("hotspot: {e}");
        }
    }

    pub fn auto(&self) -> bool {
        self.kept.auto
    }

    pub fn set_auto(&mut self, on: bool) {
        self.kept.auto = on;
        self.save();
    }

    /// The laptop uses the phone's hotspot, or is about to.
    pub fn busy(&self) -> bool {
        !matches!(self.stage, Stage::Rest | Stage::GaveUp)
    }

    /// The internet comes from the phone right now.
    pub fn metered(&self) -> bool {
        self.net.up && !self.kept.spot.is_empty() && self.net.id == self.kept.spot
    }

    fn go(&mut self, s: Stage, now: i64) {
        (self.stage, self.since, self.next) = (s, now, now);
    }

    /// The laptop is on the network whose router is this phone.
    pub fn guest(&mut self) {
        if self.net.up && self.net.wifi && !self.net.id.is_empty() && self.kept.spot != self.net.id {
            self.kept.spot = self.net.id.clone();
            if self.kept.home == self.net.id {
                (self.kept.home, self.kept.home_name) = Default::default();
            }
            self.save();
        }
    }

    pub fn woke(&mut self) {
        (self.had, self.lost) = (false, None);
        if self.stage == Stage::GaveUp {
            self.stage = Stage::Rest;
        }
    }

    /// `cut`: the laptop runs on its battery although it was plugged in a moment ago.
    pub fn network(&mut self, net: Net, cut: bool, now: i64) {
        if net == self.net {
            return;
        }
        let was = std::mem::replace(&mut self.net, net);
        if self.net.up {
            self.lost = None;
            self.said = false;
            let mine = self.net.id == self.kept.spot;
            if !mine && !self.net.id.is_empty() && self.kept.home != self.net.id && matches!(self.stage, Stage::Rest | Stage::GaveUp) {
                (self.kept.home, self.kept.home_name) = (self.net.id.clone(), self.net.name.clone());
                self.save();
            }
            self.had = true;
            if self.stage == Stage::GaveUp {
                self.go(Stage::Rest, now);
            }
        } else if was.up {
            self.cut = cut;
            self.lost = Some(now);
        }
    }

    /// Somebody asked for it. Without a phone nothing happens.
    pub fn want(&mut self, on: bool, phone: Phone, now: i64) -> (Result<String, String>, Vec<Do>) {
        if !phone.here {
            return (Err("I cannot reach your phone right now, so I cannot switch its hotspot.".into()), Vec::new());
        }
        if phone.spot.is_none() {
            return (Err(ALLOW.into()), Vec::new());
        }
        if on {
            self.asked = true;
            self.go(Stage::Asked, now);
            let more = if self.kept.spot.is_empty() { FIRST } else { "" };
            return (Ok(format!("Turning on your phone's hotspot. The laptop joins it as soon as it is there.{more}")), vec![Do::Phone(true)]);
        }
        let mut l = vec![Do::Phone(false)];
        if self.net.id == self.kept.spot && !self.kept.home.is_empty() {
            l.push(Do::Join(self.kept.home.clone()));
        }
        // Turned off by hand is not a network that was lost.
        (self.asked, self.had, self.lost) = (false, false, None);
        self.go(Stage::Rest, now);
        (Ok("Turning your phone's hotspot off.".into()), l)
    }

    pub fn how(&self, phone: Phone) -> String {
        let is = match (self.stage, phone.spot) {
            (Stage::On | Stage::Returning, _) => "The laptop is using your phone's hotspot.",
            (_, Some(true)) => "Your phone's hotspot is on.",
            (_, Some(false)) => "Your phone's hotspot is off.",
            _ if !phone.here => "I cannot reach your phone right now.",
            _ => ALLOW,
        };
        let auto = if self.kept.auto { "It turns on by itself when the Wi-Fi goes, and off when it is back." } else { "It only turns on when you say so." };
        format!("{is} {auto}")
    }

    /// When `step` wants to be called again, if at all.
    pub fn due(&self) -> Option<i64> {
        match self.stage {
            Stage::Rest => self.lost.filter(|_| self.kept.auto && self.had).map(|t| (t + PATIENCE).max(self.next)),
            Stage::GaveUp => None,
            _ => Some(self.next),
        }
    }

    fn name(&self) -> &str {
        if self.kept.home_name.is_empty() { "The Wi-Fi" } else { &self.kept.home_name }
    }

    fn give_up(&mut self, why: String, now: i64) -> Vec<Do> {
        self.go(Stage::GaveUp, now);
        vec![Do::Say(why, vec![("Try again", "hotspot on")])]
    }

    /// `near`: the usual Wi-Fi is in the air. `answers`: what the last probe found.
    pub fn step(&mut self, phone: Phone, near: bool, answers: Option<bool>, now: i64) -> Vec<Do> {
        let mine = self.net.up && !self.kept.spot.is_empty() && self.net.id == self.kept.spot;
        match self.stage {
            Stage::Rest => {
                // The router may be alive while the line behind it is dead. The phone notices that by itself.
                if self.net.up && phone.here && phone.dead && self.had && !mine {
                    self.lost.get_or_insert(now);
                } else if self.net.up {
                    self.lost = None;
                }
                let Some(t) = self.lost.filter(|_| self.kept.auto && self.had) else { return Vec::new() };
                if now < (t + PATIENCE).max(self.next) {
                    return Vec::new();
                }
                self.next = now + 15;
                if !phone.here {
                    return Vec::new();
                }
                let once = |s: &mut Self, text: String, b| if std::mem::replace(&mut s.said, true) { Vec::new() } else { vec![Do::Say(text, b)] };
                let what = format!("{} is gone", self.name());
                match (phone.spot, phone.battery) {
                    (None, _) => once(self, format!("{what}. {ALLOW}"), Vec::new()),
                    (Some(false), Some(n)) if n < LOW => {
                        once(self, format!("{what}, and your phone is at {n}%, so I leave its hotspot off."), vec![("Turn it on anyway", "hotspot on")])
                    }
                    _ => {
                        self.asked = false;
                        self.go(Stage::Asked, now);
                        vec![Do::Phone(true)]
                    }
                }
            }
            Stage::Asked if phone.spot == Some(true) || mine => {
                self.go(Stage::Joining, now);
                self.step(phone, near, answers, now)
            }
            Stage::Asked if now - self.since > START => self.give_up("Your phone did not switch its hotspot on. LinkAgent on the phone shows the switch in Android's settings.".into(), now),
            Stage::Asked => {
                self.next = now + 3;
                Vec::new()
            }
            Stage::Joining if mine => {
                self.go(Stage::On, now);
                self.next = now + LOOK;
                self.seen = 0;
                let why = match (self.asked, self.cut) {
                    (true, _) => String::new(),
                    (_, true) => "The power went out and took the Wi-Fi with it. ".into(),
                    _ => format!("{} is gone. ", self.name()),
                };
                let off = if self.asked { "" } else { " It turns off when the Wi-Fi is back." };
                vec![Do::Say(format!("{why}The laptop is online through your phone now.{off}"), vec![("Turn off", "hotspot off")])]
            }
            Stage::Joining if now - self.since > JOIN => {
                let why = if self.kept.spot.is_empty() { format!("Your phone's hotspot is on.{FIRST}") } else { "Your phone's hotspot is on, but the laptop did not get in.".into() };
                self.give_up(why, now)
            }
            Stage::Joining | Stage::Returning if now < self.next => Vec::new(),
            Stage::Joining => {
                self.next = now + 10;
                if self.kept.spot.is_empty() { Vec::new() } else { vec![Do::Scan, Do::Join(self.kept.spot.clone())] }
            }
            // The user went to another network, or the phone's hotspot was ended there.
            Stage::On if self.net.up && !mine => {
                let l = if self.asked { Vec::new() } else { vec![Do::Phone(false)] };
                self.go(Stage::Rest, now);
                l
            }
            Stage::On if !self.net.up && now - self.since > JOIN => {
                self.go(Stage::Rest, now);
                self.lost = Some(now);
                Vec::new()
            }
            Stage::On => {
                if now < self.next {
                    return Vec::new();
                }
                self.next = now + LOOK;
                if self.asked || self.kept.home.is_empty() {
                    return Vec::new();
                }
                self.seen = if near { self.seen + 1 } else { 0 };
                // Twice, because a router is in the air before it is ready.
                if self.seen < 2 {
                    return vec![Do::Scan];
                }
                self.seen = 0;
                self.go(Stage::Returning, now);
                self.next = now + 6;
                vec![Do::Join(self.kept.home.clone())]
            }
            Stage::Returning if self.net.up && !mine && answers == Some(true) => {
                self.go(Stage::Rest, now);
                self.lost = None;
                let text = format!("{} is back, so I turned your phone's hotspot off.", self.name());
                vec![Do::Phone(false), Do::Say(text, Vec::new())]
            }
            Stage::Returning if now - self.since > RETURN => {
                self.go(Stage::On, now);
                self.next = now + AGAIN;
                vec![Do::Join(self.kept.spot.clone())]
            }
            Stage::Returning => {
                self.next = now + 6;
                if self.net.up && !mine { vec![Do::Probe] } else { Vec::new() }
            }
            Stage::GaveUp => Vec::new(),
        }
    }

    pub fn home(&self) -> &str {
        &self.kept.home
    }
}

const ALLOW: &str = "LinkAgent may not switch your phone's hotspot yet. Allow it in the app on the phone: More, \"Hotspot when the Wi-Fi goes\".";
const FIRST: &str = " Pick it once in the laptop's network menu and enter its password. After that the laptop joins by itself.";

const NM: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
type Settings = HashMap<String, HashMap<String, OwnedValue>>;

async fn get<T: TryFrom<OwnedValue>>(c: &Connection, path: &str, of: &str, name: &str) -> Option<T> {
    let m = c.call_method(Some(NM), path, Some("org.freedesktop.DBus.Properties"), "Get", &(of, name)).await.ok()?;
    m.body().deserialize::<OwnedValue>().ok()?.try_into().ok()
}

async fn read(c: &Connection) -> Net {
    let up = get::<u32>(c, ROOT, NM, "State").await.is_some_and(|n| n >= 60);
    let mut net = Net { up, ..Default::default() };
    if let (true, Some(p)) = (up, get::<OwnedObjectPath>(c, ROOT, NM, "PrimaryConnection").await.filter(|p| p.as_str() != "/")) {
        let of = "org.freedesktop.NetworkManager.Connection.Active";
        net.name = get(c, p.as_str(), of, "Id").await.unwrap_or_default();
        net.id = get(c, p.as_str(), of, "Uuid").await.unwrap_or_default();
        net.wifi = get::<String>(c, p.as_str(), of, "Type").await.is_some_and(|t| t.contains("wireless"));
    }
    net
}

/// Says `Net` whenever the laptop's network changes. Without NetworkManager it never does.
pub async fn watch(tx: mpsc::Sender<Msg>) {
    loop {
        let _ = follow(&tx).await;
        sleep(Duration::from_secs(120)).await;
        if tx.is_closed() {
            return;
        }
    }
}

async fn follow(tx: &mpsc::Sender<Msg>) -> zbus::Result<()> {
    use futures_util::StreamExt;
    let c = crate::exec::connect(true).await?;
    let rule = MatchRule::builder().msg_type(Type::Signal).sender(NM)?.path(ROOT)?.interface("org.freedesktop.DBus.Properties")?;
    let mut s = MessageStream::for_match_rule(rule.member("PropertiesChanged")?.build(), &c, None).await?;
    let mut was = None;
    loop {
        let is = read(&c).await;
        if was.as_ref() != Some(&is) {
            was = Some(is.clone());
            if tx.send(Msg::Net(is)).await.is_err() {
                return Ok(());
            }
        }
        if s.next().await.is_none() {
            return Ok(());
        }
        // Several changes come together.
        while tokio::time::timeout(Duration::from_millis(500), s.next()).await.is_ok_and(|m| m.is_some()) {}
    }
}

async fn radio(c: &Connection) -> Option<OwnedObjectPath> {
    let m = c.call_method(Some(NM), ROOT, Some(NM), "GetDevices", &()).await.ok()?;
    for d in m.body().deserialize::<Vec<OwnedObjectPath>>().ok()? {
        if get::<u32>(c, d.as_str(), "org.freedesktop.NetworkManager.Device", "DeviceType").await == Some(2) {
            return Some(d);
        }
    }
    None
}

async fn profile(c: &Connection, id: &str) -> Option<OwnedObjectPath> {
    let of = "org.freedesktop.NetworkManager.Settings";
    let path = "/org/freedesktop/NetworkManager/Settings";
    c.call_method(Some(NM), path, Some(of), "GetConnectionByUuid", &(id,)).await.ok()?.body().deserialize().ok()
}

/// Whether the Wi-Fi of the profile with this id is in the air, and strong enough to be of use.
pub async fn near(id: String) -> bool {
    let look = async {
        let c = crate::exec::connect(true).await.ok()?;
        let p = profile(&c, &id).await?;
        let of = "org.freedesktop.NetworkManager.Settings.Connection";
        let mut s: Settings = c.call_method(Some(NM), &p, Some(of), "GetSettings", &()).await.ok()?.body().deserialize().ok()?;
        let ssid: Vec<u8> = s.get_mut("802-11-wireless")?.remove("ssid")?.try_into().ok()?;
        let r = radio(&c).await?;
        let none: HashMap<&str, Value> = HashMap::new();
        // Refused if the last one was only a moment ago, and then its result is still good.
        if c.call_method(Some(NM), &r, Some(WIRELESS), "RequestScan", &(none,)).await.is_ok() {
            sleep(Duration::from_secs(5)).await;
        }
        let l: Vec<OwnedObjectPath> = c.call_method(Some(NM), &r, Some(WIRELESS), "GetAllAccessPoints", &()).await.ok()?.body().deserialize().ok()?;
        let of = "org.freedesktop.NetworkManager.AccessPoint";
        for a in l {
            if get::<Vec<u8>>(&c, a.as_str(), of, "Ssid").await.as_ref() == Some(&ssid) && get::<u8>(&c, a.as_str(), of, "Strength").await > Some(30) {
                return Some(());
            }
        }
        None
    };
    tokio::time::timeout(Duration::from_secs(15), look).await.ok().flatten().is_some()
}

/// Connects with a profile that the laptop knows.
pub async fn join(id: String) {
    let go = async {
        let c = crate::exec::connect(true).await?;
        let Some(p) = profile(&c, &id).await else { return Ok(()) };
        let any = zbus::zvariant::ObjectPath::try_from("/")?;
        c.call_method(Some(NM), ROOT, Some(NM), "ActivateConnection", &(&p, &any, &any)).await.map(|_| ())
    };
    let r: zbus::Result<()> = go.await;
    if let (Err(e), true) = (r, std::env::var_os("LINKAGENT_DEBUG").is_some()) {
        eprintln!("hotspot: {e}");
    }
}

/// Whether the internet answers. Only a connection is opened, nothing is sent.
pub async fn probe() -> bool {
    let to = |ip: [u8; 4]| tokio::time::timeout(Duration::from_secs(4), tokio::net::TcpStream::connect((std::net::Ipv4Addr::from(ip), 443)));
    let (a, b) = tokio::join!(to([1, 1, 1, 1]), to([8, 8, 8, 8]));
    [a, b].into_iter().any(|r| matches!(r, Ok(Ok(_))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(id: &str) -> Net {
        Net { up: !id.is_empty(), name: id.to_uppercase(), id: id.into(), wifi: true }
    }

    fn spot(name: &str, known: bool) -> Spot {
        let mut s = Spot::load(std::env::temp_dir().join(format!("linkagent-test-{}-{name}.json", std::process::id())));
        if known {
            s.kept.spot = "phone".into();
        }
        s.net = Net::default();
        s.network(net("home"), false, 0);
        s
    }

    fn end(s: Spot) {
        let _ = std::fs::remove_file(&s.path);
    }

    fn said(l: &[Do]) -> String {
        l.iter().filter_map(|d| if let Do::Say(t, _) = d { Some(t.as_str()) } else { None }).collect()
    }

    const OFF: Phone = Phone { here: true, spot: Some(false), dead: false, battery: Some(80) };
    const ON: Phone = Phone { here: true, spot: Some(true), dead: false, battery: Some(80) };

    #[test]
    fn a_power_cut_and_back() {
        let mut s = spot("cut", true);
        assert_eq!(s.due(), None, "nothing to do while all is well");
        s.network(net(""), true, 100);
        assert_eq!(s.due(), Some(120));
        assert_eq!(s.step(OFF, false, None, 110), vec![], "a router that restarts");
        assert_eq!(s.step(OFF, false, None, 120), vec![Do::Phone(true)]);
        assert_eq!(s.step(OFF, false, None, 123), vec![]);
        assert_eq!(s.step(ON, false, None, 126), vec![Do::Scan, Do::Join("phone".into())]);
        s.network(net("phone"), false, 131);
        assert!(said(&s.step(ON, false, None, 131)).starts_with("The power went out"));
        assert!(s.busy());
        // Not home yet, then once by chance, then twice.
        assert_eq!(s.step(ON, false, None, 171), vec![Do::Scan]);
        assert_eq!(s.step(ON, true, None, 211), vec![Do::Scan]);
        assert_eq!(s.step(ON, true, None, 251), vec![Do::Join("home".into())]);
        s.network(net("home"), false, 255);
        assert_eq!(s.step(ON, true, None, 257), vec![Do::Probe]);
        let l = s.step(ON, true, Some(true), 263);
        assert_eq!(l[0], Do::Phone(false));
        assert_eq!(said(&l), "HOME is back, so I turned your phone's hotspot off.");
        assert_eq!((s.busy(), s.due()), (false, None));
        end(s);
    }

    #[test]
    fn back_to_the_phone_if_home_has_no_internet() {
        let mut s = spot("dead", true);
        // The router lives, but the phone finds no internet behind it.
        let dead = Phone { dead: true, ..OFF };
        assert_eq!(s.step(dead, true, None, 50), vec![]);
        assert_eq!(s.step(dead, true, None, 71), vec![Do::Phone(true)]);
        s.step(ON, true, None, 75);
        s.network(net("phone"), false, 80);
        assert!(said(&s.step(ON, true, None, 80)).starts_with("HOME is gone"));
        s.step(ON, true, None, 120);
        assert_eq!(s.step(ON, true, None, 160), vec![Do::Join("home".into())]);
        s.network(net("home"), false, 165);
        assert_eq!(s.step(ON, true, Some(false), 170), vec![Do::Probe]);
        assert_eq!(s.step(ON, true, Some(false), 206), vec![Do::Join("phone".into())]);
        s.network(net("phone"), false, 210);
        assert_eq!(s.step(ON, true, None, 250), vec![], "not again right away");
        end(s);
    }

    #[test]
    fn leaves_the_phone_alone() {
        // Too little battery is said once, with a way around it.
        let mut s = spot("low", true);
        s.network(net(""), false, 100);
        let low = Phone { battery: Some(9), ..OFF };
        assert!(said(&s.step(low, false, None, 121)).contains("9%"));
        assert_eq!(s.step(low, false, None, 140), vec![]);
        end(s);
        // Switched off by the user, away from the phone, not allowed yet, or awake in another place.
        let mut s = spot("off", true);
        s.set_auto(false);
        s.network(net(""), false, 100);
        assert_eq!((s.due(), s.step(OFF, false, None, 200)), (None, vec![]));
        s.set_auto(true);
        assert_eq!(s.step(Phone::default(), false, None, 220), vec![]);
        assert!(said(&s.step(Phone { here: true, ..Default::default() }, false, None, 240)).contains("Allow it in the app"));
        s.woke();
        assert_eq!((s.due(), s.step(OFF, false, None, 300)), (None, vec![]));
        end(s);
    }

    #[test]
    fn by_hand() {
        let mut s = spot("hand", false);
        assert!(s.want(true, Phone::default(), 5).0.is_err());
        let (r, l) = s.want(true, OFF, 10);
        assert!(r.unwrap().contains("enter its password"));
        assert_eq!(l, vec![Do::Phone(true)]);
        assert_eq!(s.step(ON, false, None, 14), vec![], "waits for the user, who joins for the first time");
        s.network(net("phone"), false, 40);
        s.guest();
        assert_eq!(said(&s.step(ON, false, None, 44)), "The laptop is online through your phone now.");
        // Home is in the air, but the user wanted it like this.
        for t in [90, 130, 170, 210] {
            assert_eq!(s.step(ON, true, None, t), vec![]);
        }
        assert_eq!(s.want(false, ON, 220).1, vec![Do::Phone(false), Do::Join("home".into())]);
        s.network(net(""), false, 222);
        assert_eq!(s.step(OFF, true, None, 300), vec![], "no hotspot against the user's will");
        end(s);
    }

    #[test]
    fn a_phone_that_does_nothing() {
        let mut s = spot("nothing", true);
        s.network(net(""), false, 100);
        s.step(OFF, false, None, 121);
        assert!(said(&s.step(OFF, false, None, 170)).contains("Android's settings"));
        assert_eq!(s.due(), None);
        s.network(net("home"), false, 400);
        s.network(net(""), false, 500);
        assert_eq!(s.step(OFF, false, None, 521), vec![Do::Phone(true)], "the next time counts anew");
        end(s);
    }
}
