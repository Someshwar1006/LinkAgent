//! The lights of the MK4100 Mercury keyboard (36ae:fe9c) and of the Razer DeathAdder Essential (1532:0098).
//! Only lighting commands, never firmware, keys or macros. The keyboard keeps every change in a memory
//! that wears out, so only what differs is written, in few steps, and only for what the user asked for.
use linkagent_core::chat::BarStyle;
use std::fs::File;
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Asks for the effect and the colours, and sets them. Nothing else is ever sent.
const ALLOWED: [u8; 4] = [10, 11, 18, 19];
/// How many bytes describe an effect. The third says which one it is, and 0 is dark.
pub const LONG: usize = 11;
/// The effect that shows a colour of its own for each key.
pub const CUSTOM: u8 = 16;
/// Places for a colour: six rows of 21, three bytes each.
pub const BYTES: usize = 126 * 3;
const PART: usize = 56;

pub type Rgb = [u8; 3];

/// The moving effects of the keyboard that need no typing.
pub const MODES: [(&str, u8); 11] = [
    ("breathing", 2), ("spin", 3), ("spectrum", 4), ("flow", 5), ("bloom", 6), ("shuttle", 8), ("rain", 9), ("meteor", 10), ("ripple", 12), ("grid", 14), ("tide", 15),
];

/// Where the keys lie: the place of their colour in the row, and how far from the left edge, in keys.
const WIDE: f32 = 22.5;
const ROWS: [&[(u8, f32)]; 6] = [
    &[(0, 0.0), (1, 2.0), (2, 3.0), (3, 4.0), (4, 5.0), (5, 6.5), (6, 7.5), (7, 8.5), (8, 9.5), (9, 11.0), (10, 12.0), (11, 13.0), (12, 14.0), (13, 15.25), (14, 16.25), (15, 17.25)],
    &[(0, 0.0), (1, 1.0), (2, 2.0), (3, 3.0), (4, 4.0), (5, 5.0), (6, 6.0), (7, 7.0), (8, 8.0), (9, 9.0), (10, 10.0), (11, 11.0), (12, 12.0), (13, 13.5), (14, 15.25), (15, 16.25), (16, 17.25), (17, 18.5), (18, 19.5), (19, 20.5), (20, 21.5)],
    &[(0, 0.25), (1, 1.5), (2, 2.5), (3, 3.5), (4, 4.5), (5, 5.5), (6, 6.5), (7, 7.5), (8, 8.5), (9, 9.5), (10, 10.5), (11, 11.5), (12, 12.5), (13, 13.75), (14, 15.25), (15, 16.25), (16, 17.25), (17, 18.5), (18, 19.5), (19, 20.5)],
    &[(0, 0.4), (1, 1.75), (2, 2.75), (3, 3.75), (4, 4.75), (5, 5.75), (6, 6.75), (7, 7.75), (8, 8.75), (9, 9.75), (10, 10.75), (11, 11.75), (13, 13.4), (17, 18.5), (18, 19.5), (19, 20.5), (20, 21.5)],
    &[(0, 0.6), (2, 2.25), (3, 3.25), (4, 4.25), (5, 5.25), (6, 6.25), (7, 7.25), (8, 8.25), (9, 9.25), (10, 10.25), (11, 11.25), (13, 13.1), (15, 16.25), (17, 18.5), (18, 19.5), (19, 20.5), (20, 21.5)],
    &[(0, 0.1), (1, 1.35), (2, 2.6), (6, 6.4), (10, 10.1), (11, 11.35), (12, 12.6), (13, 13.85), (14, 15.25), (15, 16.25), (16, 17.25), (18, 19.0), (19, 20.5)],
];

fn keys() -> impl Iterator<Item = (usize, f32)> {
    ROWS.iter().enumerate().flat_map(|(r, l)| l.iter().map(move |(c, x)| (r * 21 + *c as usize, (x + 0.5) / WIDE)))
}

/// Every key in what `f` says about it: its place, and how far to the right it is, from 0 to 1.
pub fn paint(f: impl Fn(usize, f32) -> Rgb) -> Vec<u8> {
    let mut l = vec![0; BYTES];
    keys().for_each(|(k, x)| l[k * 3..k * 3 + 3].copy_from_slice(&f(k, x)));
    l
}

