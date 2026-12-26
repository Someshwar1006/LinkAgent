//! Installs games from Steam by name. Steam itself asks where to, and it alone buys anything.
use crate::exec::user_env;
use crate::games::value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

/// Something in Steam's store.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub id: u32,
    pub name: String,
    /// What it costs, or nothing if the store does not say.
    pub price: String,
}

impl Offer {
    pub fn label(&self) -> String {
        if self.price.is_empty() { self.name.clone() } else { format!("{} ({})", self.name, self.price) }
    }
}

fn plain(s: &str) -> String {
    s.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How far a name is from what was typed, from 0 to 1.
fn off(asked: &str, name: &str) -> f64 {
    let (a, n) = (plain(asked), plain(name));
    // "gta v" is short for its first letters.
    let short: String = n.split(' ').map(|w| w.chars().next().unwrap_or(' ')).collect();
    if a.len() > 1 && short.starts_with(&a.replace(' ', "")) {
        return 0.3;
    }
    linkagent_core::fuzzy::distance(&a, &n) as f64 / a.chars().count().max(n.chars().count()).max(1) as f64
}

fn read(text: &str) -> Vec<Offer> {
    let v: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    let one = |i: &serde_json::Value| {
        let price = match (i["price"]["final"].as_u64(), i["price"]["currency"].as_str()) {
            (Some(n), Some(c)) => format!("{c} {}", if n % 100 == 0 { format!("{}", n / 100) } else { format!("{}.{:02}", n / 100, n % 100) }),
            // Free, or not out yet: the search does not say which.
            _ => String::new(),
        };
        let name: String = i["name"].as_str()?.chars().filter(|c| !c.is_control()).take(80).collect();
        (i["type"] == "app").then_some(Offer { id: i["id"].as_u64()?.try_into().ok()?, name, price })
    };
    v["items"].as_array().into_iter().flatten().filter_map(one).collect()
}

/// The closest ones first. When nothing is called like that, the last words were probably misspelled.
fn best(asked: &str, mut l: Vec<Offer>) -> Vec<Offer> {
    l.sort_by(|a, b| off(asked, &a.name).total_cmp(&off(asked, &b.name)));
    if l.first().is_some_and(|f| off(asked, &f.name) < 0.2) {
        l.retain(|o| off(asked, &o.name) < 0.45);
    }
    l.truncate(4);
    l
}

/// The store finds nothing without a country, and prices depend on it. "en_IN.UTF-8" is India.
fn country(locale: &str) -> &str {
    let c = locale.split(['.', '@']).next().and_then(|l| l.split_once('_')).map_or("", |l| l.1);
    if c.len() == 2 && c.bytes().all(|b| b.is_ascii_uppercase()) { c } else { "US" }
}

/// None if the store cannot be reached.
pub async fn search(asked: &str) -> Option<Vec<Offer>> {
    let words: Vec<&str> = asked.split_whitespace().collect();
    // The whole name, then without its last words, then without its first one.
    let mut tries: Vec<String> = (1..=words.len()).rev().take(4).map(|n| words[..n].join(" ")).collect();
    if words.len() > 1 {
        tries.push(words[1..].join(" "));
    }
    let locale = ["LC_ALL", "LC_MONETARY", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty())).unwrap_or_default();
    let mut reached = false;
    for t in tries {
        let mut c = std::process::Command::new("curl");
        c.args(["--fail", "--silent", "--get", "--proto", "=https", "--max-time", "10", "https://store.steampowered.com/api/storesearch/"]);
        c.args(["-d", "l=english", "--data-urlencode"]).arg(format!("term={t}")).args(["-d", &format!("cc={}", country(&locale))]).stdin(Stdio::null());
        user_env(&mut c);
        let out = tokio::process::Command::from(c).kill_on_drop(true).output().await.ok()?;
        if !out.status.success() {
            continue;
        }
        reached = true;
        let l = read(&String::from_utf8_lossy(&out.stdout));
        if !l.is_empty() {
            return Some(best(asked, l));
        }
    }
    reached.then(Vec::new)
}

/// What Steam has written down about a game.
#[derive(Debug, Default, PartialEq)]
pub struct State {
    pub ready: bool,
    pub done: u64,
    pub total: u64,
    /// What is still to be written, unpacked.
    pub write: u64,
}

pub fn state(home: &Path, id: u32) -> Option<State> {
    let f = crate::games::libraries(home).into_iter().map(|l| l.join(format!("steamapps/appmanifest_{id}.acf"))).find(|f| f.exists())?;
    Some(manifest(&std::fs::read_to_string(f).ok()?))
}

fn manifest(text: &str) -> State {
    let n = |k: &str| value(text, k).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    let (done, total) = (n("BytesDownloaded"), n("BytesToDownload"));
    let write = n("BytesToStage").saturating_sub(n("BytesStaged"));
    State { ready: n("StateFlags") & 4 != 0 && done >= total, done, total, write }
}

