//! Installs games from Steam by name. Steam itself asks where to, and it alone buys anything.
use crate::exec::user_env;
use crate::games::value;
use std::path::{Path, PathBuf};
use std::process::Stdio;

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
}

pub fn state(home: &Path, id: u32) -> Option<State> {
    let f = crate::games::libraries(home).into_iter().map(|l| l.join(format!("steamapps/appmanifest_{id}.acf"))).find(|f| f.exists())?;
    let text = std::fs::read_to_string(f).ok()?;
    let n = |k: &str| value(&text, k).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    let (done, total) = (n("BytesDownloaded"), n("BytesToDownload"));
    Some(State { ready: n("StateFlags") & 4 != 0 && done >= total, done, total })
}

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
        assert_eq!(state(&home, 7), Some(State { ready: false, done: 40, total: 100 }));
        put(4, 100);
        assert!(state(&home, 7).unwrap().ready);
        assert_eq!(command(&home, 7), ["steam", "steam://install/7"]);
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
