//! Commands in a terminal that take long: copying, packing, building, updating. The app shows them on its Activity page.
//! A glance reads the short name of every program. Only what is on the list below is looked at closer. Nothing is stopped or changed.
use crate::care::long;
use crate::transfer::size;
use linkagent_core::chat::{Phase, Report};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// What is over sooner is not worth a card.
const YOUNG: f64 = 20.0;
/// How many of those that are over stay, and for how long.
const OVER: usize = 5;
const SHOW: i64 = 3600;
/// Files that are counted to know how much there is to copy. The drive has enough to do already.
const FILES: u32 = 5000;
pub const FROM: &str = "Terminal";

/// How far it is can be told by what it has written, by how far it has read into a file, by the file it downloads, or not at all.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    Wrote,
    Reads,
    Gets,
    Time,
}

fn base(a: &str) -> &str {
    a.trim_end_matches('/').rsplit('/').next().unwrap_or(a)
}

/// The last part of an address, without a password or a key that may stand in it.
fn page(a: &str) -> &str {
    base(a.split(['?', '#']).next().unwrap_or(a).trim_end_matches(".git"))
}

/// What a command does, in words, and how to tell how far it is. Nothing for one that is quick or never ends, such as a server.
fn what(name: &str, args: &[String], dir: &str) -> Option<(String, Way)> {
    let plain: Vec<&str> = args.iter().map(String::as_str).filter(|a| !a.starts_with('-')).collect();
    let first = plain.first().copied().unwrap_or("");
    let has = |l: &[&str]| args.iter().any(|a| l.contains(&a.as_str()));
    let after = |l: &[&str]| args.iter().position(|a| l.contains(&a.as_str())).and_then(|i| args.get(i + 1)).map(String::as_str);
    let short = |c: char| args.iter().any(|a| a.starts_with('-') && !a.starts_with("--") && a.contains(c));
    let here = |s: String| if dir.is_empty() { s } else { format!("{s} in {dir}") };
    let one = |verb: &str, a: &str| if a.is_empty() { format!("{verb} something") } else { format!("{verb} {}", base(a)) };
    let some = |ok: &[&str]| ok.contains(&first).then(|| (here(format!("{name} {first}")), Way::Time));
    Some(match name {
        "cp" | "mv" | "rsync" | "scp" => {
            let (from, to) = sources(args);
            let verb = if name == "mv" { "Moving" } else { "Copying" };
            let what = match from[..] {
                [] => return None,
                [a] => one(verb, if a == "." { dir } else { a }),
                _ => format!("{verb} {} things", from.len()),
            };
            let to = to.map(|t| t.rsplit(':').next().unwrap_or(t)).map(base).filter(|t| !["", ".", ".."].contains(t));
            (to.map_or(what.clone(), |t| format!("{what} to {t}")), if name == "scp" { Way::Reads } else { Way::Wrote })
        }
        "dd" => {
            let of = |k: &str| args.iter().find_map(|a| a.strip_prefix(k)).map(base);
            (format!("Copying {} to {}", of("if=").unwrap_or("data"), of("of=").unwrap_or("a pipe")), Way::Wrote)
        }
        "tar" | "bsdtar" => {
            let mode = args.first().map(String::as_str).filter(|a| !a.starts_with("--")).unwrap_or("");
            let file = args.iter().map(|a| a.strip_prefix("--file=").unwrap_or(a)).find(|a| [".tar", ".tgz", ".txz", ".tbz", ".tzst"].iter().any(|e| a.contains(e))).unwrap_or("");
            if mode.contains('x') || has(&["--extract"]) { (one("Unpacking", file), Way::Reads) } else { (one("Packing", file), Way::Wrote) }
        }
        "unzip" | "unrar" => (one("Unpacking", plain.iter().find(|a| a.contains('.')).unwrap_or(&"")), Way::Reads),
        "7z" | "7za" | "7zz" | "7zr" => {
            let file = plain.get(1).copied().unwrap_or("");
            if ["x", "e", "t"].contains(&first) { (one("Unpacking", file), Way::Reads) } else { (one("Packing", file), Way::Wrote) }
        }
        "zip" => (one("Packing", first), Way::Wrote),
        "gunzip" | "unxz" | "unzstd" => (one("Unpacking", first), Way::Reads),
        "zstd" | "xz" | "gzip" | "bzip2" | "pigz" | "lz4" => (one(if short('d') || has(&["--decompress"]) { "Unpacking" } else { "Packing" }, first), Way::Reads),
        "sha256sum" | "sha512sum" | "sha1sum" | "md5sum" | "b2sum" | "b3sum" => (one("Checking", first), if plain.len() == 1 { Way::Reads } else { Way::Time }),
        "shred" => (one("Wiping", first), Way::Time),
        "e2image" => (one("Copying the drive", plain.iter().find(|a| a.starts_with("/dev/")).unwrap_or(&first)), Way::Time),
        n if n.starts_with("partclone") => ("Copying a drive".into(), Way::Time),
        n if n.starts_with("mkfs") || n == "mke2fs" => (one("Formatting", plain.last().unwrap_or(&"")), Way::Time),
        n if n.starts_with("fsck") || n == "e2fsck" => (one("Checking the drive", plain.last().unwrap_or(&"")), Way::Time),
        "badblocks" => (one("Testing the drive", plain.last().unwrap_or(&"")), Way::Time),
        "resize2fs" => (one("Resizing", first), Way::Time),
        "ffmpeg" => {
            let out = args.last().filter(|a| !a.starts_with(['-', 'p']) || a.contains('.')).map_or("", String::as_str);
            (if out.contains('.') { one("Making", out) } else { "ffmpeg".into() }, Way::Time)
        }
        "blender" if has(&["-b", "--background"]) => (one("Rendering", plain.iter().find(|a| a.ends_with(".blend")).unwrap_or(&"")), Way::Time),
        "make" | "gmake" | "ninja" | "cmake" | "makepkg" | "mvn" | "pytest" | "meson" => {
            // "make -j8 -C src all": what stands after a number or a folder is the goal.
            let folder = after(&["-C", "--directory", "--build", "-S"]).map(base).filter(|f| !f.starts_with('.') && *f != "build").unwrap_or(dir);
            (if folder.is_empty() { name.into() } else { format!("{name} in {folder}") }, Way::Time)
        }
        "gcc" | "g++" | "cc" | "c++" | "clang" | "clang++" | "rustc" | "nvcc" => {
            let file = plain.iter().find(|a| [".c", ".cc", ".cpp", ".cxx", ".rs", ".cu"].iter().any(|e| a.ends_with(e))).unwrap_or(&"");
            (one("Compiling", file), Way::Time)
        }
        "java" if args.iter().any(|a| a.starts_with("org.gradle.launcher.GradleMain") || a.starts_with("org.gradle.wrapper")) => (here("gradle".into()), Way::Time),
        "cargo" => return some(&["build", "b", "check", "c", "test", "t", "clippy", "install", "doc", "bench", "fetch", "update", "publish"]),
        "npm" | "pnpm" | "yarn" | "bun" => {
            let script = plain.get(1).copied().unwrap_or("");
            match first {
                "install" | "i" | "ci" | "add" | "update" | "test" | "build" => (here(format!("{name} {first}")), Way::Time),
                "" if name == "yarn" => (here("yarn install".into()), Way::Time),
                "run" if ["build", "test", "lint", "compile", "bundle", "deploy"].iter().any(|w| script.starts_with(w)) => (here(format!("{name} run {script}")), Way::Time),
                _ => return None,
            }
        }
        "go" | "dotnet" => return some(&["build", "test", "install", "mod", "publish", "restore", "generate"]),
        "docker" | "podman" => match (first, plain.get(1).copied().unwrap_or("")) {
            ("build" | "pull" | "push" | "save" | "load", _) => return some(&[first]),
            ("compose" | "image" | "buildx", b @ ("build" | "pull" | "push")) => (here(format!("{name} {b}")), Way::Time),
            _ => return None,
        },
        "git" => match first {
            "clone" => (format!("git clone {}", page(plain.get(1).copied().unwrap_or(""))), Way::Time),
            _ => return some(&["fetch", "pull", "push", "gc", "repack", "lfs", "submodule", "checkout", "fsck", "bisect"]),
        },
        "pacman" | "yay" | "paru" => match (short('S'), short('u')) {
            (true, true) => ("Updating the system".into(), Way::Time),
            (false, _) if name != "pacman" && args.is_empty() => ("Updating the system".into(), Way::Time),
            (true, _) => (one("Installing", first), Way::Time),
            _ if short('R') || short('U') => (format!("{name} at work"), Way::Time),
            _ => return None,
        },
        "flatpak" | "pip" | "pip3" | "pipx" | "uv" | "apt" | "apt-get" | "dnf" => match first {
            "install" | "sync" | "download" | "add" => (one("Installing", plain.get(1).unwrap_or(&"")), Way::Time),
            "update" | "upgrade" | "full-upgrade" => (format!("{name} {first}"), Way::Time),
            _ => return None,
        },
        "wget" | "curl" | "aria2c" => {
            let out = after(&["-o", "-O", "--output", "--output-document"]).filter(|o| !o.contains("://") && *o != "-");
            (one("Downloading", out.or(plain.iter().find(|a| a.contains("://")).map(|a| page(a))).unwrap_or("")), Way::Gets)
        }
        "yt-dlp" => ("Downloading a video".into(), Way::Gets),
        "hashcat" => ("hashcat".into(), Way::Time),
        _ => return None,
    })
}

