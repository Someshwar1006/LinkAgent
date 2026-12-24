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
    exe: PathBuf,
    env: Vec<(String, String)>,
}

impl Laptop {
    pub fn start(name: &str) -> Laptop {
        Laptop::with(name, &[("config.json", r#"{"lan_port":0}"#)])
    }
    pub fn with(name: &str, files: &[(&str, &str)]) -> Laptop {
        Laptop::with_env(name, files, &[])
    }
    pub fn with_env(name: &str, files: &[(&str, &str)], env: &[(&str, &str)]) -> Laptop {
        let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("data")).unwrap();
        for (f, text) in files {
            std::fs::write(home.join("data").join(f), text).unwrap();
        }
        let exe = env!("CARGO_BIN_EXE_linkagent").into();
        let l = Laptop { home, exe, env: env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() };
        assert!(l.cli(&["start"]).contains("Started"));
        l
    }
    /// Laid out like the real folder, so the agent has to find its data by itself. Not started.
    pub fn folder(name: &str) -> Laptop {
        let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::create_dir_all(home.join("data")).unwrap();
        // A link, because starting a program fails while any test still has it open for writing.
        std::fs::hard_link(env!("CARGO_BIN_EXE_linkagent"), home.join("bin/linkagent")).unwrap();
        std::os::unix::fs::symlink("bin/linkagent", home.join("linkagent")).unwrap();
        std::fs::write(home.join("data/config.json"), r#"{"lan_port":0}"#).unwrap();
        Laptop { exe: home.join("linkagent"), home, env: Vec::new() }
    }
    /// The same folder in another place, copied while the agent is stopped.
    pub fn copy(&self, name: &str) -> Laptop {
        let home = self.home.with_file_name(name);
        let _ = std::fs::remove_dir_all(&home);
        assert!(Command::new("cp").arg("-a").arg(&self.home).arg(&home).status().unwrap().success());
        Laptop { exe: home.join("linkagent"), home, env: self.env.clone() }
    }
    /// The port for phones, as the agent reports it.
    pub fn port(&self) -> u16 {
        let s = self.cli(&["status"]);
        let (_, rest) = s.split_once("listening on port ").unwrap_or_else(|| panic!("{s}"));
        rest.split(|c: char| !c.is_ascii_digit()).next().unwrap().parse().unwrap()
    }
    pub fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(&self.exe);
        c.args(args).env_remove("LINKAGENT_HOME").env("LINKAGENT_DRY_RUN", "1").envs(self.env.clone());
        if !self.exe.starts_with(&self.home) {
            c.env("LINKAGENT_HOME", &self.home);
        }
        c
    }
    pub fn cli(&self, args: &[&str]) -> String {
        let o = self.cmd(args).output().unwrap();
        String::from_utf8(o.stdout).unwrap() + &String::from_utf8(o.stderr).unwrap()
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
    /// What the agent printed, including its pretend notifications.
    pub fn output(&self) -> String {
        std::fs::read_to_string(self.home.join("logs/agent.log")).unwrap_or_default()
    }

    /// Waits for a pretend reminder notification and returns its number.
    pub fn rings(&self, text: &str) -> u32 {
        let want = format!(": Reminder: {text}\n");
        let mut n = None;
        until(&format!("reminder {text}"), || {
            n = self.output().lines().find(|l| format!("{l}\n").ends_with(&want)).map(String::from);
            n.is_some()
        });
        n.unwrap().split_whitespace().nth(3).unwrap().trim_end_matches(':').parse().unwrap()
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
        if let Some((_, crash)) = log.split_once("panicked") {
            let crash: String = crash.chars().take(500).collect();
            match std::thread::panicking() {
                true => eprintln!("the agent crashed: {crash}"),
                false => panic!("the agent crashed: {crash}"),
            }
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
    ToLaptop::Do { id, at: 0, text: text.into(), chat: false }
}

pub fn result(r: Result<ToPhone, Error>) -> (bool, String) {
    match r {
        Ok(ToPhone::Result { ok, msg, .. }) => (ok, msg),
        r => panic!("{r:?}"),
    }
}

/// Waits for something that happens shortly after the call that caused it.
pub fn until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(15), "never happened: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

/// Presses a button on a notification, as the desktop would. Needs the session bus.
pub fn press(n: u32, button: &str) -> bool {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        eprintln!("skipped: no session bus");
        return false;
    }
    let n = n.to_string();
    let args =
        ["--user", "emit", "/org/freedesktop/Notifications", "org.freedesktop.Notifications", "ActionInvoked", "us", &n, button];
    assert!(Command::new("busctl").args(args).status().unwrap().success());
    true
}
