//! Tells about the laptop's own troubles while the user is elsewhere: battery, disk, heat.
use linkagent_core::chat::Button;
use std::path::{Path, PathBuf};

/// Twelve hours, with a look every two minutes.
const CALM: u32 = 360;
const LOW: u8 = 15;
const VERY_LOW: u8 = 6;
/// Bytes that should stay free, or this part of a small disk.
const FREE: u64 = 5_000_000_000;
const FREE_PART: u64 = 20;
const HOT: i64 = 95_000;

pub struct Alerts {
    sys: PathBuf,
    /// How low the battery was when it was last said.
    battery: u8,
    disk: bool,
    /// How many looks in a row found it too hot.
    hot: u32,
    /// Looks until it may be told again. A long job heats and cools the laptop over and over.
    calm: u32,
}

pub struct Alert {
    pub text: String,
    pub buttons: Vec<Button>,
}

fn button(label: &str, say: &str) -> Button {
    Button { label: label.into(), say: say.into() }
}

/// Free and total bytes for the user.
pub fn space(p: &Path) -> Option<(u64, u64)> {
    let c = std::ffi::CString::new(p.as_os_str().as_encoded_bytes()).ok()?;
    // SAFETY: a valid path and a zeroed struct that the call fills in.
    let s = unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(c.as_ptr(), &mut s) == 0).then_some(s)?
    };
    Some((s.f_bavail as u64 * s.f_frsize as u64, s.f_blocks as u64 * s.f_frsize as u64))
}

/// The processor's heat, in thousandths of a degree.
pub fn hottest(sys: &Path) -> Option<i64> {
    let zones = std::fs::read_dir(sys.join("class/thermal")).ok()?;
    let read = |p: &Path, f: &str| std::fs::read_to_string(p.join(f)).unwrap_or_default().trim().to_string();
    // Other zones report battery limits or nonsense.
    let cpu = |t: &str| ["x86_pkg_temp", "k10temp", "cpu-thermal", "cpu_thermal", "TCPU"].contains(&t);
    zones.flatten().map(|z| z.path()).filter(|z| cpu(&read(z, "type"))).filter_map(|z| read(&z, "temp").parse().ok()).max()
}

impl Alerts {
    pub fn new(sys: &Path) -> Alerts {
        Alerts { sys: sys.into(), battery: 100, disk: false, hot: 0, calm: 0 }
    }

    pub fn look(&mut self, home: &Path) -> Vec<Alert> {
        let charge = crate::desktop::charge(&self.sys.join("class/power_supply"));
        let (battery, heat) = (self.battery(charge), self.heat(hottest(&self.sys)));
        [battery, self.disk(space(home)), heat].into_iter().flatten().collect()
    }

    fn battery(&mut self, charge: Option<(u8, bool)>) -> Option<Alert> {
        let (n, plugged) = charge?;
        if plugged || n > LOW + 5 {
            self.battery = 100;
            return None;
        }
        let limit = if n <= VERY_LOW { VERY_LOW } else { LOW };
        if n > limit || self.battery <= limit {
            return None;
        }
        self.battery = limit;
        let text = format!("The laptop's battery is at {n}% and it is not plugged in.");
        Some(Alert { text, buttons: vec![button("Dim the screen", "brightness 10"), button("Sleep", "sleep")] })
    }

    fn disk(&mut self, space: Option<(u64, u64)>) -> Option<Alert> {
        let (free, all) = space?;
        let limit = FREE.min(all / FREE_PART);
        if free >= limit {
            // Not again for every file that comes and goes around the limit.
            self.disk &= free < limit * 2;
            return None;
        }
        if std::mem::replace(&mut self.disk, true) {
            return None;
        }
        let text = format!("The laptop's disk is almost full: {:.1} GB are left.", free as f64 / 1e9);
        Some(Alert { text, buttons: Vec::new() })
    }

    fn heat(&mut self, now: Option<i64>) -> Option<Alert> {
        let now = now?;
        self.calm = self.calm.saturating_sub(1);
        if now < HOT {
            self.hot = if now < HOT - 15_000 { 0 } else { self.hot };
            return None;
        }
        self.hot += 1;
        if self.hot != 3 || self.calm > 0 {
            return None;
        }
        self.calm = CALM;
        // Games reach this for a moment. Only when it stays.
        Some(Alert {
            text: format!("The laptop has been very hot for some minutes: {} °C.", now / 1000),
            buttons: vec![button("What is running?", "what's running"), button("Sleep", "sleep")],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_trouble_is_told_once() {
        let mut a = Alerts::new(Path::new("/nowhere"));
        let mut said = |n, plugged| a.battery(Some((n, plugged))).is_some();
        assert_eq!([said(16, false), said(15, false), said(14, false), said(6, false), said(5, false)], [false, true, false, true, false]);
        assert_eq!([said(5, true), said(12, true), said(12, false)], [false, false, true]);
        assert!(a.battery(None).is_none());

        let tb = 1_000_000_000_000;
        let mut said = |free| a.disk(Some((free, tb))).is_some();
        assert_eq!([said(6_000_000_000), said(4_900_000_000), said(5_100_000_000), said(4_000_000_000)], [false, true, false, false]);
        assert_eq!([said(20_000_000_000), said(4_000_000_000)], [false, true]);

        let mut said = |t| a.heat(Some(t)).is_some();
        assert_eq!([said(96_000), said(60_000), said(97_000), said(97_000), said(90_000), said(97_000), said(97_000)], [false, false, false, false, false, true, false]);
        assert_eq!([said(60_000), said(97_000), said(97_000), said(97_000)], [false; 4]);
        for _ in 0..CALM {
            assert!(!said(60_000));
        }
        assert_eq!([said(97_000), said(97_000), said(97_000)], [false, false, true]);
        assert!(a.look(Path::new("/")).len() <= 1);
    }
}
