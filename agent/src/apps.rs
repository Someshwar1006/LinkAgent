//! Finds installed applications in .desktop files. Read when needed, never written, never cached.
use crate::fuzzy::name_score;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct App {
    pub name: String,
    generic: String,
    pub argv: Vec<String>,
    pub dir: Option<String>,
    pub terminal: bool,
    /// It runs on the phone and shows here.
    pub phone: bool,
}

impl App {
    pub fn new(name: String, argv: Vec<String>) -> App {
        App { name, generic: String::new(), argv, dir: None, terminal: false, phone: false }
    }
}

#[derive(Debug, PartialEq)]
pub enum Found {
    One(App),
    Many(Vec<String>),
    None,
}

/// Splits an Exec line by the Desktop Entry rules and drops the %f-style placeholders.
fn split_exec(exec: &str, name: &str) -> Option<Vec<String>> {
    let (mut out, mut cur, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    let mut it = exec.chars();
    while let Some(c) = it.next() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            '\\' => cur.push(it.next()?),
            ' ' | '\t' if !quoted => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            '%' => match it.next()? {
                '%' => cur.push('%'),
                'c' => cur.push_str(name),
                _ => {}
            },
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    (!quoted && !out.is_empty()).then_some(out)
}

fn in_path(cmd: &str) -> bool {
    if cmd.contains('/') {
        return Path::new(cmd).is_file();
    }
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
}

fn parse(text: &str) -> Option<App> {
    let (mut name, mut generic, mut exec, mut dir) = (None, "", None, None);
    let (mut terminal, mut app, mut phone) = (false, false, false);
    let mut here = false;
    for line in text.lines() {
        if line.starts_with('[') {
            here = line.trim() == "[Desktop Entry]";
            continue;
        }
        let Some((k, v)) = line.split_once('=').filter(|_| here) else { continue };
        let v = v.trim();
        match k.trim() {
            "Name" => name = Some(v),
            "GenericName" => generic = v,
            "Exec" => exec = Some(v),
            "Path" if !v.is_empty() => dir = Some(v.to_string()),
            "Terminal" => terminal = v == "true",
            "X-LinkAgent" => phone = v == "1",
            "Type" => app = v == "Application",
            "NoDisplay" | "Hidden" if v == "true" => return None,
            "TryExec" if !in_path(v) => return None,
            _ => {}
        }
    }
    let name = name?.to_string();
    let argv = split_exec(&exec?.replace("\\\\", "\\"), &name)?;
    app.then(|| App { generic: generic.into(), argv, dir, terminal, phone, name })
}

fn dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(h) = std::env::var_os("HOME").map(PathBuf::from) {
        v.push(h.join(".local/share/applications"));
        v.push(h.join(".local/share/flatpak/exports/share/applications"));
    }
    let sys = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or("/usr/local/share:/usr/share".into());
    v.extend(sys.split(':').map(|d| Path::new(d).join("applications")));
    v.push("/var/lib/flatpak/exports/share/applications".into());
    v
}

fn walk(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for p in entries.flatten().map(|e| e.path()) {
        if p.is_dir() && depth > 0 {
            walk(&p, depth - 1, out);
        } else if p.extension().is_some_and(|e| e == "desktop") {
            out.push(p);
        }
    }
}

pub fn installed() -> Vec<App> {
    // An earlier directory overrides a later one with the same file name, even to hide it.
    let (mut seen, mut apps) = (HashSet::new(), Vec::new());
    for d in dirs() {
        let mut files = Vec::new();
        walk(&d, 2, &mut files);
        files.sort();
        for f in files {
            if seen.insert(f.strip_prefix(&d).unwrap_or(&f).to_path_buf()) {
                apps.extend(std::fs::read_to_string(&f).ok().and_then(|t| parse(&t)));
            }
        }
    }
    // After the desktop's own entries, so a game that has a shortcut there is listed once.
    if let Some(h) = std::env::var_os("HOME") {
        apps.extend(crate::games::installed(Path::new(&h)));
    }
    // What the laptop has itself wins over the phone's app of the same name.
    apps.sort_by_key(|a| a.phone);
    let mut names = HashSet::new();
    apps.retain(|a| names.insert(a.name.to_lowercase()));
    apps
}

/// How people call some apps.
fn nickname(query: &str) -> Option<&'static str> {
    Some(match query.to_lowercase().as_str() {
        "yt" => "youtube",
        "yt music" => "youtube music",
        "insta" | "ig" => "instagram",
        "wa" => "whatsapp",
        "fb" => "facebook",
        "gmaps" => "maps",
        "vscode" | "vs code" => "visual studio code",
        _ => return None,
    })
}

