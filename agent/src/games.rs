//! Installed games, read from the launchers' own files. Nothing is written, and nothing is asked over the network.
use crate::apps::App;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

/// The value of the first `"key"  "value"` line in one of Steam's text files.
pub fn value(text: &str, key: &str) -> Option<String> {
    values(text, key).into_iter().next()
}

fn values(text: &str, key: &str) -> Vec<String> {
    let line = |l: &str| {
        let mut parts = Vec::new();
        let (mut cur, mut inside, mut it) = (String::new(), false, l.chars());
        while let Some(c) = it.next() {
            match c {
                '"' if inside => {
                    parts.push(std::mem::take(&mut cur));
                    inside = false;
                }
                '"' => inside = true,
                '\\' if inside => cur.extend(it.next()),
                c if inside => cur.push(c),
                _ => {}
            }
        }
        match parts.as_slice() {
            [k, v] if k.eq_ignore_ascii_case(key) => Some(v.clone()),
            _ => None,
        }
    };
    text.lines().filter_map(line).collect()
}

fn game(name: String, argv: &[&str]) -> App {
    App::new(name, argv.iter().map(|s| s.to_string()).collect())
}

/// Steam's own helpers are installed like games.
pub fn helper(name: &str) -> bool {
    ["Proton", "Steam Linux Runtime", "Steamworks Common"].iter().any(|h| name.starts_with(h))
}

fn steam(home: &Path, out: &mut Vec<App>) {
    let native = [home.join(".local/share/Steam"), home.join(".steam/steam"), home.join(".steam/root")];
    let flatpak = home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam");
    let start: [(&[PathBuf], &[&str]); 2] =
        [(&native, &["steam"]), (std::slice::from_ref(&flatpak), &["flatpak", "run", "com.valvesoftware.Steam"])];
    let mut ids = HashSet::new();
    for (roots, launcher) in start {
        // The main folder is a library too, and games may live on other drives.
        let mut libraries: Vec<PathBuf> = Vec::new();
        for r in roots {
            libraries.push(r.clone());
            for f in ["steamapps/libraryfolders.vdf", "config/libraryfolders.vdf"] {
                let text = std::fs::read_to_string(r.join(f)).unwrap_or_default();
                libraries.extend(values(&text, "path").into_iter().map(PathBuf::from));
            }
        }
        for l in libraries {
            let Ok(files) = std::fs::read_dir(l.join("steamapps")) else { continue };
            for f in files.flatten().map(|f| f.path()) {
                let name = f.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                    continue;
                }
                let text = std::fs::read_to_string(&f).unwrap_or_default();
                let (Some(id), Some(name)) = (value(&text, "appid"), value(&text, "name")) else { continue };
                let flags: u32 = value(&text, "StateFlags").and_then(|f| f.parse().ok()).unwrap_or(0);
                // Bit 4 means fully installed. Without it the game is still downloading.
                let ready = flags & 4 != 0 && !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
                if ready && !helper(&name) && ids.insert(id.clone()) {
                    let url = format!("steam://rungameid/{id}");
                    out.push(game(name, &[launcher, &[url.as_str()]].concat()));
                }
            }
        }
    }
}

/// Every folder that Steam keeps games in.
pub fn libraries(home: &Path) -> Vec<PathBuf> {
    let mut l = Vec::new();
    for r in [home.join(".local/share/Steam"), home.join(".steam/steam"), home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam")] {
        let text = std::fs::read_to_string(r.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
        l.push(r);
        l.extend(values(&text, "path").into_iter().map(PathBuf::from));
    }
    l
}

fn json(p: PathBuf) -> serde_json::Value {
    std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn heroic(home: &Path, out: &mut Vec<App>) {
    let flatpak = home.join(".var/app/com.heroicgameslauncher.hgl/config/heroic");
    let start: [(PathBuf, &[&str]); 2] =
        [(home.join(".config/heroic"), &["heroic"]), (flatpak, &["flatpak", "run", "com.heroicgameslauncher.hgl"])];
    let mut add = |launcher: &[&str], runner: &str, id: &str, title: &str| {
        // The id ends up in a link, so only plain ones are used.
        if !id.is_empty() && !title.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)) {
            let url = format!("heroic://launch?appName={id}&runner={runner}");
            out.push(game(title.into(), &[launcher, &["--no-gui", url.as_str()]].concat()));
        }
    };
    for (dir, launcher) in start {
        // Epic Games
        if let Some(all) = json(dir.join("legendaryConfig/legendary/installed.json")).as_object() {
            for (id, g) in all {
                if g["is_dlc"] != true {
                    add(launcher, "legendary", id, g["title"].as_str().unwrap_or_default());
                }
            }
        }
        // GOG keeps what is installed and what it is called in two files.
        let (installed, library) = (json(dir.join("gog_store/installed.json")), json(dir.join("store_cache/gog_library.json")));
        for g in installed["installed"].as_array().into_iter().flatten().filter(|g| g["is_dlc"] != true) {
            let id = g["appName"].as_str().unwrap_or_default();
            let named = library["games"].as_array().into_iter().flatten().find(|x| x["app_name"] == id);
            add(launcher, "gog", id, named.and_then(|x| x["title"].as_str()).unwrap_or_default());
        }
    }
}

