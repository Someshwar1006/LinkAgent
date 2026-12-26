//! What the laptop does by itself, and what belongs to it.
mod common;
use common::*;
use linkagent_core::chat::News;
use linkagent_core::client::Conn;
use linkagent_core::{PhoneAct, ToLaptop, ToPhone};
use std::time::Duration;

fn news(c: &mut Conn, since: u64) -> News {
    let m = ToLaptop::Chat { id: "q".into(), since, wait: false, hold: 0, calm: false, phone: Default::default() };
    let ToPhone::Chat { news, .. } = c.ask(&m).unwrap() else { panic!() };
    news
}

#[test]
fn switches_quiet_and_ringing() {
    let l = Laptop::start("care");
    let (key, code) = l.paired("Note");
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    let n = news(&mut c, 0);
    let on = |n: &News, p: &str| n.auto.as_ref().unwrap().iter().find(|a| a.name == p).unwrap().on;
    assert!(on(&n, "codes") && n.auto.as_ref().unwrap().len() == 16);
    assert!(news(&mut c, n.rev).auto.is_none());
    // An app that has just started again has no list yet, although it knows the conversation.
    let phone = linkagent_core::chat::Phone { fresh: true, ..Default::default() };
    let ToPhone::Chat { news: again, .. } = c.ask(&ToLaptop::Chat { id: "q".into(), since: n.rev, wait: true, hold: 5, calm: false, phone }).unwrap() else { panic!() };
    assert!(again.auto.is_some() && again.jobs.is_some());

    // A code is ready to paste, unless that is switched off.
    let note = |id: &str, code: &str| ToLaptop::Note { id: id.into(), app: "a.b".into(), name: "Bank".into(), title: "Bank".into(), text: "Your code".into(), reply: false, code: Some(code.into()), at: 0 };
    assert!(result(c.ask(&note("1", "482913"))).0);
    assert!(l.output().contains("Bank: Bank. Code 482913 is copied") && !l.log().contains("482913"), "{}", l.output());
    assert!(l.cli(&["do", "auto codes off"]).contains("Copy one-time codes from the phone to this laptop is off."));
    assert!(!on(&news(&mut c, n.rev), "codes"));
    assert!(result(c.ask(&note("2", "771204"))).0);
    assert!(!l.output().contains("Code 771204"));
    assert!(l.cli(&["do", "what do you do by yourself"]).contains("✗ Copy one-time codes"));

    // On both, for as long as was said.
    let rev = news(&mut c, 0).rev;
    assert!(l.cli(&["do", "do not disturb for 1 hour"]).contains("Do not disturb for 1 hour, here and on the phone."));
    until("quiet", || l.output().contains("[dry run] quiet"));
    let n = news(&mut c, rev);
    assert!(n.orders.iter().any(|o| o.act == PhoneAct::QuietOn) && n.laptop.unwrap().quiet);
    assert!(l.cli(&["do", "dnd off"]).contains("Notifications show again"));
    until("loud", || l.output().contains("[dry run] loud"));
    assert!(news(&mut c, rev).orders.iter().any(|o| o.act == PhoneAct::QuietOff));

    assert!(l.cli(&["do", "ring my laptop"]).contains("The laptop is ringing."));
    assert!(l.output().contains("[dry run] ring") && l.output().contains("The phone is looking for this laptop"));
    assert!(l.cli(&["do", "stop ringing"]).contains("The laptop is quiet again."));
    std::thread::sleep(Duration::from_millis(50));
    assert!(!l.cli(&["do", "stop ringing"]).contains("quiet again"));
}

#[test]
fn lights_out_leaves_the_laptop_on() {
    let l = Laptop::start("lights");
    let (key, code) = l.paired("Note");
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    let out = |n: &News| n.laptop.as_ref().and_then(|x| x.lights.as_ref()).map(|x| x.out);
    assert_eq!(out(&news(&mut c, 0)), Some(false));
    assert!(l.cli(&["do", "lights out"]).contains("still on and unlocked"));
    assert!(l.output().contains("[dry run] screens off"));
    assert_eq!(out(&news(&mut c, 0)), Some(true));
    assert!(l.cli(&["do", "lights on"]).contains("lit again"));
    assert!(l.output().contains("[dry run] screens on") && !l.output().contains("[dry run] lock"));
    assert_eq!(out(&news(&mut c, 0)), Some(false));
    // Said, not done: this keyboard is only pretended.
    assert!(l.cli(&["do", "how do i take a screenshot"]).contains("Screenshot: Print."));
}
