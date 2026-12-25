//! A phone that stays connected while it is in a pocket.
mod common;
use common::*;
use linkagent_core::chat::{News, Phone as State};
use linkagent_core::client::Conn;
use linkagent_core::{device_id, Pair, PairCode, ToLaptop, ToPhone, KNOCK};
use std::net::UdpSocket;
use std::time::{Duration, Instant};

fn open(key: &Pair, code: &PairCode, port: u16) -> Conn {
    Conn::open(connect(port), &key.private, &code.laptop).unwrap()
}

/// Waits for news as the app does with its screen off.
fn wait(c: &mut Conn, since: u64, hold: u32, calm: bool, door: Option<u16>) -> News {
    let phone = State { battery: Some(64), door, ..Default::default() };
    match c.ask(&ToLaptop::Chat { id: "w".into(), since, wait: hold > 0, hold, calm, phone }).unwrap() {
        ToPhone::Chat { news, .. } => news,
        m => panic!("{m:?}"),
    }
}

#[test]
fn only_wakes_the_phone_for_what_matters() {
    let l = Laptop::start("calm");
    let (key, code) = l.paired("Note");
    let mut c = open(&key, &code, code.port);
    let rev = wait(&mut c, 0, 0, false, None).rev;
    std::thread::scope(|s| {
        let c = &mut c;
        let held = s.spawn(move || (wait(c, rev, 18, true, None), Instant::now()));
        until("connected", || l.cli(&["status"]).contains("Note: connected over the cable, battery 64%"));
        // Another device moves a slider, which the desktop shows. The phone sleeps on.
        assert!(l.cli(&["do", "volume 33"]).contains("33"));
        std::thread::sleep(Duration::from_millis(400));
        assert!(!held.is_finished());
        // Longer than a phone without patience would wait.
        std::thread::sleep(Duration::from_secs(13));
        assert!(!held.is_finished());
        assert!(l.cli(&["status"]).contains("Note: connected"), "still there while it waits");
        let asked = Instant::now();
        assert!(l.cli(&["tell", "Dinner is ready"]).contains("Sent to Note"));
        let (news, at) = held.join().unwrap();
        assert!(at - asked < Duration::from_secs(1));
        assert_eq!(news.lines.last().unwrap().text, "Dinner is ready");
        assert!(news.rev > rev);
    });
    let was = wait(&mut c, 0, 0, false, None);
    std::thread::scope(|s| {
        let (c, rev) = (&mut c, was.rev);
        let held = s.spawn(move || wait(c, rev, 18, true, None));
        std::thread::sleep(Duration::from_millis(200));
        assert!(l.cli(&["remind", "in 2h", "water the plants"]).contains("Reminder set"));
        assert!(held.join().unwrap().reminders > was.reminders, "the phone fetches the reminders at once");
    });
}

#[test]
fn a_phone_that_leaves() {
    let l = Laptop::start("leaves");
    let (key, code) = l.paired("Note");
    let mut c = open(&key, &code, code.port);
    let rev = wait(&mut c, 0, 0, false, None).rev;
    std::thread::scope(|s| {
        // Gone in the middle of waiting: the other end of the connection closes.
        let (tx, rx) = std::sync::mpsc::channel();
        let (key, code) = (&key, &code);
        s.spawn(move || {
            let stream = connect(code.port);
            tx.send(stream.try_clone().unwrap()).unwrap();
            let mut c = Conn::open(stream, &key.private, &code.laptop).unwrap();
            let phone = State::default();
            assert!(c.ask(&ToLaptop::Chat { id: "w".into(), since: rev, wait: true, hold: 60, calm: true, phone }).is_err());
        });
        let stream = rx.recv().unwrap();
        until("connected", || l.cli(&["status"]).contains("Note: connected"));
        std::thread::sleep(Duration::from_millis(300));
        stream.shutdown(std::net::Shutdown::Both).unwrap();
    });
    let t = Instant::now();
    until("noticed", || l.cli(&["status"]).contains("Note: not connected"));
    assert!(t.elapsed() > Duration::from_secs(8), "a short gap is no goodbye");
    assert!(l.cli(&["tell", "Hello?"]).contains("not connected right now"));
}

#[test]
fn knocks_after_a_restart() {
    let l = Laptop::start("knock");
    let (key, code) = l.paired("Note");
    let door = UdpSocket::bind("127.0.0.1:0").unwrap();
    door.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut c = open(&key, &code, code.port);
    wait(&mut c, 0, 0, false, Some(door.local_addr().unwrap().port()));
    assert!(l.cli(&["stop"]).contains("Stopped"));
    assert!(l.cli(&["start"]).contains("Started"));
    let mut b = [0; 200];
    let (n, from) = door.recv_from(&mut b).unwrap();
    let word = String::from_utf8(b[..n].to_vec()).unwrap();
    let port = l.port();
    assert_eq!(word, format!("{KNOCK} {} {port}", device_id(&code.laptop)));
    // Where it says it is, it is.
    assert!(from.ip().is_loopback());
    assert!(wait(&mut open(&key, &code, port), 0, 0, false, None).rev > 0);
}
