//! The picture on the desktop, made small, so that the phone's app can look the same.
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Where the small copy is, below the data folder.
const DIR: &str = "data/paper";

/// The value of `key` in the group whose header is `[a][b]...`.
fn value<'a>(config: &'a str, group: &str, key: &str) -> Option<&'a str> {
    let mut here = false;
    for l in config.lines() {
        if l.starts_with('[') {
            here = l.trim() == group;
        } else if let Some((k, v)) = l.split_once('=').filter(|_| here) {
            if k == key {
                return Some(v.trim());
            }
        }
    }
    None
}

/// The picture in KDE's settings that is on a screen right now. None for a wallpaper that is drawn by a program.
fn chosen(config: &str, activity: Option<&str>) -> Option<String> {
    let groups = config.lines().filter(|l| l.starts_with("[Containments][") && l.matches('[').count() == 2).map(str::trim);
    let mut all: Vec<(i32, &str)> = groups
        .filter_map(|g| {
            let screen: i32 = value(config, g, "lastScreen")?.parse().ok()?;
            let ours = matches!(value(config, g, "plugin")?, "org.kde.plasma.folder" | "org.kde.desktopcontainment");
            let now = activity.is_none_or(|a| value(config, g, "activityId").is_none_or(|x| x.is_empty() || x == a));
            (ours && now && screen >= 0).then_some((screen, g))
        })
        .collect();
    all.sort();
    let (_, g) = all.first()?;
    let plugin = value(config, g, "wallpaperplugin").filter(|p| matches!(*p, "org.kde.image" | "org.kde.slideshow"))?;
    let v = value(config, &format!("{g}[Wallpaper][{plugin}][General]"), "Image")?;
    Some(v.strip_prefix("file://").unwrap_or(v).to_string()).filter(|v| v.starts_with('/'))
}

/// A wallpaper of KDE's is a folder with the same picture in several sizes.
fn file(p: &Path) -> Option<PathBuf> {
    if p.is_file() {
        return Some(p.to_path_buf());
    }
    let l = std::fs::read_dir(p.join("contents/images")).ok()?.flatten();
    l.filter_map(|f| Some((f.metadata().ok()?.len(), f.path()))).max().map(|f| f.1)
}

