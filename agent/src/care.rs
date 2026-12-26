//! What LinkAgent does by itself. Only decides; the daemon does it. Every part has a switch of its own.
use linkagent_core::chat::Job;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// The parts: the word for the switch, and what it does.
pub const PARTS: [(&str, &str); 16] = [
    ("power", "In a power cut: dim the screen, tell how long the battery lasts, and sleep before it is empty"),
    ("data", "On the phone's hotspot: big downloads wait for the Wi-Fi"),
    ("codes", "Copy one-time codes from the phone to this laptop"),
    ("battery", "Tell here when the phone is almost empty or full"),
    ("games", "Keep notifications quiet while a game runs"),
    ("clipboard", "What you copy here is ready to paste on the phone"),
    ("notices", "Show this laptop's notifications in the app"),
    ("brief", "A short overview in the morning"),
    ("nudges", "Remind you of somebody who waits for an answer"),
    ("summaries", "Tell long conversations in a sentence, with the small AI on this laptop"),
    ("updates", "Keep the app on the phone up to date"),
    ("progress", "Downloads and renders fill F1 to F12 on the keyboard, green when done and red if they fail"),
    ("signals", "The keyboard lights up for calls, messages from programs, and heat"),
    ("gamekeys", "Light up the keys for playing while a game runs"),
    ("wallkeys", "The keyboard takes the colour of a new wallpaper"),
    ("lockdark", "Keyboard and mouse lights are off while the laptop is locked"),
];

/// A download that is smaller is over before it matters.
const BIG: u64 = 150_000_000;
const PHONE_LOW: u8 = 15;
/// The Wi-Fi box or the other drives go out within this many seconds of the mains.
const TOGETHER: i64 = 120;
const WARN: u8 = 12;
const SLEEP: u8 = 7;

#[derive(Debug, Clone, PartialEq)]
pub enum Deed {
    /// In the conversation, so that the phone knows it, too.
    Say(String, Vec<(&'static str, &'static str)>),
    /// Somebody waits for this, so it is a notification on the phone as well.
    Ping(String),
    /// Only a notification on this desktop.
    Show(String, String),
    Dim,
    /// Back to how bright it was.
    Bright,
    Sleep,
    Pause(String),
    Resume(String),
    /// No notifications on this desktop, or again.
    Quiet(bool),
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    off: BTreeMap<String, bool>,
}

#[derive(Default)]
pub struct Care {
    path: PathBuf,
    kept: Kept,
    /// Since when it runs on its battery.
    unplugged: Option<i64>,
    cut: bool,
    warned: bool,
    /// The user wants it to stay on, or it has been put to sleep in this power cut.
    awake: bool,
    phones: HashMap<String, (bool, bool)>,
    held: Vec<(String, String)>,
    game: bool,
    /// Do not disturb, until then.
    quiet: Option<i64>,
    silent: bool,
}

/// How the laptop stands.
#[derive(Debug, Clone, Copy, Default)]
pub struct Power {
    pub plugged: bool,
    pub percent: u8,
    /// Seconds until the battery is empty.
    pub left: Option<u64>,
    pub net: bool,
    /// The drive LinkAgent lives on is gone.
    pub drive_gone: bool,
}

impl Care {
    pub fn load(path: PathBuf) -> Care {
        let kept = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Care { path, kept, ..Default::default() }
    }

    pub fn on(&self, part: &str) -> bool {
        !self.kept.off.get(part).copied().unwrap_or(false)
    }

    pub fn switch(&mut self, part: &str, on: bool) -> Result<String, String> {
        let Some((_, what)) = PARTS.iter().find(|p| p.0 == part) else {
            return Err(format!("I know no \"{part}\". Ask \"what do you do by yourself\" for the list."));
        };
        self.kept.off.insert(part.into(), !on);
        let r = serde_json::to_vec_pretty(&self.kept).map_err(Into::into).and_then(|b| crate::paths::replace(&self.path, &b));
        r.map_err(|e| format!("Could not save that: {e}"))?;
        Ok(format!("{} {}.", what, if on { "is on" } else { "is off" }))
    }

    pub fn parts(&self) -> Vec<linkagent_core::chat::Auto> {
        PARTS.iter().map(|(n, what)| linkagent_core::chat::Auto { name: n.to_string(), text: what.to_string(), on: self.on(n) }).collect()
    }

