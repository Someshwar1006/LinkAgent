//! What the laptop shows and plays of the phone, and the phone of the laptop.
mod common;
use common::*;
use linkagent_core::client::Conn;
use linkagent_core::chat::Card;
use linkagent_core::{base64, Error, Kind, PhoneApp, ToLaptop, ToPhone};
use std::io::Write;
use std::sync::mpsc;
use std::time::Duration;

fn note(id: &str, title: &str, code: Option<&str>) -> ToLaptop {
    ToLaptop::Note {
        id: id.into(),
        app: "com.example.chat".into(),
        name: "Chat".into(),
        title: title.into(),
        text: "Are you <b>there</b>?\nCall me".into(),
        reply: true,
        code: code.map(Into::into),
        at: 0,
    }
}

#[test]
fn notifications() {
    let l = Laptop::start("notes");
    let (key, code) = l.paired("Note");
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    assert!(result(c.ask(&note("n1", "Mum", None))).0);
    assert!(l.output().contains("notification 1000002 from the phone: Chat: Mum"), "{}", l.output());
    assert!(l.output().contains(r#""inline-reply", "Reply", "open", "Open here"]"#));
    // The same one again takes its place, with a button for the code.
    assert!(result(c.ask(&note("n1", "Bank", Some("482913")))).0);
    assert!(l.output().contains(r#"notification 1000002 from the phone: Chat: Bank: 29 chars, buttons ["default", "Open", "code", "Copy 482913""#), "{}", l.output());
    // What is no code gets no button.
    assert!(result(c.ask(&note("n2", "Odd", Some("; rm -rf")))).0);
    assert!(!l.output().contains("rm -rf"));
    assert!(!result(c.ask(&note("", "Nameless", None))).0);
    assert!(result(c.ask(&ToLaptop::Gone { id: "n1".into() })).0);
    assert!(result(c.ask(&ToLaptop::Gone { id: "never".into() })).0);
    until("closed", || l.output().contains("close notification 1000002"));
    // What people write to each other stays out of the log.
    assert!(!l.log().contains("Mum") && !l.log().contains("482913"));
}

#[test]
fn what_messages_say() {
    let l = Laptop::start("insight");
    assert!(l.cli(&["do", "what did i miss"]).contains("Switch that on in the app"));
    let (key, code) = l.paired("Note");
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    let mut tell = |id: &str, name: &str, title: &str, text: &str, reply: bool, code: Option<&str>, at: i64| {
        let m = ToLaptop::Note { id: id.into(), app: "a.b".into(), name: name.into(), title: title.into(), text: text.into(), reply, code: code.map(Into::into), at };
        assert!(result(c.ask(&m)).0);
    };
    tell("a1", "WhatsApp", "Mum", "when will you be home?", true, None, 0);
    // It came while the laptop was away: it counts, and nothing pops up.
    tell("a2", "Messages", "VM-HDFCBK", "Rs.450.00 debited from a/c XX1234 to VPA swiggy@icici", false, None, now() - 3600);
    tell("a3", "Messages", "VM-HDFCBK", "482913 is your OTP", false, Some("482913"), 0);
    assert!(l.output().contains("the phone: WhatsApp: Mum") && !l.output().contains("Rs.450"));
    let out = l.cli(&["do", "wat did i mis"]);
    assert!(out.contains("Waits for your answer:\n• Mum: when will you be home?") && out.contains("Spent: Rs 450, Swiggy") && !out.contains("482913"), "{out}");
    assert!(l.cli(&["do", "how much did i spend this month"]).contains("Rs 450 in 1 payment"));

    // Texting asks first, and then takes the way that is open.
    let r = c.ask(&say("text mum I'm late, sorry")).unwrap();
    let ToPhone::Result { ask: Some(a), msg: q, .. } = r else { panic!("{r:?}") };
    assert_eq!(q, "Send this to Mum in WhatsApp?\n\u{201c}I'm late, sorry\u{201d}");
    let (ok, msg) = result(c.ask(&ToLaptop::Pick { id: "p1".into(), ask: a.id, n: Some(0), chat: false }));
    assert!(ok && msg == "Your phone sends it to Mum in WhatsApp.", "{msg}");
    let news = |c: &mut Conn| {
        let m = ToLaptop::Chat { id: "q".into(), since: 0, wait: false, hold: 0, calm: true, phone: Default::default() };
        let ToPhone::Chat { news, .. } = c.ask(&m).unwrap() else { panic!() };
        news
    };
    let n = news(&mut c);
    assert!(n.orders.iter().any(|o| o.act == linkagent_core::PhoneAct::Reply && o.ring == "a1" && o.text == "I'm late, sorry"), "{:?}", n.orders);
    assert!(l.cli(&["do", "who is waiting for a reply"]).contains("Nobody"));
    // What was answered shows in the conversation, and stays out of the log.
    let typed = ToLaptop::Do { id: "m1".into(), at: 0, text: "messages from mum".into(), chat: true };
    assert!(result(c.ask(&typed)).0);
    assert!(news(&mut c).lines.iter().any(|x| x.text.contains("when will you be home?")));
    assert!(!l.log().contains("when will you be home") && !l.log().contains("Rs 450"));
    let r = c.ask(&say("sms ravi kumar: happy birthday")).unwrap();
    let ToPhone::Result { ask: Some(a), msg: q, .. } = r else { panic!("{r:?}") };
    assert!(q.starts_with("Send this to ravi kumar as an SMS?"), "{q}");
    assert!(result(c.ask(&ToLaptop::Pick { id: "p2".into(), ask: a.id, n: Some(0), chat: false })).0);
    assert!(news(&mut c).orders.iter().any(|o| o.act == linkagent_core::PhoneAct::Text && o.ring == "ravi kumar" && o.text == "happy birthday"));
}

#[test]
fn apps_in_the_menu() {
    let l = Laptop::start("menu");
    let (key, code) = l.paired("Note");
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    let app = |package: &str, name: &str| PhoneApp { package: package.into(), name: name.into(), icon: base64(b"RIFF\0\0\0\0WEBPVP8 ") };
    let part = |first, last, list| ToLaptop::Apps { id: "a".into(), first, last, list };
    assert!(result(c.ask(&part(true, false, vec![app("com.whatsapp", "WhatsApp"), app("com.old", "Old")]))).0);
    let dir = l.home.join("data/phone/menu/share/applications");
    assert!(!dir.exists(), "only once the list is complete");
    assert!(result(c.ask(&part(false, true, vec![app("org.maps", "Maps 100%")]))).0);
    let text = std::fs::read_to_string(dir.join("linkagent-com.whatsapp.desktop")).unwrap();
    assert!(text.contains("\nName=WhatsApp\n") && text.contains(" app com.whatsapp\n") && text.contains("com.whatsapp.webp\n"), "{text}");
    assert!(l.home.join("data/phone/menu/config/menus/applications-merged/linkagent.menu").is_file());
    // Uninstalled on the phone, and a file of somebody else with a similar name.
    std::fs::write(dir.join("linkagent-mine.desktop"), "[Desktop Entry]\nName=Mine\n").unwrap();
    assert!(result(c.ask(&part(true, true, vec![app("com.whatsapp", "WhatsApp")]))).0);
    let mut left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
    left.sort();
    let whole = ["linkagent-linkagent.control.desktop", "linkagent-linkagent.screen.desktop"];
    assert_eq!(left, ["linkagent-camera.desktop", "linkagent-com.whatsapp.desktop", whole[0], whole[1], "linkagent-mine.desktop"]);
    assert!(l.cli(&["app", "linkagent.screen"]).contains("--window-title=Phone screen"));
    let out = l.cli(&["app", "com.whatsapp"]);
    assert!(out.contains("--start-app=com.whatsapp --window-title=WhatsApp"), "{out}");
    assert!(l.cli(&["app", "--help me.x"]).contains("not the name of an app"));
}

#[test]
fn photos() {
    let l = Laptop::start("photos");
    let (key, code) = l.paired("Note");
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    let pic = vec![7u8; 90_000];
    let said = c.upload("p1", "IMG_1.jpg", pic.len() as u64, &mut pic.as_slice(), "photo").unwrap();
    assert_eq!(said, "Saved on the laptop as data/received/photos/IMG_1.jpg");
    assert_eq!(std::fs::read(l.home.join("data/received/photos/IMG_1.jpg")).unwrap(), pic);
    assert!(!l.output().contains("File from"), "pictures come quietly");
}

/// Counts what arrives, and closes after `most` pieces.
struct Ears(mpsc::Sender<usize>, usize);

impl Write for Ears {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if self.1 == 0 {
            return Err(std::io::ErrorKind::BrokenPipe.into());
        }
        self.1 -= 1;
        let _ = self.0.send(b.len());
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn hears_the_laptop() {
    let l = Laptop::start("hear");
    let (key, code) = l.paired("Note");
    let conn = || Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    let wait = Duration::from_secs(5);
    // Ended on the phone.
    let (tx, rx) = mpsc::channel();
    assert!(matches!(conn().hear("h1", &mut Ears(tx, 5)), Ok(None)));
    assert_eq!(rx.iter().collect::<Vec<_>>(), [3842; 5], "20 ms of stereo and its length");
    until("closed", || l.log().contains("Stopped on the phone."));

    std::thread::scope(|s| {
        // A second one of the same phone takes over, as after the Wi-Fi was away.
        let (tx, rx) = mpsc::channel();
        let old = s.spawn(move || conn().hear("h2", &mut Ears(tx, usize::MAX)));
        rx.recv_timeout(wait).unwrap();
        let (tx, rx) = mpsc::channel();
        let new = s.spawn(move || conn().hear("h3", &mut Ears(tx, usize::MAX)));
        assert_eq!(old.join().unwrap().unwrap().as_deref(), Some("Stopped on the laptop."));
        rx.recv_timeout(wait).unwrap();
        // Another phone has to wait.
        let (key, code) = l.paired("Tab");
        let r = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap().hear("h4", &mut Ears(mpsc::channel().0, 1));
        assert!(matches!(r, Err(Error::Refused(m)) if m.contains("already shares sound with Note")));
        // Ended on the laptop.
        assert!(l.cli(&["do", "stop listening"]).contains("Stopped"));
        assert_eq!(new.join().unwrap().unwrap().as_deref(), Some("Stopped on the laptop."));
    });
    assert!(l.cli(&["do", "stop listening"]).contains("No sound"));
}

#[test]
fn music_waits_for_calls() {
    let l = Laptop::start("hold");
    let (key, code) = l.paired("Note");
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    let mut call = |id: &str, kind, pause| {
        std::thread::scope(|s| {
            let m = ToLaptop::Ringing { id: id.into(), name: "Mum".into(), kind, snooze: false, pause };
            let c = &mut c;
            let held = s.spawn(move || c.ask(&m));
            until("shown", || l.log().matches("\"ringing\"").count() >= 1);
            until("decided", || l.cli(&["do", "hang up"]).contains("Told the phone"));
            assert!(matches!(held.join().unwrap(), Ok(ToPhone::Act { .. })));
        });
        c.ask(&ToLaptop::Quiet { id: id.into() }).unwrap();
    };
    call("k0", Kind::Call, false);
    assert!(!l.log().contains("pause the music"));
    call("k1", Kind::Call, true);
    call("k1-on", Kind::Talking, true);
    assert_eq!(l.log().matches("pause the music for a call").count(), 1);
    assert!(!l.log().contains("music goes on"), "not between ringing and talking");
    until("goes on", || l.log().contains("music goes on"));
}

/// A desktop's notification service on a bus of its own. Remembers what it was told to show.
struct Desk(mpsc::Sender<(u32, String, Vec<String>)>, u32);

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Desk {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &mut self,
        _app: String,
        old: u32,
        _icon: String,
        title: String,
        body: String,
        buttons: Vec<String>,
        _hints: std::collections::HashMap<String, zbus::zvariant::OwnedValue>,
        _time: i32,
    ) -> u32 {
        let n = if old > 0 { old } else { self.1 + 1 };
        self.1 = self.1.max(n);
        let _ = self.0.send((n, format!("{title}: {body}"), buttons));
        n
    }
    fn close_notification(&self, id: u32) {
        let _ = self.0.send((id, "closed".into(), Vec::new()));
    }
}

/// Buttons, a written answer and the X, as KDE reports them. Needs dbus-daemon, which every desktop has.
#[test]
fn buttons_on_a_real_bus() {
    use std::io::BufRead;
    struct Bus(std::process::Child);
    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    // Without folders to look in it starts no services, which would work with the user's own files.
    let d = std::process::Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address"])
        .env("XDG_DATA_HOME", "/nonexistent")
        .env("XDG_DATA_DIRS", "/nonexistent")
        .env("XDG_RUNTIME_DIR", "/nonexistent")
        .stdout(std::process::Stdio::piped())
        .spawn();
    let mut d = Bus(d.unwrap());
    let mut bus = String::new();
    std::io::BufReader::new(d.0.stdout.take().unwrap()).read_line(&mut bus).unwrap();
    let bus = bus.trim().to_string();
    let (tx, shown) = mpsc::channel();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let c = rt.block_on(async {
        let b = zbus::connection::Builder::address(bus.as_str()).unwrap().name("org.freedesktop.Notifications").unwrap();
        b.serve_at("/org/freedesktop/Notifications", Desk(tx, 0)).unwrap().build().await.unwrap()
    });
    let press = |what: &str, body: &dyn Fn() -> zbus::Message| {
        let _ = what;
        rt.block_on(c.send(&body())).unwrap();
    };
    let signal = |name: &'static str, n: u32, arg: &str| {
        let (n, arg) = (n, arg.to_string());
        move || {
            let b = zbus::Message::signal("/org/freedesktop/Notifications", "org.freedesktop.Notifications", name).unwrap();
            match arg.parse::<u32>() {
                Ok(r) if name == "NotificationClosed" => b.build(&(n, r)).unwrap(),
                _ => b.build(&(n, arg.as_str())).unwrap(),
            }
        }
    };
    // Not a dry run, but on a bus where nothing else is.
    let env = [("DBUS_SESSION_BUS_ADDRESS", bus.as_str()), ("DBUS_SYSTEM_BUS_ADDRESS", &bus), ("LINKAGENT_DRY_RUN", "0")];
    let l = Laptop::with_env("buttons", &[("config.json", r#"{"lan_port":0}"#)], &env);
    let wait = Duration::from_secs(5);
    let next = || shown.recv_timeout(wait).unwrap();
    let (key, code) = l.paired("Note");
    let first = next().1;
    assert!(first.starts_with("Phone paired"), "{first}");
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    // The phone listens for what to do, as the app does after each notification.
    let mut rev = 0;
    let mut orders = |c: &mut Conn| {
        for _ in 0..50 {
            let m = ToLaptop::Chat { id: "q".into(), since: rev, wait: true, hold: 0, calm: false, phone: Default::default() };
            let ToPhone::Chat { news, .. } = c.ask(&m).unwrap() else { panic!() };
            rev = news.rev;
            if !news.orders.is_empty() {
                return news.orders;
            }
        }
        panic!("no order came");
    };
    let tell = |c: &mut Conn, id: &str, title: &str| {
        assert!(result(c.ask(&note(id, title, Some("482913")))).0);
        let (n, text, buttons) = next();
        assert_eq!(text, format!("{title}: Are you &lt;b&gt;there&lt;/b&gt;?\nCall me"));
        assert!(buttons.contains(&"inline-reply".to_string()));
        n
    };

    let n = tell(&mut c, "m1", "Mum");
    press("reply", &signal("NotificationReplied", n, "on my way"));
    press("closed", &signal("NotificationClosed", n, "2"));
    let o = orders(&mut c);
    assert_eq!((o.len(), o[0].act, o[0].ring.as_str(), o[0].text.as_str()), (1, linkagent_core::PhoneAct::Reply, "m1", "on my way"));

    // It left the screen by itself: still there to be answered or closed.
    let n = tell(&mut c, "m2", "Dad");
    press("gone", &signal("NotificationClosed", n, "1"));
    press("closed", &signal("NotificationClosed", n, "2"));
    let o = orders(&mut c);
    assert_eq!((o.len(), o[0].act, o[0].ring.as_str()), (1, linkagent_core::PhoneAct::Dismiss, "m2"));

    // There is no clipboard on this bus, and that is said instead of nothing.
    let n = tell(&mut c, "m3", "Bank");
    press("code", &signal("ActionInvoked", n, "code"));
    let (_, text, _) = next();
    assert!(text.starts_with("Chat: "), "{text}");
    assert!(!l.log().contains("482913") && !l.log().contains("on my way"));

    // What another program here announces is for the page in the app. What LinkAgent itself shows is not.
    rt.block_on(async {
        let b = zbus::connection::Builder::address(bus.as_str()).unwrap().build().await.unwrap();
        let hints = std::collections::HashMap::<String, zbus::zvariant::Value>::new();
        let to = Some("org.freedesktop.Notifications");
        let args = ("Firefox", 0u32, "firefox", "Download <b>done</b>", "ubuntu.iso &amp; more", Vec::<String>::new(), hints, -1i32);
        b.call_method(to, "/org/freedesktop/Notifications", to, "Notify", &args).await.unwrap();
    });
    assert!(next().1.starts_with("Download"));
    let ask = |c: &mut Conn, since: u64| {
        let m = ToLaptop::Chat { id: "q".into(), since, wait: false, hold: 0, calm: true, phone: Default::default() };
        let ToPhone::Chat { news, .. } = c.ask(&m).unwrap() else { panic!() };
        news
    };
    let seen = (0..50).find_map(|_| {
        std::thread::sleep(Duration::from_millis(60));
        ask(&mut c, 0).notices
    });
    let l1 = seen.expect("no notifications came").list;
    assert_eq!(l1.iter().map(|n| (n.app.as_str(), n.title.as_str(), n.text.as_str())).collect::<Vec<_>>(), [("Firefox", "Download done", "ubuntu.iso & more")]);
    assert!(l.cli(&["do", "laptop notifications"]).contains("Firefox: Download done"));
    assert!(!l.log().contains("ubuntu.iso"));
    let rev = ask(&mut c, 0).rev;
    assert!(ask(&mut c, rev).notices.is_none());
    l.cli(&["do", "clear laptop notifications"]);
    let n = ask(&mut c, rev).notices.unwrap();
    assert!(n.whole && n.list.is_empty());

    // Read on the phone.
    let n = tell(&mut c, "m4", "Ann");
    assert!(result(c.ask(&ToLaptop::Gone { id: "m4".into() })).0);
    assert_eq!(next(), (n, "closed".into(), Vec::new()));
    drop(l);
}

#[test]
fn messy_typing() {
    let l = Laptop::start("messy");
    let tell = |s: &str| l.cli(&["do", s]);
    assert!(tell("plss tunr teh volme to 40 lol").contains("40"));
    let out = tell("vol 30 n brigtness 20");
    assert!(out.contains("30") && out.contains("20") && out.lines().count() == 2, "{out}");
    // Whatever cannot be taken back is asked about, never guessed.
    let out = tell("shtu down wen downlod is doen");
    assert!(out.contains("Did you mean \"shut down when the download is done\"?") && out.contains("Nothing was done"), "{out}");
    let out = tell("lcok n shutdwon");
    assert!(out.contains("Do all of this?\n1. lcok\n2. shutdwon") && out.contains("Nothing was done"), "{out}");
    assert!(tell("use my fone as webcam").contains("open Phone camera"));
    assert!(tell("heyy").contains("What should I do?") && tell("thx bro").contains("Any time"));
    assert!(tell("the weather is nice").contains("I don't know how to do that"));
}

#[test]
fn rules() {
    let l = Laptop::start("rules");
    let (key, code) = l.paired("Note");
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    assert!(l.cli(&["do", "when my phone starts charging remind me in 2 hours to unplug it"]).contains("Okay. When your phone starts charging: remind me in 2 hours to unplug it"));
    assert!(l.cli(&["do", "when i leave home blorf the wumpus"]).contains("I do not understand \"blorf the wumpus\""));
    assert!(l.cli(&["do", "every day at 10pm volume 20"]).contains("Every day at 22:00: volume 20"));
    let mut news = |charging: bool| {
        let phone = linkagent_core::chat::Phone { battery: Some(50), charging, ..Default::default() };
        let ToPhone::Chat { news, .. } = c.ask(&ToLaptop::Chat { id: "q".into(), since: 0, wait: false, hold: 0, calm: true, phone }).unwrap() else { panic!() };
        news
    };
    let n = news(false);
    assert!(n.auto.unwrap().iter().any(|a| a.name == "rule 1" && a.on && a.text.starts_with("When your phone")));
    news(true);
    until("the rule has run", || l.cli(&["reminders"]).contains("unplug it"));
    let n = news(true);
    assert!(n.lines.iter().any(|x| x.from == "Automation"), "{:?}", n.lines);
    assert!(l.cli(&["do", "auto rule 1 off"]).contains("is off."));
    assert!(l.cli(&["do", "delete automation 2"]).contains("Gone."));

    // A newer app for the phone.
    let mut got = Vec::new();
    let pull = ToLaptop::Pull { id: "u".into(), path: "linkagent:app".into(), at: 0 };
    assert!(c.pull(&pull, &mut got, &|| true).unwrap_err().to_string().contains("no app to give"));
    std::fs::create_dir_all(l.home.join("bin")).unwrap();
    std::fs::write(l.home.join("bin/linkagent.apk"), b"PK app").unwrap();
    assert!(c.pull(&pull, &mut got, &|| true).unwrap() && got == b"PK app");
}

#[test]
fn everyday_sentences() {
    let l = Laptop::start("everyday");
    let (key, code) = l.paired("Note");
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    let say = |s: &str| l.cli(&["do", s]);
    assert!(say("what's 15% of 2300").contains("= 345"));
    assert!(say("set a timer for 5 minutes").contains("in 5 minutes. It rings here and on your phone"));
    assert!(say("google cheap flights").contains("https://www.google.com/search?q=cheap+flights"));
    assert!(say("open wikipedia.org").contains("https://wikipedia.org"));
    assert!(say("play zorbix lullaby remix").contains("on YouTube"));
    // Nothing is closed without a yes, and Wi-Fi is not cut either.
    let q = say("close the notes program");
    assert!(q.contains("Close this window?") && !q.contains("[dry run] close"), "{q}");
    assert!(say("turn off wifi").contains("Turn off the laptop's Wi-Fi?"));
    assert!(say("is the internet working").contains("network Status"));
    assert!(say("im going to bed").contains("put the laptop to sleep?"));

    let phone = linkagent_core::chat::Phone { battery: Some(63), charging: true, ..Default::default() };
    let _ = c.ask(&ToLaptop::Chat { id: "q".into(), since: 0, wait: false, hold: 0, calm: true, phone }).unwrap();
    assert!(say("how is my phone battery").contains("Note is at 63% and charging"));

    assert!(say("sleep in 30 min").contains("The laptop goes to sleep"));
    assert!(say("cancel the shutdown").contains("Okay, it stays on."));
    assert!(!say("keep it on").contains("Okay, it stays on.\n[dry"));

    // The phone's sound, asked for by the phone and by a sentence.
    let ToPhone::Result { ok, msg, .. } = c.ask(&ToLaptop::Tune { id: "t".into(), on: true, name: "Note".into() }).unwrap() else { panic!() };
    assert!(ok && msg.contains("would play Note"), "{msg}");
    assert!(say("phone sound off").contains("would play the phone's sound here: false"));
}

/// Asks for news as an app of today does, and says what it was told to do.
fn orders(c: &mut Conn, app: u32) -> Vec<(linkagent_core::PhoneAct, String, String)> {
    let phone = linkagent_core::chat::Phone { app, ..Default::default() };
    let ToPhone::Chat { news, .. } = c.ask(&ToLaptop::Chat { id: "q".into(), since: 0, wait: false, hold: 0, calm: true, phone }).unwrap() else { panic!() };
    news.orders.into_iter().map(|o| (o.act, o.ring, o.text)).collect()
}

/// Says a sentence as the phone does, and gives the question that comes back.
fn asked(c: &mut Conn, id: &str, text: &str) -> (String, linkagent_core::Ask) {
    let ToPhone::Result { msg, ask: Some(ask), .. } = c.ask(&ToLaptop::Do { id: id.into(), text: text.into(), at: now(), chat: false }).unwrap() else { panic!("no question to {text}") };
    (msg, ask)
}

fn pick(c: &mut Conn, id: &str, ask: &linkagent_core::Ask, n: Option<usize>) -> (bool, String, Option<linkagent_core::Ask>) {
    let ToPhone::Result { ok, msg, ask, .. } = c.ask(&ToLaptop::Pick { id: id.into(), ask: ask.id.clone(), n, chat: false }).unwrap() else { panic!() };
    (ok, msg, ask)
}

#[test]
fn people() {
    use linkagent_core::{Person, PhoneAct};
    let l = Laptop::start("people");
    let (key, code) = l.paired("Note");
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    orders(&mut c, 25);
    let one = |name: &str, whats| Person { name: name.into(), whats, star: false };
    let list = vec![one("Nikhil Rao", true), one("Priya", true), one("Ravi Kumar", true), one("Ravi Gym", true), one("Plumber", false)];
    assert!(result(c.ask(&ToLaptop::People { id: "p".into(), first: true, last: true, list })).0);
    assert!(!l.log().contains("Nikhil"));

    // WhatsApp unless something else was asked for, and never without a yes.
    let (q, a) = asked(&mut c, "a1", "text nikhl im late");
    assert_eq!(q, "Send this to Nikhil Rao in WhatsApp?\n\u{201c}im late\u{201d}");
    assert!(orders(&mut c, 25).is_empty());
    let r = pick(&mut c, "a2", &a, Some(0));
    assert!(r.0 && r.1.contains("sends it to Nikhil Rao in WhatsApp"), "{}", r.1);
    assert_eq!(orders(&mut c, 25), [(PhoneAct::Whats, "Nikhil Rao".into(), "im late".into())]);
    assert!(asked(&mut c, "a3", "sms priya hello").0.contains("to Priya as an SMS"));
    assert!(asked(&mut c, "a4", "text plumber the tap drips").0.contains("because they have no WhatsApp"));

    // Of several, one has to be chosen.
    let (q, a) = asked(&mut c, "b1", "text ravi call me");
    assert!(q.contains("to which ravi?") && a.options.len() == 2, "{q}");
    let n = a.options.iter().position(|o| o == "Ravi Gym");
    assert!(pick(&mut c, "b2", &a, n).0);
    assert_eq!(orders(&mut c, 25), [(PhoneAct::Whats, "Ravi Gym".into(), "call me".into())]);

    // A call: where to speak is asked.
    let (q, a) = asked(&mut c, "c1", "call priya");
    assert_eq!((q.as_str(), a.options.as_slice()), ("Call Priya. Where do you want to speak?", &["On the phone".to_string(), "On the laptop".into()][..]));
    assert!(pick(&mut c, "c2", &a, Some(0)).1.contains("Speak on your phone"));
    assert_eq!(orders(&mut c, 25), [(PhoneAct::Call, "Priya".into(), "".into())]);
    let (_, a) = asked(&mut c, "c3", "call nikhil");
    assert!(pick(&mut c, "c4", &a, Some(1)).1.contains("Speak here"));
    assert_eq!(orders(&mut c, 25), [(PhoneAct::Call, "Nikhil Rao".into(), "laptop".into())]);
    let ToPhone::Result { ok, msg, .. } = c.ask(&ToLaptop::Do { id: "d".into(), text: "call zorbix".into(), at: now(), chat: false }).unwrap() else { panic!() };
    assert!(!ok && msg.contains("nobody called \"zorbix\""), "{msg}");

    // An app that cannot do it yet is not asked to.
    orders(&mut c, 24);
    let (_, a) = asked(&mut c, "e1", "call priya");
    assert!(pick(&mut c, "e2", &a, Some(0)).1.contains("too old"));
}

#[test]
fn pings() {
    let l = Laptop::start("pings");
    let (key, code) = l.paired("Note");
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    let news = |c: &mut Conn, since| match c.ask(&ToLaptop::Chat { id: "s".into(), since, wait: false, hold: 0, calm: false, phone: Default::default() }) {
        Ok(ToPhone::Chat { news, .. }) => news,
        o => panic!("{o:?}"),
    };
    let rev = news(&mut c, 0).rev;
    // Written on the laptop: a notification on the phone, and nothing on the laptop.
    let said = l.cli(&["do", "ping \"Dinner is ready\""]);
    assert!(said.contains("Sent to Note"), "{said}");
    let new = news(&mut c, rev);
    assert!(new.lines.iter().any(|l| l.ping && l.text == "Dinner is ready"), "{:?}", new.lines);
    assert!(!l.output().contains("notification 1:"), "{}", l.output());
    // A program that is done says so the same way.
    assert!(l.cli(&["ping", "--from", "Claude", "The build is done"]).contains("Sent to Note"));
    assert!(l.cli(&["report", "--from", "Claude", "--task", "app", "--done", "Installed"]).contains("Told your phone"));
    let new = news(&mut c, new.rev);
    assert_eq!(new.lines.iter().filter(|l| l.ping).count(), 2, "{:?}", new.lines);
    assert!(new.lines.iter().any(|l| l.from == "Claude" && l.text == "The build is done"), "{:?}", new.lines);
    // With a picture, which the phone can get and which is no other file.
    let shot = l.home.join("shot.ppm");
    std::fs::write(&shot, [b"P6 2000 100 255\n".to_vec(), vec![90; 600_000]].concat()).unwrap();
    assert!(l.cli(&["ping", "--from", "Claude", "--image", shot.to_str().unwrap(), "New page"]).contains("Sent to Note"));
    let with = news(&mut c, new.rev);
    let Some(Card::Picture { name, size, .. }) = with.lines.iter().find(|l| l.text == "New page").and_then(|l| l.card.clone()) else { panic!("{:?}", with.lines) };
    assert!(name.starts_with("sent-") && size > 100, "{name} {size}");
    assert!(matches!(c.ask(&ToLaptop::Picture { id: "i".into(), name, at: 0 }), Ok(ToPhone::Part { .. })));
    // Files that are sent, either way, show up in the conversation. A second of a tone:
    let tone: Vec<u8> = (0..8000).flat_map(|i| (((i as f32 * 0.35).sin() * 9000.0) as i16).to_le_bytes()).collect();
    let n = tone.len() as u32;
    let head = [b"RIFF".as_slice(), &(36 + n).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &1u16.to_le_bytes(), &8000u32.to_le_bytes(), &16000u32.to_le_bytes(), &2u16.to_le_bytes(), &16u16.to_le_bytes(), b"data", &n.to_le_bytes()].concat();
    let wav = [head, tone].concat();
    std::fs::write(l.home.join("tone.wav"), &wav).unwrap();
    assert!(l.cli(&["send", l.home.join("tone.wav").to_str().unwrap()]).contains("Offered tone.wav"));
    let put = ToLaptop::Push { id: "aaaabbbb-7".into(), name: "memo.wav".into(), folder: String::new(), size: wav.len() as u64, kind: String::new(), nth: 1, of: 1 };
    c.push(&put, &mut std::fs::File::open(l.home.join("tone.wav")).unwrap(), &|| true).unwrap().unwrap();
    for (text, me) in [("tone.wav", false), ("memo.wav", true)] {
        let mut line = None;
        for _ in 0..100 {
            line = news(&mut c, 0).lines.into_iter().find(|l| l.text == text);
            if line.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let line = line.unwrap_or_else(|| panic!("{text} is not in the conversation"));
        let Some(Card::Picture { name, secs, wave, .. }) = line.card else { panic!("{text}") };
        assert!(line.me == me && (secs - 1.0).abs() < 0.01 && wave.len() == 44 && wave[20] > 90, "{text} {secs} {wave:?}");
        assert!(matches!(c.ask(&ToLaptop::Picture { id: "j".into(), name, at: 0 }), Ok(ToPhone::Part { .. })));
    }
    std::fs::write(l.home.join("no.txt"), "secret").unwrap();
    assert!(l.cli(&["ping", "--image", l.home.join("no.txt").to_str().unwrap(), "x"]).contains("no picture"));
    // A reel that somebody shares from the phone is shown and can be opened. It is not downloaded.
    let reel = "https://www.instagram.com/reel/abc123/?igsh=x";
    assert!(matches!(c.ask(&ToLaptop::Do { id: "r1".into(), text: reel.into(), at: now(), chat: true }), Ok(ToPhone::Result { ok: true, .. })));
    until("the link shows", || l.output().contains(&format!("Instagram reel link: {reel}")));
    let with = news(&mut c, with.rev);
    assert!(with.lines.iter().any(|l| l.buttons.iter().any(|b| b.say == format!("open {reel}"))), "{:?}", with.lines);
    let new = with;
    // Written on the phone: a notification on the laptop, and none on the phone.
    let ToPhone::Result { ok, msg, .. } = c.ask(&ToLaptop::Do { id: "p1".into(), text: "ping \"back in 5 minutes\"".into(), at: now(), chat: false }).unwrap() else { panic!() };
    assert!(ok && msg.contains("shows on the laptop"), "{msg}");
    until("it shows", || l.output().contains("Ping from Note: back in 5 minutes"));
    assert!(news(&mut c, new.rev).lines.iter().all(|l| !l.ping));
    // Or on both.
    assert!(l.cli(&["do", "ping both devices saying lunch"]).contains("Sent to Note"));
    until("it shows here too", || l.output().contains("Ping: lunch"));
}

#[test]
fn alarms_and_quiet() {
    let l = Laptop::start("alarms");
    let say = |s: &str| l.cli(&["do", s]);
    assert!(say("stop ringing").contains("Nothing rings"));
    assert!(say("wake me up at 7am").contains("Alarm set for"));
    assert!(say("set an alarm for 6:30 pm for the gym").contains("gym"));
    let all = say("my alarms");
    assert_eq!(all.lines().count(), 2, "{all}");
    let said = say("cancel the 7am alarm");
    assert!(said.contains("Cancelled") || said.contains("Alarm"), "{said}");
    assert_eq!(say("my alarms").lines().count(), 1);
    // One that rings here stops here.
    assert!(say("set an alarm in 1 second").contains("Alarm set for"));
    until("it rings", || std::fs::read_to_string(l.home.join("logs/agent.log")).is_ok_and(|s| s.contains("[dry run] ring")));
    let said = say("stop ringing");
    assert!(said.contains("The alarm is off."), "{said}");
    assert!(say("stop ringing").contains("Nothing rings"));
}

#[test]
fn steps() {
    let l = Laptop::with_env("steps", &[("config.json", r#"{"lan_port":0}"#)], &[("HOME", &format!("{}/steps/me", env!("CARGO_TARGET_TMPDIR")))]);
    let down = l.home.join("me/Downloads");
    std::fs::create_dir_all(&down).unwrap();
    std::fs::write(down.join("camera_front.log"), "x").unwrap();
    std::fs::write(down.join("camera_back.log"), "xx").unwrap();
    std::fs::write(down.join("Report May.pdf"), "x").unwrap();
    std::fs::write(down.join("setup.sh"), "x").unwrap();
    let say = |s: &str| l.cli(&["do", s]);
    let out = say("find the camera logs i downloaded today");
    assert!(out.contains("Which one?") && out.contains("camera_front.log") && out.contains("camera_back.log") && !out.contains("Report"), "{out}");
    let out = say("find the latest pdf and open it");
    assert!(out.contains("Report May.pdf") && out.contains("Open it: It is on the laptop's screen"), "{out}");
    // "It" stays what was found.
    assert!(say("open it").contains("It is on the laptop's screen"));
    let out = say("find setup.sh and open it");
    assert!(out.contains("could run something"), "{out}");
    let out = say("find the latest pdf on my phone, send it to the laptop and open it");
    assert!(out.contains("\u{2717} Find the") && out.contains("\u{2022} Open it"), "{out}");

    // Works of other programs.
    assert!(l.cli(&["report", "--from", "Claude", "--task", "Website", "--progress", "40", "Writing tests"]).contains("Shown on your phone"));
    assert!(say("what is claude doing").contains("Claude, Website: 40%"), "{}", say("what is claude doing"));
    assert!(l.cli(&["report", "--from", "Claude", "--task", "Website", "--done", "All tests pass"]).contains("Told your phone"));
    assert!(say("is the build done").contains("Claude, Website: done"));
    assert!(say("what's in my downloads").contains("Downloads has 4 files"));
}
