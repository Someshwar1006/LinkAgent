//! What is being worked on: builds and other long commands, what AI agents report, and where Claude is. Answers "is the build
//! done" and "what is Claude doing". All of it is read here and none of it leaves this laptop.
use linkagent_core::chat::{Phase, Report};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const MOST: usize = 12;
const LONG: usize = 600;

/// The latest from every agent, the newest first.
#[derive(Default)]
pub struct Works(pub Vec<Report>);

fn cut(s: &str, most: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= most { s } else { format!("{}\u{2026}", s.chars().take(most).collect::<String>().trim_end()) }
}

impl Works {
    /// A report. Says whether it is the end of that work, which is worth a word to the user.
    pub fn take(&mut self, r: Report) -> Result<bool, String> {
        let r = Report { from: cut(&r.from, 40), task: cut(&r.task, 80), text: cut(&r.text, LONG), percent: r.percent.map(|p| p.min(100)), ..r };
        if r.task.is_empty() && r.text.is_empty() {
            return Err("Say what it is about, for example: linkagent report --from Claude --task \"Website\" --progress 40 \"Writing the tests\"".into());
        }
        let old = self.0.iter().position(|o| o.from == r.from && o.task == r.task).map(|i| self.0.remove(i));
        let over = !matches!(r.phase, Phase::Running) && old.is_none_or(|o| o.phase != r.phase || o.text != r.text);
        self.0.insert(0, r);
        self.0.truncate(MOST);
        Ok(over)
    }

    /// Whether somebody of one of these names says how far it is.
    pub fn tells(&self, by: &[String], now: i64) -> bool {
        let fresh = |x: &&Report| x.phase == Phase::Paused || x.phase == Phase::Running && now - x.at < 600;
        self.0.iter().filter(fresh).any(|x| words(&x.from).any(|w| by.contains(&w)))
    }

    /// Forgets what has been over for a while, and what nobody has said anything about for a day.
    pub fn tidy(&mut self, now: i64) -> bool {
        let n = self.0.len();
        self.0.retain(|r| now - r.at < if r.phase == Phase::Running { 86_400 } else { 6 * 3600 });
        n != self.0.len()
    }
}

pub fn line(r: &Report, now: i64) -> String {
    let who = match (r.from.as_str(), r.task.as_str()) {
        ("", t) | (t, "") => t.to_string(),
        (f, t) => format!("{f}, {t}"),
    };
    let how = match (r.phase, r.percent) {
        (Phase::Done, _) => "done".to_string(),
        (Phase::Failed, _) => "failed".into(),
        (Phase::Paused, _) => "waits".into(),
        (_, Some(p)) => format!("{p}%"),
        _ => "at work".into(),
    };
    let text = if r.text.is_empty() { String::new() } else { format!(". {}", r.text) };
    format!("{who}: {how}, {}{text}", ago(now - r.at))
}

fn ago(secs: i64) -> String {
    if secs < 45 { "just now".into() } else { format!("{} ago", crate::care::long(secs)) }
}

/// Commands that take long and that people wait for.
const BUILDS: &[(&str, &str)] = &[
    ("cargo", "cargo"), ("gradle", "gradle"), ("gradlew", "gradle"), ("make", "make"), ("ninja", "ninja"), ("cmake", "cmake"), ("mvn", "maven"), ("npm", "npm"), ("pnpm", "pnpm"), ("yarn", "yarn"),
    ("webpack", "webpack"), ("ffmpeg", "ffmpeg"), ("blender", "blender"), ("makepkg", "makepkg"), ("docker", "docker"), ("pytest", "pytest"), ("rsync", "rsync"), ("hashcat", "hashcat"), ("go", "go"), ("dotnet", "dotnet"),
];

