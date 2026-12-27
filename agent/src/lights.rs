//! The lights of the keyboard and the mouse. Nothing here happens unless the user asks for it: dark and lit, their own
//! choices from the app, and in "lights out" the progress of what runs, over the dark keyboard.
//! A thread of its own does it, because the keyboard may take its time.
use crate::beacon::{self, warm, Limits};
use crate::keyboard::{self, colours, effect, paint, set_colours, set_effect, Port, Rgb, CUSTOM, MODES};
use linkagent_core::chat::{BarStyle, Lights as Seen, Tell};
use linkagent_core::glow::Light;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Which of the effect's bytes says what it is. 0 is dark.
const WHICH: usize = 2;
/// The one that says how bright, from 0 to 4.
const BRIGHT: usize = 3;
/// The keyboard's memory wears out. The bar moves in steps of so many percent, and rests this long after each.
const STEP: u8 = 5;
/// What has only just begun shows as much as this, the first keys on the left. Nothing at all would look as if nothing runs.
const BEGUN: u8 = 10;
const REST: Duration = Duration::from_secs(20);
/// What is over sooner needs no bar.
const SETTLED: Duration = Duration::from_secs(8);
/// How long each signal stays when they are only shown.
const SHOWN: Duration = Duration::from_millis(2200);
/// The mouse's light while something waits.
const GLOW: u8 = 130;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Look {
    light: Vec<u8>,
    colours: Vec<u8>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// The user's effect, while the keyboard is dark. After a crash it comes back.
    light: Option<Vec<u8>>,
    /// The user's colours, while a bar lies over them.
    under: Option<Vec<u8>>,
    mouse: Option<u8>,
    /// How the keyboard was before anybody chose something in the app.
    old: Option<Look>,
}

/// What runs, as the keyboard shows it in the dark.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    percent: Option<u8>,
    colour: Option<Rgb>,
    style: BarStyle,
}

/// Everything the dark keyboard shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scene {
    bar: Option<Bar>,
    /// Something waits: all keys but the number pad in this colour.
    signal: Option<Rgb>,
    /// The number pad, from cold to hot.
    heat: Option<u8>,
    /// The effect's brightness, from 1 to 4.
    bright: u8,
    /// The mouse glows as well.
    mouse: bool,
}

impl Scene {
    fn empty(&self) -> bool {
        self.bar.is_none() && self.signal.is_none() && self.heat.is_none()
    }

