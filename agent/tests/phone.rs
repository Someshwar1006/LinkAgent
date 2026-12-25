//! A simulated phone against the real agent binary, over real sockets on this machine.
mod common;
use common::*;
use linkagent_core::client::{dial, pair, Conn};
use linkagent_core::remind::{Change, Reminder};
use linkagent_core::timeparse::Rule;
use linkagent_core::{generate, random, Error, Kind, PairCode, ToLaptop, ToPhone};
use std::io::{Read, Write};
use std::net::TcpListener;

#[test]
fn pair_and_command() {
    let l = Laptop::start("command");
    let (key, code) = l.paired("Note10");
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    assert!(matches!(c.ask(&ToLaptop::Ping { id: String::new() }), Ok(ToPhone::Pong { .. })));
    assert_eq!(result(c.ask(&say("volume 40"))), (true, "[dry run] volume 0.40".into()));
    assert_eq!(
        result(c.ask(&say("make me a sandwich"))),
        (false, "I don't know how to do that. The AI is off: there is no key in .env.local.".into())
    );
    assert!(result(c.ask(&say("remind me in an hour to take the food out"))).1.contains("Reminder set"));
    assert!(!result(c.ask(&say(&"x".repeat(5000)))).0);
    assert!(l.cli(&["reminders"]).contains("take the food out"));
    assert!(l.cli(&["devices"]).contains("Note10"));
    assert!(l.log().contains("\"source\":\"phone:Note10 ("));
}

#[test]
fn code_works_once() {
    let l = Laptop::start("once");
    let (_, code) = l.paired("First");
    let thief = generate().unwrap();
    assert!(pair(connect(code.port), &code, &thief.private, "Thief").is_err());
    assert!(!l.cli(&["devices"]).contains("Thief"));
}

#[test]
fn guessing_the_secret_cancels_the_code() {
    let l = Laptop::start("guess");
    let (code, mut child, mut out) = l.show_code();
    let key = generate().unwrap();
    let wrong = PairCode { secret: random(), ..code.clone() };
    for _ in 0..5 {
        assert!(pair(connect(code.port), &wrong, &key.private, "Thief").is_err());
    }
    let mut rest = String::new();
    out.read_to_string(&mut rest).unwrap();
    assert!(rest.contains("cancelled") && !child.wait().unwrap().success(), "{rest}");
    // With nobody paired and no code shown the door is shut again.
    until("port closed", || dial(&["127.0.0.1".into()], code.port, WAIT).is_err());
}

#[test]
fn strangers_are_refused_then_ignored() {
    let l = Laptop::start("stranger");
    let (_, code) = l.paired("Mine");
    let s = generate().unwrap();
    for _ in 0..10 {
        let mut c = Conn::open(connect(code.port), &s.private, &code.laptop).unwrap();
        assert!(matches!(c.ask(&say("lock")), Err(Error::Refused(_))));
    }
    until("blocked", || Conn::open(connect(code.port), &s.private, &code.laptop).is_err());
    assert!(!l.log().contains("[dry run] lock"));
    assert!(l.log().contains("rejected: unknown device"));
}

#[test]
fn revoked_phone_is_out_at_once() {
    let l = Laptop::start("revoke");
    let (lost, code) = l.paired("Lost");
    let (kept, _) = l.paired("Kept");
    let mut open = Conn::open(connect(code.port), &lost.private, &code.laptop).unwrap();
    assert!(result(open.ask(&say("volume 10"))).0);
    assert!(l.cli(&["revoke", "lost"]).contains("Removed Lost"));
    assert!(matches!(open.ask(&say("volume 20")), Err(Error::Refused(_))));
    let mut again = Conn::open(connect(code.port), &lost.private, &code.laptop).unwrap();
    assert!(matches!(again.ask(&say("volume 30")), Err(Error::Refused(_))));
    let mut other = Conn::open(connect(code.port), &kept.private, &code.laptop).unwrap();
    assert!(result(other.ask(&say("volume 50"))).0);
    let log = l.log();
    assert!(!log.contains("volume 0.20") && !log.contains("volume 0.30"));
}

