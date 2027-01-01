//! Commands the AI may run to find something out. They only read, have no network, see no hidden files and none of LinkAgent's
//! secrets, and end after a few seconds. There is no shell, so nothing can be hidden in an argument.
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;

pub const PROGRAMS: &[&str] = &["ls", "find", "du", "df", "free", "uptime", "uname", "date", "stat", "file", "wc", "head", "tail", "cat", "grep", "git", "lsblk", "lscpu", "lspci", "lsusb", "sensors", "pacman", "journalctl", "ffprobe", "pdftotext", "jq", "sort", "uniq", "cut", "diff", "cmp", "tree", "sha256sum", "md5sum", "bc", "which"];
const LONGEST: Duration = Duration::from_secs(8);
const MOST: u64 = 60_000;

/// What git may do: only tell.
const GIT: &[&str] = &["status", "log", "branch", "show", "diff", "remote", "rev-parse", "describe", "shortlog", "tag"];
/// Words in a name or a line that smell of a secret.
const SECRET: &[&str] = &["password", "passwd", "secret", "token", "api_key", "apikey", "api-key", "private key", "credential", "id_rsa", "id_ed25519", ".pem", ".key", ".kdbx", "keystore"];

fn hush(s: &str) -> bool {
    let low = s.to_lowercase();
    SECRET.iter().any(|w| low.contains(w))
}

/// Whether the command is one that only looks.
fn check(program: &str, args: &[String], home: &Path) -> Result<(), String> {
    let no = |why: &str| Err(format!("Not allowed: {why}"));
    if !PROGRAMS.contains(&program) {
        return no("only a few reading commands can be run.");
    }
    if args.len() > 24 || args.iter().any(|a| a.len() > 300 || a.chars().any(char::is_control)) {
        return no("that is too long.");
    }
    for a in args {
        let low = a.to_lowercase();
        let bad = match program {
            "pacman" => !low.starts_with("-q") && low.starts_with('-'),
            "find" => ["-exec", "-ok", "-delete", "-fprint", "-fls", "-files0"].iter().any(|b| low.starts_with(b)),
            "git" => ["-c", "--exec", "--output", "--ext-diff", "--textconv", "--upload", "--git-dir", "--work-tree", "-d", "-m", "-f", "--delete", "--move", "--force", "--set-upstream", "-u"].iter().any(|b| low == *b || low.starts_with("--") && low.starts_with(b)),
            "grep" => ["-r", "--recursive", "--dereference-recursive", "-f", "--file"].iter().any(|b| low == *b || low.starts_with("--") && low.starts_with(b)) || low.starts_with('-') && !low.starts_with("--") && low.contains(['r', 'f']),
            "date" => low.starts_with("-s") || low.starts_with("--set"),
            "tail" => low.starts_with("-f") || low.starts_with("--f"),
            "file" => low.starts_with("-c") || low.starts_with("-m") || low.starts_with("--"),
            _ => false,
        };
        if bad {
            return no("that option does more than reading.");
        }
        if a.starts_with('-') && !a.contains('/') {
            continue;
        }
        if hush(a) {
            return no("that looks like a secret.");
        }
        let path = home.join(a.rsplit('=').next().unwrap_or(a));
        if path.components().any(|c| matches!(c, Component::ParentDir)) {
            return no("paths with .. are not.");
        }
        // What was thrown away may be looked at, like any other file.
        let inner = bins(home).iter().find_map(|b| path.strip_prefix(b).ok().map(Path::to_path_buf));
        let hidden = inner.as_deref().unwrap_or_else(|| path.strip_prefix(home).unwrap_or(&path)).components().any(|c| matches!(c, Component::Normal(n) if n.to_string_lossy().starts_with('.')));
        if hidden && a != "." {
            return no("hidden files are not for you.");
        }
    }
    if program == "git" {
        // Where, and then what: git -C /folder status
        let what = match args {
            [c, _, w, ..] if c == "-C" => w,
            [w, ..] => w,
            _ => return no("git needs a command."),
        };
        if !GIT.contains(&what.as_str()) {
            return no("git may only tell, with status, log, branch, show or diff.");
        }
    }
    Ok(())
}

