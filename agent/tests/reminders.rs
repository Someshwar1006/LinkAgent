//! Reminders shared with a simulated phone on the local network. The laptop's notifications are pretend
//! ones (dry run), numbered and printed to its log.
mod common;
use common::*;
use linkagent_core::client::Conn;
use linkagent_core::remind::{Change, Reminder};
use linkagent_core::{Pair, PairCode, ToLaptop, ToPhone};
use std::time::Duration;

struct Phone {
    key: Pair,
    code: PairCode,
    n: u32,
}

impl Phone {
    fn new(l: &Laptop) -> Phone {
        let (key, code) = l.paired("Phone");
        Phone { key, code, n: 0 }
    }

    fn send(&mut self, m: ToLaptop) -> ToPhone {
        let mut c = Conn::open(connect(self.code.port), &self.key.private, &self.code.laptop).unwrap();
        c.ask(&m).unwrap()
    }

    fn change(&mut self, change: Change) -> (bool, String) {
        self.n += 1;
        match self.send(ToLaptop::Rem { id: format!("r{}", self.n), change }) {
            ToPhone::Result { ok, msg, .. } => (ok, msg),
            m => panic!("{m:?}"),
        }
    }

    fn list(&mut self) -> (i64, Vec<Reminder>) {
        match self.send(ToLaptop::Sync { id: "s".into() }) {
            ToPhone::Reminders { rev, list, .. } => (rev, list),
            m => panic!("{m:?}"),
        }
    }
}

fn reminder(id: &str, text: &str, due: i64) -> Reminder {
    Reminder { id: id.into(), text: text.into(), due, rule: None, ring: false }
}

/// Scenario 1, the laptop's half: made on the phone, rings on the laptop, dismissed on the phone.
#[test]
fn made_and_dismissed_on_the_phone() {
    let l = Laptop::start("rem-phone");
    let mut p = Phone::new(&l);
    let due = now() + 6;
    let (ok, msg) = p.change(Change::Add { r: reminder("a1", "take the food out", due) });
    assert!(ok && msg.starts_with("Reminder set for"), "{msg}");
    let (rev, list) = p.list();
    assert_eq!(list, [reminder("a1", "take the food out", due)]);
    let n = l.rings("take the food out");
    assert!(p.list().0 > rev, "firing changed the list");
    assert!(p.list().1.is_empty());
    assert_eq!(p.change(Change::Done { rid: "a1".into(), due }), (true, "Dismissed: take the food out".into()));
    until("closed", || l.output().contains(&format!("close notification {n}")));
}

#[test]
fn dismissed_on_the_phone_before_the_laptop_rings() {
    let l = Laptop::start("rem-early");
    let mut p = Phone::new(&l);
    let due = now() + 8;
    p.change(Change::Add { r: reminder("b1", "early", due) });
    assert!(p.change(Change::Done { rid: "b1".into(), due }).0);
    std::thread::sleep(Duration::from_secs(10));
    assert!(!l.output().contains("Reminder: early"));
}

#[test]
fn snoozed_on_the_phone() {
    let l = Laptop::start("rem-snooze");
    let mut p = Phone::new(&l);
    let due = now() + 1;
    p.change(Change::Add { r: reminder("c1", "tea", due) });
    let n = l.rings("tea");
    let again = now() + 6;
    let (ok, msg) = p.change(Change::Snooze { rid: "c1".into(), due, until: again });
    assert!(ok && msg.starts_with("Snoozed until"), "{msg}");
    until("closed", || l.output().contains(&format!("close notification {n}")));
    assert_eq!(p.list().1, [reminder(&format!("c1-{due}"), "tea", again)]);
    until("again", || l.output().matches("Reminder: tea").count() == 2);
}