/// The number pad stands apart, and can show something of its own.
pub fn pad(k: usize) -> bool {
    k >= 21 && k % 21 >= 17
}
/// Where the other keys end.
const MAIN: f32 = 18.25 / WIDE;

/// Everything the dark keyboard shows at once: what [main] says, and the number pad in a colour of its own if there is one.
pub fn scene(main: impl Fn(usize, f32) -> Rgb, numbers: Option<Rgb>) -> Vec<u8> {
    paint(|k, x| match numbers {
        Some(c) if pad(k) => c,
        Some(_) => main(k, (x / MAIN).min(1.0)),
        None => main(k, x),
    })
}

/// The keyboard filled up to `percent`. Without a colour it is a rainbow, and without a number the lowest row says that something runs.
pub fn bar(percent: Option<u8>, c: Option<Rgb>, style: BarStyle) -> impl Fn(usize, f32) -> Rgb {
    let p = percent.map(|p| p.min(100) as f32 / 100.0);
    move |k, x| {
        let lit = match (p, style) {
            (None, _) => k >= 5 * 21,
            (Some(0.0), _) => false,
            (Some(p), BarStyle::Row) => (1..=12).contains(&k) && (k as f32 - 0.5) / 12.0 <= p,
            (Some(p), BarStyle::Fill) => x <= p,
            (Some(p), BarStyle::Middle) => (x - 0.5).abs() * 2.0 <= p,
            // Like water: the lowest row first, and each from the left.
            (Some(p), BarStyle::Rise) => ((5 - k / 21) as f32 + x) / 6.0 <= p,
        };
        if lit { c.unwrap_or_else(|| rainbow(x)) } else { [0; 3] }
    }
}