/// What the AI may do once the user has seen it, word for word, and said yes.
#[derive(Debug, Clone, PartialEq)]
pub enum Deed {
    Command { program: String, args: Vec<String>, folder: PathBuf },
    Write { path: PathBuf, text: String },
    Trash(Vec<PathBuf>),
}

/// The longest text it may write. All of it is shown in the question.
const PAGE: usize = 6000;
const PATIENT: Duration = Duration::from_secs(600);
/// What a yes is not enough for: becoming root, wiping, and what hides another command in itself.
const NEVER: &[&str] = &[
    "sudo", "su", "doas", "pkexec", "run0", "rm", "rmdir", "unlink", "shred", "truncate", "dd", "wipefs", "fdisk", "parted", "mount", "umount", "chown", "chattr", "sh", "bash", "zsh", "fish",
    "dash", "ksh", "csh", "tcsh", "busybox", "env", "xargs", "parallel", "nohup", "setsid", "timeout", "nice", "ionice", "watch", "script", "strace", "gdb", "flock", "awk", "gawk", "mawk", "nawk", "expect", "at", "batch", "crontab",
    "systemd-run", "ssh", "scp", "sftp", "nc", "ncat", "socat", "telnet", "adb", "gpg", "pass", "secret-tool", "bwrap", "unshare", "chroot", "stdbuf", "time", "ld.so", "eval", "exec", "vi", "vim", "nvim", "emacs", "ed",
];
/// These take a program as an argument, where nobody could read it.
const TALKS: &[&str] = &["python", "perl", "ruby", "node", "php", "lua", "deno", "bun", "tclsh", "guile"];

/// A path of the user's own that the AI may change: in the home folder or on a drive, not hidden, no secret, not LinkAgent.
fn mine(path: &str, home: &Path, root: &Path) -> Result<PathBuf, String> {
    let p = home.join(path.strip_prefix("~/").unwrap_or(path));
    if path.trim().is_empty() || path.chars().any(char::is_control) || hush(path) || p.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("Not allowed: that path is not for you.".into());
    }
    // Where it really is, even through a link. What does not exist yet counts by its folder.
    let real = std::iter::successors(Some(p.as_path()), |p| p.parent()).find_map(|q| Some(q.canonicalize().ok()?.join(p.strip_prefix(q).ok()?))).ok_or("No such folder.")?;
    let real: PathBuf = real.components().collect();
    let at_home = home.canonicalize().unwrap_or_else(|_| home.into());
    let mut bases = vec![at_home];
    bases.extend(drives(home));
    let inner = bases.iter().find_map(|b| real.strip_prefix(b).ok()).filter(|r| r.components().next().is_some()).ok_or("Not allowed: only the home folder and the drives are for you.")?;
    if inner.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')) {
        return Err("Not allowed: hidden files are not for you.".into());
    }
    if own(root).iter().any(|o| real.starts_with(o) || o.starts_with(&real)) {
        return Err("Not allowed: that is LinkAgent itself.".into());
    }
    Ok(real)
}

fn drives(home: &Path) -> Vec<PathBuf> {
    let user = home.file_name().unwrap_or_default();
    let mut l = dirs(&Path::new("/run/media").join(user));
    l.extend(dirs(Path::new("/mnt")));
    l
}

/// The folders of LinkAgent.
fn own(root: &Path) -> Vec<PathBuf> {
    std::iter::once(root.to_path_buf()).chain(crate::paths::workshop(root)).map(|p| p.canonicalize().unwrap_or(p)).collect()
}