/// Where the script stands in "python -W ignore render.py", or the module after "-m". Not for "-c", where a whole program stands in
/// place of a name.
pub fn script_at(args: &[String]) -> Option<usize> {
    let mut i = 1;
    loop {
        match args.get(i)?.as_str() {
            "-m" => return args.get(i + 1).map(|_| i + 1),
            "-c" | "-e" => return None,
            "-W" | "-X" => i += 2,
            a if a.starts_with('-') => i += 1,
            _ => return Some(i),
        }
    }
}

/// The name of a script or module that runs, and where it stands.
fn script_of(args: &[String]) -> Option<(String, usize)> {
    let base = |a: &str| a.rsplit('/').next().unwrap_or(a).to_string();
    let runs = base(args.first()?);
    if !["bash", "sh", "zsh", "python", "node", "bun", "deno", "perl", "ruby"].contains(&runs.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.')) {
        return None;
    }
    let at = script_at(args)?;
    let name = base(&args[at]);
    let low = name.to_lowercase();
    let file = args[at - 1] == "-m" || [".sh", ".py", ".js", ".ts", ".mjs", ".pl", ".rb"].iter().any(|e| low.ends_with(e));
    (file && name.len() < 60).then_some((name, at))
}

/// The name of a script that is some work with an end: it has such a word in it, or the one that was asked about.
fn script(args: &[String], asked: &str) -> Option<String> {
    const WORK: [&str; 12] = ["build", "compile", "render", "train", "test", "deploy", "export", "convert", "encode", "backup", "finetune", "benchmark"];
    let (name, _) = script_of(args)?;
    let low = name.to_lowercase();
    (low.split(|c: char| !c.is_alphanumeric()).any(|w| WORK.iter().any(|x| w.starts_with(x)) || asked.len() > 3 && w.starts_with(asked))).then_some(name)
}

/// A program of the user's that runs.
struct Proc {
    args: Vec<String>,
    parent: u32,
    dir: String,
    /// For how long it runs, how long it has worked, and how long those it started and that are over have, in seconds.
    age: f64,
    cpu: f64,
    past: f64,
}

fn procs(proc: &Path) -> HashMap<u32, Proc> {
    use std::os::unix::fs::MetadataExt;
    let up: f64 = std::fs::read_to_string(proc.join("uptime")).ok().and_then(|s| s.split(' ').next()?.parse().ok()).unwrap_or(0.0);
    // SAFETY: it only reads a number of this process.
    let me = unsafe { libc::getuid() };
    let one = |p: PathBuf| {
        let pid: u32 = p.file_name()?.to_str()?.parse().ok()?;
        if p.metadata().ok()?.uid() != me {
            return None;
        }
        let args: Vec<String> = std::fs::read(p.join("cmdline")).ok()?.split(|b| *b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
        let stat = std::fs::read_to_string(p.join("stat")).ok()?;
        let l: Vec<f64> = stat.rsplit(')').next()?.split_whitespace().skip(1).map(|n| n.parse().unwrap_or(0.0)).collect();
        let dir = std::fs::read_link(p.join("cwd")).ok().and_then(|d| Some(d.file_name()?.to_string_lossy().into_owned())).unwrap_or_default();
        let at = |i: usize| l.get(i).copied().unwrap_or(0.0);
        Some((pid, Proc { args, parent: at(0) as u32, dir, age: (up - at(18) / 100.0).max(0.0), cpu: (at(10) + at(11)) / 100.0, past: (at(12) + at(13)) / 100.0 }))
    };
    std::fs::read_dir(proc).into_iter().flatten().flatten().filter_map(|d| one(d.path())).collect()
}

/// How long a program and all that it started have worked so far, in seconds.
pub fn worked(proc: &Path, pid: u32) -> f64 {
    let all = procs(proc);
    let under = |mut p: u32| (0..16).any(|_| p == pid || { p = all.get(&p).map_or(0, |x| x.parent); false });
    all.iter().filter(|(p, _)| under(**p)).map(|(_, x)| x.cpu + x.past).sum()
}

/// The first word after the name that says what it does: "npm run", "factory stock".
fn verb(args: &[String], at: usize) -> Option<&String> {
    args.iter().skip(at + 1).find(|a| !a.starts_with(['-', '+']) && a.len() < 24 && !a.contains('/'))
}

/// A command that runs.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// Its name with the word that says what it does.
    pub name: String,
    pub pid: u32,
    /// The part of it that is at work right now.
    step: String,
    dir: String,
    secs: u64,
    /// One of the well-known ones, which mostly build something and always end.
    pub known: bool,
    /// The words in the names of the scripts that started it, its own included.
    by: Vec<String>,
}