    /// Nothing here blinks: each change is a write to the keyboard's memory.
    fn colours(&self) -> Vec<u8> {
        let numbers = self.heat.map(warm);
        match (self.signal, self.bar) {
            (Some(c), _) => keyboard::scene(|_, _| c, numbers),
            (None, Some(b)) => keyboard::scene(keyboard::bar(b.percent, b.colour, b.style), numbers),
            (None, None) => keyboard::scene(|_, _| [0; 3], numbers),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Order {
    Dark { on: bool, mouse: bool },
    Scene(Option<Scene>),
    /// Each for a moment, and then as before.
    Show(Vec<Scene>),
    Own(Light),
    /// Only a look at how everything is.
    See,
}

struct Work {
    file: PathBuf,
    kept: Kept,
    /// The colours that the keyboard holds, once they are known.
    held: Option<Vec<u8>>,
}

/// From 0 to 4 as a share of a hundred, and back.
fn share(level: u8) -> u8 {
    level.min(4) * 25
}
fn level(share: u8) -> u8 {
    ((share.min(100) + 12) / 25).max(1)
}

fn hsv(c: Rgb) -> Rgb {
    let [r, g, b] = c.map(f32::from);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    let h = if d == 0.0 { 0.0 } else if hi == r { ((g - b) / d).rem_euclid(6.0) } else if hi == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    [(h * 42.5).round().min(255.0) as u8, if hi == 0.0 { 0 } else { (d / hi * 255.0) as u8 }, hi as u8]
}

impl Work {
    fn save(&self) {
        let r = serde_json::to_vec(&self.kept).map_err(std::io::Error::from).and_then(|b| crate::paths::replace(&self.file, &b));
        if let Err(e) = r {
            eprintln!("Could not save the keyboard's lights: {e}");
        }
    }

    fn keyboard(&mut self, k: &mut impl Port, dark: bool) -> std::io::Result<()> {
        if !dark && self.kept.light.is_none() {
            return Ok(());
        }
        let mut now = effect(k)?;
        // Dark already, or lit by the user's own hand meanwhile: then it stays as it is. A bar is ours.
        let is_dark = now[WHICH] == 0;
        let ours = is_dark || self.kept.under.is_some() && now[WHICH] == CUSTOM;
        if dark && !is_dark {
            if !ours {
                // Saved first: whatever happens now, the user's lights are not lost.
                self.kept.light = Some(now.clone());
                self.save();
            }
            now[WHICH] = 0;
            set_effect(k, &now)?;
        } else if let (false, Some(l)) = (dark, self.kept.light.clone()) {
            if let Some(under) = self.kept.under.clone() {
                self.colour(k, &under)?;
            }
            if ours && now != l {
                set_effect(k, &l)?;
            }
            (self.kept.light, self.kept.under) = (None, None);
            self.save();
        }
        Ok(())
    }

    fn colour(&mut self, k: &mut impl Port, want: &[u8]) -> std::io::Result<()> {
        let mut now = match self.held.take() {
            Some(l) => l,
            None => colours(k)?,
        };
        set_colours(k, &mut now, want)?;
        self.held = Some(now);
        Ok(())
    }

    /// Lays the picture over the dark keyboard, or takes it away again. Not without the dark.
    fn scene(&mut self, k: &mut impl Port, s: Option<(Vec<u8>, u8)>) -> std::io::Result<()> {
        let Some((want, bright)) = s else { return if self.kept.under.is_some() { self.keyboard(k, true) } else { Ok(()) } };
        let mut now = effect(k)?;
        if self.kept.under.is_none() {
            self.held = None;
            let l = colours(k)?;
            // It may have been dark before anybody asked. Then it is dark again afterwards.
            self.kept.light.get_or_insert_with(|| now.clone());
            self.kept.under = Some(l);
            self.save();
        }
        self.colour(k, &want)?;
        if (now[WHICH], now[BRIGHT]) != (CUSTOM, bright) {
            (now[WHICH], now[BRIGHT]) = (CUSTOM, bright);
            set_effect(k, &now)?;
        }
        Ok(())
    }

    /// Something chosen in the app or the chat, while the lights are on.
    fn own(&mut self, k: &mut impl Port, o: &Light) -> std::io::Result<()> {
        let mut l = effect(k)?;
        self.held = None;
        let now = colours(k)?;
        if self.kept.old.is_none() {
            self.kept.old = Some(Look { light: l.clone(), colours: now.clone() });
            self.save();
        }
        let mut want = None;
        l[BRIGHT] = l[BRIGHT].max(1);
        match o {
            Light::All(c) => {
                l[WHICH] = CUSTOM;
                l[8..11].copy_from_slice(&hsv(*c));
                want = Some(paint(|_, _| *c));
            }
            Light::Keys(places, c) => {
                l[WHICH] = CUSTOM;
                let mut w = now.clone();
                for k in places.iter().map(|p| *p as usize * 3).filter(|k| k + 3 <= keyboard::BYTES) {
                    w[k..k + 3].copy_from_slice(c);
                }
                want = Some(w);
            }
            Light::Theme(t) => {
                l[WHICH] = CUSTOM;
                want = keyboard::theme(t);
            }
            Light::Blend(c) if !c.is_empty() => {
                l[WHICH] = CUSTOM;
                want = Some(keyboard::blend(c));
            }
            Light::Mode(m) => l[WHICH] = MODES.iter().find(|x| x.0 == m).ok_or(std::io::ErrorKind::InvalidInput)?.1,
            Light::Bright(n) => l[BRIGHT] = level(*n),
            Light::Mine => {
                let old = self.kept.old.clone().filter(|o| o.colours.len() == keyboard::BYTES && o.light.len() == keyboard::LONG);
                if let Some(old) = old {
                    (l, want) = (old.light, Some(old.colours));
                }
            }
            _ => return Ok(()),
        }
        if let Some(w) = want {
            self.held = Some(now);
            self.colour(k, &w)?;
        }
        if effect(k)? != l {
            set_effect(k, &l)?;
        }
        Ok(())
    }

    fn mouse(&mut self, sys: &Path, dark: bool) -> std::io::Result<()> {
        if !dark && self.kept.mouse.is_none() {
            return Ok(());
        }
        let f = keyboard::mouse(sys).ok_or(std::io::ErrorKind::NotFound)??;
        if dark {
            let now = keyboard::mouse_light(&f)?;
            // A glow of ours is not the user's light.
            if now != 0 && self.kept.mouse.is_none() {
                self.kept.mouse = Some(now);
                self.save();
            }
            return keyboard::set_mouse_light(&f, 0);
        }
        keyboard::set_mouse_light(&f, self.kept.mouse.unwrap_or(255))?;
        self.kept.mouse = None;
        self.save();
        Ok(())
    }

    /// How everything is right now. In the dark it says what comes back afterwards.
    fn see(&self, sys: &Path) -> Seen {
        let mut s = Seen::default();
        if let Some(Ok(mut k)) = keyboard::keyboard(sys) {
            if let Some(l) = self.kept.light.clone().or_else(|| effect(&mut k).ok()) {
                (s.keyboard, s.mode, s.bright) = (true, l[WHICH], share(l[BRIGHT]));
                let c = self.kept.under.clone().or_else(|| colours(&mut k).ok()).unwrap_or_default();
                // One colour for all keys, or none in particular.
                s.keys = c.iter().map(|b| format!("{b:02x}")).collect();
                s.colour = c.get(..3).filter(|a| c.chunks(3).take(12).all(|b| b == *a)).map(|a| [a[0], a[1], a[2]]);
            }
        }
        match keyboard::mouse(sys) {
            Some(Ok(f)) => {
                s.mouse = self.kept.mouse.or_else(|| keyboard::mouse_light(&f).ok()).map(|n| (n as u16 * 100 / 255) as u8);
                s.dpi = keyboard::mouse_speed(&f).ok();
            }
            Some(Err(_)) => s.asks = true,
            None => {}
        }
        s
    }
}

/// How the last order went.
const WAITS: u8 = 0;
const DONE: u8 = 1;
const MOUSE_LIT: u8 = 2;
const FAILED: u8 = 3;

/// Lives as long as the agent. The devices are open only while something is asked of them.
fn run(sys: PathBuf, file: PathBuf, orders: Receiver<Order>, went: Arc<AtomicU8>, seen: Arc<Mutex<Seen>>) {
    let kept: Kept = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut w = Work { file, kept, held: None };
    // What was left dark last time is lit first.
    let mut keys = w.kept.light.is_some().then_some(false);
    let mut mouse = w.kept.mouse.is_some().then_some(false);
    let mut bar: Option<Option<Scene>> = None;
    let mut now: Option<Scene> = None;
    let mut glows = false;
    let mut own = None;
    let mut tries = 0;
    loop {
        let mut said = DONE;
        let trouble = |what: &str, e: std::io::Error| {
            if tries == 0 {
                eprintln!("{what} lights: {e}");
            }
        };
        if keys.is_some() || bar.is_some() {
            let r = keyboard::keyboard(&sys).unwrap_or(Err(std::io::ErrorKind::NotFound.into())).and_then(|mut k| {
                if let Some(d) = keys {
                    w.keyboard(&mut k, d)?;
                    keys = None;
                }
                if let Some(b) = &bar {
                    w.scene(&mut k, b.as_ref().map(|b| (b.colours(), b.bright)))?;
                    now = b.clone();
                    bar = None;
                }
                Ok(())
            });
            if let Err(e) = r {
                w.held = None;
                trouble("keyboard", e);
            }
        }
        let glow = now.as_ref().is_some_and(|s| s.mouse && s.signal.is_some());
        if mouse.is_none() && glow != glows {
            glows = glow;
            // Only a light that "lights out" has switched off.
            if w.kept.mouse.is_some() {
                if let Some(Err(e)) = keyboard::mouse(&sys).map(|f| f.and_then(|f| keyboard::set_mouse_light(&f, if glow { GLOW } else { 0 }))) {
                    trouble("mouse", e);
                }
            }
        }
        if let Some(d) = mouse {
            match w.mouse(&sys, d) {
                Ok(()) => mouse = None,
                // No such mouse is no trouble.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    said = if d { MOUSE_LIT } else { DONE };
                    trouble("mouse", e);
                }
            }
        }
        if let Some(o) = own.take() {
            let r = match o {
                Light::MouseLight(n) => keyboard::mouse(&sys).unwrap_or(Err(std::io::ErrorKind::NotFound.into())).and_then(|f| keyboard::set_mouse_light(&f, (n.min(100) as u16 * 255 / 100) as u8)),
                Light::Dpi(n) => keyboard::mouse(&sys).unwrap_or(Err(std::io::ErrorKind::NotFound.into())).and_then(|f| keyboard::set_mouse_speed(&f, n)),
                o => keyboard::keyboard(&sys).unwrap_or(Err(std::io::ErrorKind::NotFound.into())).and_then(|mut k| w.own(&mut k, &o)),
            };
            if let Err(e) = r {
                said = FAILED;
                eprintln!("lights: {e}");
            }
            *seen.lock().unwrap() = w.see(&sys);
        }
        went.store(said, Ordering::Relaxed);
        // It may be plugged out. A few tries, and then only when somebody asks again.
        tries += 1;
        let next = if (keys.is_some() || mouse.is_some() || bar.is_some()) && tries < 6 {
            orders.recv_timeout(Duration::from_secs(2))
        } else {
            orders.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match next {
            Ok(Order::Dark { on, mouse: m }) => {
                (keys, mouse, bar, tries) = (Some(on), Some(on && m), None, 0);
                (now, glows) = (None, false);
            }
            Ok(Order::Scene(s)) => (bar, tries) = (Some(s), 0),
            Ok(Order::Show(l)) => {
                let lit = w.kept.light.is_none();
                let r = keyboard::keyboard(&sys).unwrap_or(Err(std::io::ErrorKind::NotFound.into())).and_then(|mut k| {
                    if lit {
                        w.held = None;
                        w.keyboard(&mut k, true)?;
                    }
                    for s in &l {
                        w.scene(&mut k, Some((s.colours(), s.bright)))?;
                        std::thread::sleep(SHOWN);
                    }
                    w.scene(&mut k, None)?;
                    if lit { w.keyboard(&mut k, false) } else { Ok(()) }
                });
                if let Err(e) = r {
                    eprintln!("keyboard lights: {e}");
                    w.held = None;
                }
                if lit {
                    keys = w.kept.light.is_some().then_some(false);
                } else {
                    bar = Some(now.clone());
                }
                tries = 0;
            }
            Ok(Order::Own(o)) => (own, tries) = (Some(o), 0),
            Ok(Order::See) => {
                *seen.lock().unwrap() = w.see(&sys);
                tries = 0;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// What the user chose for "lights out".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wish {
    pub bar: bool,
    /// None is a rainbow.
    pub colour: Option<Rgb>,
    pub style: BarStyle,
    /// The mouse keeps its light.
    pub mouse_lit: bool,
    pub heat: bool,
    pub limits: Limits,
    pub signals: Vec<Tell>,
    pub mouse_tells: bool,
    /// Out of a hundred.
    pub glow: u8,
}

impl Wish {
    pub fn tell(&mut self, what: linkagent_core::chat::Signal, f: impl FnOnce(&mut Tell)) {
        if let Some(t) = self.signals.iter_mut().find(|t| t.what == what) {
            f(t);
        }
    }
}

impl Default for Wish {
    fn default() -> Wish {
        Wish { bar: true, colour: Some([0, 255, 0]), style: BarStyle::Fill, mouse_lit: false, heat: true, limits: beacon::LIMITS, signals: Tell::all(), mouse_tells: false, glow: 75 }
    }
}

#[derive(Default)]
pub struct Lights {
    tx: Option<Sender<Order>>,
    /// Everything is dark, screens too.
    pub out: bool,
    /// And the keyboard and the mouse show nothing at all.
    pub total: bool,
    /// Keyboard and mouse are dark because the user said so.
    pub dark: bool,
    pub wish: Wish,
    file: PathBuf,
    /// Whether the keyboard and the mouse were told to be dark.
    sent: (bool, bool),
    went: Arc<AtomicU8>,
    seen: Arc<Mutex<Seen>>,
    /// The bar as it is, and everything that is shown.
    shown: Option<Bar>,
    scene: Option<Scene>,
    pub gauge: beacon::Gauge,
    pub signals: beacon::Signals,
    /// When the bar last moved, and since when there is something for it.
    moved: Option<Instant>,
    since: Option<Instant>,
    /// The keyboard and the mouse, when somebody looked last.
    there: (bool, bool),
}

impl Lights {
    pub fn start(root: &Path) -> Lights {
        let (tx, rx) = std::sync::mpsc::channel();
        let file = root.join("data/lights.json");
        let (went, seen) = (Arc::new(AtomicU8::new(DONE)), Arc::new(Mutex::new(Seen::default())));
        let (tell, show) = (went.clone(), seen.clone());
        let _ = std::thread::Builder::new().name("lights".into()).spawn(move || run("/sys".into(), file, rx, tell, show));
        let file = root.join("data/glow.json");
        let wish = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Lights { tx: Some(tx), went, seen, file, wish, ..Default::default() }
    }

    fn send(&self, o: Order) {
        if let Some(tx) = &self.tx {
            self.went.store(WAITS, Ordering::Relaxed);
            let _ = tx.send(o);
        }
    }

    /// Passes on what the user asked for.
    pub fn settle(&mut self) {
        let dark = self.out || self.dark;
        let mouse = dark && !(self.out && !self.total && self.wish.mouse_lit);
        if std::mem::replace(&mut self.sent, (dark, mouse)) != (dark, mouse) {
            self.send(Order::Dark { on: dark, mouse: mouse || !dark });
            (self.shown, self.moved, self.since, self.scene) = (None, None, None, None);
            self.gauge = Default::default();
            self.signals.clear();
        }
    }

    /// Tells the dark keyboard what there is to show. Only "lights out" does.
    pub fn tell(&mut self, runs: Option<Option<u8>>) {
        self.progress(runs);
        let s = if self.out && !self.total {
            let signal = self.signals.first(&self.wish.signals, Instant::now()).map(|t| t.colour);
            Scene { bar: self.shown, signal, heat: self.gauge.shows().filter(|_| self.wish.heat), bright: level(self.wish.glow), mouse: self.wish.mouse_tells }
        } else {
            Scene::default()
        };
        let s = (!s.empty()).then_some(s);
        if s != self.scene {
            self.scene = s.clone();
            self.send(Order::Scene(s));
        }
    }

    /// Every signal for a moment.
    pub fn show(&self) {
        let one = Scene { bright: level(self.wish.glow), ..Default::default() };
        let bar = Bar { percent: Some(50), colour: self.wish.colour, style: self.wish.style };
        let mut l = vec![Scene { bar: Some(bar), heat: Some(0), ..one.clone() }, Scene { bar: Some(bar), heat: Some(beacon::STEPS), ..one.clone() }];
        l.extend(self.wish.signals.iter().map(|t| Scene { signal: Some(t.colour), ..one.clone() }));
        self.send(Order::Show(l));
    }

    /// What runs, and how far it is. None if nothing does.
    fn progress(&mut self, runs: Option<Option<u8>>) {
        let now = Instant::now();
        let runs = runs.filter(|_| self.out && self.wish.bar);
        match runs {
            None => self.since = None,
            Some(_) if self.since.is_none() => self.since = Some(now),
            _ => {}
        }
        let want = runs.filter(|_| self.since.is_some_and(|s| now - s >= SETTLED || self.shown.is_some())).map(|p| Bar { percent: p.map(|p| (p.min(100) / STEP * STEP).max(BEGUN)), colour: self.wish.colour, style: self.wish.style });
        // Going dark, and a new wish, need not wait.
        let same = |a: &Bar, b: &Bar| (a.colour, a.style) == (b.colour, b.style);
        let hurry = match (&self.shown, &want) {
            (Some(a), Some(b)) => !same(a, b),
            _ => true,
        };
        if want != self.shown && (hurry || self.moved.is_none_or(|m| now - m >= REST)) {
            self.shown = want;
            self.moved = Some(now);
        }
    }

    /// Keeps a choice for "lights out".
    pub fn choose(&mut self, f: impl FnOnce(&mut Wish)) -> Result<(), String> {
        f(&mut self.wish);
        if self.tx.is_none() {
            return Ok(());
        }
        serde_json::to_vec(&self.wish).map_err(std::io::Error::from).and_then(|b| crate::paths::replace(&self.file, &b)).map_err(|e| format!("That could not be saved: {e}"))
    }

    pub async fn own(&self, l: Light) -> Result<(), String> {
        self.send(Order::Own(l));
        if self.end().await == FAILED { Err("The keyboard or the mouse did not take that. Is it plugged in?".into()) } else { Ok(()) }
    }

    pub async fn look(&self) {
        self.send(Order::See);
        self.end().await;
    }

    /// What the app shows.
    pub fn seen(&self) -> Seen {
        let s = self.seen.lock().unwrap().clone();
        Seen { out: self.out, total: self.out && self.total, dark: self.dark, bar: self.wish.bar, bar_colour: self.wish.colour, bar_style: self.wish.style, mouse_stays: self.wish.mouse_lit, heat: self.wish.heat, limits: self.wish.limits, signals: self.wish.signals.clone(), mouse_tells: self.wish.mouse_tells, glow: self.wish.glow, ..s }
    }

    /// Looks which of the two are plugged in, which costs next to nothing. A new one is asked how it is set.
    pub fn plugged(&mut self) {
        if self.tx.is_none() {
            return;
        }
        let sys = Path::new("/sys");
        let now = (keyboard::keyboard_there(sys), keyboard::mouse_there(sys));
        if std::mem::replace(&mut self.there, now) != now {
            {
                let mut s = self.seen.lock().unwrap();
                if !now.0 {
                    (s.keyboard, s.colour) = (false, None);
                    s.keys.clear();
                }
                if !now.1 {
                    (s.mouse, s.dpi, s.asks) = (None, None, false);
                }
            }
            if now.0 || now.1 {
                self.send(Order::See);
            }
        }
    }

    async fn end(&self) -> u8 {
        for _ in 0..60 {
            if self.went.load(Ordering::Relaxed) != WAITS {
                break;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        self.went.load(Ordering::Relaxed)
    }

    /// Whether the mouse kept its light although it was told not to. Waits a moment for the devices.
    pub async fn mouse_lit(&self) -> bool {
        self.end().await == MOUSE_LIT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard::tests::Fake;

    fn work(name: &str) -> (Fake, Work, Vec<u8>) {
        let d = std::env::temp_dir().join(format!("linkagent-lights-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mine = vec![1, 0, 10, 4, 2, 1, 255, 0, 0, 253, 0];
        (Fake { light: mine.clone(), colours: paint(|k, _| [k as u8, 7, 9]), writes: 0 }, Work { file: d.join("lights.json"), kept: Kept::default(), held: None }, mine)
    }

    #[test]
    fn the_users_lights_always_come_back() {
        let (mut k, mut w, mine) = work("back");
        w.keyboard(&mut k, false).unwrap();
        assert_eq!(k.writes, 0, "nothing was asked, nothing is written");
        w.keyboard(&mut k, true).unwrap();
        w.keyboard(&mut k, true).unwrap();
        assert_eq!((k.writes, k.light[WHICH]), (1, 0));
        // The agent dies here, and starts again.
        let kept = serde_json::from_slice(&std::fs::read(&w.file).unwrap()).unwrap();
        let mut w = Work { file: w.file.clone(), kept, held: None };
        w.keyboard(&mut k, false).unwrap();
        w.keyboard(&mut k, false).unwrap();
        assert_eq!((k.writes, &k.light), (2, &mine));
        // Lit by hand in the dark: that choice stays.
        w.keyboard(&mut k, true).unwrap();
        k.light[WHICH] = 4;
        w.keyboard(&mut k, false).unwrap();
        assert_eq!((k.writes, k.light[WHICH]), (3, 4));
        // What an older version saved does no harm.
        let old: Kept = serde_json::from_str(r#"{"first":{"light":[1]},"own":{"light":[1],"colours":[]},"covered":false,"mouse":null}"#).unwrap();
        assert!(old.light.is_none());
    }

    #[test]
    fn a_bar_in_the_dark_leaves_nothing_behind() {
        let (mut k, mut w, mine) = work("bar");
        let was = k.colours.clone();
        let b = |p| Some((keyboard::scene(keyboard::bar(Some(p), Some([0, 255, 0]), BarStyle::Rise), Some([0, 0, 255])), 3));
        w.keyboard(&mut k, true).unwrap();
        w.scene(&mut k, b(20)).unwrap();
        assert_eq!((k.light[WHICH], &k.colours), (CUSTOM, &b(20).unwrap().0));
        let n = k.writes;
        w.scene(&mut k, b(20)).unwrap();
        assert_eq!(k.writes, n, "the same bar is not written again");
        w.scene(&mut k, b(45)).unwrap();
        // Done: dark again, and the user's effect is still known.
        w.scene(&mut k, None).unwrap();
        assert_eq!((k.light[WHICH], w.kept.light.as_ref()), (0, Some(&mine)));
        w.scene(&mut k, b(5)).unwrap();
        // The agent dies in the middle of a bar.
        let kept = serde_json::from_slice(&std::fs::read(&w.file).unwrap()).unwrap();
        let mut w = Work { file: w.file.clone(), kept, held: None };
        w.keyboard(&mut k, false).unwrap();
        assert_eq!((&k.light, &k.colours), (&mine, &was));
        assert!(w.kept.light.is_none() && w.kept.under.is_none());
    }

    #[test]
    fn a_choice_and_the_old_lights() {
        let (mut k, mut w, mine) = work("own");
        let was = k.colours.clone();
        w.own(&mut k, &Light::All([255, 0, 0])).unwrap();
        assert_eq!((k.light[WHICH], &k.colours[..3]), (CUSTOM, &[255, 0, 0][..]));
        let n = k.writes;
        w.own(&mut k, &Light::Keys(vec![0, 1, 200], [0, 9, 9])).unwrap();
        assert_eq!((&k.colours[..9], k.writes - n), (&[0, 9, 9, 0, 9, 9, 255, 0, 0][..], 1));
        w.own(&mut k, &Light::Mode("rain".into())).unwrap();
        w.own(&mut k, &Light::Bright(50)).unwrap();
        assert_eq!((k.light[WHICH], k.light[BRIGHT]), (9, 2));
        w.own(&mut k, &Light::Mine).unwrap();
        assert_eq!((&k.light, &k.colours), (&mine, &was));
    }

    /// Run by hand, with the devices connected. A bar shows for a few seconds, and then all is as before.
    #[test]
    #[ignore]
    fn the_real_devices() {
        let sys = Path::new("/sys");
        let mut k = keyboard::keyboard(sys).expect("no keyboard").unwrap();
        let was = (effect(&mut k).unwrap(), colours(&mut k).unwrap());
        let (_, mut w, _) = work("real");
        w.keyboard(&mut k, true).unwrap();
        for p in [20, 60] {
            let bar = Bar { percent: Some(p), colour: Some([0, 255, 0]), style: BarStyle::Fill };
            let s = Scene { bar: Some(bar), heat: Some(p / 20), bright: 3, ..Default::default() }.colours();
            w.scene(&mut k, Some((s.clone(), 3))).unwrap();
            assert_eq!((effect(&mut k).unwrap()[WHICH], colours(&mut k).unwrap() == s), (CUSTOM, true));
            std::thread::sleep(Duration::from_millis(1200));
        }
        w.scene(&mut k, None).unwrap();
        assert_eq!(effect(&mut k).unwrap()[WHICH], 0);
        w.keyboard(&mut k, false).unwrap();
        assert_eq!((effect(&mut k).unwrap(), colours(&mut k).unwrap()), was);
        // The speed it has already, so nothing changes.
        let m = keyboard::mouse(sys).expect("no mouse").unwrap();
        let dpi = keyboard::mouse_speed(&m).unwrap();
        keyboard::set_mouse_speed(&m, dpi).unwrap();
        println!("bar shown and gone, all as before, mouse at {dpi}: {:?}", w.see(sys));
    }

    #[test]
    fn the_bar_moves_rarely_and_only_in_the_dark() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut l = Lights { tx: Some(tx), wish: Wish { heat: false, ..Default::default() }, ..Default::default() };
        let sent = |rx: &Receiver<Order>| rx.try_iter().collect::<Vec<_>>();
        l.tell(Some(Some(40)));
        assert!(sent(&rx).is_empty(), "the lights are on");
        l.out = true;
        l.tell(Some(Some(40)));
        assert!(sent(&rx).is_empty(), "it may be over at once");
        l.since = Instant::now().checked_sub(SETTLED);
        l.tell(Some(Some(43)));
        assert!(matches!(sent(&rx)[..], [Order::Scene(Some(Scene { bar: Some(Bar { percent: Some(40), .. }), .. }))]));
        l.tell(Some(Some(60)));
        assert!(sent(&rx).is_empty(), "too soon");
        l.moved = Instant::now().checked_sub(REST);
        l.tell(Some(Some(60)));
        assert_eq!(sent(&rx).len(), 1);
        l.tell(None);
        assert_eq!(sent(&rx), [Order::Scene(None)]);
        // A new one has only just begun, and is seen all the same.
        l.since = Instant::now().checked_sub(SETTLED);
        l.tell(Some(Some(3)));
        let [Order::Scene(Some(s))] = &sent(&rx)[..] else { panic!() };
        assert_eq!(s.colours()[..3], [0, 255, 0]);
        l.tell(None);
        sent(&rx);
        // No lights at all means none, whatever runs or waits.
        l.gauge.over = true;
        l.wish.heat = true;
        l.total = true;
        l.since = Instant::now().checked_sub(SETTLED);
        l.tell(Some(Some(50)));
        assert!(sent(&rx).is_empty());
        (l.total, l.wish.heat, l.shown, l.gauge) = (false, false, None, Default::default());
        l.wish.bar = false;
        l.since = Instant::now().checked_sub(SETTLED);
        l.tell(Some(None));
        assert!(sent(&rx).is_empty(), "switched off");
        // Somebody writes: nothing before it is wanted, and then all keys but the number pad.
        use linkagent_core::chat::Signal;
        l.signals.add(Signal::Message, Instant::now());
        l.tell(None);
        assert!(sent(&rx).is_empty(), "not asked for");
        l.wish.tell(Signal::Message, |t| t.on = true);
        l.wish.heat = true;
        l.gauge.over = true;
        l.tell(None);
        let [Order::Scene(Some(s))] = &sent(&rx)[..] else { panic!() };
        let c = s.colours();
        assert_eq!((&c[..3], &c[(5 * 21 + 18) * 3..][..3]), (&[0, 0, 255][..], &[255, 0, 0][..]));
    }
}