impl Deed {
    pub fn command(program: &str, args: Vec<String>, folder: &str, home: &Path, root: &Path) -> Result<Deed, String> {
        let no = |why: &str| Err(format!("Not allowed: {why}"));
        let base = program.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
        if program.is_empty() || program.starts_with('-') || !program.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.+".contains(&b)) {
            return no("give the plain name of one program.");
        }
        if NEVER.contains(&program) || NEVER.contains(&base) || program.starts_with("mkfs") {
            return no("that program is not for you. To delete, use trash. There is no shell and no root.");
        }
        if !Path::new("/usr/bin").join(program).exists() {
            return Err(format!("{program} is not installed."));
        }
        if args.len() > 40 || args.iter().any(|a| a.len() > 600 || a.chars().any(char::is_control)) {
            return no("that is too long.");
        }
        for a in &args {
            let low = a.to_lowercase();
            let bad = match base {
                b if TALKS.contains(&b) => ["-c", "-e", "-r", "-", "-p", "--eval", "--print", "-i"].iter().any(|x| low == *x || x.len() == 2 && *x != "-i" && low.starts_with(x)),
                "find" | "fd" => ["-exec", "-ok", "-delete", "-fprint", "-fls", "-x", "--exec"].iter().any(|x| low.starts_with(x)),
                "rsync" => low.starts_with("--del") || low.starts_with("--remove") || low.starts_with("-e") || low.starts_with("--rsh") || low.starts_with("--rsync-path"),
                "tar" => ["--to-command", "--checkpoint-action", "--use-compress", "-i", "--remove", "--rsh", "--info-script", "--new-volume"].iter().any(|x| low.starts_with(x)),
                "git" => ["push", "clean", "reset", "filter-branch", "--force", "-f", "-c", "--hard", "config", "--exec", "--upload-pack", "-d", "--delete", "restore", "checkout"].contains(&low.as_str()) || low.starts_with("ext::"),
                "sed" => low.contains("e ") && !low.starts_with("s"),
                "yt-dlp" => low.starts_with("--exec") || low.starts_with("--config") || low.starts_with("--cookies") || low.starts_with("--external") || low.starts_with("--downloader") || low.starts_with("--netrc"),
                "curl" | "wget" => ["-d", "--data", "-f", "--form", "-t", "--upload", "--post", "-k", "--config", "--use-askpass", "-x", "--execute"].iter().any(|x| low.starts_with(x)) && a != "-fsSL",
                _ => false,
            };
            if bad {
                return no("that option is not, because nobody could see what it does.");
            }
            let path = a.rsplit('=').next().unwrap_or(a);
            let path = Path::new(path);
            if !a.contains("://") && (hush(a) || path.strip_prefix(home).unwrap_or(path).components().any(|c| matches!(c, Component::ParentDir) || matches!(c, Component::Normal(n) if n.to_string_lossy().starts_with('.')))) {
                return no("hidden files, secrets and paths with .. are not for you.");
            }
        }
        let folder = if matches!(folder.trim(), "" | "~" | "." | "~/") { home.to_path_buf() } else { mine(folder, home, root)? };
        if !folder.is_dir() {
            return Err(format!("There is no folder {}.", folder.display()));
        }
        // It never writes over something that is there.
        let args = if matches!(program, "cp" | "mv") { std::iter::once("-n".to_string()).chain(args).collect() } else { args };
        Ok(Deed::Command { program: program.into(), args, folder })
    }

    pub fn write(path: &str, text: &str, home: &Path, root: &Path) -> Result<Deed, String> {
        let path = mine(path, home, root)?;
        if text.len() > PAGE || text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\t')) {
            return Err(format!("A text may have {PAGE} characters at most, and only plain ones. Write it in several files."));
        }
        if path.is_dir() || path.extension().is_some_and(|e| e == "desktop") {
            return Err("Not allowed: that is no text file.".into());
        }
        Ok(Deed::Write { path, text: text.into() })
    }

    pub fn trash(paths: &[String], home: &Path, root: &Path) -> Result<Deed, String> {
        let l = paths.iter().map(|p| mine(p, home, root)).collect::<Result<Vec<_>, _>>()?;
        if l.is_empty() || l.len() > 30 {
            return Err("Between 1 and 30 files at once.".into());
        }
        if let Some(p) = l.iter().find(|p| p.symlink_metadata().is_err()) {
            return Err(format!("There is no {}.", p.display()));
        }
        // Whole main folders are no clutter.
        if let Some(p) = l.iter().find(|p| p.is_dir() && (p.parent() == home.canonicalize().ok().as_deref() || drives(home).iter().any(|d| p.parent() == Some(d)))) {
            return Err(format!("{} is a main folder. Only the user may delete that.", p.display()));
        }
        Ok(Deed::Trash(l))
    }

    /// Exactly what will happen, for the question.
    pub fn describe(&self, home: &Path) -> String {
        let short = |p: &Path| p.strip_prefix(home).map_or_else(|_| p.display().to_string(), |r| if r.as_os_str().is_empty() { "your home folder".into() } else { r.display().to_string() });
        match self {
            Deed::Command { program, args, folder } => {
                let word = |a: &String| if a.is_empty() || a.contains(|c: char| c.is_whitespace() || "\"'$&|;<>*?()".contains(c)) { format!("'{}'", a.replace('\'', "'\\''")) } else { a.clone() };
                let line = std::iter::once(program.clone()).chain(args.iter().map(word)).collect::<Vec<_>>().join(" ");
                format!("Run in {}: {line}", short(folder))
            }
            Deed::Write { path, text } => format!("{} {}:\n{text}", if path.exists() { "Replace the text of (the old one goes to the trash)" } else { "Write" }, short(path)),
            Deed::Trash(l) => format!("Move to the trash: {}", l.iter().map(|p| short(p)).collect::<Vec<_>>().join(", ")),
        }
    }

    pub async fn go(self, home: &Path, root: &Path) -> Result<String, String> {
        match self {
            Deed::Trash(l) => {
                let n = l.len();
                bin(&l).await?;
                Ok(if n == 1 { format!("{} is in the trash.", l[0].file_name().unwrap_or_default().to_string_lossy()) } else { format!("{n} files are in the trash.") })
            }
            Deed::Write { path, text } => {
                // A link that appeared since the question leads somewhere else.
                if mine(&path.display().to_string(), home, root)? != path {
                    return Err("That file has changed since I asked. Nothing was written.".into());
                }
                if path.exists() {
                    bin(std::slice::from_ref(&path)).await?;
                }
                if let Some(d) = path.parent() {
                    std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
                }
                use std::io::Write;
                std::fs::File::create_new(&path).and_then(|mut f| f.write_all(text.as_bytes())).map_err(|e| format!("{}: {e}", path.display()))?;
                Ok(format!("Saved as {}", path.strip_prefix(home).unwrap_or(&path).display()))
            }
            Deed::Command { program, args, folder } => act(home, root, &program, &args, &folder).await,
        }
    }
}