/// Scenario 15 through the phone: same time, one repeating, one cancelled; and late or repeated copies.
#[test]
fn same_time_cancelled_and_late_copies() {
    let l = Laptop::start("rem-same");
    let mut p = Phone::new(&l);
    let due = now() + 8;
    p.change(Change::Add { r: reminder("d1", "one", due) });
    p.change(Change::Add { r: reminder("d2", "two", due) });
    assert_eq!(p.change(Change::Cancel { rid: "d2".into() }), (true, "Cancelled: two".into()));
    assert_eq!(p.change(Change::Add { r: reminder("d2", "two", due) }), (true, "Already known here.".into()), "late copy");
    assert_eq!(p.change(Change::Add { r: reminder("d3", "long ago", now() - 3600) }).1, "Already known here.");
    for r in [Reminder { id: "ü".into(), ..reminder("x", "bad", due) }, Reminder { due: i64::MAX, ..reminder("x", "bad", due) }]
    {
        assert_eq!(p.change(Change::Add { r }), (false, "That reminder is not valid.".into()));
    }
    assert!(l.cli(&["do", "remind me every day at 23:59 to stretch"]).contains("Reminder set"));
    l.rings("one");
    std::thread::sleep(Duration::from_secs(1));
    let out = l.output();
    assert_eq!((out.matches("Reminder: one").count(), out.matches("Reminder: two").count()), (1, 0));
    assert!(!out.contains("long ago"));
    let list = p.list().1;
    assert!(list.len() == 1 && list[0].text == "stretch" && list[0].rule.is_some(), "{list:?}");
}

/// Dismissed on the laptop: the phones are told (through the relay; see relay.rs), and the store moves on.
#[test]
fn done_on_the_laptop() {
    let l = Laptop::start("rem-laptop");
    l.cli(&["remind", "in 1 second", "stand up"]);
    let n = l.rings("stand up");
    if press(n, "snooze") {
        until("snoozed", || l.log().contains("snoozed 10 min"));
        assert!(l.cli(&["reminders"]).contains("stand up"));
    }
}

/// Scenario 16: a repeating reminder keeps its wall-clock time when the time zone changes.
#[test]
fn time_zone_change() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("tz");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let zone = |name: &str| {
        let tmp = dir.join("new");
        std::os::unix::fs::symlink(format!("/usr/share/zoneinfo/{name}"), &tmp).unwrap();
        std::fs::rename(&tmp, dir.join("localtime")).unwrap();
    };
    zone("Asia/Kolkata");
    let tz = dir.join("localtime").display().to_string();
    let l = Laptop::with_env("rem-tz", &[("config.json", r#"{"lan_port":0}"#)], &[("TZ", &tz)]);
    l.cli(&["remind", "every day 07:30", "walk"]);
    let before = l.cli(&["reminders"]);
    assert!(before.contains("at 07:30"), "{before}");
    zone("America/New_York");
    until("noticed", || l.log().contains("time zone changed"));
    assert!(l.log().contains("now America/New_York, 1 repeating reminders moved"), "{}", l.log());
    let after = l.cli(&["reminders"]);
    assert!(after.contains("at 07:30"), "{after}");
    let store = std::fs::read_to_string(l.home.join("data/reminders.jsonl")).unwrap();
    assert!(store.contains(r#""ev":"due""#), "moved to 07:30 New York time: {store}");
}

/// The laptop rings first and its new list reaches the phone before the phone's own alarm: the phone must
/// still learn that there was something to ring, until somebody dismisses it.
#[test]
fn rung_until_dismissed() {
    let l = Laptop::start("rem-rung");
    let mut p = Phone::new(&l);
    let due = now() + 3;
    p.change(Change::Add { r: reminder("e1", "oven", due) });
    l.rings("oven");
    let rung = |p: &mut Phone| match p.send(ToLaptop::Sync { id: "s".into() }) {
        ToPhone::Reminders { rung, .. } => rung,
        m => panic!("{m:?}"),
    };
    until("logged", || l.log().contains(r#""result":"fired""#));
    assert_eq!(rung(&mut p), [reminder("e1", "oven", due)]);
    p.change(Change::Done { rid: "e1".into(), due });
    assert!(rung(&mut p).is_empty());
}