/// The words that tell one name from another: "Shorts Factory" and "factory.py" share one.
fn words(s: &str) -> impl Iterator<Item = String> + '_ {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 3).map(str::to_lowercase)
}

/// The words in the name of a script, if that is what these arguments run.
pub fn script_words(args: &[String]) -> Vec<String> {
    script_of(args).into_iter().flat_map(|s| words(&s.0).collect::<Vec<_>>()).collect()
}

/// Whether the one who started it says itself how far it is. "ffmpeg" next to the card of the film it makes would be the same work twice.
fn told(r: &Run, reports: &Works, now: i64) -> bool {
    reports.tells(&r.by, now)
}

/// What runs and has an end, the newest first.
fn running(proc: &Path, asked: &str) -> Vec<Run> {
    let all = procs(proc);
    let mut l: Vec<Run> = Vec::new();
    let mut add = |r: Run| {
        // Many start copies of themselves. The one that runs longest is the one somebody started.
        match l.iter_mut().find(|x| x.name == r.name && x.dir == r.dir) {
            Some(x) if x.secs >= r.secs => {}
            Some(x) => *x = r,
            None => l.push(r),
        }
    };
    let base = |a: &str| a.rsplit('/').next().unwrap_or(a).to_string();
    let by = |mut p: u32| {
        let mut l = Vec::new();
        for _ in 0..16 {
            let Some(x) = all.get(&p) else { break };
            l.extend(script_words(&x.args));
            p = x.parent;
        }
        l
    };
    let named = |name: String, args: &[String], at: usize| verb(args, at).map_or(name.clone(), |w| format!("{name} {w}"));
    for (pid, p) in &all {
        // Scripts are run by another program: "node /usr/bin/npm run build".
        let known = p.args.iter().take(2).enumerate().find_map(|(i, a)| BUILDS.iter().find(|b| b.0 == base(a)).map(|b| (i, b.1.to_string())));
        // Gradle is a Java program, and "tools/build-app.sh" or "python render.py" say by their names what they are for.
        let known = known.or_else(|| p.args.iter().position(|a| a.starts_with("org.gradle.launcher.GradleMain") || a.starts_with("org.gradle.wrapper")).map(|i| (i, "gradle".into())));
        let tool = known.is_some();
        if let Some((i, name)) = known.or_else(|| script(&p.args, asked).map(|n| (p.args.len(), n))) {
            add(Run { name: named(name, &p.args, i), pid: *pid, step: String::new(), dir: p.dir.clone(), secs: p.age as u64, known: tool, by: by(*pid) });
            continue;
        }
        // Any other script that has been hard at work for a while. It goes by the name of the one that started it.
        let Some((step, _)) = script_of(&p.args).filter(|_| p.age > 60.0 && p.cpu > p.age * 0.1) else { continue };
        let (mut top, mut id, mut deep) = (p, *pid, 0);
        while let Some(up) = all.get(&top.parent).filter(|u| deep < 6 && script_of(&u.args).is_some()) {
            (id, top, deep) = (top.parent, up, deep + 1);
        }
        let Some((name, at)) = script_of(&top.args) else { continue };
        add(Run { name: named(name, &top.args, at), pid: id, step: if deep > 0 { step } else { String::new() }, dir: top.dir.clone(), secs: top.age as u64, known: false, by: by(id) });
    }
    l.sort_by_key(|x| x.secs);
    l.truncate(5);
    l
}

