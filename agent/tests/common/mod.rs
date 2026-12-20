//! A real agent in its own folder, and the phone's side of talking to it.
#![allow(dead_code)] // each test file uses a part
use linkagent_core::client::{dial, pair};
use linkagent_core::{generate, Error, Pair, PairCode, ToLaptop, ToPhone};
use std::io::{BufRead, BufReader, Read};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub const WAIT: Duration = Duration::from_secs(2);

pub struct Laptop {
    pub home: PathBuf,
}

impl Laptop {
    pub fn start(name: &str) -> Laptop {
        Laptop::with(name, &[("config.json", r#"{"lan_port":0}"#)])
    }
    pub fn with(name: &str, files: &[(&str, &str)]) -> Laptop {
        let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("data")).unwrap();
        for (f, text) in files {
            std::fs::write(home.join("data").join(f), text).unwrap();
        }
        let l = Laptop { home };
        assert!(l.cli(&["start"]).contains("Started"));
        l
    }
    pub fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_linkagent"));
        c.args(args).env("LINKAGENT_HOME", &self.home).env("LINKAGENT_DRY_RUN", "1");
        c
    }
    pub fn cli(&self, args: &[&str]) -> String {
        String::from_utf8(self.cmd(args).output().unwrap().stdout).unwrap()
    }
    pub fn show_code(&self) -> (PairCode, Child, BufReader<std::process::ChildStdout>) {
        let mut c = self.cmd(&["pair", "--text"]).stdout(Stdio::piped()).spawn().unwrap();
        let mut out = BufReader::new(c.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        (PairCode::decode(&line).unwrap(), c, out)
    }
    pub fn paired(&self, name: &str) -> (Pair, PairCode) {
        let (code, mut child, mut out) = self.show_code();
        let key = generate().unwrap();
        pair(connect(code.port), &code, &key.private, name).unwrap();
        let mut rest = String::new();
        out.read_to_string(&mut rest).unwrap();
        assert!(rest.contains(&format!("Paired with {name}")), "{rest}");
        assert!(child.wait().unwrap().success());
        (key, code)
    }
    pub fn log(&self) -> String {
        std::fs::read_to_string(self.home.join("logs/actions.jsonl")).unwrap_or_default()
    }
}

impl Drop for Laptop {
    fn drop(&mut self) {
        self.cli(&["stop"]);
        let log = std::fs::read_to_string(self.home.join("logs/agent.log")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&self.home);
        if !std::thread::panicking() {
            assert!(!log.contains("panicked"), "the agent crashed:\n{log}");
        }
    }
}

pub fn connect(port: u16) -> TcpStream {
    dial(&["127.0.0.1".into()], port, WAIT).unwrap()
}

pub fn say(text: &str) -> ToLaptop {
    // A new id each time, as the app does.
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let id = format!("c{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    ToLaptop::Do { id, at: 0, text: text.into() }
}

pub fn result(r: Result<ToPhone, Error>) -> (bool, String) {
    match r {
        Ok(ToPhone::Result { ok, msg, .. }) => (ok, msg),
        r => panic!("{r:?}"),
    }
}

/// Waits for something that happens shortly after the call that caused it.
pub fn until(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(5), "never happened: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