/// The same without holding up everything else, as the games may lie on a slow drive.
pub async fn all() -> Vec<App> {
    tokio::task::spawn_blocking(installed).await.unwrap_or_default()
}

/// Tells the parser what can be opened, so that "i am done with blender" is understood.
pub fn teach(l: &[App]) {
    linkagent_core::programs::installed(l.iter().map(|a| a.name.clone()));
}

/// Everything installed, and Lutris only if nothing else matches, because asking it is slow.
pub async fn look_up(query: &str) -> Found {
    let query = nickname(query).unwrap_or(query);
    let all = all().await;
    teach(&all);
    match find(query, &all) {
        Found::None => find(query, &crate::games::lutris().await),
        f => f,
    }
}

/// The installed app or game with exactly this name.
pub async fn named(name: &str) -> Option<App> {
    let same = |l: Vec<App>| l.into_iter().find(|a| a.name == name);
    match same(all().await) {
        None => same(crate::games::lutris().await),
        a => a,
    }
}

pub fn find(query: &str, apps: &[App]) -> Found {
    let mut hits: Vec<(f64, &App)> = apps
        .iter()
        .map(|a| (name_score(query, &a.name).max(name_score(query, &a.generic) * 0.8), a))
        .filter(|(s, _)| *s >= 62.0)
        .collect();
    hits.sort_by(|a, b| b.0.total_cmp(&a.0));
    let Some(&(top, best)) = hits.first() else { return Found::None };
    if top >= 98.0 {
        return Found::One(best.clone());
    }
    let close: Vec<String> = hits.iter().take_while(|(s, _)| top - s <= 15.0).take(6).map(|(_, a)| a.name.clone()).collect();
    if close.len() == 1 {
        Found::One(best.clone())
    } else {
        Found::Many(close)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> App {
        App { name: name.into(), generic: String::new(), argv: vec!["x".into()], dir: None, terminal: false, phone: false }
    }

    #[test]
    fn exec_lines() {
        let s = |e| split_exec(e, "N").unwrap();
        assert_eq!(s("firefox %u"), ["firefox"]);
        assert_eq!(s(r#"sh -c "echo a b" --x=%%"#), ["sh", "-c", "echo a b", "--x=%"]);
        assert!(split_exec("\"open", "N").is_none());
    }

    #[test]
    fn desktop_file() {
        let a = parse("[Desktop Entry]\nType=Application\nName=Demo\nExec=demo %U\n[Desktop Action x]\nName=Other\nExec=other\n")
            .unwrap();
        assert_eq!((a.name.as_str(), a.argv), ("Demo", vec!["demo".to_string()]));
        assert!(parse("[Desktop Entry]\nType=Application\nName=D\nExec=d\nNoDisplay=true\n").is_none());
        assert!(parse("[Desktop Entry]\nType=Link\nName=D\nExec=d\n").is_none());
    }

    #[test]
    fn choosing() {
        let apps = [app("Google Chrome"), app("Chromium"), app("Firefox"), app("Steam")];
        assert_eq!(find("chrome", &apps), Found::Many(vec!["Google Chrome".into(), "Chromium".into()]));
        assert_eq!(find("google chrome", &apps), Found::One(app("Google Chrome")));
        assert_eq!(find("chromium", &apps), Found::One(app("Chromium")));
        assert_eq!(find("firefix", &apps), Found::One(app("Firefox")));
        assert_eq!(find("photoshop", &apps), Found::None);
    }

    /// Any program can install such a file, so a broken one must not stop the agent.
    #[test]
    fn broken_files_do_no_harm() {
        let good = "[Desktop Entry]\nType=Application\nName=Grün \"Wald\"\nGenericName=x\nExec=\"/usr/bin/a b\" --x=%c \\\\ %U\nPath=/\nTryExec=sh\n[Other]\nExec=y\n";
        let steam = "\"AppState\"\n{\n\t\"appid\"\t\t\"271590\"\n\t\"name\"\t\t\"Größe \\\"V\\\"\"\n}\n";
        assert!(parse(good).is_some());
        let mut x = 0x1234_5678_9abc_def1u64;
        let mut next = move |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % n as u64) as usize
        };
        for _ in 0..20_000 {
            for text in [good, steam] {
                let mut b = text.as_bytes().to_vec();
                for _ in 0..1 + next(4) {
                    let i = next(b.len());
                    match next(3) {
                        0 => b[i] = next(256) as u8,
                        1 => b.truncate(i + 1),
                        _ => b.insert(i, b"\"\\%=[]\n "[next(8)]),
                    }
                }
                let s = String::from_utf8_lossy(&b);
                if let Some(a) = parse(&s) {
                    find("grün", &[a]);
                }
                crate::games::value(&s, "name");
            }
        }
    }
}