/// What somebody means who waits for "the render", "the build" or just "it": what has that word in its name, else the
/// likeliest of what runs.
pub fn find(proc: &Path, asked: &str) -> Option<Run> {
    const ANY: [&str; 16] = ["", "render", "rendering", "build", "compile", "compiling", "compilation", "test", "script", "job", "task", "process", "project", "training", "encoding", "work"];
    let named = |r: &Run| !asked.is_empty() && r.name.to_lowercase().contains(asked);
    let builds = ["build", "compil", "test"].iter().any(|w| asked.starts_with(w));
    running(proc, asked).into_iter().filter(|r| named(r) || ANY.contains(&asked)).max_by_key(|r| (named(r), r.known == builds, r.secs))
}

/// Where a session of Claude Code is: its folder, when it last wrote, and what it said last.
#[derive(Debug, PartialEq)]
pub struct Session {
    pub folder: String,
    pub at: i64,
    pub said: String,
    /// It has said all it wanted to and waits for an answer.
    pub over: bool,
}

/// The end of one of its logs.
fn session(p: &Path) -> Option<Session> {
    use std::os::unix::fs::MetadataExt;
    let mut f = std::fs::File::open(p).ok()?;
    let m = f.metadata().ok()?;
    f.seek(SeekFrom::Start(m.len().saturating_sub(400_000))).ok()?;
    let mut b = Vec::new();
    f.take(400_000).read_to_end(&mut b).ok()?;
    let text = String::from_utf8_lossy(&b);
    let (mut folder, mut said, mut over, mut asked) = (String::new(), String::new(), false, false);
    for v in text.lines().rev().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        if v["isSidechain"] == true {
            continue;
        }
        // Something was said to it since, and it has not answered yet.
        let c = &v["message"]["content"];
        asked |= said.is_empty() && v["type"] == "user" && v["isMeta"] != true && (c.is_string() || c.as_array().is_some_and(|l| l.iter().any(|x| x["type"] == "text")));
        if folder.is_empty() {
            folder = v["cwd"].as_str().map(|d| d.rsplit('/').next().unwrap_or(d).to_string()).unwrap_or_default();
        }
        if said.is_empty() && v["type"] == "assistant" {
            let words = v["message"]["content"].as_array().into_iter().flatten().filter(|c| c["type"] == "text").filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join(" ");
            if !words.trim().is_empty() {
                over = v["message"]["stop_reason"] == "end_turn" && !asked;
                said = cut(&words.replace(['*', '`', '#'], ""), 260);
            }
        }
        if !folder.is_empty() && !said.is_empty() {
            break;
        }
    }
    (!said.is_empty()).then_some(Session { folder, at: m.mtime(), said, over })
}

/// The logs of the last twelve hours, the newest first.
fn logs(home: &Path, now: i64) -> Vec<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let mut l: Vec<(i64, PathBuf)> = Vec::new();
    for d in std::fs::read_dir(home.join(".claude/projects")).into_iter().flatten().flatten() {
        for f in std::fs::read_dir(d.path()).into_iter().flatten().flatten() {
            let p = f.path();
            if p.extension().is_some_and(|e| e == "jsonl") {
                l.extend(f.metadata().ok().map(|m| (m.mtime(), p)));
            }
        }
    }
    l.retain(|(at, _)| now - at < 12 * 3600);
    l.sort();
    l.into_iter().rev().take(4).map(|x| x.1).collect()
}

fn sessions(home: &Path, now: i64) -> Vec<Session> {
    logs(home, now).iter().filter_map(|p| session(p)).collect()
}

fn title(s: &Session) -> String {
    format!("Claude in {}", if s.folder.is_empty() { "a chat" } else { &s.folder })
}

/// The sessions of Claude Code that are at work: where they write, and what to call them.
pub fn at_work(home: &Path, now: i64) -> Vec<(PathBuf, String)> {
    let l = logs(home, now).into_iter().filter_map(|p| session(&p).map(|s| (p, s)));
    l.filter(|(_, s)| !s.over && now - s.at < 600).map(|(p, s)| (p, title(&s))).collect()
}

