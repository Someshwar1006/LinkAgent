//! What the keyboard's and the mouse's lights show. The daemon says what is going on, `cover` decides,
//! and a thread of its own writes it, because the keyboard may take its time.
use crate::keyboard::{self, keys, slot, Keyboard, Look, Port, Rgb, CUSTOM, OFF};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const GREEN: Rgb = [0, 255, 0];
const RED: Rgb = [255, 0, 0];
const BLUE: Rgb = [0, 90, 255];
const ORANGE: Rgb = [255, 80, 0];
/// Seconds that a result or a message stays lit if nobody looks.
const UNSEEN: i64 = 600;
/// Shorter jobs are over before the row says anything, and would only wear the keyboard's memory.
const SETTLED: i64 = 15;

/// What lies over the user's own lights.
#[derive(Debug, Clone, PartialEq)]
pub enum Cover {
    None,
    Dark,
    /// These keys in these colours. With `alone` all others are dark.
    Keys { l: Vec<(usize, Rgb)>, alone: bool },
}

/// A change to the user's own lights.
#[derive(Debug, Clone, PartialEq)]
pub enum Own {
    All(Rgb),
    Keys(Vec<usize>, Rgb),
    Mode(u8),
    Rainbow,
    /// Only the colour, whatever the effect.
    Tint(Rgb),
    /// As they were before the first change.
    First,
}

pub enum Order {
    Cover(Cover),
    Own(Own),
    /// The mouse dark, or as before.
    Mouse(bool),
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    first: Option<Look>,
    own: Option<Look>,
    /// Something of ours is on the keyboard. After a crash the user's lights come back.
    covered: bool,
    mouse: Option<[u8; 2]>,
}

/// What the app shows.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Status {
    pub keyboard: bool,
    /// None without this mouse, else whether its lights can be switched.
    pub mouse: Option<bool>,
    pub mode: u8,
    pub colours: Vec<u8>,
}

/// Hue, strength and brightness, each up to 255, as the keyboard has them.
fn hsv(c: Rgb) -> [u8; 3] {
    let [r, g, b] = c.map(f32::from);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    let h = if d == 0.0 { 0.0 } else if hi == r { ((g - b) / d).rem_euclid(6.0) } else if hi == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    [(h * 42.5).round().min(255.0) as u8, if hi == 0.0 { 0 } else { (d / hi * 255.0) as u8 }, hi as u8]
}

fn rgb(h: f32, s: f32, v: f32) -> Rgb {
    let f = |n: f32| {
        let k = (n + h * 6.0) % 6.0;
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
    };
    [f(5.0), f(3.0), f(1.0)]
}

/// The user's lights with the cover on top.
fn covered(own: &Look, c: &Cover) -> Look {
    let mut l = own.clone();
    match c {
        Cover::None => {}
        Cover::Dark => l.light[2] = OFF,
        Cover::Keys { l: list, alone } => {
            if *alone {
                l.colours.fill(0);
            } else if own.mode() != CUSTOM {
                // An effect cannot run beneath, so its colour stays, dimly.
                let c = if own.mode() == OFF { [0; 3] } else { rgb(own.light[8] as f32 / 255.0, own.light[9] as f32 / 255.0, 0.25) };
                l.colours = Look::all(|_| c);
            }
            list.iter().for_each(|(k, c)| l.paint(*k, *c));
            l.light[2] = CUSTOM;
            if own.mode() == OFF || l.light[3] == 0 {
                l.light[3] = 4;
            }
        }
    }
    l
}

struct Work {
    file: PathBuf,
    kept: Kept,
    cover: Cover,
}

impl Work {
    fn save(&self) {
        let r = serde_json::to_vec(&self.kept).map_err(std::io::Error::from).and_then(|b| crate::paths::replace(&self.file, &b));
        if let Err(e) = r {
            eprintln!("Could not save the keyboard's lights: {e}");
        }
    }

