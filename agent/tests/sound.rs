//! Live sound from the phone, with scenario 13: the network goes away in the middle.
mod common;
use common::*;
use linkagent_core::client::Conn;
use linkagent_core::{Error, ToLaptop, ToPhone};
use std::io::Read;
use std::time::{Duration, Instant};

/// Silence in Opus, one packet every 20 ms, as the app sends it.
struct Mic {
    left: u32,
    buf: Vec<u8>,
}

impl Read for Mic {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.buf.is_empty() {
            if self.left == 0 {
                return Ok(0);
            }
            self.left -= 1;
            std::thread::sleep(Duration::from_millis(20));
            self.buf = vec![0, 3, 0xf8, 0xff, 0xfe];
        }
        let n = out.len().min(self.buf.len());
        out[..n].copy_from_slice(&self.buf[..n]);
        self.buf.drain(..n);
        Ok(n)
    }
}

/// Waits for the end of the sound and returns how many packets were played. All of them, unless the laptop is so busy
/// that some come too late and are skipped.
fn played(l: &Laptop) -> u32 {
    let mut n = None;
    until("played", || {
        let out = l.output();
        n = out.lines().find_map(|l| l.strip_prefix("[dry run] sound: ")?.split(' ').next()?.parse().ok());
        n.is_some()
    });
    n.unwrap()
}

#[test]
fn live_sound() {
    let l = Laptop::start("sound");
    let (key, code) = l.paired("Note");
    let conn = || Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    let mic = |left| Mic { left, buf: Vec::new() };
    assert!(l.cli(&["do", "stop listening"]).contains("No sound"));
    assert!(l.cli(&["do", "listen to my phone"]).contains("relay"));

    // Ended on the phone.
    assert!(matches!(conn().stream("s1", "Microphone", 1, &mut mic(50)), Ok(None)));
    assert!((10..=50).contains(&played(&l)));
    until("closed", || l.log().contains("Stopped on the phone."));
    assert!(l.output().contains("Playing sound from Note: Microphone"));

    // Ended on the laptop. Another phone has to wait for that.
    std::thread::scope(|s| {
        let c = conn();
        let first = s.spawn(move || c.stream("s2", "Microphone", 2, &mut mic(2000)));
        until("started", || l.log().matches("started: Microphone").count() == 2);
        let (key, code) = l.paired("Tab");
        let other = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
        assert!(matches!(other.stream("s3", "x", 1, &mut mic(5)), Err(Error::Refused(m)) if m.contains("already")));
        let t = Instant::now();
        assert!(l.cli(&["do", "stop listening"]).contains("Stopped"));
        assert_eq!(first.join().unwrap().unwrap().as_deref(), Some("Stopped on the laptop."));
        assert!(t.elapsed() < Duration::from_secs(5));
    });

    // The phone's Wi-Fi is gone: nothing more arrives, not even a goodbye.
    let mut c = conn();
    assert!(matches!(
        c.ask(&ToLaptop::Sound { id: "s4".into(), name: "Lost".into(), channels: 1 }),
        Ok(ToPhone::Result { ok: true, .. })
    ));
    until("noticed", || l.output().contains("Sound from Note ended: The connection to the phone was lost."));

    // A kind of sound that does not exist, and a removed phone.
    assert!(conn().stream("s5", "x", 7, &mut mic(500)).unwrap().unwrap().contains("cannot be played"));
    std::thread::scope(|s| {
        let c = conn();
        let r = s.spawn(move || c.stream("s6", "Spy", 1, &mut mic(2000)));
        until("started", || l.log().contains("started: Spy"));
        l.cli(&["revoke", "Note"]);
        assert!(r.join().unwrap().is_err());
    });
    until("ended", || l.log().contains("This phone was removed."));
}

/// A packet that the decoder (opus-decoder 0.1.1) crashes on, because it believes a length inside without checking.
/// Should a later version cope with it, this test needs another way to end the decoder.
#[test]
fn a_damaged_packet_only_ends_the_sound() {
    let l = Laptop::start("sound-damaged");
    let (key, code) = l.paired("Note");
    let conn = || Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    let bad = [112, 33, 53, 241, 178, 153, 46, 204, 143, 68, 90, 140, 67, 197, 86, 238, 175];
    let mut first = vec![0, bad.len() as u8];
    first.extend(bad);
    let r = conn().stream("s1", "Microphone", 1, &mut first.chain(Mic { left: 500, buf: Vec::new() }));
    assert!(r.unwrap().unwrap().contains("could not play the sound"));
    until("said here", || l.output().contains("Sound from Note ended: The laptop could not play the sound any more."));
    assert!(l.output().contains("the decoder gave up on a damaged packet"));
    // The agent is the same one, and the next sound works.
    assert!(!l.output().contains("[dry run] sound"));
    assert!(matches!(conn().stream("s2", "Microphone", 1, &mut Mic { left: 30, buf: Vec::new() }), Ok(None)));
    assert!((5..=30).contains(&played(&l)));
}
