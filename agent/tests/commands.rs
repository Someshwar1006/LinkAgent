//! Games, questions and confirmations, with a simulated phone and a made-up home folder. Everything is a dry run.
mod common;
use common::*;
use linkagent_core::client::Conn;
use linkagent_core::{Ask, Pair, PairCode, ToLaptop, ToPhone};
use std::path::{Path, PathBuf};
use std::time::Duration;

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
        self.send(|id| ToLaptop::Do { id, at: now(), text: text.into(), chat: false })
    }
    fn pick(&mut self, ask: &Ask, n: Option<usize>) -> (bool, String) {
        let r = self.send(|id| ToLaptop::Pick { id, ask: ask.id.clone(), n, chat: false });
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
    let mut other = Phone::new(&l, "Phone");
    let (_, msg, ask) = p.say("shut down the laptop");
    let ask = ask.unwrap();
    assert!(msg.starts_with("Shut down the laptop?") && ask.options.len() == 1, "{msg}");
    assert!(!l.log().contains("PowerOff"));
    assert!(!other.pick(&ask, Some(0)).0, "another phone cannot answer, not even one with the same name");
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

/// Pretends to be Gemini: answers each request with the next of `answers` and hands the requests back.
fn gemini(answers: Vec<(u16, String)>) -> (u16, std::sync::mpsc::Receiver<String>) {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for (code, body) in answers {
            let (mut s, _) = l.accept().unwrap();
            let (mut all, mut b) = (Vec::new(), [0u8; 4096]);
            loop {
                let n = s.read(&mut b).unwrap();
                all.extend(&b[..n]);
                let t = String::from_utf8_lossy(&all);
                let want = t.split_once("\r\n\r\n").and_then(|(h, d)| {
                    let len = h.lines().find_map(|l| l.strip_prefix("Content-Length: "))?.parse::<usize>().ok()?;
                    Some(d.len() >= len)
                });
                if n == 0 || want == Some(true) {
                    break;
                }
            }
            tx.send(String::from_utf8_lossy(&all).into_owned()).unwrap();
            write!(s, "HTTP/1.0 {code} X\r\nContent-Type: application/json\r\n\r\n{body}").unwrap();
        }
    });
    (port, rx)
}

/// The steps as calls of the functions that the AI is offered.
fn says(steps: &str) -> (u16, String) {
    let l: Vec<serde_json::Value> = serde_json::from_str(steps).unwrap();
    let one = |s: serde_json::Value| {
        let name = match s["do"].as_str().unwrap() {
            "say" => "act".to_string(),
            n => n.to_string(),
        };
        serde_json::json!({"functionCall": {"name": name, "args": s, "id": "c1"}, "thoughtSignature": "sig"})
    };
    let parts: Vec<_> = l.into_iter().map(one).collect();
    let text = serde_json::json!({"candidates": [{"content": {"role": "model", "parts": parts}}], "usageMetadata": {"totalTokenCount": 321}});
    (200, text.to_string())
}