    /// The user's lights, read afresh unless ours are on the keyboard.
    fn own<P: Port>(&mut self, k: &mut Keyboard<P>) -> std::io::Result<Look> {
        if let Some(l) = self.kept.own.clone().filter(|l| self.kept.covered && l.sound()) {
            return Ok(l);
        }
        let l = k.read()?;
        self.kept.first.get_or_insert_with(|| l.clone());
        self.kept.own = Some(l.clone());
        Ok(l)
    }

    fn cover<P: Port>(&mut self, k: &mut Keyboard<P>, c: Cover) -> std::io::Result<()> {
        if c == Cover::None && !self.kept.covered {
            self.cover = c;
            return Ok(());
        }
        let own = self.own(k)?;
        // Saved first: whatever happens now, the user's lights are not lost.
        self.kept.covered = true;
        self.save();
        k.show(&covered(&own, &c))?;
        if c == Cover::None {
            self.kept.covered = false;
            self.save();
        }
        self.cover = c;
        Ok(())
    }

    fn change<P: Port>(&mut self, k: &mut Keyboard<P>, o: Own) -> std::io::Result<()> {
        let mut l = self.own(k)?;
        let still = |l: &mut Look| {
            l.light[2] = CUSTOM;
            l.light[3] = l.light[3].max(1);
        };
        match o {
            Own::All(c) => (l.colours = Look::all(|_| c), still(&mut l)).1,
            Own::Rainbow => (l.colours = Look::all(|k| rgb((k % 21) as f32 / 21.0, 1.0, 1.0)), still(&mut l)).1,
            Own::Keys(list, c) => {
                if l.mode() != CUSTOM {
                    l = covered(&l, &Cover::Keys { l: Vec::new(), alone: false });
                }
                list.iter().for_each(|k| l.paint(*k, c));
                still(&mut l);
            }
            Own::Mode(m) => (l.light[2] = m, l.light[3] = l.light[3].max(1)).1,
            Own::Tint(c) if l.mode() == CUSTOM => l.colours = Look::all(|_| c),
            Own::Tint(c) => l.light[8..11].copy_from_slice(&hsv(c)),
            Own::First => l = self.kept.first.clone().unwrap_or(l),
        }
        self.kept.own = Some(l.clone());
        self.save();
        k.show(&covered(&l, &self.cover))
    }

    fn mouse(&mut self, sys: &Path, dark: bool) -> std::io::Result<()> {
        if !dark && self.kept.mouse.is_none() {
            return Ok(());
        }
        let f = keyboard::mouse(sys).ok_or(std::io::ErrorKind::NotFound)??;
        if dark {
            let now = keyboard::mouse_light(&f)?;
            if now != [0, 0] {
                self.kept.mouse = Some(now);
                self.save();
            }
            keyboard::set_mouse_light(&f, [0, 0])
        } else {
            keyboard::set_mouse_light(&f, self.kept.mouse.unwrap_or([255, 255]))?;
            self.kept.mouse = None;
            self.save();
            Ok(())
        }
    }
}