/// Into the trash, from where the user can get it back.
async fn bin(l: &[PathBuf]) -> Result<(), String> {
    let out = tokio::process::Command::new("gio").arg("trash").arg("--").args(l).stdin(Stdio::null()).output().await.map_err(|e| format!("gio: {e}"))?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

/// Runs a command that the user approved. It can change files in the home folder and on the drives, and use the internet. It cannot
/// change the system, LinkAgent or hidden settings, see keys, or talk to other programs.
async fn act(home: &Path, root: &Path, program: &str, args: &[String], folder: &Path) -> Result<String, String> {
    let mut c = std::process::Command::new("bwrap");
    c.args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp", "--tmpfs", "/run", "--unshare-all", "--share-net", "--die-with-parent", "--new-session", "--clearenv", "--cap-drop", "ALL"]);
    // Where the names of servers are looked up.
    for p in ["/run/systemd/resolve", "/run/NetworkManager"] {
        c.args(["--ro-bind-try", p, p]);
    }
    for (k, v) in [("PATH", "/usr/bin"), ("LC_ALL", "C.UTF-8"), ("GIT_TERMINAL_PROMPT", "0"), ("PAGER", "cat")] {
        c.args(["--setenv", k, v]);
    }
    c.arg("--setenv").arg("HOME").arg(home);
    for p in std::iter::once(home.to_path_buf()).chain(drives(home)) {
        c.arg("--bind").arg(&p).arg(&p);
    }
    for p in own(root) {
        c.arg("--ro-bind").arg(&p).arg(&p);
    }
    for p in covered(home, root).into_iter().filter(|p| !p.ends_with(".gitconfig")) {
        if p.is_dir() {
            c.arg("--tmpfs").arg(&p);
        } else if p.is_file() {
            c.arg("--ro-bind").arg("/dev/null").arg(&p);
        }
    }
    c.arg("--chdir").arg(folder).arg("--").arg(program).args(args);
    c.env_clear().env("PATH", "/usr/bin").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = tokio::process::Command::from(c).kill_on_drop(true).spawn().map_err(|_| "Commands cannot be run safely here: the program \"bwrap\" is missing.")?;
    let (out, err) = (child.stdout.take().ok_or("no output")?, child.stderr.take().ok_or("no output")?);
    let all = async { tokio::join!(tail(out), tail(err), child.wait()) };
    let (a, b, end) = tokio::time::timeout(PATIENT, all).await.map_err(|_| "It took longer than ten minutes, so I stopped it.")?;
    let (a, b) = (a.trim(), b.trim());
    if end.is_ok_and(|s| s.success()) {
        return Ok(if !a.is_empty() { a.into() } else if !b.is_empty() { b.into() } else { format!("Done: {program}") });
    }
    Err(format!("{program} did not work. {}", if b.is_empty() { a } else { b }))
}

/// The end of what a program prints. All of it is read, or the program would wait.
async fn tail(mut r: impl tokio::io::AsyncRead + Unpin) -> String {
    let (mut all, mut b) = (Vec::new(), [0; 8192]);
    while let Ok(n @ 1..) = r.read(&mut b).await {
        all.extend_from_slice(&b[..n]);
        if all.len() > 40_000 {
            all.drain(..all.len() - 20_000);
        }
    }
    let text = String::from_utf8_lossy(&all);
    // What a progress bar wrote over itself counts once.
    let l: Vec<&str> = text.lines().map(|l| l.trim_end_matches('\r').rsplit('\r').next().unwrap_or(l)).filter(|l| !hush(l)).collect();
    let s = l[l.len().saturating_sub(40)..].join("\n");
    s.chars().skip(s.chars().count().saturating_sub(2500)).collect()
}

/// Whether an address is on the internet, and not in this house or this laptop.
fn public(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(a) => {
            let o = a.octets();
            !(a.is_private() || a.is_loopback() || a.is_link_local() || a.is_broadcast() || a.is_documentation() || a.is_unspecified() || a.is_multicast() || o[0] == 0 || o[0] >= 240 || o[0] == 100 && (64..128).contains(&o[1]))
        }
        std::net::IpAddr::V6(a) => a.to_ipv4_mapped().is_none() && (a.segments()[0] & 0xe000) == 0x2000,
    }
}

