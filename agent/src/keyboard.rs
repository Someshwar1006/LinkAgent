//! The lights of the MK4100 Mercury keyboard (36ae:fe9c) and of the Razer DeathAdder Essential (1532:0098).
//! Only lighting commands, never firmware, keys or macros. The keyboard keeps every change in a memory
//! that wears out, so only what differs is written, and nothing here may blink.
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub type Rgb = [u8; 3];
/// Places for a colour: six rows of 21.
pub const SLOTS: usize = 126;
const BYTES: usize = SLOTS * 3;
const PART: usize = 56;
const ALLOWED: [u8; 4] = [10, 11, 18, 19];
pub const OFF: u8 = 0;
pub const CUSTOM: u8 = 16;

pub const MODES: [(&str, u8); 11] = [
    ("breathing", 2), ("spin", 3), ("spectrum", 4), ("flow", 5), ("bloom", 6), ("shuttle", 8), ("rain", 9), ("meteor", 10), ("ripple", 12), ("grid", 14), ("tide", 15),
];

/// Each row's keys with their columns. A dot is a place without a key.
const ROWS: [&str; 6] = [
    "esc f1 f2 f3 f4 f5 f6 f7 f8 f9 f10 f11 f12 print scrlock pause",
    "` 1 2 3 4 5 6 7 8 9 0 - = back insert home pgup numlock num/ num* num-",
    "tab q w e r t y u i o p [ ] \\ delete end pgdn num7 num8 num9",
    "caps a s d f g h j k l ; ' _ enter _ _ _ num4 num5 num6 num+",
    "lshift _ z x c v b n m , . / _ rshift _ up _ num1 num2 num3 numenter",
    "lctrl win lalt _ _ _ space _ _ _ ralt fn menu rctrl left down right _ num0 num.",
];

pub fn slot(key: &str) -> Option<usize> {
    ROWS.iter().enumerate().find_map(|(r, row)| row.split(' ').position(|k| k == key && k != "_").map(|c| r * 21 + c))
}

pub fn keys() -> impl Iterator<Item = usize> {
    ROWS.iter().enumerate().flat_map(|(r, row)| row.split(' ').enumerate().filter(|(_, k)| *k != "_").map(move |(c, _)| r * 21 + c))
}

/// How the keyboard is lit: the effect with its settings, and a colour for each place.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Look {
    pub light: Vec<u8>,
    pub colours: Vec<u8>,
}

impl Look {
    pub fn plain(colours: Vec<u8>) -> Look {
        Look { light: Vec::new(), colours }
    }

    pub fn sound(&self) -> bool {
        self.light.len() == 11 && self.colours.len() == BYTES
    }

    pub fn mode(&self) -> u8 {
        self.light.get(2).copied().unwrap_or(CUSTOM)
    }

    pub fn paint(&mut self, slot: usize, c: Rgb) {
        self.colours[slot * 3..slot * 3 + 3].copy_from_slice(&c);
    }

    /// Every key in what `f` says.
    pub fn all(f: impl Fn(usize) -> Rgb) -> Vec<u8> {
        let mut l = Look::plain(vec![0; BYTES]);
        keys().for_each(|k| l.paint(k, f(k)));
        l.colours
    }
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

pub struct Keyboard<P: Port> {
    port: P,
    /// What it is known to hold.
    known: Option<Look>,
    pub writes: u32,
}

impl<P: Port> Keyboard<P> {
    pub fn new(port: P) -> Self {
        Keyboard { port, known: None, writes: 0 }
    }

    pub fn read(&mut self) -> Result<Look> {
        let light = self.port.ask(&[10])?[5..16].to_vec();
        let mut colours = Vec::with_capacity(BYTES + PART);
        for off in (0..BYTES).step_by(PART) {
            colours.extend_from_slice(&self.port.ask(&[19, 58, off as u8, (off >> 8) as u8])?[8..64]);
        }
        colours.truncate(BYTES);
        let l = Look { light, colours };
        self.known = Some(l.clone());
        Ok(l)
    }

    /// Writes only what is different.
    pub fn show(&mut self, want: &Look) -> Result<()> {
        if !want.sound() {
            return Err(Error::new(ErrorKind::InvalidInput, "these are no lights"));
        }
        let mut now = match self.known.take() {
            Some(l) => l,
            None => self.read()?,
        };
        for off in (0..BYTES).step_by(PART) {
            let part = &want.colours[off..(off + PART).min(BYTES)];
            if now.colours[off..off + part.len()] == *part {
                continue;
            }
            let mut m = vec![18, part.len() as u8 + 3, off as u8, (off >> 8) as u8, 0, 0, 0];
            m.extend_from_slice(part);
            self.port.ask(&m)?;
            self.writes += 1;
            now.colours[off..off + part.len()].copy_from_slice(part);
        }
        if now.light != want.light {
            let mut m = vec![11, 11, 0, 0];
            m.extend_from_slice(&want.light);
            // A 1 here comes back as 255. A 0 keeps it at 1.
            if m[10] == 1 {
                m[10] = 0;
            }
            self.port.ask(&m)?;
            self.writes += 1;
            now.light.clone_from(&want.light);
        }
        self.known = Some(now);
        Ok(())
    }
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

const WHEEL: u8 = 1;
const LOGO: u8 = 4;

/// Sets (0x04) or reads (0x84) the brightness of one light, as OpenRazer does for this model.
fn razer(command: u8, led: u8, value: u8) -> [u8; 91] {
    let mut m = [0u8; 91];
    // The first byte is the report's number, which is not part of the message.
    m[2] = 0x3f;
    m[6] = 3;
    m[7] = 0x0f;
    m[8] = command;
    (m[9], m[10], m[11]) = (1, led, value);
    m[89] = m[3..89].iter().fold(0, |a, b| a ^ b);
    m
}

fn feature(f: &File, get: bool, m: &mut [u8; 91]) -> Result<()> {
    let code = 0xC000_0000u64 | (91 << 16) | (0x48 << 8) | if get { 7 } else { 6 };
    // SAFETY: the kernel reads or writes at most the 91 bytes named in the code.
    let r = unsafe { libc::ioctl(f.as_raw_fd(), code as _, m.as_mut_ptr()) };
    if r < 0 { Err(Error::last_os_error()) } else { Ok(()) }
}

fn talk(f: &File, mut m: [u8; 91]) -> Result<u8> {
    let (class, command) = (m[7], m[8]);
    feature(f, false, &mut m)?;
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(20));
        let mut a = [0u8; 91];
        feature(f, true, &mut a)?;
        match a[1] {
            2 if (a[7], a[8]) == (class, command) => return Ok(a[11]),
            3..=5 => return Err(Error::other("the mouse refused")),
            _ => {}
        }
    }
    Err(Error::new(ErrorKind::TimedOut, "the mouse did not answer"))
}