/// What it said last, once it has answered.
pub fn answered(log: &Path) -> Option<String> {
    session(log).filter(|s| s.over).map(|s| s.said)
}

/// The answer to a question about work. `what` is "claude", "build" and so on.
pub fn say(reports: &Works, what: &str, home: &Path, now: i64) -> String {
    let agent = what == "claude" || what == "agent";
    let mut out: Vec<String> = reports.0.iter().take(6).map(|r| format!("\u{2022} {}", line(r, now))).collect();
    let mut runs = running(Path::new("/proc"), what);
    runs.retain(|r| !told(r, reports, now));
    for r in &runs {
        let dir = if r.dir.is_empty() { String::new() } else { format!(" in {}", r.dir) };
        let step = if r.step.is_empty() { String::new() } else { format!(". It is at {}", r.step) };
        out.push(format!("\u{2022} {}{dir}, for {} now{step}", r.name, crate::care::long(r.secs as i64)));
    }
    if !agent && !runs.is_empty() {
        out.insert(reports.0.len().min(6), "Still running:".into());
    }
    if !agent && runs.is_empty() && !reports.0.iter().any(|r| r.phase == Phase::Running) {
        out.insert(0, "No build or other long command runs right now.".into());
    }
    if agent || runs.is_empty() {
        for s in sessions(home, now).into_iter().take(if agent { 4 } else { 1 }) {
            let how = if now - s.at < 90 && !s.over { "is at work".into() } else if s.over { format!("finished its answer {}", ago(now - s.at)) } else { format!("last did something {}", ago(now - s.at)) };
            out.push(format!("\u{2022} {} {how}. It said: \u{201c}{}\u{201d}", title(&s), s.said));
        }
    }
    if out.is_empty() { "No agent is at work, and none has reported anything.".into() } else { out.join("\n") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_by_their_names() {
        let s = |line: &str, asked: &str| script(&line.split(' ').map(String::from).collect::<Vec<_>>(), asked);
        assert_eq!(s("/bin/bash tools/build-app.sh", "build").as_deref(), Some("build-app.sh"));
        assert_eq!(s("python3.12 -u /home/a/video/render_scene.py --all", "build").as_deref(), Some("render_scene.py"));
        assert_eq!(s("python -m pick.voices", "").as_deref(), None);
        assert_eq!(s("env/bin/python -W ignore -m stock.render --fast", "").as_deref(), Some("stock.render"));
        assert_eq!(s("python -W ignore /x/films/render.py", "render").as_deref(), Some("render.py"));
        assert_eq!(s("python3 /x/voice/dubbing.py", "dubbing").as_deref(), Some("dubbing.py"));
        assert!(s("bash -c build_it", "build").is_none() && s("/usr/bin/chrome build.sh", "build").is_none() && s("bash", "").is_none() && s("zsh -l", "").is_none());
    }

    #[test]
    fn work_that_runs() {
        let d = std::env::temp_dir().join(format!("la-procs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let one = |pid: u32, parent: u32, line: &str, cpu: u32, start: u32| {
            let p = d.join(pid.to_string());
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("cmdline"), line.replace(' ', "\0")).unwrap();
            std::fs::write(p.join("stat"), format!("{pid} (a b) S {parent} 1 1 0 -1 4 0 0 0 0 {cpu} 0 0 0 20 0 1 0 {start} 0 0")).unwrap();
            std::os::unix::fs::symlink("/home/a/Films", p.join("cwd")).unwrap();
        };
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("uptime"), "10000.0 1.0").unwrap();
        // A pipeline that sleeps while its step works, a server that does next to nothing, and one that is asked for by name.
        one(10, 1, "env/bin/python -W ignore -m factory stock run", 100, 100_000);
        one(11, 10, "env/bin/python factory/voice/pick.py --all", 50_000, 900_000);
        one(12, 1, "python -m films.ui", 100, 100_000);
        one(13, 1, "/usr/bin/cargo build --release", 10, 998_000);
        let l: Vec<(String, u32, String, u64)> = running(&d, "render").into_iter().map(|r| (r.name, r.pid, r.step, r.secs)).collect();
        assert_eq!(l, [("cargo build".to_string(), 13, String::new(), 20), ("factory stock".into(), 10, "pick.py".into(), 9000)]);
        // What the pipeline runs is its own work, and its card says so already. A build that has nothing to do with it is not.
        one(14, 11, "/x/bin/ffmpeg -i a.wav b.mp4", 10, 999_000);
        let w = |phase, at| Works(vec![Report { from: "Shorts Factory".into(), task: "Barefoot".into(), phase, at, ..Default::default() }]);
        let left = |w: Works| running(&d, "").into_iter().filter(|r| !told(r, &w, 1000)).map(|r| r.pid).collect::<Vec<_>>();
        assert_eq!(left(w(Phase::Running, 900)), [13]);
        assert_eq!([left(w(Phase::Running, 100)).len(), left(w(Phase::Done, 990)).len(), left(w(Phase::Paused, 100)).len()], [3, 3, 1]);
        std::fs::remove_dir_all(d.join("14")).unwrap();
        let find = |w: &str| find(&d, w).map(|r| r.pid);
        assert_eq!([10, 11, 12].map(|p| worked(&d, p)), [501.0, 500.0, 1.0]);
        assert_eq!(["render", "build", "", "films", "factory", "blender"].map(find), [Some(10), Some(13), Some(10), Some(12), Some(10), None]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn reports_replace_each_other() {
        let mut w = Works::default();
        let r = |phase, text: &str, at| Report { from: "Claude".into(), task: "Site".into(), text: text.into(), phase, percent: Some(140), at };
        assert_eq!(w.take(r(Phase::Running, "tests", 100)), Ok(false));
        assert_eq!(w.take(r(Phase::Done, "all\n good", 200)), Ok(true));
        assert_eq!(w.take(r(Phase::Done, "all good", 210)), Ok(false));
        assert_eq!((w.0.len(), w.0[0].percent), (1, Some(100)));
        assert_eq!(line(&w.0[0], 220), "Claude, Site: done, just now. all good");
        assert!(w.take(Report::default()).is_err());
        assert!(w.tidy(200 + 7 * 3600) && w.0.is_empty());
    }

    #[test]
    fn the_end_of_a_session() {
        let d = std::env::temp_dir().join(format!("la-works-{}", std::process::id()));
        let p = d.join(".claude/projects/x");
        std::fs::create_dir_all(&p).unwrap();
        let l = [
            r#"cut off {"#,
            r#"{"type":"assistant","cwd":"/home/a/Website","message":{"stop_reason":"end_turn","content":[{"type":"text","text":"The **site** is ready."}]}}"#,
            r#"{"type":"user","isMeta":true,"cwd":"/home/a/Website","message":{"content":"a note"}}"#,
        ];
        std::fs::write(p.join("s.jsonl"), l.join("\n")).unwrap();
        let now = jiff::Timestamp::now().as_second();
        let s = sessions(&d, now);
        assert_eq!((s[0].folder.as_str(), s[0].said.as_str(), s[0].over), ("Website", "The site is ready.", true));
        let said = say(&Works::default(), "claude", &d, now);
        assert!(said.contains("Claude in Website finished its answer just now. It said: \u{201c}The site is ready.\u{201d}"), "{said}");
        assert!(at_work(&d, now).is_empty() && answered(&p.join("s.jsonl")).is_some());
        let more = r#"{"type":"user","cwd":"/home/a/Website","message":{"content":[{"type":"text","text":"and now the blog"}]}}"#;
        std::fs::write(p.join("s.jsonl"), format!("{}\n{more}", l.join("\n"))).unwrap();
        assert_eq!(at_work(&d, now).iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["Claude in Website"]);
        assert!(answered(&p.join("s.jsonl")).is_none());
        std::fs::remove_dir_all(d).unwrap();
    }
}
