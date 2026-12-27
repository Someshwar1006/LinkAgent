//! A phone whose app Android has put to sleep, and the debugging service that still reaches it.
mod common;
use common::*;
use linkagent_core::chat::Phone as State;
use linkagent_core::client::Conn;
use linkagent_core::{ToLaptop, ToPhone};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Sender};
use std::thread;
use std::time::Duration;

fn question(s: &mut TcpStream) -> Option<String> {
    let mut b = [0; 4];
    s.read_exact(&mut b).ok()?;
    let mut t = vec![0; usize::from_str_radix(std::str::from_utf8(&b).ok()?, 16).ok()?];
    s.read_exact(&mut t).ok()?;
    s.write_all(b"OKAY").ok()?;
    String::from_utf8(t).ok()
}

/// Pretends to be adb with two phones on the Wi-Fi. Only the second one has the app. Says what is done on that, and the other
/// one is only ever asked who it is.
fn adb(said: Sender<String>) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    thread::spawn(move || {
        for s in l.incoming() {
            let (mut s, said) = (s.unwrap(), said.clone());
            thread::spawn(move || {
                let what = question(&mut s)?;
                if what == "host:track-devices" {
                    let list = "127.0.0.1:3333\tdevice\n127.0.0.1:4444\tdevice\n";
                    s.write_all(format!("{:04x}{list}", list.len()).as_bytes()).ok()?;
                    thread::sleep(Duration::from_secs(60));
                } else {
                    let (ask, mine) = (question(&mut s)?, what == "host:transport:127.0.0.1:4444");
                    if ask.starts_with("shell:getprop ro.serialno") {
                        s.write_all(if mine { b"MINE\npackage:/data/app/base.apk\n" } else { b"SPARE\n" }).ok()?;
                        return Some(());
                    }
                    said.send(if mine { ask } else { format!("on the wrong phone: {ask}") }).ok()?;
                    s.write_all(b"Broadcast completed").ok()?;
                }
                Some(())
            });
        }
    });
    port
}

#[test]
fn wakes_a_phone_that_android_put_to_sleep() {
    let (tx, rx) = channel();
    let port = adb(tx).to_string();
    let l = Laptop::with_env("adb", &[("config.json", r#"{"lan_port":0}"#)], &[("ANDROID_ADB_SERVER_PORT", &port)]);
    let (key, code) = l.paired("Note");
    let ask = |since| {
        let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
        let phone = State { battery: Some(50), ..Default::default() };
        match c.ask(&ToLaptop::Chat { id: "w".into(), since, wait: false, hold: 0, calm: false, phone }).unwrap() {
            ToPhone::Chat { news, .. } => news,
            m => panic!("{m:?}"),
        }
    };
    let rev = ask(0).rev;
    while rx.try_recv().is_ok() {}
    until("asleep", || l.cli(&["status"]).contains("Note: connected, asleep until there is something for it, battery 50%"));
    assert!(l.cli(&["tell", "Dinner is ready"]).contains("Sent to Note"));
    let line = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(line.starts_with("shell:am broadcast") && line.contains("app.linkagent/.WakeReceiver"), "{line}");
    assert_eq!(ask(rev).lines.last().unwrap().text, "Dinner is ready");
    // One that does not come although it was woken is really gone.
    until("asleep again", || l.cli(&["status"]).contains("asleep until"));
    assert!(l.cli(&["do", "find my phone"]).contains("Note is ringing"));
    rx.recv_timeout(Duration::from_secs(5)).unwrap();
    until("gone", || l.cli(&["status"]).contains("Note: not connected"));
    assert!(l.cli(&["tell", "Hello?"]).contains("as soon as it is back"));
}