/// What Steam is downloading, or has stopped in the middle of.
fn busy(home: &Path) -> Vec<(u32, String, State)> {
    let mut l: Vec<(u32, String, State)> = Vec::new();
    for lib in crate::games::libraries(home) {
        let apps = lib.join("steamapps");
        for d in std::fs::read_dir(apps.join("downloading")).into_iter().flatten().flatten() {
            // Beside the folders there are files such as state_7_7.patch.
            let Some(id) = d.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
            let Ok(text) = std::fs::read_to_string(apps.join(format!("appmanifest_{id}.acf"))) else { continue };
            let s = manifest(&text);
            if !s.ready && !l.iter().any(|x| x.0 == id) {
                l.push((id, value(&text, "name").unwrap_or_default(), s));
            }
        }
    }
    l
}

/// How much Steam has written since it runs. Its own files tell the progress only now and then, and the room for a game
/// is taken at once, so this is the only thing that moves with a download.
fn written(pid: &mut Option<u32>) -> Option<u64> {
    let of = |p: u32| {
        let name = std::fs::read_to_string(format!("/proc/{p}/comm")).ok()?;
        let io = (name.trim() == "steam").then(|| std::fs::read_to_string(format!("/proc/{p}/io")).ok())??;
        io.lines().find_map(|l| l.strip_prefix("wchar: ")?.parse::<u64>().ok())
    };
    if let Some(w) = pid.and_then(of) {
        return Some(w);
    }
    let all = std::fs::read_dir("/proc").ok()?.flatten().filter_map(|d| d.file_name().to_str()?.parse::<u32>().ok());
    // It has small helpers of the same name.
    let (w, p) = all.filter_map(|p| Some((of(p)?, p))).max()?;
    *pid = Some(p);
    Some(w)
}

/// Follows everything that Steam downloads, whoever asked for it.
#[derive(Default)]
pub struct Pulse {
    pid: Option<u32>,
    base: Option<u64>,
    /// When it last wrote a good piece, and how much there was then.
    moved: Option<(Instant, u64)>,
    seen: Vec<(Instant, u64)>,
    /// How much of all there is, from 0 to 1.
    pub part: f64,
    /// The part that comes in each second.
    pub pace: f64,
}

impl Pulse {
    /// The games that are being downloaded right now. Steam's own helpers count for the progress, but are not named.
    pub fn feel(&mut self, home: &Path) -> Vec<(u32, String)> {
        let l = busy(home);
        // Looking for the program takes longer, so only when there is something to know.
        let w = if l.is_empty() { None } else { written(&mut self.pid) };
        self.take(l, w, Instant::now())
    }

    fn take(&mut self, l: Vec<(u32, String, State)>, written: Option<u64>, now: Instant) -> Vec<(u32, String)> {
        let Some(w) = written.filter(|_| !l.is_empty()) else {
            *self = Pulse { pid: self.pid, ..Default::default() };
            return Vec::new();
        };
        // Steam was started again.
        if self.seen.last().is_some_and(|s| w < s.1) {
            *self = Pulse { pid: self.pid, ..Default::default() };
        }
        let base = *self.base.get_or_insert(w);
        let all: u64 = l.iter().map(|x| x.2.write).sum();
        let of = |n: u64| if all > 0 { n as f64 / all as f64 } else { 0.0 };
        self.part = of(w - base).min(0.99);
        self.seen.push((now, w));
        self.seen.retain(|s| now.duration_since(s.0) <= Duration::from_secs(20));
        let (a, b) = (self.seen[0], (now, w));
        self.pace = of(b.1 - a.1) / b.0.duration_since(a.0).as_secs_f64().max(1.0);
        match self.moved {
            Some((_, n)) if w - n < 1 << 20 => {}
            None => self.moved = Some((now.checked_sub(REST).unwrap_or(now), w)),
            _ => self.moved = Some((now, w)),
        }
        if self.rests(now) { Vec::new() } else { l.into_iter().filter(|x| !crate::games::helper(&x.1) && !x.1.is_empty()).map(|x| (x.0, x.1)).collect() }
    }

    /// Whether it was stopped in Steam, or waits there for something.
    pub fn rests(&self, now: Instant) -> bool {
        self.moved.is_none_or(|m| now.duration_since(m.0) >= REST)
    }
}

/// After so long without writing anything it counts as stopped.
const REST: Duration = Duration::from_secs(90);