/// The ones above by their first letters, so that a glance is short.
fn listed(name: &str) -> bool {
    const ALL: &str = " cp mv rsync scp dd tar bsdtar unzip unrar 7z 7za 7zz 7zr zip gunzip unxz unzstd zstd xz gzip bzip2 pigz lz4 sha256sum sha512sum sha1sum md5sum b2sum b3sum shred e2image mke2fs e2fsck badblocks resize2fs ffmpeg blender make gmake ninja cmake makepkg mvn pytest meson gcc g++ cc c++ clang clang++ rustc nvcc java cargo npm pnpm yarn bun go dotnet docker podman git pacman yay paru flatpak pip pip3 pipx uv apt apt-get dnf wget curl aria2c yt-dlp hashcat ";
    !name.is_empty() && ALL.contains(&format!(" {name} ")) || ["mkfs", "fsck", "partclone"].iter().any(|p| name.starts_with(p))
}

/// What is copied, and where to.
fn sources(args: &[String]) -> (Vec<&str>, Option<&str>) {
    let (mut l, mut to, mut only) = (Vec::new(), None, false);
    let mut i = 0;
    while let Some(a) = args.get(i).map(String::as_str) {
        i += 1;
        match a {
            _ if only => l.push(a),
            "--" => only = true,
            "-t" | "--target-directory" => {
                to = args.get(i).map(String::as_str);
                i += 1;
            }
            // Options of rsync and scp with a word of their own.
            "-e" | "-S" | "-P" | "-i" | "-o" | "-l" | "--exclude" | "--include" | "--exclude-from" => i += usize::from(a != "-i" && a != "-P" && a != "-S" && a != "-l" || args.get(i).is_some_and(|n| n.parse::<u32>().is_ok())),
            _ if a.starts_with("--target-directory=") => to = a.split_once('=').map(|x| x.1),
            _ if a.starts_with('-') && a.len() > 1 => {}
            _ => l.push(a),
        }
    }
    if to.is_none() && l.len() > 1 {
        to = l.pop();
    }
    (l, to)
}