/// Lives as long as the agent. Tells through `tell` when something about the lights is different.
fn run(sys: PathBuf, file: PathBuf, orders: Receiver<Order>, status: Arc<Mutex<Status>>, tell: impl Fn()) {
    let kept: Kept = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut w = Work { file, kept, cover: Cover::None };
    let mut port = None;
    // What was left over from last time is put right first.
    let mut want = w.kept.covered.then_some(Cover::None);
    let mut mouse = w.kept.mouse.map(|_| false);
    let mut own: Vec<Own> = Vec::new();
    let mut tries = 0;
    loop {
        if port.is_none() {
            port = keyboard::keyboard(&sys).and_then(|r| r.ok()).map(Keyboard::new);
        }
        let mut r = Ok(());
        if let Some(k) = &mut port {
            while let Some(o) = own.first().cloned() {
                r = w.change(k, o);
                if r.is_err() {
                    break;
                }
                own.remove(0);
            }
            if let (Ok(()), Some(c)) = (&r, want.clone()) {
                r = w.cover(k, c);
                if r.is_ok() {
                    want = None;
                }
            }
        }
        if let Some(d) = mouse {
            if w.mouse(&sys, d).is_ok() {
                mouse = None;
            }
        }
        if let Err(e) = r {
            eprintln!("keyboard lights: {e}");
            port = None;
        }
        let pending = want.is_some() || mouse.is_some() || !own.is_empty();
        tries = if pending { tries + 1 } else { 0 };
        let seen = {
            let own = w.kept.own.as_ref();
            Status { keyboard: port.is_some(), mouse: keyboard::mouse(&sys).map(|r| r.is_ok()), mode: own.map_or(OFF, Look::mode), colours: own.map(|l| l.colours.clone()).unwrap_or_default() }
        };
        let news = std::mem::replace(&mut *status.lock().unwrap(), seen.clone()) != seen;
        if news {
            tell();
        }
        // It may have been unplugged. A few tries, then rarely.
        let wait = Duration::from_secs(if pending && tries < 5 { 2 } else { 60 });
        let mut next = orders.recv_timeout(wait);
        loop {
            match next {
                Ok(Order::Cover(c)) => want = Some(c),
                Ok(Order::Own(o)) => own.push(o),
                Ok(Order::Mouse(d)) => mouse = Some(d),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
            // Of several wishes at once only the last one is written.
            next = orders.recv_timeout(Duration::from_millis(60));
        }
    }
}

pub struct Bar {
    pub id: String,
    pub since: i64,
    pub percent: u8,
}

#[derive(Default)]
pub struct Lights {
    tx: Option<Sender<Order>>,
    pub status: Arc<Mutex<Status>>,
    /// Everything is dark, screens too.
    pub out: bool,
    /// Keyboard and mouse are dark because the user said so.
    pub dark: bool,
    pub locked: bool,
    pub night: Option<(u16, u16)>,
    pub find: Option<(Vec<usize>, i64)>,
    pub call: bool,
    pub hot: bool,
    /// Looks in a row that found it too hot, or cool again.
    looks: u8,
    pub bar: Option<Bar>,
    pub done: Option<(bool, i64)>,
    pub ping: Option<(Rgb, i64)>,
    pub game: bool,
    shown: Option<Cover>,
    mouse: bool,
}

fn within(at: u16, (from, to): (u16, u16)) -> bool {
    if from < to { (from..to).contains(&at) } else { at >= from || at < to }
}

fn row() -> impl Iterator<Item = usize> {
    1..=12
}

fn some(l: &str) -> impl Iterator<Item = usize> + '_ {
    l.split(' ').filter_map(slot)
}

pub fn slots(keys: &[String]) -> Vec<usize> {
    keys.iter().filter_map(|k| slot(k)).collect()
}

impl Lights {
    pub fn start(root: &Path, tell: impl Fn() + Send + 'static) -> Lights {
        let (tx, rx) = std::sync::mpsc::channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let (s, file) = (status.clone(), root.join("data/lights.json"));
        let _ = std::thread::Builder::new().name("lights".into()).spawn(move || run("/sys".into(), file, rx, s, tell));
        let night = std::fs::read(root.join("data/night.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).flatten();
        Lights { tx: Some(tx), status, night, ..Default::default() }
    }

    pub fn sender(&self) -> Option<Sender<Order>> {
        self.tx.clone()
    }

    pub fn send(&self, o: Order) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(o);
        }
    }

    pub fn set_night(&mut self, root: &Path, n: Option<(u16, u16)>) -> Result<(), String> {
        self.night = n;
        let b = serde_json::to_vec(&n).unwrap_or_default();
        crate::paths::replace(&root.join("data/night.json"), &b).map_err(|e| format!("Could not save that: {e}"))
    }

    /// One look at the processor, every two minutes. A build heats it for a moment, which is no reason to say anything.
    pub fn heat(&mut self, now: Option<i64>) {
        let other = now.is_some_and(|t| if self.hot { t < 85_000 } else { t >= 95_000 });
        self.looks = if other { self.looks + 1 } else { 0 };
        if self.looks >= 4 {
            (self.hot, self.looks) = (!self.hot, 0);
        }
    }

    /// The user is here and has looked.
    pub fn seen(&mut self) {
        (self.done, self.ping) = (None, None);
    }

