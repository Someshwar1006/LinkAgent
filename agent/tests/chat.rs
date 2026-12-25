//! The conversation that the phone and the widget share, and downloads.
mod common;
use common::*;
use linkagent_core::chat::{Card, JobAct, Line, News, Phase, State};
use linkagent_core::client::Conn;
use linkagent_core::{random, Pair, PairCode, PhoneAct, ToLaptop, ToPhone};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

struct Phone {
    c: Conn,
    n: u32,
    rev: u64,
}

impl Phone {
    fn new(l: &Laptop, name: &str) -> Phone {
        let (key, code) = l.paired(name);
        Phone::open(&key, &code)
    }
    fn open(key: &Pair, code: &PairCode) -> Phone {
        Phone { c: Conn::open(connect(code.port), &key.private, &code.laptop).unwrap(), n: 0, rev: 0 }
    }
    fn say(&mut self, text: &str) -> (bool, String) {
        self.n += 1;
        let id = format!("m{}", self.n);
        result(self.c.ask(&ToLaptop::Do { id, at: 0, text: text.into(), chat: true }))
    }
    fn news(&mut self, wait: bool) -> News {
        let m = ToLaptop::Chat { id: "n".into(), since: self.rev, wait, hold: 0, calm: false, phone: Default::default() };
        match self.c.ask(&m).unwrap() {
            ToPhone::Chat { news, .. } => {
                self.rev = news.rev;
                news
            }
            m => panic!("{m:?}"),
        }
    }
    /// The first of the laptop's jobs.
    fn job(&mut self) -> String {
        self.rev = 0;
        self.news(false).jobs.unwrap()[0].id.clone()
    }
    /// Listens until a line fits.
    fn line(&mut self, fits: impl Fn(&Line) -> bool) -> Line {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(20) {
            if let Some(l) = self.news(true).lines.into_iter().find(|l| fits(l)) {
                return l;
            }
        }
        panic!("that line never came");
    }
}

/// Serves /slow.bin piece by piece, going on where the last download stopped, and 404 for the rest.
fn server(size: usize, pause: Duration) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming() {
            std::thread::spawn(move || {
                let mut s = s.unwrap();
                let mut b = [0; 4096];
                let n = s.read(&mut b).unwrap();
                let req = String::from_utf8_lossy(&b[..n]).to_lowercase();
                if !req.contains(" /slow.bin") {
                    let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    return;
                }
                let from: usize = req.split("range: bytes=").nth(1).and_then(|r| r.split('-').next()?.parse().ok()).unwrap_or(0);
                let head = match from {
                    0 => format!("HTTP/1.1 200 OK\r\nContent-Length: {size}"),
                    _ => format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{size}\r\nContent-Length: {}",
                        size - 1,
                        size - from
                    ),
                };
                if s.write_all(format!("{head}\r\nConnection: close\r\n\r\n").as_bytes()).is_err() || req.starts_with("head") {
                    return;
                }
                let all: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
                for part in all[from..].chunks(size / 40) {
                    if s.write_all(part).is_err() {
                        return;
                    }
                    std::thread::sleep(pause);
                }
            });
        }
    });
    port
}