/// How much there is in some files and folders. 0 if there are too many to count.
fn weigh(paths: Vec<PathBuf>) -> u64 {
    let (mut todo, mut sum, mut n) = (paths, 0, 0);
    while let Some(p) = todo.pop() {
        let Ok(m) = p.symlink_metadata() else { continue };
        n += 1;
        if n > FILES {
            return 0;
        }
        if m.is_dir() {
            todo.extend(std::fs::read_dir(&p).into_iter().flatten().flatten().map(|d| d.path()));
        } else if m.is_file() {
            sum += m.len();
        }
    }
    sum
}

/// "2M", "512", "1G" as dd takes them.
fn amount(s: &str) -> Option<u64> {
    let n = s.trim_end_matches(|c: char| !c.is_ascii_digit());
    let by = match &s[n.len()..] {
        "" | "c" => 1,
        "k" | "K" | "KiB" => 1 << 10,
        "kB" | "KB" => 1000,
        "M" | "MiB" => 1 << 20,
        "MB" => 1_000_000,
        "G" | "GiB" => 1 << 30,
        "GB" => 1_000_000_000,
        _ => return None,
    };
    n.parse::<u64>().ok()?.checked_mul(by)
}

/// How much dd will copy.
fn dd(args: &[String], cwd: &Path) -> u64 {
    let of = |k: &str| args.iter().find_map(|a| a.strip_prefix(k));
    let whole = of("if=").map_or(0, |f| {
        let p = cwd.join(f);
        let drive = || std::fs::read_to_string(Path::new("/sys/class/block").join(base(f)).join("size")).ok()?.trim().parse::<u64>().ok().map(|n| n * 512);
        p.metadata().ok().filter(|m| m.is_file()).map(|m| m.len()).or_else(|| p.starts_with("/dev").then(drive).flatten()).unwrap_or(0)
    });
    let part = of("count=").and_then(amount).and_then(|n| n.checked_mul(amount(of("bs=").or(of("ibs=")).unwrap_or("512"))?)).unwrap_or(0);
    match (whole, part) {
        (w, 0) => w,
        (0, p) => p,
        (w, p) => w.min(p),
    }
}