/// The words of a public web page.
pub async fn page(url: &str) -> Result<String, String> {
    let mut url = url.trim().to_string();
    for _ in 0..5 {
        let rest = url.strip_prefix("https://").ok_or("Only addresses with https:// can be read.")?;
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default().to_lowercase();
        if url.len() > 400 || !url.bytes().all(|b| b.is_ascii_graphic()) || !host.contains('.') || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b)) {
            return Err("That is no address of a public page.".into());
        }
        let all: Vec<_> = tokio::net::lookup_host((host.as_str(), 443)).await.map_err(|_| format!("{host} cannot be reached."))?.map(|a| a.ip()).collect();
        let ip = *all.first().filter(|_| all.iter().all(|i| public(*i))).ok_or("That is no address of a public page.")?;
        let ip = if ip.is_ipv6() { format!("[{ip}]") } else { ip.to_string() };
        let mut c = tokio::process::Command::new("curl");
        // No settings of the user, no cookies, and only the address that was checked.
        c.args(["-q", "--silent", "--compressed", "--proto", "=https", "--noproxy", "*", "--max-time", "12", "--max-filesize", "3000000", "--user-agent", "Mozilla/5.0 (compatible; reader)", "--write-out", "\n%{http_code} %{redirect_url}", "--resolve"]);
        let out = c.arg(format!("{host}:443:{ip}")).arg("--").arg(&url).env("LC_ALL", "C.UTF-8").stdin(Stdio::null()).kill_on_drop(true).output().await.map_err(|e| format!("curl: {e}"))?;
        let all = String::from_utf8_lossy(&out.stdout).into_owned();
        let (text, end) = all.rsplit_once('\n').ok_or("The page did not answer.")?;
        let (code, to) = end.split_once(' ').unwrap_or((end, ""));
        if code.starts_with('3') && !to.is_empty() {
            url = to.into();
            continue;
        }
        if !code.starts_with('2') {
            return Err(format!("The page did not answer ({code})."));
        }
        let t = words(text);
        return if t.is_empty() { Err("There are no words on that page.".into()) } else { Ok(t) };
    }
    Err("That page only leads to other pages.".into())
}