#[test]
fn recorded_command_is_rejected() {
    let l = Laptop::start("replay");
    let (key, code) = l.paired("Phone");
    // An attacker on the Wi-Fi records everything the phone sends.
    let tap = TcpListener::bind("127.0.0.1:0").unwrap();
    let tap_port = tap.local_addr().unwrap().port();
    let port = code.port;
    let recorder = std::thread::spawn(move || {
        let (mut phone, _) = tap.accept().unwrap();
        let mut laptop = connect(port);
        let (mut back_from, mut back_to) = (laptop.try_clone().unwrap(), phone.try_clone().unwrap());
        std::thread::spawn(move || std::io::copy(&mut back_from, &mut back_to));
        let (mut seen, mut b) = (Vec::new(), [0u8; 4096]);
        while let Ok(n @ 1..) = phone.read(&mut b) {
            seen.extend_from_slice(&b[..n]);
            laptop.write_all(&b[..n]).unwrap();
        }
        let _ = laptop.shutdown(std::net::Shutdown::Both);
        seen
    });
    let mut c = Conn::open(connect(tap_port), &key.private, &code.laptop).unwrap();
    assert!(result(c.ask(&say("volume 77"))).0);
    drop(c);
    let seen = recorder.join().unwrap();
    assert!(!seen.windows(6).any(|w| w == b"volume"), "commands are not readable on the wire");
    let mut s = connect(port);
    let _ = s.write_all(&seen);
    until("replay rejected", || l.log().contains("rejected: wrong key or secret"));
    assert_eq!(l.log().matches("volume 0.77").count(), 1);
}

/// The phone tries a second route with the same id when an answer got lost.
#[test]
fn same_id_runs_once() {
    let l = Laptop::start("twice");
    let (key, code) = l.paired("Phone");
    let m = ToLaptop::Do { id: "same".into(), at: 0, text: "volume 33".into(), chat: false };
    for _ in 0..2 {
        let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
        assert_eq!(result(c.ask(&m)), (true, "[dry run] volume 0.33".into()));
    }
    l.cli(&["stop"]);
    assert!(l.cli(&["start"]).contains("Started"), "right after stop");
    let (_, code) = l.paired("Other"); // only to learn the new port
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    assert_eq!(result(c.ask(&m)), (false, "This command was already handled.".into()), "also after a restart");
    assert_eq!(l.log().matches("volume 0.33").count(), 1);
    assert_eq!(l.log().matches("already used").count(), 2);
}

#[test]
fn revoke_from_another_phone() {
    let l = Laptop::start("remote-revoke");
    let (lost, code) = l.paired("Lost");
    let (kept, _) = l.paired("Kept");
    let id = linkagent_core::device_id(&lost.public);
    let mut c = Conn::open(connect(code.port), &kept.private, &code.laptop).unwrap();
    assert!(result(c.ask(&say("paired phones"))).1.contains(&format!("{id}  Lost")));
    assert!(!result(c.ask(&say("revoke lost"))).0, "only an exact id works");
    assert!(result(c.ask(&say(&format!("revoke {id}")))).0);
    let mut gone = Conn::open(connect(code.port), &lost.private, &code.laptop).unwrap();
    assert!(matches!(gone.ask(&say("volume 1")), Err(Error::Refused(_))));
}

#[test]
fn garbage_does_not_crash_it() {
    let l = Laptop::start("garbage");
    let (key, code) = l.paired("Phone");
    for junk in [&b"GET / HTTP/1.1\r\n\r\n"[..], &[2, 0, 0], &[2, 255, 255, 1, 2, 3], &[1], &[]] {
        let mut s = connect(code.port);
        let _ = s.write_all(junk);
    }
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    assert!(result(c.ask(&say("volume 5"))).0);
}

/// Every file below `dir` with its content.
fn files(dir: &std::path::Path, out: &mut Vec<(std::path::PathBuf, Vec<u8>)>) {
    for f in std::fs::read_dir(dir).unwrap() {
        let p = f.unwrap().path();
        match p.is_dir() {
            true => files(&p, out),
            false => out.push((p.clone(), std::fs::read(&p).unwrap())),
        }
    }
    out.sort();
}

/// Scenario 18: a copy somewhere else knows the same phones and reminders, and leaves the original alone.
#[test]
fn copied_folder() {
    let old = Laptop::folder("copy-old");
    assert!(old.cli(&["start"]).contains("Started"));
    let (key, code) = old.paired("Note");
    let ask = |port, text| result(Conn::open(connect(port), &key.private, &code.laptop).unwrap().ask(&say(text)));
    assert!(ask(code.port, "remind me tomorrow at 9 to water the plants").0);
    assert!(old.cli(&["stop"]).contains("Stopped"));
    let mut before = Vec::new();
    files(&old.home, &mut before);

    // Copies often lose the folder's own protection, so each file has to be private by itself.
    for (f, _) in &before {
        let mode = std::os::unix::fs::PermissionsExt::mode(&f.metadata().unwrap().permissions());
        let ours = f.starts_with(old.home.join("data")) || f.starts_with(old.home.join("logs"));
        assert!(!ours || f.ends_with("config.json") || mode & 0o077 == 0, "{} can be read by others", f.display());
    }

    let new = old.copy("copy new, with spaces");
    assert!(new.cli(&["start"]).contains("Started"));
    assert!(ask(new.port(), "reminders").1.contains("water the plants"));
    assert!(ask(new.port(), "remind me tomorrow at 10 to feed the cat").0);
    assert!(new.cli(&["reminders"]).contains("feed the cat"));
    assert!(new.cli(&["stop"]).contains("Stopped"));
    let mut after = Vec::new();
    files(&old.home, &mut after);
    assert!(before == after, "the copy changed the original");
}