struct Chore {
    /// When it started, in the kernel's count. The number alone may be somebody else's later.
    start: u64,
    way: Way,
    name: String,
    /// How much there is to do, once that is known.
    total: Arc<AtomicU64>,
    done: u64,
    pace: f64,
    seen: f64,
    age: f64,
    text: String,
    percent: Option<u8>,
    at: i64,
}

#[derive(Default)]
pub struct Chores {
    live: HashMap<u32, Chore>,
    over: Vec<Report>,
    /// KDE Partition Manager is open.
    pub parts: bool,
}

struct Stat {
    parent: u32,
    start: u64,
}

fn stat(p: &Path) -> Option<Stat> {
    let s = std::fs::read_to_string(p.join("stat")).ok()?;
    let mut l = s.rsplit(')').next()?.split_whitespace().skip(1);
    Some(Stat { parent: l.next()?.parse().ok()?, start: l.nth(17)?.parse().ok()? })
}

fn args(p: &Path) -> Vec<String> {
    let b = std::fs::read(p.join("cmdline")).unwrap_or_default();
    let l: Vec<String> = b.split(|b| *b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
    // npm writes "npm run build" over its own name.
    if let [only] = &l[..] { only.split(' ').map(String::from).collect() } else { l }
}

/// How much it has written so far.
fn wrote(p: &Path) -> Option<u64> {
    std::fs::read_to_string(p.join("io")).ok()?.lines().find_map(|l| l.strip_prefix("wchar: ")?.parse().ok())
}

/// What it has written to a file but not counted yet. Within one drive the kernel copies up to 2 GB in one go, and counts after it.
fn ahead(p: &Path) -> u64 {
    let one = |f: std::fs::DirEntry| {
        let m = f.path().metadata().ok().filter(|m| m.is_file())?;
        let info = std::fs::read_to_string(p.join("fdinfo").join(f.file_name())).ok()?;
        let field = |k: &str| info.lines().find_map(|l| l.strip_prefix(k)).map(str::trim);
        let writes = u32::from_str_radix(field("flags:")?, 8).ok()? & 3 != 0;
        writes.then(|| m.len().saturating_sub(field("pos:").and_then(|n| n.parse().ok()).unwrap_or(u64::MAX)))
    };
    // What the terminal is redirected to has a small number.
    let l = std::fs::read_dir(p.join("fd")).into_iter().flatten().flatten();
    l.filter(|f| f.file_name().to_str().and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| n > 2)).filter_map(one).sum()
}

/// How much of a download is there, also from an earlier try. aria2c makes the whole file at once, and some write into a pipe.
fn saved(p: &Path, name: &str) -> Option<u64> {
    let one = |f: std::fs::DirEntry| {
        let m = f.path().metadata().ok().filter(|m| m.is_file())?;
        let info = std::fs::read_to_string(p.join("fdinfo").join(f.file_name())).ok()?;
        let flags = info.lines().find_map(|l| l.strip_prefix("flags:")).and_then(|f| u32::from_str_radix(f.trim(), 8).ok())?;
        (flags & 3 != 0).then_some(m.len())
    };
    let l = std::fs::read_dir(p.join("fd")).into_iter().flatten().flatten();
    let file = l.filter(|f| f.file_name().to_str().and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| n > 2)).filter_map(one).max();
    file.filter(|_| name != "aria2c").or_else(|| wrote(p)).filter(|n| *n > 0)
}

/// The address of a plain download of one whole file, or nothing if asking about it could mean something else.
fn address<'a>(name: &str, args: &'a [String]) -> Option<&'a str> {
    let short = |l: &str| args.iter().any(|a| a.starts_with('-') && !a.starts_with("--") && a.contains(|c| l.contains(c)));
    let long = |l: &[&str]| args.iter().any(|a| l.iter().any(|w| a.starts_with(w)));
    let other = match name {
        "curl" => short("XdFTrK") || long(&["--data", "--request", "--form", "--upload", "--json", "--range", "--config"]),
        "wget" => short("rmi") || long(&["--post", "--method", "--body", "--recursive", "--mirror", "--input"]),
        "aria2c" => false,
        _ => true,
    };
    let mut l = args.iter().filter(|a| a.contains("://"));
    match (l.next(), l.next()) {
        (Some(a), None) if !other && (a.starts_with("https://") || a.starts_with("http://")) => Some(a),
        _ => None,
    }
}

