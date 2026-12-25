//! The whole way: simulated phone, the real relay code, the real agent. Needs a running relay, so
//! tools/test-relay.sh starts one and sets LINKAGENT_TEST_RELAY. Without it these tests do nothing.
mod common;
use common::*;
use linkagent_core::client::Conn;
use linkagent_core::mail::{open, seal, unpack, Letter};
use linkagent_core::remind::{Change, Reminder};
use linkagent_core::{device_id, hex, Key, Pair, PhoneAct, RelayAccess, ToLaptop, ToPhone};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn relay() -> Option<String> {
    let u = std::env::var("LINKAGENT_TEST_RELAY").ok();
    if u.is_none() {
        eprintln!("skipped: run tools/test-relay.sh");
    }
    u
}

fn laptop(name: &str, url: &str) -> Laptop {
    let key = std::env::var("LINKAGENT_TEST_RELAY_KEY").unwrap();
    Laptop::with(name, &[("config.json", r#"{"lan_port":0}"#), ("relay.json", &format!(r#"{{"url":"{url}","key":"{key}"}}"#))])
}

struct Phone {
    key: Pair,
    laptop: Key,
    relay: RelayAccess,
    port: u16,
    ack: u64,
}

struct Answer {
    status: u16,
    online: bool,
    body: Vec<u8>,
}

impl Phone {
    /// Pairs and learns the relay over the local connection, as the app does.
    fn new(l: &Laptop, name: &str) -> Phone {
        let (key, code) = l.paired(name);
        let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
        let Ok(ToPhone::Pong { relay: Some(relay), .. }) = c.ask(&ToLaptop::Ping { id: "p".into() }) else {
            panic!("no relay access")
        };
        until("relay connected", || l.cli(&["status"]).contains("Relay: connected"));
        // The list of phones may still be on its way.
        let p = Phone { key, laptop: code.laptop, relay, port: code.port, ack: 0 };
        until("relay knows the phone", || p.post("mail", 0, 600, &[]).status == 200);
        p
    }

    fn post(&self, what: &str, wait: u32, ttl: i64, body: &[u8]) -> Answer {
        let host = self.relay.url.strip_prefix("http://").unwrap();
        let mut s = TcpStream::connect(host).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(40))).unwrap();
        let (room, id) = (&self.relay.room, device_id(&self.key.public));
        let head = format!(
            "POST /v1/room/{room}/{what}?wait={wait} HTTP/1.0\r\nHost: {host}\r\nX-Device: {id}\r\nAuthorization: Bearer {}\r\n\
             X-Ttl: {ttl}\r\nX-Ack: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            self.relay.token,
            self.ack,
            body.len()
        );
        s.write_all(head.as_bytes()).unwrap();
        s.write_all(body).unwrap();
        let mut all = Vec::new();
        s.read_to_end(&mut all).unwrap();
        let cut = all.windows(4).position(|w| w == b"\r\n\r\n").expect("an HTTP answer") + 4;
        let head = String::from_utf8_lossy(&all[..cut]).to_lowercase();
        assert!(!head.contains("transfer-encoding: chunked"), "{head}");
        Answer { status: head[9..12].parse().unwrap(), online: head.contains("x-laptop: online"), body: all[cut..].to_vec() }
    }

    fn sealed(&self, msg: ToLaptop, at: i64, ttl: i64) -> Vec<u8> {
        seal(&self.key.private, &self.laptop, &Letter { at, ttl, msg }).unwrap()
    }

    /// Everything waiting for the phone, after waiting up to `wait` seconds for something.
    fn mail(&mut self, wait: u32) -> Vec<ToPhone> {
        let a = self.post("mail", wait, 600, &[]);
        self.read(a)
    }

    /// Waits until a message that `want` accepts arrives, dropping others.
    fn wait_for(&mut self, want: impl Fn(&ToPhone) -> bool) -> ToPhone {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(15) {
            if let Some(m) = self.mail(5).into_iter().find(|m| want(m)) {
                return m;
            }
        }
        panic!("never arrived");
    }

    fn letter(&self, id: &str, text: &str, at: i64, ttl: i64) -> Vec<u8> {
        let msg = ToLaptop::Do { id: id.into(), at, text: text.into(), chat: false };
        seal(&self.key.private, &self.laptop, &Letter { at, ttl, msg }).unwrap()
    }

    fn read(&mut self, a: Answer) -> Vec<ToPhone> {
        assert_eq!(a.status, 200);
        let mail = unpack(&a.body).unwrap();
        self.ack = mail.iter().map(|m| m.0).max().unwrap_or(0).max(self.ack);
        mail.iter().map(|m| open::<ToPhone>(&self.key.private, &self.laptop, m.1).unwrap().msg).collect()
    }

    /// Sends a command and waits for its answer.
    fn ask(&mut self, sealed: &[u8]) -> (bool, String) {
        let a = self.post("mail", 20, 600, sealed);
        assert!(a.online, "the relay says the laptop is offline");
        let results = |m: &Vec<ToPhone>| m.iter().any(|m| matches!(m, ToPhone::Result { .. }));
        let mut m = self.read(a);
        let t = Instant::now();
        while !results(&m) && t.elapsed() < Duration::from_secs(20) {
            let a = self.post("mail", 10, 600, &[]);
            m.extend(self.read(a));
        }
        // The reminders may come along when they changed.
        m.retain(|m| !matches!(m, ToPhone::Reminders { .. }));
        match &m[..] {
            [ToPhone::Result { ok, msg, .. }] => (*ok, msg.clone()),
            m => panic!("{m:?}"),
        }
    }
}

#[test]
fn command_and_answer() {
    let Some(url) = relay() else { return };
    let l = laptop("r-command", &url);
    let mut p = Phone::new(&l, "Away");
    let m = p.letter("1", "volume 41", now(), 600);
    assert!(!m.windows(6).any(|w| w == b"volume"), "the relay cannot read it");
    assert_eq!(p.ask(&m), (true, "[dry run] volume 0.41".into()));
    for i in 0..3 {
        let t = Instant::now();
        assert!(p.ask(&p.letter(&format!("t{i}"), "volume 40", now(), 600)).0);
        eprintln!("there and back: {} ms", t.elapsed().as_millis());
    }
    assert!(l.log().contains("\"source\":\"phone:Away ("));
    // An answer is removed once the phone has confirmed it.
    let a = p.post("mail", 0, 600, &[]);
    assert!(p.read(a).is_empty());
}

#[test]
fn replayed_stale_and_early_commands_do_not_run() {
    let Some(url) = relay() else { return };
    let l = laptop("r-replay", &url);
    let mut p = Phone::new(&l, "Phone");
    let m = p.letter("once", "volume 42", now(), 600);
    assert!(p.ask(&m).0);
    p.ask(&m);
    // The same command on the local network counts as the same one.
    let mut c = Conn::open(connect(p.port), &p.key.private, &p.laptop).unwrap();
    assert!(result(c.ask(&ToLaptop::Do { id: "once".into(), at: 0, text: "volume 42".into(), chat: false })).0);
    assert_eq!(l.log().matches("volume 0.42").count(), 1);
    assert_eq!(l.log().matches("already used").count(), 2);

    let late = p.letter("late", "volume 43", now() - 3 * 3600, 600);
    assert!(p.ask(&late).1.starts_with("Expired"));
    // The phone cannot ask for more time than the laptop allows.
    let greedy = p.letter("greedy", "volume 43", now() - 700, 100_000);
    assert!(p.ask(&greedy).1.starts_with("Expired"));
    let early = p.letter("early", "volume 43", now() + 3600, 600);
    assert!(p.ask(&early).1.contains("clock is ahead"));
    assert!(!l.log().contains("volume 0.43"));
    assert!(l.log().contains("rejected: expired") && l.log().contains("rejected: sent in the future"));
}

#[test]
fn while_the_laptop_is_off() {
    let Some(url) = relay() else { return };
    let l = laptop("r-off", &url);
    let mut p = Phone::new(&l, "Phone");
    l.cli(&["stop"]);
    until("offline", || !p.post("mail", 0, 600, &[]).online);
    let t = Instant::now();
    let a = p.post("mail", 20, 1, &p.letter("gone", "volume 44", now(), 1));
    assert!(!a.online && a.status == 200 && t.elapsed() < Duration::from_secs(3), "told at once");
    p.post("mail", 0, 600, &p.letter("kept", "volume 45", now(), 600));
    std::thread::sleep(Duration::from_millis(2500));
    assert!(l.cli(&["start"]).contains("Started"));
    let a = p.post("mail", 20, 600, &[]);
    assert_eq!(p.read(a), [ToPhone::Result { id: "kept".into(), ok: true, msg: "[dry run] volume 0.45".into(), ask: None }]);
    assert!(!l.log().contains("volume 0.44") && !l.log().contains("volume 44"), "the relay dropped it, the laptop never saw it");
}

#[test]
fn revoked_phone_is_out() {
    let Some(url) = relay() else { return };
    let l = laptop("r-revoke", &url);
    let lost = Phone::new(&l, "Lost");
    let mut kept = Phone::new(&l, "Kept");
    // Waiting on the relay at the moment it is revoked.
    l.cli(&["revoke", "Lost"]);
    until("locked out", || lost.post("mail", 0, 600, &[]).status == 401);
    assert_eq!(lost.post("mail", 0, 600, &lost.letter("x", "volume 46", now(), 600)).status, 401);
    let m = kept.letter("y", "volume 47", now(), 600);
    assert!(kept.ask(&m).0);
    assert!(!l.log().contains("volume 0.46"));
    // Also when it was the last one, after which the laptop hangs up.
    l.cli(&["revoke", "Kept"]);
    until("locked out", || kept.post("mail", 0, 600, &[]).status == 401);
    until("hung up", || l.cli(&["status"]).contains("Relay: off"));
}

#[test]
fn strangers_get_nothing() {
    let Some(url) = relay() else { return };
    let l = laptop("r-stranger", &url);
    let mut p = Phone::new(&l, "Phone");
    let token = std::mem::replace(&mut p.relay.token, hex(&linkagent_core::random()));
    assert_eq!(p.post("mail", 0, 600, &[]).status, 401);
    p.relay.token = token;
    assert_eq!(p.post("push", 0, 600, b"https://example.com/steal").status, 400);
    assert_eq!(p.post("mail", 0, 600, &vec![0; 70_000]).status, 413);
    // The relay itself, or someone who broke into it, makes something up.
    p.post("mail", 0, 600, &[7; 200]);
    until("rejected", || l.log().contains("rejected: not sealed by that phone"));
    let m = p.letter("z", "volume 48", now(), 600);
    assert!(p.ask(&m).0, "still works");

    let wrong = Laptop::with(
        "r-wrong",
        &[("config.json", r#"{"lan_port":0}"#), ("relay.json", &format!(r#"{{"url":"{url}","key":"no"}}"#))],
    );
    wrong.paired("Phone");
    until("refused", || wrong.cli(&["status"]).contains("Relay: refused the key"));
}

#[test]
fn message_to_the_phone() {
    let Some(url) = relay() else { return };
    let l = laptop("r-tell", &url);
    let mut p = Phone::new(&l, "Phone");
    assert_eq!(l.cli(&["tell", "dinner is ready"]).trim(), "Sent to Phone");
    let a = p.post("mail", 10, 600, &[]);
    let m = p.read(a);
    assert!(matches!(&m[..], [ToPhone::Notice { text, .. }] if text == "dinner is ready"), "{m:?}");
}

/// The network goes away and comes back.
#[test]
fn reconnects() {
    let Some(url) = relay() else { return };
    let target = url.strip_prefix("http://").unwrap().to_string();
    let wire = TcpListener::bind("127.0.0.1:0").unwrap();
    let through = format!("http://{}", wire.local_addr().unwrap());
    let open: Arc<Mutex<Vec<TcpStream>>> = Default::default();
    let keep = open.clone();
    std::thread::spawn(move || {
        for a in wire.incoming().flatten() {
            let Ok(b) = TcpStream::connect(&target) else { continue };
            for (mut from, mut to) in
                [(a.try_clone().unwrap(), b.try_clone().unwrap()), (b.try_clone().unwrap(), a.try_clone().unwrap())]
            {
                std::thread::spawn(move || {
                    let _ = std::io::copy(&mut from, &mut to);
                    let _ = to.shutdown(Shutdown::Both);
                });
            }
            keep.lock().unwrap().extend([a, b]);
        }
    });
    let l = laptop("r-cut", &through);
    let mut p = Phone::new(&l, "Phone");
    p.relay.url = url;
    for s in open.lock().unwrap().drain(..) {
        let _ = s.shutdown(Shutdown::Both);
    }
    until("noticed", || !l.cli(&["status"]).contains("Relay: connected"));
    until("back", || l.cli(&["status"]).contains("Relay: connected"));
    let m = p.letter("after", "volume 49", now(), 600);
    assert!(p.ask(&m).0);
}

/// Scenario 1 through the relay: made on the laptop, the phone gets it pushed; dismissed on the laptop,
/// the phone is told; and a change from the phone may arrive late, unlike a command.
#[test]
fn reminders_both_ways() {
    let Some(url) = relay() else { return };
    let l = laptop("r-rem", &url);
    let mut p = Phone::new(&l, "Phone");
    l.cli(&["remind", "in 2 seconds", "food"]);
    let list = |m: &ToPhone| matches!(m, ToPhone::Reminders { list, .. } if list.iter().any(|r| r.text == "food"));
    let ToPhone::Reminders { list, .. } = p.wait_for(list) else { unreachable!() };
    let due = list[0].due;
    let n = l.rings("food");
    if press(n, "done") {
        let rid = list[0].id.clone();
        assert_eq!(p.wait_for(|m| matches!(m, ToPhone::Dismiss { .. })), ToPhone::Dismiss { rid, due });
    }

    let r = Reminder { id: "late1".into(), text: "made offline".into(), due: now() + 7200, rule: None, ring: false };
    let late = p.sealed(ToLaptop::Rem { id: "m1".into(), change: Change::Add { r } }, now() - 20 * 3600, 86400);
    let r = p.ask(&late);
    assert!(r.0, "a reminder change keeps for a day: {r:?}");
    let list = l.cli(&["reminders"]);
    assert!(list.contains("made offline"), "{r:?} {list} {}", l.log());
    let cmd = p.letter("m2", "volume 50", now() - 20 * 3600, 86400);
    assert!(p.ask(&cmd).1.starts_with("Expired"), "a command does not");
}

/// Scenario 14: the phone is anywhere, rings, and is stopped from the laptop.
#[test]
fn find_my_phone() {
    let Some(url) = relay() else { return };
    let l = laptop("relay-find", &url);
    let mut p = Phone::new(&l, "Note");
    assert!(l.cli(&["do", "find my phone"]).contains("Asked Note to ring"));
    let act = |m: ToPhone| match m {
        ToPhone::Act { act, ring, .. } => (act, ring),
        m => panic!("{m:?}"),
    };
    assert_eq!(act(p.wait_for(|m| matches!(m, ToPhone::Act { .. }))), (PhoneAct::Find, String::new()));
    let ringing = p.sealed(
        ToLaptop::Ringing { id: "f1".into(), name: "Find my phone".into(), kind: Default::default(), snooze: false, pause: false },
        now(),
        60,
    );
    // Sent twice, as a dishonest relay could: one notification.
    p.post("mail", 0, 60, &ringing);
    p.post("mail", 0, 60, &ringing);
    until("notification", || l.output().contains("Ringing on Note: Find my phone"));
    assert!(l.cli(&["do", "stop alarm"]).contains("Told the phone to stop"));
    assert_eq!(act(p.wait_for(|m| matches!(m, ToPhone::Act { .. }))), (PhoneAct::Stop, "f1".into()));
    p.post("mail", 0, 60, &p.sealed(ToLaptop::Quiet { id: "f1".into() }, now(), 60));
    until("closed", || l.output().contains("close notification"));
    p.post("mail", 0, 60, &ringing);
    // Old news is ignored.
    p.post("mail", 0, 60, &p.sealed(ToLaptop::Said { id: "s0".into(), text: "old".into() }, now() - 500, 600));
    p.post("mail", 0, 60, &p.sealed(ToLaptop::Said { id: "s1".into(), text: "It vibrates now".into() }, now(), 60));
    until("said", || l.output().contains("Note: It vibrates now"));
    assert_eq!(l.output().matches("Ringing on Note").count(), 1);
    assert!(!l.output().contains("Note: old"));
}