/// As with two copies running at once.
#[test]
fn port_in_use() {
    let l = Laptop::folder("port-in-use");
    let other = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    let port = other.local_addr().unwrap().port();
    std::fs::write(l.home.join("data/config.json"), format!("{{\"lan_port\":{port}}}")).unwrap();
    assert!(l.cli(&["start"]).contains("Started"));
    assert!(l.cli(&["pair", "--text"]).contains("in use"));
    drop(other);
    l.paired("Note");
    assert_eq!(l.port(), port);
    l.cli(&["stop"]);
    let _other = std::net::TcpListener::bind(("0.0.0.0", port)).unwrap();
    assert!(l.cli(&["start"]).contains("Started"));
    assert!(l.cli(&["status"]).contains(&format!("port {port} is taken")), "{}", l.cli(&["status"]));
}

/// A phone that was paired and then taken over sends whatever it likes. The agent may refuse it, but must not stop.
/// Test builds treat an overflow as a crash, so this finds more than the release build would show.
#[test]
fn a_hostile_phone_cannot_stop_it() {
    let l = Laptop::start("hostile");
    let (key, code) = l.paired("Evil");
    let open = || Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    let long = "é".repeat(15_000);
    let texts = ["", " ", "a", "../..", "\u{0}\n", "ä-ö", long.as_str()];
    let mut n = 0;
    let mut id = || {
        n += 1;
        format!("h{n}")
    };
    let mut c = open();
    let nums = [i64::MIN, -1, 0, 1, 60, 221_845_391_999, i64::MAX];
    // Every number and every text, each with two different partners.
    for shift in [0, 3] {
        for (i, t) in texts.iter().enumerate() {
            let num = nums[(i + shift) % nums.len()];
            let (text, big) = (t.to_string(), num as u64);
            let r = Reminder { id: text.clone(), text: text.clone(), due: num, rule: None, ring: false };
            let every = |rule| Reminder { id: format!("r{num}"), text: "x".into(), due: num, rule: Some(rule), ring: false };
            let interval = every(Rule::Interval { secs: num });
            let days = every(Rule::Days { mask: num as u8, hour: num as i8, minute: num as i8 });
            let all = [
                ToLaptop::Do { id: id(), at: num, text: text.clone(), chat: false },
                ToLaptop::Do { id: id(), at: num, text: format!("remind me in {num} days to x"), chat: false },
                ToLaptop::Do { id: id(), at: num, text: format!("volume {num}"), chat: false },
                ToLaptop::Ping { id: text.clone() },
                ToLaptop::Rem { id: id(), change: Change::Add { r } },
                ToLaptop::Rem { id: id(), change: Change::Add { r: interval } },
                ToLaptop::Rem { id: id(), change: Change::Add { r: days } },
                ToLaptop::Rem { id: id(), change: Change::Done { rid: format!("r{num}"), due: num } },
                ToLaptop::Rem { id: id(), change: Change::Snooze { rid: format!("r{num}"), due: num, until: num } },
                ToLaptop::Rem { id: id(), change: Change::Cancel { rid: text.clone() } },
                ToLaptop::Sync { id: id() },
                ToLaptop::Pick { id: id(), ask: text.clone(), n: Some(num as usize), chat: false },
                ToLaptop::Clip { id: id(), text: text.clone() },
                ToLaptop::Put { id: id(), name: text.clone(), size: big, at: 0, data: "AAAA".into(), kind: String::new() },
                ToLaptop::Put { id: id(), name: text.clone(), size: 3, at: big, data: "AAAA".into(), kind: String::new() },
                ToLaptop::Get { id: text.clone(), at: big },
                ToLaptop::Drop { id: text.clone(), got: false },
                ToLaptop::Said { id: id(), text: text.clone() },
                ToLaptop::Quiet { id: text.clone() },
                ToLaptop::Sound { id: text.clone(), name: text.clone(), channels: num as u8 },
            ];
            for m in &all {
                let sound = matches!(m, ToLaptop::Sound { .. });
                if c.ask(m).is_err() || sound {
                    c = open();
                }
            }
        }
    }
    // Held back until somebody decides, so nobody waits for an answer.
    for t in ["", long.as_str()] {
        let _ = c.ask(&ToLaptop::Ringing { id: t.into(), name: t.into(), kind: Kind::Call, snooze: true, pause: false });
        c = open();
    }
    assert!(l.cli(&["status"]).contains("Running"), "{}", l.output());
    assert!(l.cli(&["do", "volume 30"]).contains("volume 0.30"));
}