/// The picture's strongest colour, for lights. None if it is all grey.
pub fn tint(root: &Path, name: &str) -> Option<[u8; 3]> {
    let o = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(known(root, name)?).args(["-vf", "scale=24:24", "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]).stdin(Stdio::null()).output().ok()?;
    strongest(&o.stdout)
}

fn strongest(l: &[u8]) -> Option<[u8; 3]> {
    let mut sum = [[0u64; 4]; 12];
    for c in l.chunks_exact(3) {
        let (hi, lo) = (*c.iter().max()?, *c.iter().min()?);
        let d = (hi - lo) as i32;
        if d < 24 {
            continue;
        }
        let [r, g, b] = [c[0], c[1], c[2]].map(i32::from);
        let h = if hi == c[0] { ((g - b) * 60 / d + 360) % 360 } else if hi == c[1] { (b - r) * 60 / d + 120 } else { (r - g) * 60 / d + 240 };
        let s = &mut sum[(h / 30) as usize % 12];
        // Strong colours count for more.
        let w = d as u64;
        (0..3).for_each(|i| s[i] += (c[i] - lo) as u64 * w);
        s[3] += w * w;
    }
    let s = sum.iter().max_by_key(|s| s[3]).filter(|s| s[3] > 0)?;
    let most = s[..3].iter().max().copied().filter(|m| *m > 0)?;
    Some([s[0], s[1], s[2]].map(|x| (x * 255 / most) as u8))
}

/// Makes the small copy if there is none yet. Returns its name and size.
pub fn look(root: &Path, home: &Path) -> Option<(String, u64)> {
    let config = std::fs::read_to_string(home.join(".config/plasma-org.kde.plasma.desktop-appletsrc")).ok()?;
    let activities = std::fs::read_to_string(home.join(".config/kactivitymanagerdrc")).unwrap_or_default();
    let from = file(Path::new(&chosen(&config, value(&activities, "[main]", "currentActivity"))?))?;
    let m = from.metadata().ok()?;
    let at = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    let mut h = std::hash::DefaultHasher::new();
    (&from, at, m.len()).hash(&mut h);
    let name = format!("paper-{:016x}.jpg", h.finish());
    let to = root.join(DIR).join(&name);
    if !to.is_file() {
        let _ = std::fs::remove_dir_all(root.join(DIR));
        std::fs::create_dir_all(root.join(DIR)).ok()?;
        let part = to.with_extension("part.jpg");
        let ok = Command::new("ffmpeg")
            .args(["-v", "error", "-nostdin", "-y", "-i"])
            .arg(&from)
            .args(["-frames:v", "1", "-vf", "scale=w='min(1280,iw)':h=-2", "-q:v", "4"])
            .arg(&part)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if !ok.is_ok_and(|s| s.success()) || std::fs::rename(&part, &to).is_err() {
            return None;
        }
    }
    Some((name, to.metadata().ok()?.len()))
}

/// Where a picture with this name is, if it is one of these.
pub fn known(root: &Path, name: &str) -> Option<PathBuf> {
    let id = name.strip_prefix("paper-")?.strip_suffix(".jpg")?;
    (id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit())).then(|| root.join(DIR).join(name))
}

/// Makes a copy of a program's picture for the conversation, small enough for a phone far away. Returns its name in
/// data/screenshots and its size. Those that are in no line any more (`used`) go.
pub fn keep(root: &Path, from: &Path, used: std::collections::HashSet<String>) -> Result<(String, u64), String> {
    let dir = root.join("data/screenshots");
    let m = from.metadata().map_err(|e| format!("{}: {e}", from.display()))?;
    if !m.is_file() || m.len() > 60 << 20 {
        return Err("That is not a picture, or it is larger than 60 MB.".into());
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let n = f.file_name().to_string_lossy().into_owned();
        // Not one that is being made for another line right now.
        let old = f.metadata().ok().and_then(|m| m.modified().ok()?.elapsed().ok()).is_some_and(|t| t.as_secs() > 600);
        if n.starts_with(SENT) && old && !used.contains(&n) {
            let _ = std::fs::remove_file(f.path());
        }
    }
    let name = format!("{SENT}{}.jpg", &linkagent_core::hex(&linkagent_core::random())[..16]);
    let to = dir.join(&name);
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-y", "-protocol_whitelist", "file", "-i"])
        .arg(from)
        .args(["-frames:v", "1", "-vf", "scale=w='min(1600,iw)':h=-2", "-q:v", "4"])
        .arg(&to)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    match (out, to.metadata()) {
        (Ok(s), Ok(m)) if s.success() && m.len() > 0 => Ok((name, m.len())),
        (Err(e), _) => Err(format!("ffmpeg could not be started: {e}")),
        _ => {
            let _ = std::fs::remove_file(&to);
            Err("That file is no picture I can read.".into())
        }
    }
}

/// How the names of pictures begin that programs have sent.
const SENT: &str = "sent-";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whose_picture() {
        let c = "[Containments][2]\nplugin=org.kde.panel\nlastScreen=0\nwallpaperplugin=org.kde.image\n\n[Containments][5]\nactivityId=old\nlastScreen=0\nplugin=org.kde.plasma.folder\nwallpaperplugin=org.kde.image\n\n[Containments][5][Wallpaper][org.kde.image][General]\nImage=/old.png\n\n\
                 [Containments][8]\nactivityId=now\nlastScreen=0\nplugin=org.kde.plasma.folder\nwallpaperplugin=org.kde.image\n\n[Containments][8][Applets][9]\nplugin=x\n\n[Containments][8][Wallpaper][org.kde.image][General]\nImage=file:///home/me/sea view.jpg\n";
        assert_eq!(chosen(c, Some("now")).as_deref(), Some("/home/me/sea view.jpg"));
        assert_eq!(chosen(c, Some("old")).as_deref(), Some("/old.png"));
        assert_eq!(chosen(&c.replace("folder\nwallpaperplugin=org.kde.image", "folder\nwallpaperplugin=my.own"), Some("now")), None);
        assert_eq!(chosen("", None), None);
        let r = Path::new("/r");
        assert!(known(r, "paper-0123456789abcdef.jpg").is_some() && known(r, "paper-../../secret12.jpg").is_none() && known(r, "x.jpg").is_none());
    }
}