/// A web page without its code.
fn words(html: &str) -> String {
    let low = html.to_ascii_lowercase();
    if !low.contains("</") {
        return html.trim().into();
    }
    let (mut out, mut i) = (String::new(), 0);
    while let Some(n) = html[i..].find('<') {
        out.push_str(&html[i..i + n]);
        i += n;
        let skip = ["script", "style", "svg", "noscript", "head"].iter().find(|t| low[i + 1..].starts_with(**t) && !low[i + 1 + t.len()..].starts_with(|c: char| c.is_ascii_alphanumeric()));
        let end = skip.and_then(|t| low[i..].find(&format!("</{t}"))).unwrap_or(0);
        if !["<b>", "<a ", "</a>", "</b>", "<i>", "</i>", "<em", "</em", "<span", "</span", "<strong", "</strong"].iter().any(|t| low[i..].starts_with(t)) {
            out.push('\n');
        }
        match html[i + end..].find('>') {
            Some(e) => i += end + e + 1,
            None => i = html.len(),
        }
    }
    out.push_str(&html[i..]);
    for (a, b) in [("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&#x27;", "'"), ("&amp;", "&")] {
        out = out.replace(a, b);
    }
    out.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// Where the drives are and what is on them, two folders deep. Nothing hidden.
pub fn places(home: &Path) -> String {
    let user = home.file_name().unwrap_or_default().to_os_string();
    let mut tops = vec![home.to_path_buf()];
    for base in [Path::new("/run/media").join(&user), "/mnt".into(), "/media".into()] {
        tops.extend(dirs(&base));
    }
    let mut out = String::new();
    for t in tops {
        out.push_str(&format!("{}:\n", t.display()));
        for d in dirs(&t).into_iter().take(40) {
            let kids: Vec<_> = dirs(&d).iter().take(12).filter_map(|k| Some(k.file_name()?.to_string_lossy().into_owned())).collect();
            let name = d.file_name().unwrap_or_default().to_string_lossy().into_owned();
            out.push_str(&if kids.is_empty() { format!("  {name}\n") } else { format!("  {name} ({})\n", kids.join(", ")) });
        }
    }
    out
}

fn dirs(p: &Path) -> Vec<PathBuf> {
    let mut l: Vec<_> = std::fs::read_dir(p).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && !e.file_name().to_string_lossy().starts_with('.')).map(|e| e.path()).collect();
    l.sort();
    l
}

/// The trash: what is in it, and where it came from.
fn bins(home: &Path) -> [PathBuf; 2] {
    ["files", "info"].map(|d| home.join(".local/share/Trash").join(d))
}

/// Everything in the home folder that is hidden, and what LinkAgent keeps for itself.
fn covered(home: &Path, root: &Path) -> Vec<PathBuf> {
    let mut l: Vec<PathBuf> = std::fs::read_dir(home).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with('.')).map(|e| e.path()).collect();
    for r in std::iter::once(root.to_path_buf()).chain(crate::paths::workshop(root)) {
        l.extend(["data", "keys", "logs", ".env.local", ".toolchain", "relay/.dev.vars"].map(|d| r.join(d)));
    }
    l.retain(|p| p.symlink_metadata().is_ok_and(|m| !m.is_symlink()));
    l
}

