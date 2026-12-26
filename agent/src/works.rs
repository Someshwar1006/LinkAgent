//! What is being worked on: builds and other long commands, what AI agents report, and where Claude is. Answers "is the build
//! done" and "what is Claude doing". All of it is read here and none of it leaves this laptop.
use linkagent_core::chat::{Phase, Report};
use serde_json::Value;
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

/// The name of a script that is some work with an end: it has such a word in it, or the one that was asked about.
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

fn script(args: &[String], asked: &str) -> Option<String> {
    const WORK: [&str; 12] = ["build", "compile", "render", "train", "test", "deploy", "export", "convert", "encode", "backup", "finetune", "benchmark"];
    let base = |a: &str| a.rsplit('/').next().unwrap_or(a).to_string();
    let runs = base(args.first()?);
    if !["bash", "sh", "zsh", "python", "node", "bun", "deno", "perl", "ruby"].contains(&runs.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.')) {
        return None;
    }
    let at = script_at(args)?;
    let name = base(&args[at]);
    let (low, module) = (name.to_lowercase(), args[at - 1] == "-m");
    let file = module || [".sh", ".py", ".js", ".ts", ".mjs", ".pl", ".rb"].iter().any(|e| low.ends_with(e));
    (file && name.len() < 60 && low.split(|c: char| !c.is_alphanumeric()).any(|w| WORK.iter().any(|x| w.starts_with(x)) || asked.len() > 3 && w.starts_with(asked))).then_some(name)
}

/// A command that runs: its name with the word that says what it does, its folder, and for how many seconds.
fn running(proc: &Path, asked: &str) -> Vec<(String, String, u64)> {
    let up: f64 = std::fs::read_to_string(proc.join("uptime")).ok().and_then(|s| s.split(' ').next()?.parse().ok()).unwrap_or(0.0);
    let me = format!("Uid:\t{}\t", unsafe { libc::getuid() });
    let mut l: Vec<(String, String, u64)> = Vec::new();
    for p in std::fs::read_dir(proc).into_iter().flatten().flatten().map(|d| d.path()) {
        if !p.file_name().is_some_and(|n| n.to_string_lossy().bytes().all(|b| b.is_ascii_digit())) {
            continue;
        }
        let Ok(all) = std::fs::read(p.join("cmdline")) else { continue };
        let args: Vec<String> = all.split(|b| *b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
        let base = |a: &str| a.rsplit('/').next().unwrap_or(a).to_string();
        // Scripts are run by another program: "node /usr/bin/npm run build".
        let known = args.iter().take(2).enumerate().find_map(|(i, a)| BUILDS.iter().find(|b| b.0 == base(a)).map(|b| (i, b.1.to_string())));
        // Gradle is a Java program, and "tools/build-app.sh" or "python render.py" say by their names what they are for.
        let known = known.or_else(|| args.iter().position(|a| a.starts_with("org.gradle.launcher.GradleMain") || a.starts_with("org.gradle.wrapper")).map(|i| (i, "gradle".into())));
        let Some((i, name)) = known.or_else(|| script(&args, asked).map(|n| (args.len(), n))) else { continue };
        if !std::fs::read_to_string(p.join("status")).is_ok_and(|s| s.contains(&me)) {
            continue;
        }
        let what = args.iter().skip(i + 1).find(|a| !a.starts_with(['-', '+']) && a.len() < 24 && !a.contains('/')).cloned().unwrap_or_default();
        let dir = std::fs::read_link(p.join("cwd")).ok().and_then(|d| Some(d.file_name()?.to_string_lossy().into_owned())).unwrap_or_default();
        let stat = std::fs::read_to_string(p.join("stat")).unwrap_or_default();
        let start: f64 = stat.rsplit(')').next().and_then(|s| s.split_whitespace().nth(19)?.parse().ok()).unwrap_or(0.0);
        let secs = (up - start / 100.0).max(0.0) as u64;
        let name = if what.is_empty() { name } else { format!("{name} {what}") };
        // Many start copies of themselves. The one that runs longest is the one somebody started.
        match l.iter_mut().find(|x| x.0 == name && x.1 == dir) {
            Some(x) => x.2 = x.2.max(secs),
            None => l.push((name, dir, secs)),
        }
    }
    l.sort_by_key(|x| x.2);
    l.truncate(5);
    l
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
    let (mut folder, mut said, mut over) = (String::new(), String::new(), false);
    for v in text.lines().rev().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        if v["isSidechain"] == true {
            continue;
        }
        if folder.is_empty() {
            folder = v["cwd"].as_str().map(|d| d.rsplit('/').next().unwrap_or(d).to_string()).unwrap_or_default();
        }
        if said.is_empty() && v["type"] == "assistant" {
            let words = v["message"]["content"].as_array().into_iter().flatten().filter(|c| c["type"] == "text").filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join(" ");
            if !words.trim().is_empty() {
                over = v["message"]["stop_reason"] == "end_turn";
                said = cut(&words.replace(['*', '`', '#'], ""), 260);
            }
        }
        if !folder.is_empty() && !said.is_empty() {
            break;
        }
    }
    (!said.is_empty()).then_some(Session { folder, at: m.mtime(), said, over })
}

/// The sessions of the last twelve hours, the newest first.
fn sessions(home: &Path, now: i64) -> Vec<Session> {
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
    l.iter().rev().take(4).filter_map(|(_, p)| session(p)).collect()
}

/// The answer to a question about work. `what` is "claude", "build" and so on.
pub fn say(reports: &Works, what: &str, home: &Path, now: i64) -> String {
    let agent = what == "claude" || what == "agent";
    let mut out: Vec<String> = reports.0.iter().take(6).map(|r| format!("\u{2022} {}", line(r, now))).collect();
    let runs = running(Path::new("/proc"), what);
    for (name, dir, secs) in &runs {
        let dir = if dir.is_empty() { String::new() } else { format!(" in {dir}") };
        out.push(format!("\u{2022} {name}{dir}, for {} now", crate::care::long(*secs as i64)));
    }
    if !agent && !runs.is_empty() {
        out.insert(reports.0.len().min(6), "Still running:".into());
    }
    if !agent && runs.is_empty() {
        out.insert(0, "No build or other long command runs right now.".into());
    }
    if agent || runs.is_empty() {
        for s in sessions(home, now).into_iter().take(if agent { 4 } else { 1 }) {
            let how = if now - s.at < 90 && !s.over { "is at work".into() } else if s.over { format!("finished its answer {}", ago(now - s.at)) } else { format!("last did something {}", ago(now - s.at)) };
            out.push(format!("\u{2022} Claude in {} {how}. It said: \u{201c}{}\u{201d}", if s.folder.is_empty() { "a chat" } else { &s.folder }, s.said));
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
            r#"{"type":"user","cwd":"/home/a/Website","message":{"content":"thanks"}}"#,
        ];
        std::fs::write(p.join("s.jsonl"), l.join("\n")).unwrap();
        let now = jiff::Timestamp::now().as_second();
        let s = sessions(&d, now);
        assert_eq!((s[0].folder.as_str(), s[0].said.as_str(), s[0].over), ("Website", "The site is ready.", true));
        let said = say(&Works::default(), "claude", &d, now);
        assert!(said.contains("Claude in Website finished its answer just now. It said: \u{201c}The site is ready.\u{201d}"), "{said}");
        std::fs::remove_dir_all(d).unwrap();
    }
}