    pub fn list(&self) -> String {
        let l = PARTS.iter().map(|(n, what)| format!("{} {what} ({n})", if self.on(n) { "✓" } else { "✗" }));
        format!("{}\nSwitch one with, for example, \"auto codes off\".", l.collect::<Vec<_>>().join("\n"))
    }

    pub fn power(&mut self, p: Power, now: i64) -> Vec<Deed> {
        let mut l = Vec::new();
        if p.plugged {
            if let (true, Some(t)) = (self.cut, self.unplugged) {
                l.push(Deed::Bright);
                l.push(Deed::Say(format!("The power is back. It was gone for {}.", long(now - t)), Vec::new()));
            }
            (self.unplugged, self.cut, self.warned, self.awake) = (None, false, false, false);
            return l;
        }
        let since = *self.unplugged.get_or_insert(now);
        if !self.on("power") {
            return l;
        }
        let left = p.left.filter(|s| (300..200_000).contains(s)).map(|s| format!(" It lasts about {} more.", long(s as i64))).unwrap_or_default();
        // Somebody who carries it away unplugs it, too. In a power cut other things go out with it.
        if !self.cut && (!p.net || p.drive_gone) && now - since <= TOGETHER {
            self.cut = true;
            l.push(Deed::Dim);
            let b = vec![("Make it bright again", "brightness 80"), ("Hotspot on", "hotspot on")];
            l.push(Deed::Say(format!("The power seems to be out. The battery is at {}%.{left} I dimmed the screen to save it.", p.percent), b));
        }
        if self.cut && !self.awake {
            if p.percent <= SLEEP {
                self.awake = true;
                l.push(Deed::Say(format!("The battery is at {}%, so the laptop goes to sleep now. Nothing that is open gets lost.", p.percent), Vec::new()));
                l.push(Deed::Sleep);
            } else if p.percent <= WARN && !self.warned {
                self.warned = true;
                l.push(Deed::Say(format!("The battery is at {}% and the power is still out. At {SLEEP}% I put the laptop to sleep.", p.percent), vec![("Keep it on", "keep it on")]));
            }
        }
        l
    }

    /// The user wants the laptop to stay on until the end.
    pub fn stay(&mut self) -> bool {
        self.cut && !std::mem::replace(&mut self.awake, true)
    }

    pub fn phone(&mut self, id: &str, name: &str, battery: Option<u8>, charging: bool) -> Option<Deed> {
        let n = battery?;
        let (low, full) = self.phones.entry(id.into()).or_insert((n <= PHONE_LOW, charging && n >= 100));
        if charging || n > PHONE_LOW + 5 {
            *low = false;
        }
        if !charging || n < 95 {
            *full = false;
        }
        let r = if n <= PHONE_LOW && !charging && !std::mem::replace(low, true) {
            Some((format!("{name} is at {n}%"), "It is not charging.".to_string()))
        } else if charging && n >= 100 && !std::mem::replace(full, true) {
            Some((format!("{name} is fully charged"), "You can unplug it.".to_string()))
        } else {
            None
        };
        r.filter(|_| self.on("battery")).map(|(a, b)| Deed::Show(a, b))
    }

    /// `metered`: the internet comes from the phone. `home`: it comes from somewhere else.
    pub fn downloads(&mut self, metered: bool, home: bool, jobs: &[Job]) -> Vec<Deed> {
        let mut l = Vec::new();
        self.held.retain(|h| jobs.iter().any(|j| j.id == h.0 && j.active()));
        if metered && self.on("data") {
            let big = |j: &&Job| j.can_pause && j.phase == linkagent_core::chat::Phase::Running && (j.total == 0 || j.total.saturating_sub(j.done) >= BIG);
            let new: Vec<&Job> = jobs.iter().filter(big).filter(|j| !self.held.iter().any(|h| h.0 == j.id)).collect();
            if !new.is_empty() {
                let names: Vec<&str> = new.iter().map(|j| j.name.as_str()).collect();
                let text = format!("Paused {} to save your mobile data. It goes on when the Wi-Fi is back.", names.join(", "));
                l.extend(new.iter().map(|j| Deed::Pause(j.id.clone())));
                l.push(Deed::Say(text, vec![("Go on now", "resume downloads")]));
                self.held.extend(new.iter().map(|j| (j.id.clone(), j.name.clone())));
            }
        } else if home && !self.held.is_empty() {
            let held = std::mem::take(&mut self.held);
            let names: Vec<&str> = held.iter().map(|h| h.1.as_str()).collect();
            l.push(Deed::Say(format!("The Wi-Fi is back, so {} goes on.", names.join(", ")), Vec::new()));
            l.extend(held.iter().map(|h| Deed::Resume(h.0.clone())));
        }
        l
    }

