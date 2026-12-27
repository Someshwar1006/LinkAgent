//! Whether nobody has been at the laptop for long enough to put its lights out: five minutes after the screensaver came, or
//! would have come. A film or a call needs no keys either, so those keep it lit.
use crate::exec::Exec;
use crate::lan::Msg;
use crate::touched::Touched;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};
use tokio::sync::mpsc;

/// How long the screensaver may run.
const AFTER: Duration = Duration::from_secs(300);
/// When the screensaver comes. It stays away while anything keeps the laptop awake, also a switch that is just always on.
const SAVER: Duration = Duration::from_secs(180);
const LOOK: Duration = Duration::from_secs(20);

/// Who keeps the laptop awake without anybody watching. Programs that report how far they are are left out as well.
const KEEPERS: &[&str] = &["plasmashell", "linkagent", "claude"];

/// Tells the daemon each time nobody has been there for long enough, once until somebody is back.
pub async fn watch(agent: Rc<crate::agent::Agent>, tx: mpsc::Sender<Msg>) {
    loop {
        if let Some(t) = Touched::watch(AFTER).await {
            while t.turn(true).await {
                let quiet = async {
                    let mut free = Instant::now().checked_sub(AFTER).unwrap_or_else(Instant::now);
                    loop {
                        let saver = saver();
                        if saver.is_none() && watched(&agent).await {
                            free = Instant::now();
                        }
                        if due(saver, free.elapsed()) {
                            break;
                        }
                        tokio::time::sleep(LOOK).await;
                    }
                };
                tokio::select! {
                    _ = quiet => if tx.send(Msg::Nobody).await.is_err() { return },
                    _ = t.turn(false) => continue,
                }
                if !t.turn(false).await {
                    break;
                }
            }
        }
        // The desktop started anew, or is not there yet.
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
}

/// How long the screensaver runs, and for how long nobody was there and nothing was watched.
fn due(saver: Option<Duration>, free: Duration) -> bool {
    saver.map_or(free >= SAVER + AFTER, |s| s >= AFTER)
}

/// For how long the screensaver has been running. It holds a lock on a file as long as it does.
fn saver() -> Option<Duration> {
    use std::os::unix::fs::MetadataExt;
    let m = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("dot-saver.lock").metadata().ok()?;
    held(&std::fs::read_to_string("/proc/locks").ok()?, m.ino()).then(|| SystemTime::now().duration_since(m.modified().ok()?).ok())?
}

fn held(locks: &str, file: u64) -> bool {
    let end = format!(":{file}");
    locks.lines().any(|l| l.split_whitespace().any(|w| w.ends_with(&end)))
}

async fn watched(agent: &crate::agent::Agent) -> bool {
    if crate::care::playing(Path::new("/proc")) {
        return true;
    }
    let l = keep_awake(&agent.exec).await.unwrap_or_default();
    let works = agent.works.borrow();
    films(&l, &works.0.iter().map(|r| r.from.as_str()).collect::<Vec<_>>())
}

/// Who keeps the screens lit, and why.
async fn keep_awake(e: &Exec) -> Option<Vec<Vec<String>>> {
    let agent = Some("org.kde.Solid.PowerManagement.PolicyAgent");
    let m = e.bus().await.ok()?.call_method(Some("org.kde.Solid.PowerManagement"), "/org/kde/Solid/PowerManagement/PolicyAgent", agent, "ListInhibitions", &()).await.ok()?;
    m.body().deserialize().ok()
}

fn films(keep: &[Vec<String>], work: &[&str]) -> bool {
    keep.iter().filter_map(|k| k.first()).any(|who| {
        let name = who.to_lowercase();
        !KEEPERS.iter().any(|k| name.contains(k)) && !work.iter().any(|w| w.to_lowercase() == name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_minutes_after_the_screensaver() {
        let m = |n: u64| Duration::from_secs(n * 60);
        assert!(!due(Some(m(4)), m(30)) && due(Some(m(5)), m(5)));
        assert!(!due(None, m(7)) && due(None, m(8)), "one that was kept away counts from when it would have come");
        assert!(held("1: FLOCK  ADVISORY  WRITE 1234 00:36:77 0 EOF\n", 77));
        assert!(!held("1: FLOCK  ADVISORY  WRITE 77 00:36:177 0 EOF\n", 77));
    }

    #[test]
    fn a_film_is_not_nobody() {
        let k = |who: &str| vec![who.to_string(), "why".to_string()];
        let always = [k("org.kde.plasmashell"), k("/usr/bin/claude-desktop"), k("Video Factory")];
        assert!(!films(&always, &["Video Factory"]));
        assert!(films(&always, &[]), "nobody knows what that is");
        assert!(films(&[k("org.kde.plasmashell"), k("Google Chrome")], &[]));
        assert!(!films(&[], &[]));
    }
}