    pub fn cover(&self, now: i64, minute: u16, on: &dyn Fn(&str) -> bool) -> Cover {
        if self.out || self.dark {
            return Cover::Dark;
        }
        if let Some((l, _)) = self.find.as_ref().filter(|f| now < f.1) {
            return Cover::Keys { l: l.iter().map(|k| (*k, [255; 3])).collect(), alone: true };
        }
        if self.locked && on("lockdark") || self.night.is_some_and(|n| within(minute, n)) {
            return Cover::Dark;
        }
        if self.call && on("signals") {
            return Cover::Keys { l: keys().map(|k| (k, GREEN)).collect(), alone: false };
        }
        let mut l: Vec<(usize, Rgb)> = Vec::new();
        let game = self.game && on("gamekeys");
        if game {
            l.extend(some("w a s d").map(|k| (k, RED)));
            l.extend(some("q e r f lshift lctrl space tab esc 1 2 3 4 5").map(|k| (k, ORANGE)));
        }
        if self.hot && on("signals") {
            l.extend(row().map(|k| (k, RED)));
        } else if on("progress") {
            if let Some(b) = self.bar.as_ref().filter(|b| now - b.since >= SETTLED) {
                let lit = (b.percent as usize * 12 / 100).max(1);
                l.extend(row().map(|k| (k, if k <= lit { BLUE } else { [6, 6, 10] })));
            } else if let Some((ok, _)) = self.done.filter(|d| now - d.1 < UNSEEN) {
                l.extend(row().map(|k| (k, if ok { GREEN } else { RED })));
            }
        }
        if let Some((c, _)) = self.ping.filter(|p| on("signals") && now - p.1 < UNSEEN) {
            l.push((0, c));
        }
        if l.is_empty() { Cover::None } else { Cover::Keys { l, alone: game } }
    }

    /// Sends what has changed, and says when to look again.
    pub fn settle(&mut self, now: i64, minute: u16, on: &dyn Fn(&str) -> bool) -> Option<i64> {
        let c = self.cover(now, minute, on);
        if self.shown.as_ref().unwrap_or(&Cover::None) != &c {
            self.send(Order::Cover(c.clone()));
        }
        let dark = c == Cover::Dark;
        self.shown = Some(c);
        if dark != self.mouse {
            self.mouse = dark;
            self.send(Order::Mouse(dark));
        }
        let ends = [self.find.as_ref().map(|f| f.1), self.bar.as_ref().map(|b| b.since + SETTLED), self.done.map(|d| d.1 + UNSEEN), self.ping.map(|p| p.1 + UNSEEN)];
        ends.into_iter().flatten().filter(|t| *t > now).min()
    }

    /// The first job that is far enough to tell. `l` has ids and percentages.
    pub fn progress(&mut self, l: &[(String, u8)], now: i64) {
        self.bar = match (self.bar.take(), l.first()) {
            (Some(b), Some(_)) if l.iter().any(|j| j.0 == b.id) => {
                let percent = l.iter().find(|j| j.0 == b.id).map_or(0, |j| j.1);
                Some(Bar { percent, ..b })
            }
            (_, Some((id, percent))) => Some(Bar { id: id.clone(), percent: *percent, since: now }),
            _ => None,
        };
    }

