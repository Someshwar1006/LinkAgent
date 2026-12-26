//! Which program is in front on this laptop. KWin tells it through a small script of its own, which only runs while somebody
//! looks at the laptop from the phone. Titles of windows never leave KWin, only the program's name does.
use crate::exec::Exec;
use std::path::{Path, PathBuf};

const SCRIPT: &str = "linkagent-front";
const KWIN: Option<&str> = Some("org.kde.KWin");
const IFACE: Option<&str> = Some("org.kde.kwin.Scripting");

fn script(bus: &str) -> String {
    format!(
        r#"function tell(w) {{
    const id = w && w.normalWindow && !w.skipTaskbar ? String(w.desktopFileName || w.resourceClass || "") : "";
    callDBus("{bus}", "/app/linkagent", "app.linkagent.Agent1", "Front", id);
}}
workspace.windowActivated.connect(tell);
tell(workspace.activeWindow);
"#
    )
}

/// Pretending agents leave the real desktop alone, unless a test has one of its own.
fn allowed(dry: bool) -> bool {
    !dry || std::env::var_os("LINKAGENT_FRONT").is_some_and(|v| v == "1")
}

pub async fn watch(exec: &Exec, root: &Path) -> Option<()> {
    if !allowed(exec.dry) {
        return None;
    }
    let file = root.join("data/front.js");
    std::fs::write(&file, script(&std::env::var("LINKAGENT_BUS_NAME").unwrap_or_else(|_| crate::bus::NAME.into()))).ok()?;
    let bus = exec.bus().await.ok()?;
    let _ = bus.call_method(KWIN, "/Scripting", IFACE, "unloadScript", &(SCRIPT,)).await;
    let m = bus.call_method(KWIN, "/Scripting", IFACE, "loadScript", &(file.to_str()?, SCRIPT)).await.ok()?;
    let id: i32 = m.body().deserialize().ok()?;
    let at = format!("/Scripting/Script{id}");
    bus.call_method(KWIN, at.as_str(), Some("org.kde.kwin.Script"), "run", &()).await.ok()?;
    Some(())
}

pub async fn leave(exec: &Exec) {
    if let (true, Ok(bus)) = (allowed(exec.dry), exec.bus().await) {
        let _ = bus.call_method(KWIN, "/Scripting", IFACE, "unloadScript", &(SCRIPT,)).await;
    }
}

fn folders() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(|h| Path::new(&h).join(".local/share"));
    let all = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    home.into_iter().chain(all.split(':').filter(|d| d.starts_with('/')).map(PathBuf::from)).collect()
}

/// "org.kde.konsole" is called Konsole. The program's own file knows.
pub fn title(id: &str) -> String {
    named(&folders(), id)
}

fn named(dirs: &[PathBuf], id: &str) -> String {
    let id = id.trim().trim_end_matches(".desktop");
    if id.is_empty() || id.len() > 120 || id.contains('/') {
        return String::new();
    }
    let read = |d: &PathBuf| {
        let text = std::fs::read_to_string(d.join("applications").join(format!("{id}.desktop"))).ok()?;
        let own = text.split("\n[").next()?;
        own.lines().find_map(|l| l.strip_prefix("Name=")).map(|n| n.trim().chars().take(40).collect::<String>())
    };
    dirs.iter().find_map(read).filter(|n| !n.is_empty()).unwrap_or_else(|| {
        let last = id.rsplit('.').next().unwrap_or(id).replace(['-', '_'], " ");
        let mut c = last.chars();
        c.next().map(|f| f.to_uppercase().chain(c).take(40).collect()).unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_programs() {
        let d = std::env::temp_dir().join(format!("la-front-{}", std::process::id()));
        std::fs::create_dir_all(d.join("applications")).unwrap();
        std::fs::write(d.join("applications/org.kde.konsole.desktop"), "[Desktop Entry]\nType=Application\nName=Konsole\n[Desktop Action x]\nName=Other\n").unwrap();
        let l = [d.clone()];
        assert_eq!(named(&l, "org.kde.konsole"), "Konsole");
        assert_eq!(named(&l, "org.some.great-editor"), "Great editor");
        assert_eq!((named(&l, ""), named(&l, "../../etc/passwd")), (String::new(), String::new()));
        std::fs::remove_dir_all(d).unwrap();
        assert!(script("app.x").contains(r#"callDBus("app.x", "/app/linkagent""#));
    }
}
