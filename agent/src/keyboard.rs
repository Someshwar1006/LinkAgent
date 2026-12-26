//! The lights of the MK4100 Mercury keyboard (36ae:fe9c) and of the Razer DeathAdder Essential (1532:0098).
//! Only lighting commands, never firmware, keys or macros. The keyboard keeps every change in a memory
//! that wears out, so it is written only when the user asks for dark or light.
use std::fs::File;
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Asks for the effect, and sets it. Nothing else is ever sent.
const ALLOWED: [u8; 2] = [10, 11];
/// How many bytes describe an effect. The third says which one it is, and 0 is dark.
pub const LONG: usize = 11;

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

/// How bright it is.
pub fn mouse_light(f: &File) -> Result<u8> {
    talk(f, razer(0x84, LOGO, 0))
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
        pub writes: u32,
    }

    impl Port for Fake {
        fn ask(&mut self, p: &[u8]) -> Result<[u8; 64]> {
            assert!(ALLOWED.contains(&p[0]), "{p:?}");
            let mut a = [0u8; 64];
            if p[0] == 10 {
                a[5..5 + LONG].copy_from_slice(&self.light);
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

    /// Only reads. Run by hand, with the keyboard connected.
    #[test]
    #[ignore]
    fn the_real_keyboard_answers() {
        let mut k = keyboard(Path::new("/sys")).expect("no keyboard").unwrap();
        let (a, b) = (effect(&mut k).unwrap(), effect(&mut k).unwrap());
        println!("{a:?}, mouse: {:?}", mouse(Path::new("/sys")).map(|m| m.map(|_| ()).map_err(|e| e.kind())));
        assert_eq!(a, b);
    }
}