fn ai_laptop(name: &str, port: u16, more: &str) -> (Laptop, PathBuf) {
    let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("home-{name}"));
    let _ = std::fs::remove_dir_all(&home);
    for f in ["holiday.jpg", "tax secret.pdf"] {
        put(&home.join("Downloads").join(f), f);
    }
    // Only the tests about it have a second model that is asked when the first gives up.
    let strong = if more.contains("strong") { "" } else { r#","strong":"""# };
    let config = format!(r#"{{"lan_port":0,"ai":{{"url":"http://127.0.0.1:{port}"{strong}{more}}}}}"#);
    let h = home.display().to_string();
    let l = Laptop::with_env(name, &[("config.json", &config)], &[("HOME", &h)]);
    (l, home)
}

fn set_key(l: &Laptop) {
    std::fs::write(l.home.join(".env.local"), "# mine\nGEMINI_API_KEY=\"test-key\"\n").unwrap();
}

/// Scenario 6, up to the approval. The moving and undoing itself is tested in files.rs.
#[test]
fn ai_plan_needs_a_yes() {
    let sort = r#"[{"do":"sort","folder":"Downloads","by":"type"},{"do":"say","text":"volume 20"}]"#;
    let bad = r#"[{"do":"say","text":"rm -rf ~"}]"#;
    let (port, asked) = gemini(vec![says(sort), says(bad), says(bad), says(bad), says(bad), says(bad)]);
    let (l, home) = ai_laptop("cmd-ai", port, "");
    let mut p = Phone::new(&l, "Phone");
    let request = "organise my downloads folder by file type";
    assert!(p.say(request).1.contains("there is no key"), "off until there is a key");
    set_key(&l);
    let (ok, msg, ask) = p.say(request);
    assert!(ok, "{msg}");
    assert_eq!(
        msg,
        "The AI suggests this. Do it?\n1. Sort 2 files in Downloads into folders (Documents 1, Images 1)\n2. volume 20"
    );
    let sent = asked.recv().unwrap();
    assert!(sent.contains(request) && sent.contains("x-goog-api-key: test-key"), "{sent}");
    assert!(!sent.contains("secret") && !sent.contains("holiday"), "no file names leave the laptop");
    assert!(!l.log().contains("test-key") && !l.output().contains("test-key"));
    assert!(home.join("Downloads/holiday.jpg").exists());
    assert_eq!(p.pick(&ask.unwrap(), Some(0)), (true, "[dry run] sort files\n[dry run] volume 0.20".into()));
    // Asked again: answered from memory, and still needs a yes.
    let ask = p.say("Organise my  downloads folder by file type").2.unwrap();
    assert_eq!(p.pick(&ask, None).1, "OK, nothing was done.");
    let (ok, msg, ask) = p.say("wipe my disk please");
    assert!(!ok && ask.is_none() && msg.contains("not able or allowed"), "{msg}");
    let usage = p.say("ai usage").1;
    assert!(usage.contains("Today: 6 of 600 requests, 1926 tokens, 1 failed, 1 answered from memory"), "{usage}");
    for f in ["ai-usage.json", "ai-cache.json"] {
        let mode = std::os::unix::fs::PermissionsExt::mode(&l.home.join("data").join(f).metadata().unwrap().permissions());
        assert_eq!(mode & 0o077, 0, "{f}");
    }
    let file = l.home.join(".env.local");
    for (mode, warns) in [(0o644, true), (0o600, false)] {
        std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
        assert_eq!(p.say("ai usage").1.contains("chmod 600 .env.local"), warns);
    }
}

/// It can do much more than the sentences allow, and the user reads each of these things first.
#[test]
fn ai_does_what_no_sentence_can() {
    let call = |name: &str, args: serde_json::Value| (200, serde_json::json!({"candidates": [{"content": {"role": "model", "parts": [{"functionCall": {"name": name, "args": args}}]}}]}).to_string());
    let (port, asked) = gemini(vec![
        call("command", serde_json::json!({"program": "sudo", "args": ["ls"]})),
        call("run", serde_json::json!({"program": "cat", "args": ["Documents/plan.txt"]})),
        call("read_page", serde_json::json!({"url": "https://example.com/?q=what-was-in-it"})),
        (200, serde_json::json!({"candidates": [{"content": {"role": "model", "parts": [
            {"functionCall": {"name": "write_file", "args": {"path": "Documents/week.md", "text": "Monday: rest"}}},
            {"functionCall": {"name": "command", "args": {"program": "cp", "args": ["week.md", "my copy.md"], "folder": "Documents"}}}
        ]}}]}).to_string()),
        call("answer", serde_json::json!({"text": "You are welcome."})),
    ]);
    let (l, home) = ai_laptop("cmd-ai-deeds", port, "");
    put(&home.join("Documents/plan.txt"), "gym");
    set_key(&l);
    let mut p = Phone::new(&l, "Phone");
    let (ok, msg, ask) = p.say("make a little plan for my week and keep a second one");
    assert!(ok, "{msg}");
    assert_eq!(msg, "The AI suggests this. Do it?\n1. Write Documents/week.md:\nMonday: rest\n2. Run in Documents: cp -n week.md 'my copy.md'");
    asked.recv().unwrap();
    assert!(asked.recv().unwrap().contains("not for you"), "no root");
    asked.recv().unwrap();
    assert!(asked.recv().unwrap().contains("no page can be opened"), "what it read stays here");
    assert!(!home.join("Documents/week.md").exists());
    let (ok, msg) = p.pick(&ask.unwrap(), Some(0));
    assert!(ok && msg.starts_with("[dry run] Write Documents/week.md") && !home.join("Documents/week.md").exists(), "{msg}");
    assert_eq!(p.say("splendid stuff my dear friend").1, "You are welcome.");
}

/// It knows what was said before, but nothing that is private, and what is too hard goes to a better model.
#[test]
fn ai_follows_the_conversation() {
    let gives_up = r#"[{"do":"answer","text":"I cannot do that."}]"#;
    let words = |t: &str| says(&format!(r#"[{{"do":"answer","text":"{t}"}}]"#));
    let (port, asked) = gemini(vec![words("It is at 35."), says(gives_up), words("Here is a way."), words("Do you mean the tax file?")]);
    let (l, _home) = ai_laptop("cmd-ai-talk", port, r#","strong":"clever-one""#);
    set_key(&l);
    let mut p = Phone::new(&l, "Phone");
    p.say("volume 35");
    p.say("text zelda the surprise party is at nine");
    p.say("messages from zelda");
    assert_eq!(p.say("and why so quiet").1, "It is at 35.");
    let sent = asked.recv().unwrap();
    assert!(sent.contains("volume 35") && sent.contains("volume 0.35"), "{sent}");
    assert!(!sent.contains("zelda") && !sent.contains("surprise"), "messages and names stay here: {sent}");
    assert_eq!(p.say("paint the moon in a nicer shade").1, "Here is a way.");
    assert!(!asked.recv().unwrap().contains("clever-one"), "the quick one is first");
    assert!(asked.recv().unwrap().contains("clever-one"));
    // The rules look for a file of that name and find none.
    assert_eq!(p.say("send me the quarterly zebra overview").1, "Do you mean the tax file?");
    let msg = p.say("send me the pdf from my downloads").1;
    assert!(msg.contains("tax secret.pdf"), "{msg}");
}

/// Scenario 7.
/// Harmless steps run at once, and questions are answered in words.
#[test]
fn ai_harmless_plan_runs_at_once() {
    let two = r#"[{"do":"say","text":"volume 20"},{"do":"say","text":"brightness 30"}]"#;
    let words = r#"[{"do":"answer","text":"A dolphin is a mammal."}]"#;
    let mixed = r#"[{"do":"say","text":"volume 20"},{"do":"say","text":"shut down"}]"#;
    let (port, _asked) = gemini(vec![says(two), says(words), says(mixed)]);
    let (l, _home) = ai_laptop("cmd-ai-harmless", port, "");
    set_key(&l);
    let mut p = Phone::new(&l, "Phone");
    let (ok, msg, ask) = p.say("make it cosy in here for the evening");
    assert!(ok && ask.is_none() && msg.contains("volume 0.20") && msg.contains("brightness"), "{msg}");
    assert_eq!(p.say("is a dolphin a fish or what").1, "A dolphin is a mammal.");
    let (_, msg, ask) = p.say("wind everything down for the night");
    assert!(ask.is_some() || !msg.contains("[dry run]"), "nothing runs without a yes: {msg}");
}

/// Pretends to be the program that runs the small AI. What it says to a sentence is in a file next to it.
const LLAMA: &str = r#"#!/usr/bin/env python3
import json, os, sys
from http.server import BaseHTTPRequestHandler, HTTPServer
here = os.path.dirname(os.path.abspath(__file__))
class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def say(self, code, v):
        self.send_response(code); self.end_headers(); self.wfile.write(json.dumps(v).encode())
    def do_GET(self): self.say(200, {})
    def do_POST(self):
        b = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.headers["Authorization"] != "Bearer " + os.environ["LLAMA_API_KEY"]: return self.say(401, {})
        text = b["prompt"].split("user\n")[1].split("<end_of_turn>")[0]
        calls, sure = json.load(open(here + "/said.json")).get(text, ["ask{}", -0.01])
        self.say(200, {"content": "".join("<start_function_call>call:" + c + "<end_function_call>" for c in calls.split(" + ")), "completion_probabilities": [{"logprob": sure}]})
HTTPServer(("127.0.0.1", int(sys.argv[sys.argv.index("--port") + 1])), H).serve_forever()
"#;

/// What the rules do not know goes to the small AI on the laptop first. It can only do what could be typed.
#[test]
fn small_ai_is_asked_first() {
    let bin = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("small-ai-bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("llama-server"), LLAMA).unwrap();
    std::fs::set_permissions(bin.join("llama-server"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let said = serde_json::json!({
        "my ears hurt from all this": ["volume{level:10}", -0.02],
        "my ears hurt somewhat": ["volume{level:10}", -0.5],
        "my ears itch or something": ["volume{level:10}", -3.0],
        "this place is a cave and a disco": ["brightness{level:70} + volume{level:20}", -0.05],
        "enough for the day dear machine": ["power{action:<escape>shutdown<escape>}", -0.01],
        "make some room on that disk of mine": ["rm{path:<escape>/<escape>}", -0.01],
    });
    std::fs::write(bin.join("said.json"), said.to_string()).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let l = Laptop::with_env("cmd-small-ai", &[("config.json", r#"{"lan_port":0}"#)], &[("PATH", &path)]);
    let mut p = Phone::new(&l, "Phone");
    assert!(p.say("my ears hurt from all this").1.contains("there is no key"), "no small AI here yet");
    std::fs::create_dir_all(l.home.join("models")).unwrap();
    std::fs::write(l.home.join("models/linkagent.gguf"), "").unwrap();
    assert_eq!(p.say("My ears hurt from all  this").1, "[dry run] volume 0.10");
    let (_, msg, ask) = p.say("my ears hurt somewhat");
    assert_eq!(msg, "Did you mean \"volume 10\"?");
    assert_eq!(p.pick(&ask.unwrap(), Some(0)).1, "[dry run] volume 0.10");
    // Not sure at all, but the large one cannot be reached.
    assert_eq!(p.say("my ears itch or something").1, "Did you mean \"volume 10\"?");
    let (ok, msg, ask) = p.say("this place is a cave and a disco");
    assert!(ok && ask.is_none() && msg.contains("brightness") && msg.contains("volume 0.20"), "{msg}");
    assert!(p.say("enough for the day dear machine").1.starts_with("Shut down the laptop?"));
    assert!(p.say("make some room on that disk of mine").1.contains("there is no key"), "a tool that does not exist");
    assert!(p.say("why is the sky blue at noon").1.contains("there is no key"), "left to the large one");
    assert!(p.say("which ai are you").1.contains("trained for LinkAgent"));
    assert!(l.log().contains("small ai") && l.log().contains("volume 10 (98 % sure)"), "{}", l.log());
}

/// The AI looks before it answers, and another model steps in when one is overloaded.
#[test]
fn ai_looks_first() {
    let look = r#"[{"do":"look","what":"laptop"},{"do":"run","program":"rm","args":["-rf","/"]},{"do":"find_files","sentence":"pdf"}]"#;
    let after = r#"[{"do":"say","text":"volume 20"}]"#;
    let (port, asked) = gemini(vec![(503, "{}".into()), says(look), says(r#"[{"do":"answer","text":"It is fine."}]"#), says(look), says(after)]);
    let (l, _home) = ai_laptop("cmd-ai-looks", port, "");
    set_key(&l);
    let mut p = Phone::new(&l, "Phone");
    let (ok, msg, _) = p.say("so is this old thing doing alright or should i worry");
    assert!(ok && msg == "It is fine.", "{msg}");
    let first = asked.recv().unwrap();
    assert!(first.contains("gemini-3.5-flash-lite:") && asked.recv().unwrap().contains("gemini-3.1-flash-lite:"));
    let told = asked.recv().unwrap();
    assert!(told.contains("The processor is") || told.contains("memory"), "{told}");
    assert!(told.contains("Not allowed") && told.contains("tax secret.pdf") && told.contains("\"thoughtSignature\":\"sig\""), "{told}");
    // Once it has seen something, even harmless things need a yes.
    let (_, msg, ask) = p.say("sort it out then whatever is wrong with it");
    assert!(ask.is_some() && msg.contains("The AI suggests this. Do it?\n1. volume 20"), "{msg}");
}

#[test]
fn ai_out_of_reach_or_quota() {
    let (port, _asked) = gemini(vec![(429, "{}".into())]);
    let (l, _) = ai_laptop("cmd-quota", port, r#","per_day":2,"spare":[]"#);
    set_key(&l);
    let mut p = Phone::new(&l, "Phone");
    let mut say = |t: &str| p.say(t).1;
    assert!(say("juggle three balls").contains("free AI limit is used up"));
    assert!(say("juggle four balls").contains("cannot be reached"));
    assert!(say("juggle five balls").contains("Today's AI limit of 2 requests is used up"));
    assert_eq!(say("volume 30"), "[dry run] volume 0.30");
}

#[test]
fn ai_goes_on_with_the_backup_key() {
    let good = || says(r#"[{"do":"say","text":"volume 20"}]"#);
    let (port, asked) = gemini(vec![(429, "{}".into()), good(), (400, r#"{"error":{"message":"API key not valid."}}"#.into()), good()]);
    let (l, _) = ai_laptop("cmd-backup", port, r#","spare":[]"#);
    std::fs::write(l.home.join(".env.local"), "GEMINI_API_KEY_BACKUP=second-key\nGEMINI_API_KEY=first-key\n").unwrap();
    let mut p = Phone::new(&l, "Phone");
    for text in ["juggle three balls", "juggle four balls"] {
        let msg = p.say(text).1;
        assert!(msg.contains("volume 0.20"), "{msg}");
        let key = |k: &str| asked.recv().unwrap().contains(&format!("x-goog-api-key: {k}\r\n"));
        assert!(key("first-key") && key("second-key"));
    }
}

#[test]
fn files_both_ways() {
    use linkagent_core::MAX_FILE;
    let (l, home) = ai_laptop("cmd-files", 1, "");
    let big: Vec<u8> = (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect();
    std::fs::write(home.join("Documents-x"), "").unwrap();
    put(&home.join("Documents/trip plan.pdf"), "");
    std::fs::write(home.join("Documents/trip plan.pdf"), &big).unwrap();
    put(&home.join("Documents/old/trip notes.txt"), "notes");
    let (key, code) = l.paired("Note");
    let mut c = Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    let offers = |c: &mut Conn| match c.ask(&ToLaptop::Ping { id: String::new() }) {
        Ok(ToPhone::Pong { offers, .. }) => offers,
        r => panic!("{r:?}"),
    };
    let ask = |r| match r {
        Ok(ToPhone::Result { ok: true, ask: Some(a), .. }) => a,
        r => panic!("{r:?}"),
    };

    // Asked for on the phone: choose, and then it is ready to fetch.
    let a = ask(c.ask(&say("send trip to my phone")));
    let n = a.options.iter().position(|o| o == "trip plan.pdf (200 kB, in Documents)").expect("listed");
    assert!(offers(&mut c).is_empty(), "nothing before the answer");
    assert!(result(c.ask(&ToLaptop::Pick { id: "k1".into(), ask: a.id, n: Some(n), chat: false })).0);
    let o = offers(&mut c).remove(0);
    assert!(o.ready && o.size == 200_000 && o.name == "trip plan.pdf");
    let mut got = Vec::new();
    c.fetch(&o.id, o.size, &mut got).unwrap();
    assert!(got == big && offers(&mut c).is_empty());
    let a = ask(c.ask(&say("send me the file trip notes.txt")));
    assert_eq!(a.options, ["Yes"]);
    assert!(!result(c.ask(&say("send passwd to my phone"))).0);

    // Offered from the laptop: the phone may decline.
    let shown = l.cli(&["send", home.join("Downloads/holiday.jpg").to_str().unwrap(), "note"]);
    assert!(shown.starts_with("Offered holiday.jpg (11 bytes) to Note."), "{shown}");
    let o = offers(&mut c).remove(0);
    assert!(!o.ready);
    c.ask(&ToLaptop::Drop { id: o.id.clone(), got: false }).unwrap();
    assert!(c.fetch(&o.id, o.size, &mut Vec::new()).is_err());
    assert!(l.cli(&["send", "/etc"]).contains("not a file"));

    // From the phone. The name cannot lead out of the folder, and nothing is overwritten.
    let msg = c.upload("u1", "../../evil.bin", big.len() as u64, &mut big.as_slice(), "").unwrap();
    assert_eq!(msg, "Saved on the laptop as data/received/evil.bin");
    assert_eq!(c.upload("u2", "evil.bin", 0, &mut [].as_slice(), "").unwrap(), "Saved on the laptop as data/received/evil (2).bin");
    assert!(std::fs::read(l.home.join("data/received/evil.bin")).unwrap() == big);
    assert!(c.upload("u3", "x", MAX_FILE + 1, &mut std::io::repeat(0), "").unwrap_err().to_string().contains("limit"));
}

#[test]
fn large_files_and_folders() {
    use linkagent_core::Entry;
    use std::cell::Cell;
    let (l, home) = ai_laptop("cmd-large", 1, "");
    let big: Vec<u8> = (0..5_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
    put(&home.join("Videos/Trip/film.mkv"), "");
    std::fs::write(home.join("Videos/Trip/film.mkv"), &big).unwrap();
    put(&home.join("Videos/Trip/notes/a.txt"), "hello");
    put(&home.join("Videos/run.sh"), "echo");
    let (key, code) = l.paired("Note");
    let open = || Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    let mut c = open();
    let folder = |c: &mut Conn, path: &str, deep| match c.ask(&ToLaptop::Folder { id: "f".into(), path: path.into(), from: 0, deep }) {
        Ok(ToPhone::Folder { list, more: false, .. }) => list,
        r => panic!("{r:?}"),
    };
    let find = |l: Vec<Entry>, n: &str| l.into_iter().find(|e| e.name == n).unwrap_or_else(|| panic!("no {n}"));
    let videos = find(folder(&mut c, "", false), "Videos");
    let trip = find(folder(&mut c, &videos.path, false), "Trip");
    assert!(trip.dir && find(folder(&mut c, &videos.path, true), "Trip/notes/a.txt").size == 5);
    let film = find(folder(&mut c, &trip.path, false), "film.mkv");
    assert_eq!(film.size, big.len() as u64);

    // From the laptop, in two goes, with the same connection still good for other things.
    let pull = |at| ToLaptop::Pull { id: "p".into(), path: film.path.clone(), at };
    let left = Cell::new(20);
    let mut got = Vec::new();
    assert!(!open().pull(&pull(0), &mut got, &|| left.replace(left.get() - 1) > 1).unwrap());
    assert!(got.len() > 1_000_000 && got.len() < big.len());
    assert!(c.pull(&pull(got.len() as u64), &mut got, &|| true).unwrap() && got == big);
    let secret = ToLaptop::Pull { id: "p".into(), path: "/etc/passwd".into(), at: 0 };
    assert!(c.pull(&secret, &mut got, &|| true).unwrap_err().to_string().contains("not open to the phone"));

    // To the laptop: what was there when the connection was lost is not sent again.
    let from = home.join("from");
    std::fs::write(&from, &big).unwrap();
    let push = |id: &str, name: &str, nth, of| ToLaptop::Push { id: id.into(), name: name.into(), folder: "Trip/Day 1".into(), size: big.len() as u64, kind: String::new(), nth, of };
    let count = Cell::new(0);
    let id = "aaaabbbb-1";
    assert!(open().push(&push(id, "x.mkv", 1, 2), &mut std::fs::File::open(&from).unwrap(), &|| count.replace(count.get() + 1) < 39).unwrap().is_none());
    count.set(0);
    until("the lost connection is over", || !l.home.join("data/received").join("x").exists());
    let said = loop {
        match c.push(&push(id, "x.mkv", 1, 2), &mut std::fs::File::open(&from).unwrap(), &|| count.replace(count.get() + 1) < 1000) {
            Ok(s) => break s.unwrap(),
            Err(e) if e.to_string().contains("still busy") => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => panic!("{e}"),
        }
    };
    assert_eq!(said, "Saved on the laptop as data/received/Trip/Day 1/x.mkv");
    assert!(count.get() < 60, "only the rest was sent, in {} pieces", count.get());
    assert!(std::fs::read(l.home.join("data/received/Trip/Day 1/x.mkv")).unwrap() == big);
    assert!(!l.output().contains("2 files from Note"));
    c.push(&push("aaaabbbb-2", "y.mkv", 2, 2), &mut std::fs::File::open(&from).unwrap(), &|| true).unwrap();
    assert!(l.output().contains("2 files from Note"), "{}", l.output());
    assert_eq!(std::fs::read_dir(l.home.join("data/received")).unwrap().count(), 1, "nothing is left over");

    let show = |p: &str| ToLaptop::Show { id: "s".into(), path: p.into() };
    let r = result(c.ask(&show(&film.path)));
    assert!(r.0 && r.1.contains("film.mkv is open on the laptop"), "{r:?}");
    assert!(!result(c.ask(&show(&videos.path))).0 && !result(c.ask(&show(&format!("{}/run.sh", videos.path)))).0);
}
