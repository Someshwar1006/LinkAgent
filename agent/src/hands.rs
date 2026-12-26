//! Commands the AI may run to find something out. They only read, have no network, see no hidden files and none of LinkAgent's
//! secrets, and end after a few seconds. There is no shell, so nothing can be hidden in an argument.
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;

pub const PROGRAMS: &[&str] = &["ls", "find", "du", "df", "free", "uptime", "uname", "date", "stat", "file", "wc", "head", "tail", "cat", "grep", "git"];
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
        let hidden = path.strip_prefix(home).unwrap_or(&path).components().any(|c| matches!(c, Component::Normal(n) if n.to_string_lossy().starts_with('.')));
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

    #[tokio::test]
    async fn only_looks() {
        let d = std::env::temp_dir().join(format!("la-hands-{}", std::process::id()));
        let root = d.join("LinkAgent");
        for (p, s) in [("notes.txt", "hello\nmy password is x\n"), (".ssh/id", "k"), (".profile", "p"), ("LinkAgent/data/inbox.json", "m"), ("LinkAgent/README.md", "r")] {
            std::fs::create_dir_all(d.join(p).parent().unwrap()).unwrap();
            std::fs::write(d.join(p), s).unwrap();
        }
        let go = async |line: &str| {
            let w: Vec<String> = line.split(' ').map(String::from).collect();
            run(&d, &root, &w[0], &w[1..]).await
        };
        for bad in [
            "rm notes.txt", "bash -c ls", "find . -delete", "find . -exec rm {} +", "cat .profile", "cat LinkAgent/.env.local", "ls ../..", "cat server.key", "git push", "git -C LinkAgent commit", "git -c core.pager=x log", "grep -r x .", "date -s now",
            "tail -f notes.txt", "git branch -D main", "git diff --output=x",
        ] {
            assert!(go(bad).await.is_err_and(|e| e.starts_with("Not allowed")), "{bad}");
        }
        if !Path::new("/usr/bin/bwrap").exists() {
            return;
        }
        assert_eq!(go("cat notes.txt").await.as_deref(), Ok("hello"), "lines with secrets are left out");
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
