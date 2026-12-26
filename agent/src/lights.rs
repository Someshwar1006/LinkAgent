//! Keyboard and mouse dark, and as they were before. Nothing here happens unless the user asks for it.
//! A thread of its own does it, because the keyboard may take its time.
use crate::keyboard::{self, effect, set_effect, Port};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

/// Which of the effect's bytes says what it is. 0 is dark.
const WHICH: usize = 2;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// The user's effect, while the keyboard is dark. After a crash it comes back.
    light: Option<Vec<u8>>,
    mouse: Option<u8>,
}

struct Work {
    file: PathBuf,
    kept: Kept,
}

impl Work {
    fn save(&self) {
        let r = serde_json::to_vec(&self.kept).map_err(std::io::Error::from).and_then(|b| crate::paths::replace(&self.file, &b));
        if let Err(e) = r {
            eprintln!("Could not save the keyboard's lights: {e}");
        }
    }

    fn keyboard(&mut self, k: &mut impl Port, dark: bool) -> std::io::Result<()> {
        if !dark && self.kept.light.is_none() {
            return Ok(());
        }
        let mut now = effect(k)?;
        // Dark already, or lit by the user's own hand meanwhile: then it stays as it is.
        let is_dark = now[WHICH] == 0;
        if dark && !is_dark {
            // Saved first: whatever happens now, the user's lights are not lost.
            self.kept.light = Some(now.clone());
            self.save();
            now[WHICH] = 0;
            set_effect(k, &now)?;
        } else if let (false, Some(l)) = (dark, self.kept.light.clone()) {
            if is_dark {
                set_effect(k, &l)?;
            }
            self.kept.light = None;
            self.save();
        }
        Ok(())
    }

    fn mouse(&mut self, sys: &Path, dark: bool) -> std::io::Result<()> {
        if !dark && self.kept.mouse.is_none() {
            return Ok(());
        }
        let f = keyboard::mouse(sys).ok_or(std::io::ErrorKind::NotFound)??;
        if dark {
            let now = keyboard::mouse_light(&f)?;
            if now != 0 {
                self.kept.mouse = Some(now);
                self.save();
            }
            return keyboard::set_mouse_light(&f, 0);
        }
        keyboard::set_mouse_light(&f, self.kept.mouse.unwrap_or(255))?;
        self.kept.mouse = None;
        self.save();
        Ok(())
    }
}

/// How the last order went.
const WAITS: u8 = 0;
const DONE: u8 = 1;
const MOUSE_LIT: u8 = 2;

/// Lives as long as the agent. The devices are open only while something is asked of them.
fn run(sys: PathBuf, file: PathBuf, orders: Receiver<bool>, went: Arc<AtomicU8>) {
    let kept: Kept = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut w = Work { file, kept };
    // What was left dark last time is lit first.
    let mut keys = w.kept.light.is_some().then_some(false);
    let mut mouse = w.kept.mouse.is_some().then_some(false);
    let mut tries = 0;
    loop {
        if let Some(d) = keys {
            let r = match keyboard::keyboard(&sys) {
                Some(f) => f.and_then(|mut k| w.keyboard(&mut k, d)),
                None => Err(std::io::ErrorKind::NotFound.into()),
            };
            match r {
                Ok(()) => keys = None,
                Err(e) if tries == 0 => eprintln!("keyboard lights: {e}"),
                Err(_) => {}
            }
        }
        let mut lit = false;
        if let Some(d) = mouse {
            match w.mouse(&sys, d) {
                Ok(()) => mouse = None,
                // No such mouse is no trouble.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    lit = d;
                    if tries == 0 {
                        eprintln!("mouse lights: {e}");
                    }
                }
            }
        }
        went.store(if lit { MOUSE_LIT } else { DONE }, Ordering::Relaxed);
        // It may be plugged out. A few tries, and then only when somebody asks again.
        tries += 1;
        let next = if (keys.is_some() || mouse.is_some()) && tries < 6 {
            orders.recv_timeout(Duration::from_secs(2))
        } else {
            orders.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match next {
            Ok(d) => (keys, mouse, tries) = (Some(d), Some(d), 0),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[derive(Default)]
pub struct Lights {
    tx: Option<Sender<bool>>,
    /// Everything is dark, screens too.
    pub out: bool,
    /// Keyboard and mouse are dark because the user said so.
    pub dark: bool,
    sent: bool,
    went: Arc<AtomicU8>,
}

impl Lights {
    pub fn start(root: &Path) -> Lights {
        let (tx, rx) = std::sync::mpsc::channel();
        let file = root.join("data/lights.json");
        let went = Arc::new(AtomicU8::new(DONE));
        let tell = went.clone();
        let _ = std::thread::Builder::new().name("lights".into()).spawn(move || run("/sys".into(), file, rx, tell));
        Lights { tx: Some(tx), went, ..Default::default() }
    }

    /// Passes on what the user asked for.
    pub fn settle(&mut self) {
        let dark = self.out || self.dark;
        if std::mem::replace(&mut self.sent, dark) != dark {
            if let Some(tx) = &self.tx {
                self.went.store(WAITS, Ordering::Relaxed);
                let _ = tx.send(dark);
            }
        }
    }

    /// Whether the mouse kept its light although it was told not to. Waits a moment for the devices.
    pub async fn mouse_lit(&self) -> bool {
        for _ in 0..30 {
            if self.went.load(Ordering::Relaxed) != WAITS {
                break;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        self.went.load(Ordering::Relaxed) == MOUSE_LIT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard::tests::Fake;

    #[test]
    fn the_users_lights_always_come_back() {
        let d = std::env::temp_dir().join(format!("linkagent-lights-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mine = vec![1, 0, 10, 4, 2, 1, 255, 0, 0, 253, 0];
        let mut k = Fake { light: mine.clone(), writes: 0 };
        let mut w = Work { file: d.join("lights.json"), kept: Kept::default() };
        w.keyboard(&mut k, false).unwrap();
        assert_eq!(k.writes, 0, "nothing was asked, nothing is written");
        w.keyboard(&mut k, true).unwrap();
        w.keyboard(&mut k, true).unwrap();
        assert_eq!((k.writes, k.light[WHICH]), (1, 0));
        // The agent dies here, and starts again.
        let kept = serde_json::from_slice(&std::fs::read(&w.file).unwrap()).unwrap();
        let mut w = Work { file: w.file.clone(), kept };
        w.keyboard(&mut k, false).unwrap();
        w.keyboard(&mut k, false).unwrap();
        assert_eq!((k.writes, &k.light), (2, &mine));
        // Lit by hand in the dark: that choice stays.
        w.keyboard(&mut k, true).unwrap();
        k.light[WHICH] = 4;
        w.keyboard(&mut k, false).unwrap();
        assert_eq!((k.writes, k.light[WHICH]), (3, 4));
        // What an older version saved does no harm.
        let old: Kept = serde_json::from_str(r#"{"first":{"light":[1]},"own":{"light":[1],"colours":[]},"covered":false,"mouse":null}"#).unwrap();
        assert!(old.light.is_none());
    }
}