/// Lutris keeps its games in a database, so it is asked instead, which takes a second. Only when nothing else
/// matched, and never for long: reminders wait meanwhile.
pub async fn lutris() -> Vec<App> {
    let mut c = Command::new("lutris");
    c.args(["--list-games", "--installed", "--json"]).stdin(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
    let Ok(Ok(o)) = tokio::time::timeout(Duration::from_secs(5), c.output()).await else { return Vec::new() };
    let list: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap_or_default();
    let one = |g: &serde_json::Value| {
        Some(game(g["name"].as_str()?.into(), &["lutris", &format!("lutris:rungameid/{}", g["id"].as_u64()?)]))
    };
    list.as_array().into_iter().flatten().filter_map(one).collect()
}

pub fn installed(home: &Path) -> Vec<App> {
    let mut out = Vec::new();
    steam(home, &mut out);
    heroic(home, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::{find, Found};

    fn put(p: PathBuf, text: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn manifest(id: u32, name: &str, flags: u32) -> String {
        format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"{id}\"\n\t\"universe\"\t\t\"1\"\n\t\"name\"\t\t\"{name}\"\n\t\"StateFlags\"\t\t\"{flags}\"\n\t\"UserConfig\"\n\t{{\n\t\t\"language\"\t\t\"english\"\n\t}}\n}}\n")
    }

    #[test]
    fn reads_the_launchers() {
        let home = std::env::temp_dir().join(format!("linkagent-test-{}-games", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let main = home.join(".local/share/Steam");
        let other = home.join("other \"drive\"");
        put(
            main.join("steamapps/libraryfolders.vdf"),
            &format!("\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t\t\"apps\"\n\t\t{{\n\t\t\t\"271590\"\t\t\"1\"\n\t\t}}\n\t}}\n}}\n",
                main.display(), other.display().to_string().replace('"', "\\\"")),
        );
        put(other.join("steamapps/appmanifest_271590.acf"), &manifest(271590, "Grand Theft Auto V Legacy", 4));
        put(main.join("steamapps/appmanifest_1.acf"), &manifest(1, "Half \\\"Quoted\\\" Life", 6));
        put(main.join("steamapps/appmanifest_2.acf"), &manifest(2, "Still Downloading", 1026));
        put(main.join("steamapps/appmanifest_3.acf"), &manifest(3, "Proton Experimental", 4));
        put(main.join("steamapps/appmanifest_4.acf"), "damaged");
        let h = home.join(".config/heroic");
        put(
            h.join("legendaryConfig/legendary/installed.json"),
            r#"{"Fox":{"title":"Rocket Fox","is_dlc":false},"Dlc":{"title":"Extra","is_dlc":true},"a&b=c":{"title":"Odd"}}"#,
        );
        put(h.join("gog_store/installed.json"), r#"{"installed":[{"appName":"1207","is_dlc":false}]}"#);
        put(h.join("store_cache/gog_library.json"), r#"{"games":[{"app_name":"1207","title":"The Witcher 3: Wild Hunt"}]}"#);

        let g = installed(&home);
        let mut names: Vec<_> = g.iter().map(|a| a.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["Grand Theft Auto V Legacy", "Half \"Quoted\" Life", "Rocket Fox", "The Witcher 3: Wild Hunt"]);
        let Found::One(a) = find("gta v", &g) else { panic!() };
        assert_eq!(a.argv, ["steam", "steam://rungameid/271590"]);
        let Found::One(a) = find("witcher 3", &g) else { panic!() };
        assert_eq!(a.argv, ["heroic", "--no-gui", "heroic://launch?appName=1207&runner=gog"]);
        std::fs::remove_dir_all(&home).unwrap();
    }
}