pub async fn run(home: &Path, root: &Path, program: &str, args: &[String]) -> Result<String, String> {
    // "-C" of git is a folder, and all options are checked in lower case.
    let plain: Vec<String> = if program == "git" && args.first().is_some_and(|a| a == "-C") { args.iter().skip(1).cloned().collect() } else { args.to_vec() };
    check(program, &plain, home).or_else(|e| if program == "git" && plain.len() < args.len() { check(program, &plain[1..], home).and(check("ls", &plain[..1], home)) } else { Err(e) })?;
    let mut c = std::process::Command::new("bwrap");
    c.args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp", "--unshare-all", "--die-with-parent", "--new-session", "--clearenv", "--cap-drop", "ALL"]);
    for (k, v) in [("PATH", "/usr/bin"), ("LC_ALL", "C.UTF-8"), ("GIT_PAGER", "cat"), ("GIT_OPTIONAL_LOCKS", "0"), ("GIT_CONFIG_NOSYSTEM", "1")] {
        c.args(["--setenv", k, v]);
    }
    c.arg("--setenv").arg("HOME").arg(home);
    if let Ok(tz) = std::env::var("TZ") {
        c.args(["--setenv", "TZ", &tz]);
    }
    let user = format!("/run/user/{}", unsafe { libc::getuid() });
    if Path::new(&user).is_dir() {
        c.args(["--tmpfs", &user]);
    }
    for p in covered(home, root) {
        if p.is_dir() {
            c.arg("--tmpfs").arg(&p);
        } else if p.is_file() {
            c.arg("--ro-bind").arg("/dev/null").arg(&p);
        }
    }
    for b in bins(home).iter().filter(|b| b.is_dir()) {
        c.arg("--ro-bind").arg(b).arg(b);
    }
    c.arg("--chdir").arg(home).arg("--").arg(program).args(args);
    c.env_clear().env("PATH", "/usr/bin").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = tokio::process::Command::from(c).kill_on_drop(true).spawn().map_err(|_| "Commands cannot be run safely here: the program \"bwrap\" is missing.")?;
    let (out, err) = (child.stdout.take().ok_or("no output")?, child.stderr.take().ok_or("no output")?);
    let all = async {
        let (mut a, mut b) = (Vec::new(), Vec::new());
        let (mut out, mut err) = (out.take(MOST), err.take(4000));
        let _ = tokio::join!(out.read_to_end(&mut a), err.read_to_end(&mut b));
        (a, b)
    };
    let (a, b) = tokio::time::timeout(LONGEST, all).await.map_err(|_| "It took too long, so I stopped it. Look at something smaller.")?;
    let said = |b: &[u8]| String::from_utf8_lossy(b).lines().filter(|l| !hush(l)).collect::<Vec<_>>().join("\n");
    match (said(&a), said(&b)) {
        (o, _) if !o.trim().is_empty() => Ok(o),
        (_, e) if !e.trim().is_empty() => Err(e),
        _ => Ok("It printed nothing.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pages() {
        assert_eq!(words("<html><head><title>x</title></head><body><script>var a = '<p>';</script><p>Rain &amp; <b>sun</b></p><div>12 °C</div></body></html>"), "Rain & sun\n12 °C");
        for no in ["127.0.0.1", "192.168.1.1", "10.0.0.1", "169.254.169.254", "100.64.0.1", "::1", "fe80::1", "fd00::1", "::ffff:127.0.0.1"] {
            assert!(!public(no.parse().unwrap()), "{no}");
        }
        assert!(public("1.1.1.1".parse().unwrap()) && public("2606:4700::1111".parse().unwrap()));
    }

    #[tokio::test]
    async fn deeds() {
        let d = std::env::temp_dir().join(format!("la-deeds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let root = d.join("LinkAgent");
        for (p, s) in [("Documents/a.txt", "hello\n"), (".ssh/id", "k"), ("LinkAgent/data/x", "m"), ("LinkAgent/README.md", "r")] {
            std::fs::create_dir_all(d.join(p).parent().unwrap()).unwrap();
            std::fs::write(d.join(p), s).unwrap();
        }
        let d = d.canonicalize().unwrap();
        std::os::unix::fs::symlink(d.join(".ssh"), d.join("Documents/link")).unwrap();
        let cmd = |line: &str| {
            let w: Vec<String> = line.split(' ').map(String::from).collect();
            Deed::command(&w[0], w[1..].to_vec(), "Documents", &d, &root)
        };
        for bad in ["sudo ls", "rm a.txt", "bash -c ls", "env rm a.txt", "python3 -c print(1)", "python3 -cprint(1)", "find . -delete", "git push", "cat .ssh/id", "cat ../x", "mkfs.ext4 /dev/sda", "/usr/bin/rm a", "dd if=a", "curl -d @a https://x.org"] {
            assert!(cmd(bad).is_err(), "{bad}");
        }
        for bad in ["/etc/x", "~/.bashrc", ".config/x", "LinkAgent/x", "Documents/link/id", "../x", "", "~/", "Documents/passwords.txt"] {
            assert!(Deed::write(bad, "x", &d, &root).is_err(), "{bad}");
        }
        assert!(Deed::trash(&["Documents".into()], &d, &root).is_err(), "a main folder");
        let w = Deed::write("Documents/new/b.txt", "one\ntwo", &d, &root).unwrap();
        assert_eq!(w.describe(&d), "Write Documents/new/b.txt:\none\ntwo");
        w.go(&d, &root).await.unwrap();
        assert_eq!(std::fs::read_to_string(d.join("Documents/new/b.txt")).unwrap(), "one\ntwo");
        if Path::new("/usr/bin/bwrap").exists() {
            let c = cmd("cp a.txt c.txt").unwrap();
            assert_eq!(c.describe(&d), "Run in Documents: cp -n a.txt c.txt");
            c.go(&d, &root).await.unwrap();
            assert!(d.join("Documents/c.txt").exists());
            for no in [d.join("LinkAgent/evil"), "/etc/evil".into()] {
                assert!(cmd(&format!("touch {}", no.display())).unwrap().go(&d, &root).await.is_err());
                assert!(!no.exists());
            }
            assert!(cmd("cat link/id").unwrap().go(&d, &root).await.is_err(), "keys are not there");
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    #[tokio::test]
    async fn only_looks() {
        let d = std::env::temp_dir().join(format!("la-hands-{}", std::process::id()));
        let root = d.join("LinkAgent");
        for (p, s) in [("notes.txt", "hello\nmy password is x\n"), (".ssh/id", "k"), (".profile", "p"), (".local/share/keys/k", "k"), (".local/share/Trash/files/old.txt", "gone"), ("LinkAgent/data/inbox.json", "m"), ("LinkAgent/README.md", "r")] {
            std::fs::create_dir_all(d.join(p).parent().unwrap()).unwrap();
            std::fs::write(d.join(p), s).unwrap();
        }
        let go = async |line: &str| {
            let w: Vec<String> = line.split(' ').map(String::from).collect();
            run(&d, &root, &w[0], &w[1..]).await
        };
        for bad in [
            "rm notes.txt", "bash -c ls", "find . -delete", "find . -exec rm {} +", "cat .profile", "ls .local/share", "cat .local/share/Trash/files/../../keys/k", "cat LinkAgent/.env.local", "ls ../..", "cat server.key", "git push", "git -C LinkAgent commit", "git -c core.pager=x log", "grep -r x .", "date -s now",
            "tail -f notes.txt", "git branch -D main", "git diff --output=x",
        ] {
            assert!(go(bad).await.is_err_and(|e| e.starts_with("Not allowed")), "{bad}");
        }
        if !Path::new("/usr/bin/bwrap").exists() {
            return;
        }
        assert_eq!(go("cat notes.txt").await.as_deref(), Ok("hello"), "lines with secrets are left out");
        assert_eq!(go("cat .local/share/Trash/files/old.txt").await.as_deref(), Ok("gone"), "the trash may be read");
        assert!(!go("find . -type f").await.unwrap().contains("share/keys"));
        assert_eq!(go("ls LinkAgent").await.as_deref(), Ok("README.md\ndata"));
        assert_eq!(go("ls LinkAgent/data").await.as_deref(), Ok("It printed nothing."), "covered");
        // Built in one place and at home in another.
        std::fs::create_dir_all(d.join("Home")).unwrap();
        std::os::unix::fs::symlink(&root, d.join("Home/source")).unwrap();
        let w = ["ls".to_string(), "LinkAgent/data".into()];
        assert_eq!(run(&d, &d.join("Home"), &w[0], &w[1..]).await.as_deref(), Ok("It printed nothing."), "covered there, too");
        assert!(go("find . -name *.txt").await.unwrap().contains("./notes.txt"));
        assert!(!go("find . -type f").await.unwrap().contains(".ssh/id"));
        std::fs::remove_dir_all(d).unwrap();
    }
}
