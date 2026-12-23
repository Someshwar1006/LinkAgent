//! Games, questions and confirmations, with a simulated phone and a made-up home folder. Everything is a dry run.
mod common;
use common::*;
use linkagent_core::client::Conn;
use linkagent_core::{Ask, Pair, PairCode, ToLaptop, ToPhone};
use std::path::{Path, PathBuf};

struct Phone {
    key: Pair,
    code: PairCode,
    n: u32,
}

impl Phone {
    fn new(l: &Laptop, name: &str) -> Phone {
        let (key, code) = l.paired(name);
        Phone { key, code, n: 0 }
    }
    fn send(&mut self, m: impl Fn(String) -> ToLaptop) -> (bool, String, Option<Ask>) {
        self.n += 1;
        let mut c = Conn::open(connect(self.code.port), &self.key.private, &self.code.laptop).unwrap();
        match c.ask(&m(format!("c{}", self.n))).unwrap() {
            ToPhone::Result { ok, msg, ask, .. } => (ok, msg, ask),
            m => panic!("{m:?}"),
        }
    }
    fn say(&mut self, text: &str) -> (bool, String, Option<Ask>) {
        self.send(|id| ToLaptop::Do { id, at: now(), text: text.into() })
    }
    fn pick(&mut self, ask: &Ask, n: Option<usize>) -> (bool, String) {
        let r = self.send(|id| ToLaptop::Pick { id, ask: ask.id.clone(), n });
        (r.0, r.1)
    }
}

fn put(p: &Path, text: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// A laptop with two browsers and one Steam game.
fn laptop(name: &str) -> (Laptop, PathBuf) {
    let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("home-{name}"));
    let _ = std::fs::remove_dir_all(&home);
    for (file, app) in [("chrome", "Google Chrome"), ("chromium", "Chromium")] {
        let text = format!("[Desktop Entry]\nType=Application\nName={app}\nExec={file} %U\n");
        put(&home.join(format!("apps/applications/{file}.desktop")), &text);
    }
    let game =
        "\"AppState\"\n{\n\t\"appid\"\t\t\"271590\"\n\t\"name\"\t\t\"Grand Theft Auto V Legacy\"\n\t\"StateFlags\"\t\t\"4\"\n}\n";
    put(&home.join(".local/share/Steam/steamapps/appmanifest_271590.acf"), game);
    let (h, d) = (home.display().to_string(), home.join("apps").display().to_string());
    let l = Laptop::with_env(name, &[("config.json", r#"{"lan_port":0}"#)], &[("HOME", &h), ("XDG_DATA_DIRS", &d)]);
    (l, home)
}

/// Scenario 4.
#[test]
fn opens_a_steam_game() {
    let (l, home) = laptop("cmd-game");
    let mut p = Phone::new(&l, "Phone");
    let manifest = home.join(".local/share/Steam/steamapps/appmanifest_271590.acf");
    let before = std::fs::metadata(&manifest).unwrap().modified().unwrap();
    for s in ["open gta v", "launch GTA 5", "open grand theft auto"] {
        let want = "[dry run] open Grand Theft Auto V Legacy: steam steam://rungameid/271590";
        assert_eq!(p.say(s), (true, want.into(), None), "{s}");
    }
    assert_eq!(std::fs::metadata(&manifest).unwrap().modified().unwrap(), before);
}

/// Scenario 5.
#[test]
fn asks_which_and_remembers() {
    let (l, _) = laptop("cmd-which");
    let mut p = Phone::new(&l, "Phone");
    let ask = p.say("open chrome").2.expect("a question");
    assert_eq!(ask.options, ["Google Chrome", "Chromium"]);
    assert_eq!(p.pick(&ask, None), (true, "OK, nothing was done.".into()));
    assert_eq!(p.pick(&ask, Some(0)), (false, "That question is no longer open. Nothing was done.".into()), "answered once");
    let ask = p.say("open chrome").2.expect("nothing was remembered");
    assert!(!p.pick(&ask, Some(7)).0);
    let ask = p.say("open chrome").2.unwrap();
    assert_eq!(p.pick(&ask, Some(1)), (true, "[dry run] open Chromium: chromium".into()));
    assert_eq!(p.say("open Chrome"), (true, "[dry run] open Chromium: chromium".into(), None), "remembered");
    assert!(p.say("forget chrome").0);
    assert!(p.say("open chrome").2.is_some());
}

#[test]
fn shutdown_needs_a_yes_from_the_same_phone() {
    let (l, _) = laptop("cmd-power");
    let mut p = Phone::new(&l, "Phone");
    let mut other = Phone::new(&l, "Other");
    let (_, msg, ask) = p.say("shut down the laptop");
    let ask = ask.unwrap();
    assert!(msg.starts_with("Shut down the laptop?") && ask.options.len() == 1, "{msg}");
    assert!(!l.log().contains("PowerOff"));
    assert!(!other.pick(&ask, Some(0)).0, "another phone cannot answer");
    assert_eq!(p.pick(&ask, Some(0)), (true, "[dry run] PowerOff".into()));
}

#[test]
fn clipboard_text_is_not_logged() {
    let (l, _) = laptop("cmd-clip");
    let mut p = Phone::new(&l, "Phone");
    let r = p.send(|id| ToLaptop::Clip { id, text: "hunter2".into() });
    assert_eq!((r.0, r.1.as_str()), (true, "[dry run] clipboard set, 7 characters"));
    assert_eq!(p.say("send my clipboard to my phone").1, "[dry run] clipboard text");
    assert!(!l.log().contains("hunter2") && !l.log().contains("clipboard text"), "{}", l.log());
}