/// How large the server says it is. Only its headers are asked for, once. 0 if it does not say.
fn ask(url: &str) -> u64 {
    let mut c = std::process::Command::new("curl");
    c.args(["--fail", "--location", "--silent", "--head", "--globoff", "--max-time", "20", "--proto", "=http,https", "--proto-redir", "=http,https"]);
    c.args(["--output", "/dev/null", "--write-out", "%header{content-length}", "--", url]).stdin(std::process::Stdio::null());
    c.output().ok().filter(|o| o.status.success()).and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok()).unwrap_or(0)
}

/// How far it, or a program it started, has read into its largest file, and how large that is.
fn reads(proc: &Path, pid: u32) -> Option<(u64, u64)> {
    let p = proc.join(pid.to_string());
    let kids = std::fs::read_to_string(p.join(format!("task/{pid}/children"))).unwrap_or_default();
    let mut best: Option<(u64, u64)> = None;
    for id in std::iter::once(pid).chain(kids.split_whitespace().filter_map(|k| k.parse().ok())) {
        let q = proc.join(id.to_string());
        for f in std::fs::read_dir(q.join("fd")).into_iter().flatten().flatten() {
            let Some(m) = f.path().metadata().ok().filter(|m| m.is_file() && m.len() > 1_000_000) else { continue };
            let info = std::fs::read_to_string(q.join("fdinfo").join(f.file_name())).unwrap_or_default();
            let field = |k: &str| info.lines().find_map(|l| l.strip_prefix(k)).map(str::trim).unwrap_or("").to_string();
            // Open for reading only.
            if u32::from_str_radix(&field("flags:"), 8).is_ok_and(|f| f & 3 == 0) && best.is_none_or(|b| m.len() > b.1) {
                best = Some((field("pos:").parse().unwrap_or(0), m.len()));
            }
        }
    }
    best
}

impl Chores {
    pub fn busy(&self) -> bool {
        !self.live.is_empty()
    }

    /// One glance. `told` are the reports of others: what they start is their work. Says whether anything changed.
    pub fn look(&mut self, proc: &Path, told: &crate::works::Works, now: i64) -> bool {
        let up: f64 = std::fs::read_to_string(proc.join("uptime")).ok().and_then(|s| s.split(' ').next()?.parse().ok()).unwrap_or(0.0);
        let short = |pid: u32| {
            let c = std::fs::read_to_string(proc.join(format!("{pid}/comm"))).unwrap_or_default();
            c.split_whitespace().next().unwrap_or("").to_string()
        };
        let mut found: HashMap<u32, (Stat, String)> = HashMap::new();
        self.parts = false;
        for d in std::fs::read_dir(proc).into_iter().flatten().flatten() {
            let Some(pid) = d.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
            let name = short(pid);
            self.parts |= name == crate::disks::COMM;
            if listed(&name) {
                found.extend(stat(&d.path()).map(|s| (pid, (s, name))));
            }
        }
        let mut changed = false;
        // What is over.
        let gone: Vec<u32> = self.live.iter().filter(|(p, c)| found.get(p).is_none_or(|f| f.0.start != c.start)).map(|x| *x.0).collect();
        for pid in gone {
            let c = self.live.remove(&pid).expect("it was just found");
            // Nobody but the terminal knows whether it went well.
            let r = Report { from: FROM.into(), task: c.name, text: format!("Ended after {}", long(c.age as i64)), phase: Phase::Done, percent: None, at: now };
            self.over.retain(|o| o.task != r.task);
            self.over.insert(0, r);
            self.over.truncate(OVER);
            changed = true;
        }
        let n = self.over.len();
        self.over.retain(|o| now - o.at < SHOW);
        changed |= n != self.over.len();
        for (pid, (s, name)) in &found {
            let p = proc.join(pid.to_string());
            let age = up - s.start as f64 / 100.0;
            if !self.live.contains_key(pid) {
                if age < YOUNG {
                    continue;
                }
                let Some((title, way, args)) = known(&p, name) else { continue };
                if !theirs(proc, s.parent, &found, told, now) {
                    continue;
                }
                let total = Arc::new(AtomicU64::new(0));
                let cwd = std::fs::read_link(p.join("cwd")).unwrap_or_default();
                match name.as_str() {
                    "curl" | "wget" | "aria2c" => {
                        if let Some(url) = address(name, &args).map(String::from) {
                            let t = total.clone();
                            std::thread::spawn(move || t.store(ask(&url), Ordering::Relaxed));
                        }
                    }
                    "dd" => total.store(dd(&args, &cwd), Ordering::Relaxed),
                    "cp" | "mv" => {
                        let l = sources(&args).0.into_iter().map(|a| cwd.join(a)).collect();
                        let t = total.clone();
                        std::thread::spawn(move || t.store(weigh(l), Ordering::Relaxed));
                    }
                    _ => {}
                }
                let c = Chore { start: s.start, way, name: title, total, done: 0, pace: 0.0, seen: 0.0, age, text: String::new(), percent: None, at: now };
                self.live.insert(*pid, c);
            }
            let c = self.live.get_mut(pid).expect("it is there now");
            c.age = age;
            let got = match c.way {
                Way::Wrote => wrote(&p).map(|w| w + if matches!(name.as_str(), "cp" | "mv") { ahead(&p) } else { 0 }).filter(|w| *w > 0).map(|w| (w, c.total.load(Ordering::Relaxed))),
                Way::Reads => reads(proc, *pid),
                Way::Gets => saved(&p, name).map(|n| (n, c.total.load(Ordering::Relaxed))),
                Way::Time => None,
            };
            let (text, percent) = c.say(got, up);
            if text != c.text || percent != c.percent {
                (c.text, c.percent, c.at) = (text, percent, now);
                changed = true;
            }
        }
        changed
    }

