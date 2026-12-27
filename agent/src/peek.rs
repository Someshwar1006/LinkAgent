//! A picture of screens that are off is black. So they come on for it, and go off again right after, unless somebody
//! touched the laptop meanwhile.
use crate::desktop::{key_light, switch};
use crate::touched::Touched;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

/// The desktop paints anew once the screens are on, and the screensaver needs a moment to fade.
const PAINT: Duration = Duration::from_millis(900);
const TOUCH: Duration = Duration::from_secs(4);

#[derive(Default)]
pub struct Peek {
    /// The screens are on only for pictures.
    on: Cell<bool>,
    /// Pictures that are being taken.
    busy: Cell<u32>,
    until: Cell<Option<Instant>>,
    turn: Mutex<()>,
}

/// Keeps the screens on while a picture is taken, and for `hold` after that.
pub struct Held {
    peek: Rc<Peek>,
    hold: Duration,
}

impl Drop for Held {
    fn drop(&mut self) {
        let p = &self.peek;
        p.busy.set(p.busy.get() - 1);
        p.until.set(p.until.get().max(Some(Instant::now() + self.hold)));
    }
}

impl Peek {
    pub fn on(&self) -> bool {
        self.on.get()
    }

    /// Somebody wants the screens on, or off, for good.
    pub fn forget(&self) {
        self.on.set(false);
    }

    fn over(&self) -> bool {
        self.busy.get() == 0 && self.until.get().is_none_or(|t| t <= Instant::now())
    }

    pub async fn open(self: &Rc<Self>, hold: Duration) -> Held {
        let _turn = self.turn.lock().await;
        self.busy.set(self.busy.get() + 1);
        let held = Held { peek: self.clone(), hold };
        if self.on.get() || lit() != Some(false) {
            return held;
        }
        self.on.set(true);
        self.until.set(None);
        let touched = Touched::watch(crate::touched::STILL).await;
        let keys = key_light(None).await;
        end_saver();
        if switch(true).await.is_err() {
            self.on.set(false);
            return held;
        }
        for _ in 0..30 {
            if lit() != Some(false) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        tokio::time::sleep(PAINT).await;
        tokio::task::spawn_local(self.clone().close(touched, keys));
        held
    }

    async fn close(self: Rc<Self>, touched: Option<Touched>, keys: Option<u32>) {
        loop {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if !self.on.get() {
                return;
            }
            if touched.as_ref().and_then(|t| t.within(TOUCH)) == Some(true) {
                return self.on.set(false);
            }
            if !self.over() {
                continue;
            }
            // Whoever wants a picture now waits until it is dark, and lights them anew.
            let _turn = self.turn.lock().await;
            if !self.over() {
                continue;
            }
            let _ = switch(false).await;
            if keys == Some(0) {
                key_light(Some(0)).await;
            }
            for _ in 0..50 {
                if lit() == Some(false) || !self.on.get() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            return self.on.set(false);
        }
    }
}

/// Whether any screen is on. Nothing if this laptop does not tell.
pub fn lit() -> Option<bool> {
    let l = std::fs::read_dir("/sys/class/drm").ok()?.flatten();
    let l: Vec<String> = l.filter_map(|c| std::fs::read_to_string(c.path().join("dpms")).ok()).collect();
    (!l.is_empty()).then(|| l.iter().any(|s| s.trim() == "On"))
}

/// The screensaver would be all there is to see. It is the program that holds the lock file open.
fn end_saver() {
    let Some(lock) = std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("dot-saver.lock")) else { return };
    for p in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(id) = p.file_name().to_str().and_then(|n| n.parse::<i32>().ok()) else { continue };
        let holds = std::fs::read_dir(p.path().join("fd")).into_iter().flatten().flatten().any(|f| std::fs::read_link(f.path()).is_ok_and(|l| l == lock));
        if holds && std::fs::read_to_string(p.path().join("cmdline")).is_ok_and(|c| c.contains("saver.qml")) {
            unsafe { libc::kill(id, libc::SIGTERM) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn stays_on_until_the_last_picture_is_done() {
        let p = Rc::new(Peek::default());
        p.busy.set(2);
        let (a, b) = (Held { peek: p.clone(), hold: Duration::from_millis(80) }, Held { peek: p.clone(), hold: Duration::ZERO });
        drop(a);
        assert!(!p.over(), "one is still being taken");
        drop(b);
        assert!(!p.over(), "the live view may ask again");
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(p.over());
    }

    #[tokio::test]
    #[ignore = "lights the real screens for a moment if they are off"]
    async fn the_real_screens() {
        let set = tokio::task::LocalSet::new();
        set.run_until(async {
            println!("before: lit {:?}", lit());
            let dir = std::env::temp_dir().join(format!("peek-{}", std::process::id()));
            let exec = crate::exec::Exec::new(false);
            for name in ["one", "two"] {
                let t = Instant::now();
                let (file, size, _) = exec.picture(&dir, name).await.unwrap();
                println!("{name}: {size} bytes after {:?}, {}", t.elapsed(), dir.join("data/screenshots").join(file).display());
            }
            for _ in 0..80 {
                if !exec.peek.on() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            println!("after: lit {:?}", lit());
        })
        .await;
    }
}