pub fn rainbow(x: f32) -> Rgb {
    [5.0, 3.0, 1.0].map(|n: f32| {
        let k = (n + x * 6.0) % 6.0;
        ((1.0 - k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u8
    })
}

/// Colours that run over the keyboard from left to right, a little slanted.
pub fn blend(l: &[Rgb]) -> Vec<u8> {
    paint(|k, x| {
        let at = (x * 0.86 + (k / 21) as f32 * 0.028).min(1.0) * (l.len() - 1) as f32;
        let (a, b) = (l[at as usize], l[(at as usize + 1).min(l.len() - 1)]);
        [0, 1, 2].map(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * at.fract()).round() as u8)
    })
}

/// A theme by its name.
pub fn theme(name: &str) -> Option<Vec<u8>> {
    Some(match name {
        "rainbow" => paint(|_, x| rainbow(x)),
        "sunset" => blend(&[[255, 170, 0], [255, 60, 0], [255, 0, 90], [110, 0, 200]]),
        "ocean" => blend(&[[0, 20, 160], [0, 110, 255], [0, 230, 210]]),
        "aurora" => blend(&[[0, 255, 110], [0, 220, 200], [90, 40, 255], [220, 0, 200]]),
        "forest" => blend(&[[10, 90, 0], [0, 200, 40], [170, 230, 0]]),
        "candy" => blend(&[[255, 50, 140], [255, 130, 220], [90, 200, 255]]),
        "lava" => blend(&[[120, 0, 0], [255, 30, 0], [255, 140, 0], [255, 30, 0], [120, 0, 0]]),
        // WASD, the arrows and Esc stand out.
        "gamer" => paint(|k, _| match k {
            44 | 64 | 65 | 66 => [255, 0, 0],
            99 | 119 | 120 | 121 => [0, 150, 255],
            0 => [255, 200, 0],
            _ => [36, 0, 60],
        }),
        _ => return None,
    })
}

pub fn keyboard_there(sys: &Path) -> bool {
    node(sys, "0003:000036AE:0000FE9C", ":1.2").is_some()
}

pub fn mouse_there(sys: &Path) -> bool {
    node(sys, "0003:00001532:00000098", ":1.0").is_some()
}

/// One question to the keyboard and its answer.
pub trait Port {
    fn ask(&mut self, payload: &[u8]) -> Result<[u8; 64]>;
}

fn ready(f: &File, wait: Duration) -> bool {
    let mut p = libc::pollfd { fd: f.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // SAFETY: one valid entry.
    unsafe { libc::poll(&mut p, 1, wait.as_millis() as i32) == 1 && p.revents & libc::POLLIN != 0 }
}

impl Port for File {
    fn ask(&mut self, payload: &[u8]) -> Result<[u8; 64]> {
        if !payload.first().is_some_and(|c| ALLOWED.contains(c)) || payload.len() > 63 {
            return Err(Error::new(ErrorKind::InvalidInput, "not a lighting command"));
        }
        let mut b = [0u8; 64];
        while ready(self, Duration::ZERO) {
            self.read(&mut b)?;
        }
        let mut out = [0u8; 65];
        out[1] = 6;
        out[2..2 + payload.len()].copy_from_slice(payload);
        self.write_all(&out)?;
        let end = Instant::now() + Duration::from_millis(500);
        while ready(self, end.saturating_duration_since(Instant::now())) {
            b = [0; 64];
            self.read(&mut b)?;
            // It also tells on its own that its lights have changed.
            if b[..2] != [170, 250] {
                return Ok(b);
            }
        }
        Err(Error::new(ErrorKind::TimedOut, "the keyboard did not answer"))
    }
}

/// The effect the keyboard shows, with its settings.
pub fn effect(p: &mut impl Port) -> Result<Vec<u8>> {
    Ok(p.ask(&[10])?[5..5 + LONG].to_vec())
}

pub fn set_effect(p: &mut impl Port, light: &[u8]) -> Result<()> {
    if light.len() != LONG {
        return Err(Error::new(ErrorKind::InvalidInput, "this is no effect"));
    }
    let mut m = vec![11, LONG as u8, 0, 0];
    m.extend_from_slice(light);
    // A 1 here comes back as 255. A 0 keeps it at 1.
    if m[10] == 1 {
        m[10] = 0;
    }
    p.ask(&m).map(|_| ())
}

/// The colour of each key.
pub fn colours(p: &mut impl Port) -> Result<Vec<u8>> {
    let mut l = Vec::with_capacity(BYTES + PART);
    for off in (0..BYTES).step_by(PART) {
        l.extend_from_slice(&p.ask(&[19, 58, off as u8, (off >> 8) as u8])?[8..64]);
    }
    l.truncate(BYTES);
    Ok(l)
}

/// Writes only the parts that differ from `now`, and keeps `now` true even when it stops half way.
pub fn set_colours(p: &mut impl Port, now: &mut [u8], want: &[u8]) -> Result<()> {
    if want.len() != BYTES || now.len() != BYTES {
        return Err(Error::new(ErrorKind::InvalidInput, "these are no colours"));
    }
    for off in (0..BYTES).step_by(PART) {
        let part = off..(off + PART).min(BYTES);
        if now[part.clone()] == want[part.clone()] {
            continue;
        }
        let mut m = vec![18, part.len() as u8 + 3, off as u8, (off >> 8) as u8, 0, 0, 0];
        m.extend_from_slice(&want[part.clone()]);
        p.ask(&m)?;
        now[part.clone()].copy_from_slice(&want[part]);
    }
    Ok(())
}

/// The device file of one interface of a USB device: "0003:000036AE:0000FE9C" and ":1.2".
fn node(sys: &Path, id: &str, interface: &str) -> Option<PathBuf> {
    std::fs::read_dir(sys.join("class/hidraw")).ok()?.flatten().find_map(|n| {
        let device = std::fs::canonicalize(n.path().join("device")).ok()?;
        let ours = std::fs::read_to_string(device.join("uevent")).ok()?.lines().any(|l| l.strip_prefix("HID_ID=") == Some(id));
        (ours && device.parent()?.to_str()?.ends_with(interface)).then(|| Path::new("/dev").join(n.file_name()))
    })
}

fn open(p: &Path) -> Result<File> {
    File::options().read(true).write(true).open(p)
}

pub fn keyboard(sys: &Path) -> Option<Result<File>> {
    node(sys, "0003:000036AE:0000FE9C", ":1.2").map(|p| open(&p))
}

/// The mouse, if one is there. Without the rule in tools/ only the administrator may open it.
pub fn mouse(sys: &Path) -> Option<Result<File>> {
    node(sys, "0003:00001532:00000098", ":1.0").map(|p| open(&p))
}

/// This model has one light setting, the logo's. It refuses the one for the wheel that larger models have.
const LOGO: u8 = 4;

/// Sets (0x04) or reads (0x84) the brightness of one light, as OpenRazer does for this model.
fn razer(command: u8, led: u8, value: u8) -> [u8; 91] {
    report(0x3f, 0x0f, command, &[1, led, value])
}

/// Sets (0x05) or reads (0x85) how far the pointer goes, in points per inch, the same way.
fn speed(command: u8, dpi: u16) -> [u8; 91] {
    let [a, b] = dpi.to_be_bytes();
    // Set for good, but read what is in use right now.
    report(0xff, 4, command, &[(command == 5) as u8, a, b, a, b, 0, 0])
}

fn report(id: u8, class: u8, command: u8, l: &[u8]) -> [u8; 91] {
    let mut m = [0u8; 91];
    // The first byte is the report's number, which is not part of the message.
    m[2] = id;
    m[6] = l.len() as u8;
    m[7] = class;
    m[8] = command;
    m[9..9 + l.len()].copy_from_slice(l);
    m[89] = m[3..89].iter().fold(0, |a, b| a ^ b);
    m
}

fn feature(f: &File, get: bool, m: &mut [u8; 91]) -> Result<()> {
    let code = 0xC000_0000u64 | (91 << 16) | (0x48 << 8) | if get { 7 } else { 6 };
    // SAFETY: the kernel reads or writes at most the 91 bytes named in the code.
    let r = unsafe { libc::ioctl(f.as_raw_fd(), code as _, m.as_mut_ptr()) };
    if r < 0 { Err(Error::last_os_error()) } else { Ok(()) }
}

fn talk(f: &File, mut m: [u8; 91]) -> Result<[u8; 91]> {
    let (class, command) = (m[7], m[8]);
    feature(f, false, &mut m)?;
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(20));
        let mut a = [0u8; 91];
        feature(f, true, &mut a)?;
        match a[1] {
            2 if (a[7], a[8]) == (class, command) => return Ok(a),
            3..=5 => return Err(Error::other("the mouse refused")),
            _ => {}
        }
    }
    Err(Error::new(ErrorKind::TimedOut, "the mouse did not answer"))
}