fn with_home(name: &str) -> (Laptop, PathBuf) {
    let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-user"));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("Downloads")).unwrap();
    let l = Laptop::with_env(name, &[("config.json", r#"{"lan_port":0}"#)], &[("HOME", home.to_str().unwrap())]);
    (l, home)
}

#[test]
fn both_phones_see_one_conversation() {
    let l = Laptop::start("chat");
    let (mut a, mut b) = (Phone::new(&l, "A"), Phone::new(&l, "B"));
    assert!(a.news(false).lines.is_empty() && b.news(false).lines.is_empty());
    assert_eq!(a.say("volume 40"), (true, "[dry run] volume 0.40".into()));
    let mine = b.line(|l| l.me);
    assert_eq!((mine.text.as_str(), mine.from.as_str()), ("volume 40", "A"));
    b.rev = 0;
    let answer = b.line(|l| !l.me && l.state == State::Done);
    assert_eq!(answer.text, "[dry run] volume 0.40");
    // Commands from elsewhere, such as sliders, are not part of it.
    l.cli(&["do", "volume 20"]);
    result(a.c.ask(&say("volume 30")));
    b.rev = 0;
    assert_eq!(b.news(false).lines.len(), 2);

    // A question can be answered on the other phone, once.
    a.say("shut down");
    b.rev = 0;
    let ask = b.line(|l| l.ask.is_some()).ask.unwrap();
    let pick = |id: &str| ToLaptop::Pick { id: id.into(), ask: ask.id.clone(), n: Some(0), chat: true };
    assert!(result(b.c.ask(&pick("p1"))).0);
    assert!(!result(a.c.ask(&pick("p1"))).0);
    a.rev = 0;
    let l2 = a.news(false).lines;
    assert!(l2.iter().any(|l| l.picked.as_deref() == Some("Yes")), "{l2:?}");
    // The clipboard is not kept in it.
    result(a.c.ask(&ToLaptop::Clip { id: "x1".into(), text: "hunter2".into() }));
    a.say("get the clipboard");
    let file = std::fs::read_to_string(l.home.join("data/chat.jsonl")).unwrap();
    assert!(!file.contains("hunter2"), "{file}");
    // It survives a restart.
    l.cli(&["stop"]);
    l.cli(&["start"]);
    let file = std::fs::read_to_string(l.home.join("data/chat.jsonl")).unwrap();
    assert!(file.contains("volume 40"));
}

#[test]
fn listening_phone_rings_without_a_relay() {
    let l = Laptop::start("chat-find");
    let (key, code) = l.paired("Note");
    let mut p = Phone::open(&key, &code);
    p.news(false);
    std::thread::scope(|s| {
        let held = s.spawn(|| {
            let t = Instant::now();
            loop {
                let n = p.news(true);
                if !n.orders.is_empty() || t.elapsed() > Duration::from_secs(15) {
                    return n;
                }
            }
        });
        std::thread::sleep(Duration::from_millis(300));
        let r = l.cli(&["do", "find my phone"]);
        assert!(r.contains("Note is ringing"), "{r}");
        assert_eq!(held.join().unwrap().orders[0].act, PhoneAct::Find);
    });
    assert!(p.news(false).orders.is_empty(), "only once");
}

#[test]
fn downloads_pause_and_go_on() {
    let (l, home) = with_home("chat-load");
    let port = server(400_000, Duration::from_millis(100));
    let mut p = Phone::new(&l, "Phone");
    let r = p.say(&format!("download http://127.0.0.1:{port}/slow.bin"));
    assert_eq!(r, (true, "Downloading slow.bin to the laptop.".into()));
    let part = home.join("Downloads/slow.bin.part");
    until("some of it", || part.metadata().is_ok_and(|m| m.len() > 50_000));
    let (ok, msg) = p.say("shut down when the download is done");
    assert!(ok && msg.contains("shuts down once that is finished"), "{msg}");
    p.rev = 0;
    let n = p.news(false);
    assert!(n.after.contains("Shut down"));
    assert_eq!(n.jobs.unwrap()[0].total, 400_000);
    assert!(n.lines.iter().any(|l| matches!(&l.card, Some(Card::Jobs { ids }) if ids.len() == 1)));
    let job = p.job();
    assert!(result(p.c.ask(&ToLaptop::Job { id: "j".into(), job: job.clone(), act: JobAct::Pause })).0);
    assert!(result(p.c.ask(&ToLaptop::Job { id: "j".into(), job: job.clone(), act: JobAct::Resume })).0);
    assert!(!result(p.c.ask(&ToLaptop::Job { id: "j".into(), job: "x".into(), act: JobAct::Pause })).0);
    assert_eq!(p.say("pause the download"), (true, "Paused slow.bin.".into()));
    std::thread::sleep(Duration::from_millis(300));
    let size = part.metadata().unwrap().len();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(part.metadata().unwrap().len(), size, "paused");
    assert!(p.say("how is my download going").1.contains("paused at"));
    assert!(p.say("resume the download").0);
    p.line(|l| l.text.contains("I am shutting down in one minute"));
    let all = std::fs::read(home.join("Downloads/slow.bin")).unwrap();
    assert!(all.len() == 400_000 && all.iter().enumerate().all(|(i, b)| *b == (i % 251) as u8), "whole and in order");
    assert!(!part.exists());
    assert_eq!(p.say("keep it on").1, "Okay, it stays on.");
    assert!(!l.log().contains("[dry run] power"));

    p.say(&format!("download http://127.0.0.1:{port}/missing.bin"));
    let failed = p.line(|l| l.state == State::Failed);
    assert!(failed.text.contains("404"), "{}", failed.text);
    assert_eq!(std::fs::read_dir(home.join("Downloads")).unwrap().count(), 1, "nothing left behind");
}

#[test]
fn a_picture_of_the_screen() {
    let l = Laptop::start("chat-screen");
    let mut p = Phone::new(&l, "Phone");
    assert!(p.say("show my screen").0);
    p.rev = 0;
    let line = p.news(false).lines.into_iter().find(|l| l.card.is_some()).unwrap();
    let Some(Card::Picture { name, size, .. }) = line.card else { panic!() };
    let mut get = |name: &str| p.c.ask(&ToLaptop::Picture { id: "g".into(), name: name.into(), at: 0 }).unwrap();
    match get(&name) {
        ToPhone::Part { data, .. } => assert_eq!(linkagent_core::unbase64(&data).unwrap().len() as u64, size),
        m => panic!("{m:?}"),
    }
    std::fs::write(l.home.join("data/screenshots/other.jpg"), "private").unwrap();
    for bad in ["../identity.key", "other.jpg", "/etc/passwd", ""] {
        assert!(matches!(get(bad), ToPhone::Result { ok: false, .. }), "{bad}");
    }
}

#[test]
fn the_widget() {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        return eprintln!("skipped: no session bus");
    }
    let name = format!("app.linkagent.test{}", u32::from_le_bytes(random()[..4].try_into().unwrap()));
    let l = Laptop::with_env("chat-widget", &[("config.json", r#"{"lan_port":0}"#)], &[("LINKAGENT_BUS_NAME", &name)]);
    let call = |args: &[&str]| {
        let o = Command::new("busctl")
            .args(["--user", "--json=short", "call", &name, "/app/linkagent", "app.linkagent.Agent1"])
            .args(args)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice::<serde_json::Value>(&o.stdout).unwrap_or_default()
    };
    let state = |since: &str| {
        let text = call(&["State", "t", since])["data"][0].as_str().unwrap().to_string();
        serde_json::from_str::<serde_json::Value>(&text).unwrap()
    };
    let news = |since: &str| serde_json::from_value::<News>(state(since)["news"].clone()).unwrap();
    call(&["Say", "s", "volume 35"]);
    until("the answer", || news("0").lines.iter().any(|l| !l.me && l.text == "[dry run] volume 0.35"));
    assert_eq!(call(&["Run", "s", "volume 36"])["data"][1], "[dry run] volume 0.36");
    assert_eq!(news("0").lines.len(), 2);

    // KDE's own downloads, which busctl reports here and then is gone, like a desktop that restarts.
    let job = |phase: &str, percent: u8| {
        format!(r#"[{{"n":7,"name":"big.iso","by":"Chrome","phase":"{phase}","percent":{percent},"total":1000,"done":5}}]"#)
    };
    call(&["Jobs", "s", &job("running", 10)]);
    until("job", || news("0").jobs.is_some_and(|j| j.len() == 1 && j[0].phase == Phase::Running));
    call(&["Say", "s", "how is my download"]);
    until("progress", || news("0").lines.iter().any(|l| l.text.contains("big.iso is 10% done")));
    call(&["Jobs", "s", &job("done", 100)]);
    until("finished", || news("0").lines.iter().any(|l| l.text == "big.iso is finished."));
    let id = &news("0").jobs.unwrap()[0].id;
    call(&["Job", "ss", id, "pause"]);
    drop(l);
}