/// How bright the wheel and the logo are.
pub fn mouse_light(f: &File) -> Result<[u8; 2]> {
    Ok([talk(f, razer(0x84, WHEEL, 0))?, talk(f, razer(0x84, LOGO, 0))?])
}

pub fn set_mouse_light(f: &File, to: [u8; 2]) -> Result<()> {
    talk(f, razer(4, WHEEL, to[0]))?;
    talk(f, razer(4, LOGO, to[1])).map(|_| ())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A keyboard that only remembers.
    pub struct Fake {
        pub look: Look,
        pub asked: Vec<u8>,
    }

    impl Fake {
        pub fn new() -> Fake {
            Fake { look: Look { light: vec![0, 0, 4, 4, 2, 0, 1, 0, 9, 9, 9], colours: Look::all(|_| [1, 2, 3]) }, asked: Vec::new() }
        }
    }

    impl Port for Fake {
        fn ask(&mut self, p: &[u8]) -> Result<[u8; 64]> {
            assert!(ALLOWED.contains(&p[0]) && p.len() <= 63, "{p:?}");
            self.asked.push(p[0]);
            let mut a = [0u8; 64];
            let off = if p.len() > 3 { p[2] as usize | (p[3] as usize) << 8 } else { 0 };
            match p[0] {
                10 => a[5..16].copy_from_slice(&self.look.light),
                11 => {
                    self.look.light = p[4..15].to_vec();
                    self.look.light[6] = match self.look.light[6] { 0 => 1, 1 => 255, n => n };
                }
                19 => (off..(off + PART).min(BYTES)).for_each(|i| a[8 + i - off] = self.look.colours[i]),
                _ => self.look.colours[off..off + p.len() - 7].copy_from_slice(&p[7..]),
            }
            Ok(a)
        }
    }

    #[test]
    fn keys_are_where_they_belong() {
        let at = |k| slot(k).unwrap();
        assert_eq!((at("esc"), at("f12"), at("w"), at("enter"), at("rshift"), at("up")), (0, 12, 44, 76, 97, 99));
        assert_eq!((at("num+"), at("numenter"), at("space"), at("ralt"), at("right"), at("num0"), at("num.")), (83, 104, 111, 115, 121, 123, 124));
        assert_eq!((slot("_"), slot("nope"), keys().count()), (None, None, 104));
    }

    #[test]
    fn writes_only_what_differs_and_comes_back_exactly() {
        let mut k = Keyboard::new(Fake::new());
        let before = k.read().unwrap();
        let mut l = before.clone();
        l.light[2] = CUSTOM;
        l.paint(0, [255, 0, 0]);
        k.show(&l).unwrap();
        assert_eq!((k.writes, k.port.look.clone()), (2, l.clone()), "one packet of colours and the effect");
        k.show(&l).unwrap();
        assert_eq!(k.writes, 2, "nothing new, nothing written");
        k.show(&before).unwrap();
        assert_eq!((k.writes, k.port.look.clone()), (4, before));
        assert!(k.show(&Look::plain(vec![0; 3])).is_err());
    }

    #[test]
    fn a_message_for_the_mouse() {
        let m = razer(4, LOGO, 0);
        assert_eq!(m[..12], [0, 0, 0x3f, 0, 0, 0, 3, 0x0f, 4, 1, 4, 0]);
        assert_eq!((m[89], m[90]), (3 ^ 0x0f ^ 4 ^ 1 ^ 4, 0));
    }

    /// Only reads. Run by hand, with the keyboard connected.
    #[test]
    #[ignore]
    fn the_real_keyboard_answers() {
        let mut k = Keyboard::new(keyboard(Path::new("/sys")).expect("no keyboard").unwrap());
        let (a, b) = (k.read().unwrap(), k.read().unwrap());
        println!("mode {} light {:?}, {} keys lit", a.mode(), a.light, a.colours.chunks(3).filter(|c| c.iter().any(|x| *x > 0)).count());
        assert!(a.sound() && a == b && k.writes == 0);
        println!("mouse: {:?}", mouse(Path::new("/sys")).map(|m| m.map(|_| ()).map_err(|e| e.kind())));
    }
}
