//! A simulated phone against the real agent binary, over real sockets on this machine.
use linkagent_core::client::{dial, pair, Conn};
use linkagent_core::{generate, random, Error, Pair, PairCode, ToLaptop, ToPhone};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(2);

struct Laptop {
    home: PathBuf,
}

impl Laptop {
    fn start(name: &str) -> Laptop {
        let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("data")).unwrap();
        std::fs::write(home.join("data/config.json"), r#"{"lan_port":0}"#).unwrap();
        let l = Laptop { home };
        assert!(l.cli(&["start"]).contains("Started"));
        l
    }
    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_linkagent"));
        c.args(args).env("LINKAGENT_HOME", &self.home).env("LINKAGENT_DRY_RUN", "1");
        c
    }
    fn cli(&self, args: &[&str]) -> String {
        String::from_utf8(self.cmd(args).output().unwrap().stdout).unwrap()
    }
    fn show_code(&self) -> (PairCode, Child, BufReader<std::process::ChildStdout>) {
        let mut c = self.cmd(&["pair", "--text"]).stdout(Stdio::piped()).spawn().unwrap();
        let mut out = BufReader::new(c.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        (PairCode::decode(&line).unwrap(), c, out)
    }
    fn paired(&self, name: &str) -> (Pair, PairCode) {
        let (code, mut child, mut out) = self.show_code();
        let key = generate().unwrap();
        pair(connect(code.port), &code, &key.private, name).unwrap();
        let mut rest = String::new();
        out.read_to_string(&mut rest).unwrap();
        assert!(rest.contains(&format!("Paired with {name}")), "{rest}");
        assert!(child.wait().unwrap().success());
        (key, code)
    }
    fn log(&self) -> String {
        std::fs::read_to_string(self.home.join("logs/actions.jsonl")).unwrap_or_default()
    }
}

impl Drop for Laptop {
    fn drop(&mut self) {
        self.cli(&["stop"]);
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

fn connect(port: u16) -> TcpStream {
    dial(&["127.0.0.1".into()], port, WAIT).unwrap()
}

fn say(text: &str) -> ToLaptop {
    ToLaptop::Do { id: "c1".into(), at: 0, text: text.into() }
}

fn result(r: Result<ToPhone, Error>) -> (bool, String) {
    match r {
        Ok(ToPhone::Result { id, ok, msg }) if id == "c1" => (ok, msg),
        r => panic!("{r:?}"),
    }
}

/// Waits for something that happens shortly after the call that caused it.
fn until(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(5), "never happened: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn pair_and_command() {
    let l = Laptop::start("command");
    let (key, code) = l.paired("Note10");
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    assert!(matches!(c.ask(&ToLaptop::Ping), Ok(ToPhone::Pong { .. })));
    assert_eq!(result(c.ask(&say("volume 40"))), (true, "[dry run] volume 0.40".into()));
    assert_eq!(result(c.ask(&say("make me a sandwich"))), (false, "I don't know how to do that.".into()));
    assert!(result(c.ask(&say("remind me in an hour to take the food out"))).1.contains("Reminder set"));
    assert!(!result(c.ask(&say(&"x".repeat(5000)))).0);
    assert!(l.cli(&["reminders"]).contains("take the food out"));
    assert!(l.cli(&["devices"]).contains("Note10"));
    assert!(l.log().contains("\"source\":\"phone:Note10\""));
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