    /// A job is over. Only one that was long enough to show says so.
    pub fn over(&mut self, id: &str, ok: bool, now: i64) {
        if self.bar.as_ref().is_some_and(|b| b.id == id && now - b.since >= SETTLED) {
            self.done = Some((ok, now));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard::tests::Fake;

    fn work(name: &str) -> Work {
        let d = std::env::temp_dir().join(format!("linkagent-lights-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Work { file: d.join("lights.json"), kept: Kept::default(), cover: Cover::None }
    }

    #[test]
    fn the_users_lights_always_come_back() {
        let mut w = work("back");
        let mut k = Keyboard::new(Fake::new());
        let mine = k.read().unwrap();
        w.cover(&mut k, Cover::Dark).unwrap();
        assert_eq!((k.writes, k.read().unwrap().mode()), (1, OFF), "darkness costs one packet");
        w.cover(&mut k, Cover::Keys { l: vec![(0, RED)], alone: false }).unwrap();
        assert_eq!(k.read().unwrap().colours[..3], RED);
        // The agent dies here, and starts again.
        let kept = serde_json::from_slice(&std::fs::read(&w.file).unwrap()).unwrap();
        let mut w = Work { file: w.file.clone(), kept, cover: Cover::None };
        assert!(w.kept.covered);
        w.cover(&mut k, Cover::None).unwrap();
        assert_eq!(k.read().unwrap(), mine);
        let n = k.writes;
        w.cover(&mut k, Cover::None).unwrap();
        assert_eq!(k.writes, n);
    }

    #[test]
    fn a_new_colour_waits_beneath_and_the_first_lights_are_kept() {
        let mut w = work("own");
        let mut k = Keyboard::new(Fake::new());
        let mine = k.read().unwrap();
        w.cover(&mut k, Cover::Dark).unwrap();
        w.change(&mut k, Own::All(GREEN)).unwrap();
        assert_eq!(k.read().unwrap().mode(), OFF, "still dark");
        w.cover(&mut k, Cover::None).unwrap();
        let l = k.read().unwrap();
        assert_eq!((l.mode(), &l.colours[..3]), (CUSTOM, &GREEN[..]));
        w.change(&mut k, Own::First).unwrap();
        assert_eq!(k.read().unwrap(), mine);
        w.change(&mut k, Own::Tint(BLUE)).unwrap();
        assert_eq!(k.read().unwrap().mode(), mine.mode(), "the effect goes on in another colour");
    }

    #[test]
    fn what_matters_most_shows() {
        let all = |_: &str| true;
        let mut l = Lights::default();
        assert_eq!(l.cover(0, 0, &all), Cover::None);
        l.progress(&[("a".into(), 50)], 0);
        assert_eq!(l.cover(5, 0, &all), Cover::None, "too short to tell");
        let lit = |c: Cover| match c { Cover::Keys { l, .. } => l.iter().filter(|x| x.1 == BLUE).count(), _ => 0 };
        assert_eq!(lit(l.cover(20, 0, &all)), 6);
        assert_eq!(l.cover(20, 0, &|p| p != "progress"), Cover::None);
        l.over("a", true, 100);
        l.progress(&[], 100);
        assert_eq!(l.cover(101, 0, &all), Cover::Keys { l: row().map(|k| (k, GREEN)).collect(), alone: false });
        assert_eq!(l.cover(100 + UNSEEN, 0, &all), Cover::None);
        l.ping = Some((ORANGE, 100));
        l.seen();
        assert_eq!(l.cover(101, 0, &all), Cover::None);
        l.night = Some((23 * 60, 7 * 60));
        assert_eq!([22 * 60, 23 * 60, 3 * 60, 7 * 60].map(|m| l.cover(0, m, &all) == Cover::Dark), [false, true, true, false]);
        l.call = true;
        l.out = true;
        assert_eq!(l.cover(0, 0, &all), Cover::Dark, "dark means dark, even for a call");
    }

    #[test]
    fn heat_has_to_last() {
        let mut l = Lights::default();
        for t in [98_000, 97_000, 96_000, 70_000, 98_000, 98_000, 98_000] {
            l.heat(Some(t));
            assert!(!l.hot);
        }
        l.heat(Some(99_000));
        assert!(l.hot);
        for _ in 0..3 { l.heat(Some(60_000)); }
        assert!(l.hot, "nor does it flicker on the way down");
        l.heat(Some(60_000));
        assert!(!l.hot);
    }

    #[test]
    fn colours_there_and_back() {
        for c in [RED, GREEN, [0, 255, 255], [255; 3], [0; 3]] {
            let [h, s, v] = hsv(c);
            let r = rgb(h as f32 / 255.0, s as f32 / 255.0, v as f32 / 255.0);
            assert!(r.iter().zip(c).all(|(a, b)| a.abs_diff(b) < 8), "{c:?} {r:?}");
        }
    }
}