/// How bright it is.
pub fn mouse_light(f: &File) -> Result<u8> {
    talk(f, razer(0x84, LOGO, 0)).map(|a| a[11])
}

/// What this mouse can do.
pub const DPI: std::ops::RangeInclusive<u16> = 200..=6400;

pub fn mouse_speed(f: &File) -> Result<u16> {
    talk(f, speed(0x85, 0)).map(|a| u16::from_be_bytes([a[10], a[11]]))
}

pub fn set_mouse_speed(f: &File, dpi: u16) -> Result<()> {
    if !DPI.contains(&dpi) {
        return Err(Error::new(ErrorKind::InvalidInput, "no such speed"));
    }
    talk(f, speed(5, dpi))?;
    if mouse_speed(f)? == dpi { Ok(()) } else { Err(Error::other("the mouse kept its speed")) }
}

/// Asks afterwards, because a mouse can say yes and do nothing.
pub fn set_mouse_light(f: &File, to: u8) -> Result<()> {
    talk(f, razer(4, LOGO, to))?;
    if mouse_light(f)? == to { Ok(()) } else { Err(Error::other("the mouse kept its light")) }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A keyboard that only remembers.
    pub struct Fake {
        pub light: Vec<u8>,
        pub colours: Vec<u8>,
        pub writes: u32,
    }

    impl Port for Fake {
        fn ask(&mut self, p: &[u8]) -> Result<[u8; 64]> {
            assert!(ALLOWED.contains(&p[0]), "{p:?}");
            let mut a = [0u8; 64];
            let at = p.get(2).map_or(0, |l| *l as usize) | p.get(3).map_or(0, |h| (*h as usize) << 8);
            if p[0] == 10 {
                a[5..5 + LONG].copy_from_slice(&self.light);
            } else if p[0] == 19 {
                let l = &self.colours[at..(at + PART).min(BYTES)];
                a[8..8 + l.len()].copy_from_slice(l);
            } else if p[0] == 18 {
                assert!(p.len() == p[1] as usize + 4 && p.len() <= 63);
                self.colours[at..at + p.len() - 7].copy_from_slice(&p[7..]);
                self.writes += 1;
            } else {
                self.light = p[4..4 + LONG].to_vec();
                self.light[6] = match self.light[6] { 0 => 1, 1 => 255, n => n };
                self.writes += 1;
            }
            Ok(a)
        }
    }

    #[test]
    fn a_message_for_the_mouse() {
        let m = razer(4, LOGO, 0);
        assert_eq!(m[..12], [0, 0, 0x3f, 0, 0, 0, 3, 0x0f, 4, 1, 4, 0]);
        assert_eq!((m[89], m[90]), (3 ^ 0x0f ^ 4 ^ 1 ^ 4, 0));
    }

    #[test]
    fn a_bar_over_the_keys() {
        let lit = |l: &[u8]| l.chunks(3).filter(|c| c[1] == 255).count();
        let g = Some([0, 255, 0]);
        let bar = |p, c, s| scene(super::bar(p, c, s), None);
        // Next to the thermometer the bar still goes all the way.
        let both = scene(super::bar(Some(100), g, BarStyle::Fill), Some([0, 0, 255]));
        assert_eq!((lit(&both), both.chunks(3).filter(|c| *c == [0, 0, 255]).count()), (keys().count() - 17, 17));
        for style in [BarStyle::Fill, BarStyle::Middle, BarStyle::Rise] {
            assert_eq!((lit(&bar(Some(0), g, style)), lit(&bar(Some(100), g, style)), lit(&bar(None, g, style))), (0, keys().count(), 13), "{style:?}");
            let mut last = 0;
            for p in (0..=100).step_by(5) {
                let n = lit(&bar(Some(p), g, style));
                assert!(n >= last, "{style:?} {p}");
                last = n;
            }
            assert!((40..65).contains(&lit(&bar(Some(50), g, style))), "{style:?}");
        }
        assert_eq!((lit(&bar(Some(50), g, BarStyle::Row)), lit(&bar(Some(100), g, BarStyle::Row))), (6, 12));
        assert_eq!((rainbow(0.0), rainbow(1.0 / 3.0)), ([255, 0, 0], [0, 255, 0]));
        for t in linkagent_core::glow::THEMES {
            assert_eq!(theme(t).map(|l| l.len()), Some(BYTES), "{t}");
        }
        // No place is there twice.
        let mut l: Vec<usize> = keys().map(|k| k.0).collect();
        l.sort();
        l.dedup();
        assert_eq!((l.len(), l.iter().all(|k| *k < 126)), (keys().count(), true));
    }

    #[test]
    fn the_speed_of_the_mouse() {
        let m = speed(5, 1600);
        assert_eq!((m[2], m[6], m[7], m[8]), (0xff, 7, 4, 5));
        assert_eq!(m[9..16], [1, 6, 64, 6, 64, 0, 0]);
        assert_eq!(speed(0x85, 0)[9], 0);
    }

    /// Only reads. Run by hand, with the keyboard connected.
    #[test]
    #[ignore]
    fn the_real_keyboard_answers() {
        let mut k = keyboard(Path::new("/sys")).expect("no keyboard").unwrap();
        let (a, b) = (effect(&mut k).unwrap(), effect(&mut k).unwrap());
        println!("colours: {} bytes, speed: {:?}", colours(&mut k).unwrap().len(), mouse(Path::new("/sys")).and_then(|m| m.ok()).map(|m| mouse_speed(&m)));
        println!("{a:?}, mouse: {:?}", mouse(Path::new("/sys")).map(|m| m.map(|_| ()).map_err(|e| e.kind())));
        assert_eq!(a, b);
    }
}