    /// What downloads in a terminal right now, in words.
    pub fn downloads(&self) -> Vec<String> {
        let l = self.live.values().filter(|c| c.way == Way::Gets);
        l.map(|c| format!("{}: {}{}.", c.name, c.percent.map(|p| format!("{p}%, ")).unwrap_or_default(), c.text)).collect()
    }

    /// For the Activity page, the newest first. No two have the same name, because the app tells them apart by it.
    pub fn list(&self) -> Vec<Report> {
        let mut live: Vec<&Chore> = self.live.values().collect();
        live.sort_by(|a, b| b.start.cmp(&a.start));
        let mut l: Vec<Report> = Vec::new();
        let run = live.into_iter().map(|c| Report { from: FROM.into(), task: c.name.clone(), text: c.text.clone(), phase: Phase::Running, percent: c.percent, at: c.at });
        for r in run.chain(self.over.iter().cloned()) {
            if !l.iter().any(|o| o.task == r.task) {
                l.push(r);
            }
        }
        l
    }
}

impl Chore {
    fn say(&mut self, got: Option<(u64, u64)>, up: f64) -> (String, Option<u8>) {
        let Some((done, total)) = got else { return (format!("For {}", if self.age < 60.0 { "less than a minute".into() } else { long(self.age as i64 / 60 * 60) }), None) };
        if self.seen > 0.0 && up > self.seen {
            let pace = done.saturating_sub(self.done) as f64 / (up - self.seen);
            self.pace = if self.pace > 0.0 { self.pace * 0.7 + pace * 0.3 } else { pace };
        }
        (self.done, self.seen) = (done, up);
        // More than there was to copy: the count was wrong.
        if total == 0 || done > total + total / 50 {
            return (format!("{} so far", size(done)), None);
        }
        let left = total.saturating_sub(done);
        let time = if self.pace > 1000.0 && left > 0 { format!(", {} left", crate::jobs::left((left as f64 / self.pace) as u64)) } else { String::new() };
        (format!("{} of {}{time}", size(done.min(total)), size(total)), Some((done as f64 * 100.0 / total as f64).min(99.0) as u8))
    }
}

/// What this program does, if it is one with an end, and what it was told.
fn known(p: &Path, name: &str) -> Option<(String, Way, Vec<String>)> {
    let l = args(p);
    // Scripts are run by another program: "python /usr/bin/pip install".
    let at = l.iter().take(2).position(|a| base(a) == name).unwrap_or(0);
    let l = l.get(at + 1..).unwrap_or_default().to_vec();
    let dir = std::fs::read_link(p.join("cwd")).ok().and_then(|d| Some(d.file_name()?.to_string_lossy().into_owned())).unwrap_or_default();
    let (title, way) = what(name, &l, &dir)?;
    Some((title.chars().take(80).collect(), way, l))
}