    /// Whether a game runs. Gives back a change of how quiet the desktop is.
    pub fn game(&mut self, runs: bool, now: i64) -> Option<Deed> {
        self.game = runs && self.on("games");
        self.settle(now)
    }

    /// Do not disturb for so many seconds. None ends it.
    pub fn hush(&mut self, secs: Option<i64>, now: i64) -> Option<Deed> {
        self.quiet = secs.map(|s| now + s);
        self.settle(now)
    }

    /// When do not disturb ends by itself.
    pub fn due(&self) -> Option<i64> {
        self.quiet
    }

    pub fn hushed(&self) -> bool {
        self.quiet.is_some()
    }

    pub fn settle(&mut self, now: i64) -> Option<Deed> {
        if self.quiet.is_some_and(|t| t <= now) {
            self.quiet = None;
        }
        let want = self.game || self.quiet.is_some();
        (std::mem::replace(&mut self.silent, want) != want).then_some(Deed::Quiet(want))
    }
}

/// "2 hours 10 minutes"
pub fn long(secs: i64) -> String {
    let one = |n: i64, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    match secs.max(0) {
        s if s < 90 => one(s.max(1), "second"),
        s if s < 3600 => one((s + 30) / 60, "minute"),
        s => match (s / 3600, s % 3600 / 60) {
            (h, 0) => one(h, "hour"),
            (h, m) => format!("{} {}", one(h, "hour"), one(m, "minute")),
        },
    }
}

/// Seconds until the laptop's own battery is empty, as fast as it is used right now.
pub fn left(sys: &Path) -> Option<u64> {
    std::fs::read_dir(sys).ok()?.flatten().find_map(|d| {
        let n = |f: &str| std::fs::read_to_string(d.path().join(f)).ok()?.trim().parse::<u64>().ok();
        let text = |f: &str| std::fs::read_to_string(d.path().join(f)).unwrap_or_default();
        if text("type").trim() != "Battery" || text("scope").trim() == "Device" || text("status").trim() != "Discharging" {
            return None;
        }
        let (have, use_) = n("energy_now").zip(n("power_now")).or_else(|| n("charge_now").zip(n("current_now")))?;
        (use_ > 0).then(|| have * 3600 / use_)
    })
}

