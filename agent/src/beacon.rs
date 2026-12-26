//! What the dark keyboard tells somebody across the room, or in bed without glasses: how hot the laptop is, and whether
//! anything waits. Only decides; `lights.rs` shows it.
use linkagent_core::chat::{Signal, Tell};
use std::time::{Duration, Instant};

/// A signal nobody looks at ends by itself.
const LASTS: Duration = Duration::from_secs(600);
/// The gauge has so many colours between cold and hot, and rests this long on each: every change wears the keyboard's memory.
pub const STEPS: u8 = 5;
const REST: Duration = Duration::from_secs(60);
/// Too hot must be true so many times in a row, and is over only this far below the limit.
const TWICE: u8 = 2;
const BELOW: i16 = 4;

/// In °C, and the memory in percent. The processor is left out: it runs close to its limit whenever it works.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Heat {
    pub gpu: Option<i16>,
    pub drive: Option<i16>,
    pub memory: Option<i16>,
}

/// Graphics card, drive, memory: what the user calls too much.
pub type Limits = [u8; 3];
pub const LIMITS: Limits = [95, 78, 80];

#[derive(Debug, Default)]
pub struct Gauge {
    /// 0 is cold. None before the first look.
    step: Option<u8>,
    pub over: bool,
    strikes: u8,
    moved: Option<Instant>,
}

impl Gauge {
    pub fn look(&mut self, h: Heat, l: Limits, now: Instant) {
        let limits = l.map(i16::from);
        let is = [h.gpu, h.drive, h.memory];
        let above = |by: i16| is.iter().zip(limits).any(|(t, l)| t.is_some_and(|t| t >= l - by));
        if self.over {
            self.over = above(BELOW);
        } else {
            self.strikes = if above(0) { self.strikes + 1 } else { 0 };
            self.over = self.strikes >= TWICE;
        }
        if self.over {
            self.strikes = 0;
        }
        // How far from cool to the limit, for whatever is nearest to its own. Memory is not warm.
        let far = |t: Option<i16>, cool: i16, l: i16| t.map_or(0.0, |t| (t - cool) as f32 / (l - cool).max(10) as f32);
        let hot = far(is[0], 45, limits[0]).max(far(is[1], 35, limits[1])).clamp(0.0, 1.0);
        let step = ((hot * STEPS as f32).round() as u8).min(STEPS - 1);
        if self.step != Some(step) && (self.step.is_none() || self.moved.is_none_or(|m| now - m >= REST)) {
            self.step = Some(step);
            self.moved = Some(now);
        }
    }

    /// The last step, pure red, is for what is over a limit and for nothing else.
    pub fn shows(&self) -> Option<u8> {
        if self.over { Some(STEPS) } else { self.step }
    }
}

/// From blue over purple to red. No green in between: that is the progress.
pub fn warm(step: u8) -> [u8; 3] {
    let x = step.min(STEPS) as f32 / STEPS as f32;
    [(x.sqrt() * 255.0) as u8, 0, ((1.0 - x).sqrt() * 255.0) as u8]
}

#[derive(Debug, Default)]
pub struct Signals(Vec<(Signal, Instant)>);

impl Signals {
    pub fn add(&mut self, s: Signal, now: Instant) {
        self.end(s);
        self.0.push((s, now));
    }

    pub fn end(&mut self, s: Signal) {
        self.0.retain(|x| x.0 != s);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// The most urgent one that the user wants to see.
    pub fn first(&mut self, want: &[Tell], now: Instant) -> Option<Tell> {
        self.0.retain(|x| now.saturating_duration_since(x.1) < LASTS);
        want.iter().filter(|t| t.on && self.0.iter().any(|x| x.0 == t.what)).min_by_key(|t| t.what).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gauge_that_does_not_flicker() {
        let t = Instant::now();
        let later = |s| t + Duration::from_secs(s);
        let h = |gpu| Heat { gpu: Some(gpu), drive: Some(42), memory: Some(40) };
        let mut g = Gauge::default();
        g.look(h(46), LIMITS, t);
        assert_eq!((g.step, g.over), (Some(1), false));
        g.look(h(85), LIMITS, later(10));
        assert_eq!(g.step, Some(1), "too soon for another colour");
        g.look(h(85), LIMITS, later(70));
        assert_eq!(g.step, Some(4));
        // One reading alone may be a spike.
        g.look(h(95), LIMITS, later(80));
        assert!(!g.over);
        g.look(h(96), LIMITS, later(90));
        assert!(g.over);
        g.look(h(93), LIMITS, later(100));
        assert!(g.over, "still nearly as hot");
        g.look(h(90), LIMITS, later(110));
        assert!(!g.over && g.shows() == Some(4));
        for (x, what) in [(Heat { memory: Some(81), ..h(50) }, "memory"), (Heat { drive: Some(78), ..h(50) }, "drive")] {
            let mut g = Gauge::default();
            g.look(x, LIMITS, t);
            g.look(x, LIMITS, later(10));
            assert_eq!(g.shows(), Some(STEPS), "{what}");
        }
        assert_eq!((warm(0), warm(STEPS)), ([0, 0, 255], [255, 0, 0]));
    }

    #[test]
    fn the_most_urgent_one() {
        let t = Instant::now();
        let mut s = Signals::default();
        let mut want = Tell::all();
        want.iter_mut().for_each(|w| w.on = true);
        s.add(Signal::Failed, t);
        s.add(Signal::Message, t + Duration::from_secs(300));
        assert_eq!(s.first(&want, t + Duration::from_secs(300)).unwrap().what, Signal::Failed);
        s.end(Signal::Failed);
        assert_eq!(s.first(&want, t + Duration::from_secs(301)).unwrap().what, Signal::Message);
        s.add(Signal::Call, t + Duration::from_secs(302));
        assert_eq!(s.first(&want, t + Duration::from_secs(303)).unwrap().what, Signal::Call);
        s.end(Signal::Call);
        assert_eq!(s.first(&want, t + Duration::from_secs(304)).unwrap().what, Signal::Message);
        want.iter_mut().find(|w| w.what == Signal::Message).unwrap().on = false;
        assert!(s.first(&want, t + Duration::from_secs(305)).is_none());
        want.iter_mut().for_each(|w| w.on = true);
        assert!(s.first(&want, t + Duration::from_secs(901)).is_none(), "nobody looked");
        assert!(Tell::all().iter().all(|t| !t.on), "off until somebody switches them on");
    }
}
