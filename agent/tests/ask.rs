//! Other programs on the laptop, such as scripts and AI agents, talk to the person through the phone.
mod common;
use common::*;
use linkagent_core::client::Conn;
use linkagent_core::{ToLaptop, ToPhone};
use std::process::{Output, Stdio};
use std::time::{Duration, Instant};

fn news(c: &mut Conn, since: u64) -> linkagent_core::chat::News {
    let m = ToLaptop::Chat { id: "n".into(), since, wait: since > 0, hold: 10, calm: false, phone: Default::default() };
    match c.ask(&m).unwrap() {
        ToPhone::Chat { news, .. } => news,
        m => panic!("{m:?}"),
    }
}

fn said(o: Output) -> (bool, String) {
    (o.status.success(), String::from_utf8(o.stdout).unwrap().trim().to_string())
}

#[test]
fn a_question_from_another_program() {
    let l = Laptop::start("ask");
    // Nobody could answer.
    assert!(l.cli(&["ask", "Deploy it?", "Yes", "No"]).contains("No phone is paired"));
    let (key, code) = l.paired("Note");
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    let mut rev = news(&mut c, 0).rev;
    let ask = |args: &[&str]| l.cmd(args).stdout(Stdio::piped()).spawn().unwrap();
    for (n, want) in [(Some(1), (true, "Not today")), (None, (false, "Not now"))] {
        let who = ask(&["ask", "--from", "Builder", "Deploy it?", "Yes", "Not today"]);
        let line = loop {
            let m = news(&mut c, rev);
            rev = m.rev;
            if let Some(l) = m.lines.into_iter().find(|l| l.ask.is_some()) {
                break l;
            }
        };
        let q = line.ask.unwrap();
        assert_eq!((line.from.as_str(), line.text.as_str(), q.options.as_slice()), ("Builder", "Deploy it?", ["Yes".to_string(), "Not today".into()].as_slice()));
        assert!((590..=600).contains(&(q.until - now())), "ten minutes");
        let m = ToLaptop::Pick { id: format!("p{n:?}"), ask: q.id.clone(), n, chat: true };
        assert_eq!(result(c.ask(&m)), (true, "Builder has your answer.".into()));
        assert_eq!(said(who.wait_with_output().unwrap()), (want.0, want.1.into()));
        let m = news(&mut c, rev);
        rev = m.rev;
        let line = m.lines.last().unwrap();
        assert_eq!((line.ask.is_some(), line.picked.as_deref()), (false, Some(want.1)));
        // Only once.
        let again = ToLaptop::Pick { id: format!("q{n:?}"), ask: q.id, n, chat: false };
        assert!(result(c.ask(&again)).1.contains("no longer open"));
    }
    // Nobody answers, and a program that asked ends before anybody does.
    let start = Instant::now();
    let (late, mut gone) = (ask(&["ask", "Still there?", "Yes", "--wait", "0"]), ask(&["ask", "And now?", "Yes"]));
    let mut open = Vec::new();
    while open.len() < 2 {
        let m = news(&mut c, rev);
        rev = m.rev;
        open.extend(m.lines.into_iter().filter_map(|l| Some((l.text, l.ask?.id))));
    }
    gone.kill().unwrap();
    gone.wait().unwrap();
    let line = news(&mut c, rev).lines.pop().unwrap();
    assert_eq!((line.text.as_str(), line.ask.is_some(), line.picked.as_deref()), ("And now?", false, Some("No longer needed")));
    let id = open.iter().find(|o| o.0 == "And now?").unwrap().1.clone();
    assert!(result(c.ask(&ToLaptop::Pick { id: "g".into(), ask: id, n: Some(0), chat: false })).1.contains("no longer open"));
    assert_eq!(said(late.wait_with_output().unwrap()), (false, "No answer in time".into()));
    assert!(start.elapsed() < Duration::from_secs(15));
    // Too many answers to choose from, or none.
    assert!(l.cli(&["ask", "Which?", "1", "2", "3", "4", "5", "6", "7"]).contains("one to six answers"));
    assert!(l.cli(&["ask", "Which?"]).contains("linkagent ask"));
}

#[test]
fn a_message_waits_for_the_phone() {
    let l = Laptop::start("later");
    let (key, code) = l.paired("Note");
    assert_eq!(said(l.cmd(&["tell", "--from", "Builder", "All", "tests", "pass"]).output().unwrap()), (true, "Your phone is not connected right now. It shows there as soon as it is back.".into()));
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    let last = news(&mut c, 0).lines.pop().unwrap();
    assert_eq!((last.from.as_str(), last.text.as_str()), ("Builder", "All tests pass"));
    assert_eq!(l.cli(&["tell", "And", "now"]).trim(), "Sent to Note");
}
