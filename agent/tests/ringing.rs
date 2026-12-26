//! Alarms on the phone, controlled from the laptop: scenarios 12 and 14, the laptop's side.
mod common;
use common::*;
use linkagent_core::client::Conn;
use linkagent_core::{Error, Kind, PhoneAct, ToLaptop, ToPhone};
use std::time::Instant;

fn ringing(id: &str, name: &str) -> ToLaptop {
    ToLaptop::Ringing { id: id.into(), name: name.into(), kind: Kind::Alarm, snooze: true, pause: false }
}

fn note(l: &Laptop, text: &str) -> u32 {
    let mut n = None;
    until(text, || {
        n = l.output().lines().find(|l| l.ends_with(&format!(": Ringing on Note: {text}"))).map(String::from);
        n.is_some()
    });
    n.unwrap().split_whitespace().nth(3).unwrap().trim_end_matches(':').parse().unwrap()
}

#[test]
fn stop_and_snooze_from_the_laptop() {
    let l = Laptop::start("ringing");
    let (key, code) = l.paired("Note");
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    assert!(l.cli(&["do", "stop alarm"]).contains("No phone has reported"));
    assert!(l.cli(&["do", "find my phone"]).contains("cannot reach your phone right now"), "honest about what is missing");
    assert!(l.log().lines().any(|l| l.contains("find my phone") && l.contains("\"ok\":false")), "also in the log: {}", l.log());

    std::thread::scope(|s| {
        // The phone's question is held until somebody decides.
        let held = s.spawn(|| c.ask(&ringing("a1", "Wake up")));
        note(&l, "Wake up");
        assert!(l.cli(&["do", "stop the alarm"]).contains("Told the phone to stop"));
        let r = held.join().unwrap();
        assert!(matches!(&r, Ok(ToPhone::Act { act: PhoneAct::Stop, ring, .. }) if ring == "a1"), "{r:?}");
    });
    c.ask(&ToLaptop::Quiet { id: "a1".into() }).unwrap();
    until("notification closed", || l.output().contains("[dry run] close notification"));
    assert!(l.cli(&["do", "stop alarm"]).contains("No phone has reported"));

    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some() {
        std::thread::scope(|s| {
            let held = s.spawn(|| c.ask(&ringing("a2", "Gym")));
            let n = note(&l, "Gym");
            // Listening for buttons starts right after the notification is shown.
            std::thread::sleep(WAIT / 4);
            press(n, "snooze");
            assert!(matches!(held.join().unwrap(), Ok(ToPhone::Act { act: PhoneAct::Snooze, .. })));
        });
    }

    // Nobody decides: the phone hears so before it gives up, and asks again without a second notification.
    let t = Instant::now();
    assert!(matches!(c.ask(&ringing("a3", "Tea")), Ok(ToPhone::Act { act: PhoneAct::Wait, .. })));
    assert!(t.elapsed().as_secs() < 18);
    l.cli(&["do", "snooze"]);
    assert!(matches!(c.ask(&ringing("a3", "Tea")), Ok(ToPhone::Act { act: PhoneAct::Snooze, .. })), "decided in between");
    assert_eq!(l.output().matches("Ringing on Note: Tea").count(), 1);

    // The agent stops while the phone waits: the connection ends, without the "refused" that means locked out.
    std::thread::scope(|s| {
        let held = s.spawn(|| c.ask(&ringing("a4", "Late")));
        note(&l, "Late");
        l.cli(&["stop"]);
        assert!(matches!(held.join().unwrap(), Err(Error::Io(_))));
    });
}

/// Scenario 11, the laptop's side.
#[test]
fn calls() {
    let l = Laptop::start("calls");
    let (key, code) = l.paired("Note");
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    // As the phone does: while nobody decides it asks again.
    fn stay(c: &mut Conn, m: &ToLaptop) -> Result<ToPhone, Error> {
        loop {
            match c.ask(m) {
                Ok(ToPhone::Act { act: PhoneAct::Wait, .. }) => {}
                r => return r,
            }
        }
    }
    let call = |id: &str, kind| ToLaptop::Ringing { id: id.into(), name: "Mum".into(), kind, snooze: false, pause: true };
    assert!(l.cli(&["do", "answer"]).contains("No phone has reported a call"));
    std::thread::scope(|s| {
        let held = s.spawn(|| stay(&mut c, &call("c1", Kind::Call)));
        until("call shown", || l.output().contains(": Call on Note: Mum"));
        assert!(l.cli(&["do", "stop alarm"]).contains("No phone has reported"), "a call is not an alarm");
        assert!(l.cli(&["do", "answer the call"]).contains("Told the phone to answer"));
        assert!(matches!(held.join().unwrap(), Ok(ToPhone::Act { act: PhoneAct::Answer, .. })));
    });
    c.ask(&ToLaptop::Quiet { id: "c1".into() }).unwrap();
    std::thread::scope(|s| {
        let held = s.spawn(|| stay(&mut c, &call("c1-on", Kind::Talking)));
        until("talking", || l.output().contains(": On a call, on Note: Mum, since "));
        assert!(l.output().contains("The sound stays on the phone."));
        assert!(l.cli(&["do", "answer"]).contains("No phone has reported a call"));
        assert!(l.cli(&["do", "hang up"]).contains("Told the phone to end the call"));
        let r = held.join().unwrap();
        assert!(matches!(r, Ok(ToPhone::Act { act: PhoneAct::Reject, .. })), "{r:?}");
    });
    c.ask(&ToLaptop::Quiet { id: "c1-on".into() }).unwrap();
    until("logged", || l.log().contains("call with Mum ended after 0 min"));
}