/// Whether Steam or Lutris runs a game right now.
pub fn playing(proc: &Path) -> bool {
    let game = |p: PathBuf| {
        let Ok(c) = std::fs::read(p.join("cmdline")) else { return false };
        let c = String::from_utf8_lossy(&c);
        (c.contains("SteamLaunch\0") && c.contains("AppId=")) || c.contains("lutris-wrapper")
    };
    std::fs::read_dir(proc).into_iter().flatten().flatten().filter(|d| d.file_name().as_encoded_bytes()[0].is_ascii_digit()).any(|d| game(d.path()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use linkagent_core::chat::Phase;

    fn care() -> Care {
        Care::load("/nonexistent/care.json".into())
    }

    fn says(l: &[Deed]) -> Vec<&str> {
        l.iter().filter_map(|d| if let Deed::Say(t, _) = d { Some(t.as_str()) } else { None }).collect()
    }

    #[test]
    fn a_power_cut_is_more_than_an_unplugged_laptop() {
        let on = Power { plugged: true, percent: 80, left: None, net: true, drive_gone: false };
        let off = Power { plugged: false, left: Some(7800), ..on };
        let mut c = care();
        assert!(c.power(on, 0).is_empty() && c.power(off, 10).is_empty());
        // Carried to another room, where the Wi-Fi is lost much later.
        assert!(c.power(Power { net: false, ..off }, 1000).is_empty());
        let mut c = care();
        c.power(on, 0);
        assert!(c.power(off, 10).is_empty());
        let l = c.power(Power { net: false, ..off }, 17);
        assert_eq!(l[0], Deed::Dim);
        assert_eq!(says(&l), ["The power seems to be out. The battery is at 80%. It lasts about 2 hours 10 minutes more. I dimmed the screen to save it."]);
        assert!(c.power(Power { net: false, ..off }, 60).is_empty(), "only once");
        assert!(says(&c.power(Power { percent: 11, ..off }, 5000))[0].contains("At 7%"));
        let l = c.power(Power { percent: 7, ..off }, 6000);
        assert_eq!(l.last(), Some(&Deed::Sleep));
        assert!(c.power(Power { percent: 6, ..off }, 6010).is_empty(), "woken again by its owner, it stays on");
        let l = c.power(on, 6020);
        assert_eq!((l[0].clone(), says(&l)), (Deed::Bright, vec!["The power is back. It was gone for 1 hour 40 minutes."]));
    }

    #[test]
    fn stays_on_if_told_to() {
        let mut c = care();
        let p = Power { plugged: false, percent: 50, left: None, net: true, drive_gone: true };
        assert_eq!(c.power(p, 5)[0], Deed::Dim);
        assert!(c.stay() && !c.stay());
        assert!(c.power(Power { percent: 5, ..p }, 900).is_empty());
    }

    #[test]
    fn the_phones_battery() {
        let mut c = care();
        assert!(c.phone("a", "Note", Some(50), false).is_none());
        assert_eq!(c.phone("a", "Note", Some(15), false), Some(Deed::Show("Note is at 15%".into(), "It is not charging.".into())));
        assert!(c.phone("a", "Note", Some(14), false).is_none());
        assert!(c.phone("a", "Note", Some(99), true).is_none());
        assert!(c.phone("a", "Note", Some(100), true).is_some() && c.phone("a", "Note", Some(100), true).is_none());
        assert!(c.phone("b", "Other", Some(9), false).is_none(), "what was so before is no news");
        assert!(c.phone("a", "Note", None, false).is_none());
    }

    #[test]
    fn mobile_data() {
        let job = |id: &str, total: u64| Job { id: id.into(), name: id.into(), phase: Phase::Running, total, can_pause: true, ..Default::default() };
        let mut jobs = vec![job("big", 4_000_000_000), job("small", 9_000_000)];
        let mut c = care();
        assert!(c.downloads(false, true, &jobs).is_empty());
        let l = c.downloads(true, false, &jobs);
        assert_eq!((l[0].clone(), l.len()), (Deed::Pause("big".into()), 2));
        jobs[0].phase = Phase::Paused;
        assert!(c.downloads(true, false, &jobs).is_empty());
        // The user goes on anyway: that is respected.
        jobs[0].phase = Phase::Running;
        assert!(c.downloads(true, false, &jobs).is_empty());
        jobs[0].phase = Phase::Paused;
        assert!(c.downloads(false, false, &jobs).is_empty(), "no network at all");
        assert_eq!(c.downloads(false, true, &jobs).last(), Some(&Deed::Resume("big".into())));
        assert!(c.downloads(false, true, &jobs).is_empty());
    }

    #[test]
    fn quiet() {
        let mut c = care();
        assert_eq!(c.game(true, 0), Some(Deed::Quiet(true)));
        assert_eq!(c.hush(Some(100), 0), None);
        assert_eq!(c.game(false, 50), None, "still not to be disturbed");
        assert_eq!((c.due(), c.settle(100)), (Some(100), Some(Deed::Quiet(false))));
        assert!(!c.hushed());
    }

    #[test]
    fn switches() {
        let p = std::env::temp_dir().join(format!("linkagent-test-{}-care.json", std::process::id()));
        let mut c = Care::load(p.clone());
        assert!(c.on("codes") && c.switch("codes", false).is_ok() && !c.on("codes") && c.switch("nonsense", true).is_err());
        assert!(!Care::load(p.clone()).on("codes") && c.list().contains("✗ Copy one-time codes"));
        std::fs::remove_file(p).unwrap();
        assert_eq!((long(1), long(125), long(7200)), ("1 second".into(), "2 minutes".into(), "2 hours".into()));
    }
}