/// How Steam is told about something.
pub fn command(home: &Path, id: u32) -> Vec<String> {
    let flatpak: PathBuf = home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam");
    let own = home.join(".local/share/Steam").exists() || !flatpak.exists();
    let mut l: Vec<String> = if own { vec!["steam".into()] } else { ["flatpak", "run", "com.valvesoftware.Steam"].map(String::from).to_vec() };
    l.push(format!("steam://install/{id}"));
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"{"total":3,"items":[{"type":"app","name":"My Eyes","id":1557200,"price":{"currency":"INR","initial":19900,"final":19900}},
        {"type":"app","name":"my eyes deceive","id":2700780},{"type":"app","name":"I Must Stab 1,000,000 Eyes","id":5}]}"#;

    #[test]
    fn closest_first() {
        let l = best("my eyes decivvece", read(PAGE));
        assert_eq!(l[0].label(), "my eyes deceive");
        assert_eq!(best("my eyes", read(PAGE))[0].label(), "My Eyes (INR 199)");
        assert!(off("gta v", "Grand Theft Auto V Enhanced") < off("gta v", "Gravity"));
        assert!(read("nonsense").is_empty());
        assert_eq!((country("en_IN"), country("de_DE.UTF-8"), country("C.UTF-8"), country("")), ("IN", "DE", "US", "US"));
    }

    #[test]
    fn follows_the_download() {
        let home = std::env::temp_dir().join(format!("la-steam-{}", std::process::id()));
        let apps = home.join(".local/share/Steam/steamapps");
        std::fs::create_dir_all(&apps).unwrap();
        let put = |flags: u32, done: u64| std::fs::write(apps.join("appmanifest_7.acf"), format!("\"AppState\"\n{{\n\"appid\" \"7\"\n\"StateFlags\" \"{flags}\"\n\"BytesToDownload\" \"100\"\n\"BytesDownloaded\" \"{done}\"\n}}\n")).unwrap();
        assert_eq!(state(&home, 7), None);
        put(1026, 40);
        assert_eq!(state(&home, 7), Some(State { ready: false, done: 40, total: 100, write: 0 }));
        put(4, 100);
        assert!(state(&home, 7).unwrap().ready);
        assert_eq!(command(&home, 7), ["steam", "steam://install/7"]);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn progress_from_what_is_written() {
        let t = Instant::now();
        let at = |s: u64| t + Duration::from_secs(s);
        let mb = 1u64 << 20;
        let l = || {
            let s = |write| State { ready: false, done: 0, total: 40 * mb, write };
            vec![(7, "Game".to_string(), s(60 * mb)), (8, "Proton 9.0".to_string(), s(40 * mb))]
        };
        let mut p = Pulse::default();
        assert!(p.take(l(), Some(500 * mb), at(0)).is_empty(), "left over from another day");
        assert_eq!(p.take(l(), Some(520 * mb), at(10)), [(7, "Game".to_string())]);
        assert!((p.part - 0.2).abs() < 0.001 && (p.pace - 0.02).abs() < 0.001);
        assert_eq!(p.take(l(), Some(550 * mb), at(20)).len(), 1);
        assert!(p.take(l(), Some(550 * mb), at(120)).is_empty() && p.rests(at(120)));
        assert_eq!(p.take(l(), Some(560 * mb), at(130)).len(), 1);
        assert!((p.part - 0.6).abs() < 0.001);
        p.take(l(), Some(5 * mb), at(140));
        assert_eq!(p.part, 0.0);
        assert!(p.take(Vec::new(), None, at(150)).is_empty() && p.rests(at(150)));
    }

    #[test]
    fn finds_what_is_downloaded() {
        let home = std::env::temp_dir().join(format!("la-steam-busy-{}", std::process::id()));
        let apps = home.join(".local/share/Steam/steamapps");
        std::fs::create_dir_all(apps.join("downloading/7")).unwrap();
        std::fs::write(apps.join("downloading/state_7_7.patch"), "").unwrap();
        let put = |flags: u32| std::fs::write(apps.join("appmanifest_7.acf"), format!("\"AppState\"\n{{\n\"name\" \"Hades\"\n\"StateFlags\" \"{flags}\"\n\"BytesToDownload\" \"9\"\n\"BytesDownloaded\" \"0\"\n\"BytesToStage\" \"20\"\n}}\n")).unwrap();
        put(1026);
        assert_eq!(busy(&home), [(7, "Hades".to_string(), State { ready: false, done: 0, total: 9, write: 20 })]);
        std::fs::remove_dir(apps.join("downloading/7")).unwrap();
        assert!(busy(&home).is_empty());
        let _ = std::fs::remove_dir_all(home);
    }

    /// cargo test -p linkagent steam -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn real_store() {
        for q in ["my eyes decivvece", "half life 2", "gta v", "stardw valley"] {
            let l = search(q).await.unwrap();
            println!("{q}: {:?}", l.iter().map(Offer::label).collect::<Vec<_>>());
            assert!(!l.is_empty(), "{q}");
        }
    }
}