/// Whether the user started it. What LinkAgent itself runs, what is a step of another command on the list, and the work of
/// somebody who reports on it are not.
fn theirs(proc: &Path, mut parent: u32, found: &HashMap<u32, (Stat, String)>, told: &crate::works::Works, now: i64) -> bool {
    let mut words = Vec::new();
    for _ in 0..16 {
        let p = proc.join(parent.to_string());
        let Some(s) = stat(&p) else { break };
        if found.get(&parent).is_some_and(|(_, n)| known(&p, n).is_some()) || std::fs::read_to_string(p.join("comm")).is_ok_and(|c| c.trim() == "linkagent") {
            return false;
        }
        words.extend(crate::works::script_words(&args(&p)));
        parent = s.parent;
    }
    !told.tells(&words, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::works::Works;

    #[test]
    fn commands_in_words() {
        let w = |line: &str| {
            let mut l = line.split(' ').map(String::from);
            let name = l.next().unwrap();
            assert!(listed(&name), "{name}");
            what(&name, &l.collect::<Vec<_>>(), "Site").map(|x| x.0)
        };
        for (line, said) in [
            ("cp -r /home/a/Films /mnt/Backup/", "Copying Films to Backup"),
            ("cp a b c ../Out", "Copying 3 things to Out"),
            ("mv -t /mnt/Old big.iso", "Moving big.iso to Old"),
            ("rsync -a -e ssh --exclude .git src/ me@host:/srv/www", "Copying src to www"),
            ("dd if=/x/arch.iso of=/dev/sdb bs=4M", "Copying arch.iso to sdb"),
            ("tar xf game.tar.zst -C out", "Unpacking game.tar.zst"),
            ("tar -czf site.tgz www", "Packing site.tgz"),
            ("make -j8 all", "make in Site"),
            ("make -C /usr/src/linux", "make in linux"),
            ("cmake --build build", "cmake in Site"),
            ("cargo build --release", "cargo build in Site"),
            ("npm run build", "npm run build in Site"),
            ("git clone https://me:secret@example.com/a/tool.git", "git clone tool"),
            ("pacman -Syu", "Updating the system"),
            ("pacman -S firefox", "Installing firefox"),
            ("curl -L https://example.com/f/a.iso?key=secret", "Downloading a.iso"),
            ("e2image -ra -p /dev/sda2 /dev/sdb2", "Copying the drive sda2"),
            ("mkfs.ext4 /dev/sdb1", "Formatting sdb1"),
            ("ffmpeg -i a.mkv -c copy b.mp4", "Making b.mp4"),
            ("blender -b scene.blend -a", "Rendering scene.blend"),
        ] {
            assert_eq!(w(line).as_deref(), Some(said), "{line}");
        }
        for line in ["npm run dev", "npm start", "cargo run", "cargo watch", "docker run x", "blender scene.blend", "java -jar server.jar", "git log", "pacman -Qi x", "go run ."] {
            assert_eq!(w(line), None, "{line}");
        }
        assert_eq!([amount("4M"), amount("512"), amount("1kB"), amount("2x")], [Some(4 << 20), Some(512), Some(1000), None]);
    }

    #[test]
    fn asks_only_about_plain_downloads() {
        let a = |line: &str| {
            let l: Vec<String> = line.split(' ').map(String::from).collect();
            address(&l[0], &l[1..]).map(String::from)
        };
        let url = Some("https://x.com/a.zip".to_string());
        for line in ["curl -sSfL --retry 5 -C - -o a.zip https://x.com/a.zip", "wget -c https://x.com/a.zip", "aria2c -x16 -d /tmp https://x.com/a.zip"] {
            assert_eq!(a(line), url, "{line}");
        }
        for line in ["curl -d a=1 https://x.com/a.zip", "curl -sXPOST https://x.com/a.zip", "curl -r 0-99 https://x.com/a.zip", "curl https://x.com/a https://x.com/b",
            "wget -r https://x.com/", "curl ftp://x.com/a.zip", "yt-dlp https://x.com/v", "curl --json {} https://x.com/a.zip"] {
            assert_eq!(a(line), None, "{line}");
        }
    }

    #[test]
    fn a_download_has_a_percentage() {
        let d = std::env::temp_dir().join(format!("la-gets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let p = d.join("11");
        for f in ["fd", "fdinfo"] {
            std::fs::create_dir_all(p.join(f)).unwrap();
        }
        let part = d.join("a.zip");
        std::fs::write(&part, vec![0; 3_000_000]).unwrap();
        std::os::unix::fs::symlink(&part, p.join("fd/6")).unwrap();
        std::fs::write(p.join("fdinfo/6"), "pos:\t100\nflags:\t0100001\n").unwrap();
        std::fs::write(p.join("io"), "wchar: 1000000\n").unwrap();
        // It went on from an earlier try, so the file knows better than the counter.
        assert_eq!((saved(&p, "curl"), saved(&p, "aria2c")), (Some(3_000_000), Some(1_000_000)));
        let mut c = Chore { start: 1, way: Way::Gets, name: "Downloading a.zip".into(), total: Default::default(), done: 0, pace: 0.0, seen: 0.0, age: 30.0, text: String::new(), percent: None, at: 0 };
        assert_eq!(c.say(Some((3_000_000, 4_000_000)), 10.0), ("3.0 MB of 4.0 MB".into(), Some(75)));
        assert_eq!(c.say(Some((3_000_000, 0)), 10.0), ("3.0 MB so far".into(), None));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn from_start_to_end() {
        let d = std::env::temp_dir().join(format!("la-chores-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let one = |pid: u32, parent: u32, comm: &str, line: &str, start: u32| {
            let p = d.join(pid.to_string());
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("comm"), format!("{comm}\n")).unwrap();
            std::fs::write(p.join("cmdline"), line.replace(' ', "\0")).unwrap();
            std::fs::write(p.join("stat"), format!("{pid} ({comm}) S {parent} 1 1 0 -1 4 0 0 0 0 0 0 0 0 20 0 1 0 {start} 0 0")).unwrap();
            let _ = std::os::unix::fs::symlink(&d, p.join("cwd"));
        };
        let up = |s: u32| std::fs::write(d.join("uptime"), format!("{s}.0 1.0")).unwrap();
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("film.mkv"), vec![0; 4_000_000]).unwrap();
        up(1000);
        one(10, 1, "bash", "bash", 100);
        one(11, 10, "cp", "cp film.mkv /mnt/Backup", 90_000);
        std::fs::write(d.join("11/io"), "rchar: 5\nwchar: 1000000\n").unwrap();
        // The steps of make, a young one, one of LinkAgent's own, and one of somebody who reports.
        one(12, 10, "make", "make -j4 -C /x/tool", 80_000);
        one(13, 12, "gcc", "gcc -c a.c", 90_000);
        one(14, 10, "tar", "tar xf a.tar", 99_900);
        one(20, 1, "linkagent", "linkagent run", 100);
        one(21, 20, "curl", "curl https://x.com/a.iso", 90_000);
        one(30, 1, "python", "python factory.py", 100);
        one(31, 30, "ffmpeg", "ffmpeg -i a b.mp4", 90_000);
        let told = Works(vec![Report { from: "Shorts Factory".into(), at: 990, ..Default::default() }]);
        let mut c = Chores::default();
        assert!(c.look(&d, &told, 1000));
        for _ in 0..200 {
            if c.live[&11].total.load(Ordering::Relaxed) > 0 { break }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        up(1005);
        std::fs::write(d.join("11/io"), "rchar: 5\nwchar: 2000000\n").unwrap();
        assert!(c.look(&d, &told, 1005));
        let l: Vec<_> = c.list().into_iter().map(|r| (r.task, r.text, r.percent)).collect();
        assert_eq!(l, [
            ("Copying film.mkv to Backup".to_string(), "2.0 MB of 4.0 MB, less than a minute left".to_string(), Some(50)),
            ("make in tool".into(), "For 3 minutes".into(), None),
        ]);
        assert!(!c.look(&d, &told, 1006), "nothing new, nothing to send");
        std::fs::remove_dir_all(d.join("11")).unwrap();
        assert!(c.look(&d, &told, 1010) && c.busy());
        let r = &c.list()[1];
        assert_eq!((r.phase, r.text.as_str()), (Phase::Done, "Ended after 2 minutes"));
        for p in ["12", "13", "31"] {
            std::fs::remove_dir_all(d.join(p)).unwrap();
        }
        assert!(c.look(&d, &told, 1010 + SHOW) && !c.busy());
        assert_eq!(c.list().len(), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
