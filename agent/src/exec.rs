//! The only place that acts on the laptop. There is no shell here.
use crate::apps::App;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::os::unix::process::CommandExt;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use tokio::sync::{Mutex, MutexGuard};
use zbus::{connection::Builder, zvariant::Value, Connection};

pub struct Exec {
    /// Report what would happen without doing it. Used by the automated checks.
    pub dry: bool,
    bus: RefCell<Option<Connection>>,
    shown: Cell<u32>,
    /// Commands run side by side, but those for the same thing take turns, in the order they came.
    pub sound: Mutex<()>,
    pub screen: Mutex<()>,
    /// Counts the wishes for a brightness. A slider makes many, and only the newest one matters.
    pub wishes: Cell<u32>,
    pub player: Mutex<()>,
    /// Which players were told to pause, so that the same ones go on.
    pub held: RefCell<Vec<String>>,
    /// Screens that are on only for a picture.
    pub peek: std::rc::Rc<crate::peek::Peek>,
}

const SINK: &str = "@DEFAULT_AUDIO_SINK@";
const LOUDEST: &str = "1.5";
/// A frozen desktop service must not hold up reminders and phones for longer than this.
const PATIENCE: Duration = Duration::from_secs(5);

pub type Res<T> = Result<T, String>;

/// A command that had to wait longer than this for its turn is not done any more: when a frozen service comes back,
/// the taps of the last half minute must not all happen at once.
const TURN: Duration = Duration::from_secs(3);

pub async fn turn<'a>(m: &'a Mutex<()>, what: &str) -> Res<MutexGuard<'a, ()>> {
    let late = |_| format!("{what} is not answering right now, so nothing was changed. Try again in a moment.");
    tokio::time::timeout(TURN, m.lock()).await.map_err(late)
}

/// A connection to the desktop's bus or to the system's, on which no call waits forever.
pub async fn connect(system: bool) -> zbus::Result<Connection> {
    connect_for(system, PATIENCE).await
}

/// The same for what takes its time.
pub async fn connect_for(system: bool, patience: Duration) -> zbus::Result<Connection> {
    let b = if system { Builder::system()? } else { Builder::session()? };
    match tokio::time::timeout(PATIENCE, b.method_timeout(patience).build()).await {
        Ok(c) => c,
        Err(_) => Err(std::io::Error::from(std::io::ErrorKind::TimedOut).into()),
    }
}

/// Asks the system not to sleep on its own for as long as what this returns is kept.
pub async fn stay_awake() -> Option<std::os::fd::OwnedFd> {
    let sys = connect(true).await.ok()?;
    let args = ("sleep:idle", "LinkAgent", "Something is still downloading or running", "block");
    let (name, path) = ("org.freedesktop.login1", "/org/freedesktop/login1");
    let m = sys.call_method(Some(name), path, Some("org.freedesktop.login1.Manager"), "Inhibit", &args).await.ok()?;
    m.body().deserialize::<zbus::zvariant::OwnedFd>().ok().map(Into::into)
}

/// env.sh redirects these for building. Programs we start must see the user's own values.
pub fn user_env(cmd: &mut std::process::Command) {
    if std::env::var_os("LINKAGENT_ENV").is_none() {
        return;
    }
    for k in ["TMPDIR", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "PATH"] {
        let saved = format!("LINKAGENT_SAVED_{k}");
        match std::env::var_os(&saved).filter(|v| !v.is_empty()) {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
        cmd.env_remove(saved);
    }
    for k in [
        "LINKAGENT_ENV",
        "LINKAGENT_ROOT",
        "CARGO_HOME",
        "RUSTUP_HOME",
        "GRADLE_USER_HOME",
        "ANDROID_HOME",
        "ANDROID_SDK_ROOT",
        "ANDROID_USER_HOME",
        "JAVA_HOME",
        "npm_config_cache",
        "npm_config_userconfig",
        "npm_config_update_notifier",
        "WRANGLER_SEND_METRICS",
    ] {
        cmd.env_remove(k);
    }
}

impl Exec {
    pub fn new(dry: bool) -> Exec {
        Exec {
            dry,
            bus: RefCell::new(None),
            shown: Cell::new(1_000_000),
            sound: Mutex::new(()),
            screen: Mutex::new(()),
            wishes: Cell::new(0),
            player: Mutex::new(()),
            held: RefCell::new(Vec::new()),
            peek: Default::default(),
        }
    }

    /// The session bus, connected on first use and again after it drops.
    pub async fn bus(&self) -> Res<Connection> {
        if let Some(b) = self.bus.borrow().as_ref() {
            return Ok(b.clone());
        }
        let b = connect(false).await.map_err(|e| format!("No desktop session bus: {e}"))?;
        *self.bus.borrow_mut() = Some(b.clone());
        Ok(b)
    }

    pub fn drop_bus(&self) {
        *self.bus.borrow_mut() = None;
    }

    async fn wpctl(&self, args: &[&str]) -> Res<String> {
        let mut c = std::process::Command::new("wpctl");
        c.args(args).stdin(Stdio::null());
        user_env(&mut c);
        let run = tokio::time::timeout(PATIENCE, Command::from(c).kill_on_drop(true).output()).await;
        let out = run.map_err(|_| "The sound system does not answer.")?.map_err(|e| format!("Could not run wpctl: {e}"))?;
        if !out.status.success() {
            return Err(format!("wpctl failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    async fn level(&self) -> Res<(f64, String)> {
        let out = self.wpctl(&["get-volume", SINK]).await?;
        let v = out.split_whitespace().nth(1).and_then(|v| v.parse().ok()).ok_or("wpctl gave no volume")?;
        Ok((v, out))
    }

    /// The volume in percent, and whether it is muted.
    pub async fn loudness(&self) -> Res<(u8, bool)> {
        let (v, out) = self.level().await?;
        Ok(((v * 100.0).round().clamp(0.0, 255.0) as u8, out.contains("MUTED")))
    }

    pub async fn volume(&self, change: Option<&str>) -> Res<String> {
        if let Some(v) = change {
            if self.dry {
                return Ok(format!("[dry run] volume {v}"));
            }
            let _turn = turn(&self.sound, "The sound system").await?;
            // As far as KDE's own slider goes.
            self.wpctl(&["set-volume", "-l", LOUDEST, SINK, v]).await?;
        }
        let (v, out) = self.level().await?;
        let muted = if out.contains("MUTED") { " (muted)" } else { "" };
        Ok(format!("Volume {:.0}%{muted}", v * 100.0))
    }

    pub async fn mute(&self, on: Option<bool>) -> Res<String> {
        let v = match on {
            Some(true) => "1",
            Some(false) => "0",
            None => "toggle",
        };
        if self.dry {
            return Ok(format!("[dry run] mute {v}"));
        }
        self.wpctl(&["set-mute", SINK, v]).await?;
        self.volume(None).await
    }

    pub async fn lock(&self) -> Res<String> {
        if self.dry {
            return Ok("[dry run] lock".into());
        }
        let sys = connect(true).await.map_err(|e| format!("No system bus: {e}"))?;
        sys.call_method(
            Some("org.freedesktop.login1"),
            "/org/freedesktop/login1/session/auto",
            Some("org.freedesktop.login1.Session"),
            "Lock",
            &(),
        )
        .await
        .map_err(|e| format!("Could not lock: {e}"))?;
        Ok("Locked".into())
    }

    pub fn open(&self, app: &App) -> Res<String> {
        let mut argv = app.argv.clone();
        if app.terminal {
            argv.splice(0..0, ["konsole".to_string(), "-e".to_string()]);
        }
        if self.dry {
            return Ok(format!("[dry run] open {}: {}", app.name, argv.join(" ")));
        }
        let mut c = std::process::Command::new(&argv[0]);
        c.args(&argv[1..]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        if let Some(d) = app.dir.as_ref().map(Into::into).or_else(|| std::env::var_os("HOME")) {
            c.current_dir(d);
        }
        user_env(&mut c);
        // SAFETY: setsid is async-signal-safe. It keeps the app alive when the agent or terminal goes.
        unsafe {
            c.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        Command::from(c).spawn().map_err(|e| format!("Could not start {}: {e}", app.name))?;
        Ok(format!("Opened {}", app.name))
    }

    /// Dry runs number their notifications like real ones.
    pub fn next_number(&self) -> u32 {
        self.shown.set(self.shown.get() + 1);
        self.shown.get()
    }

    pub async fn notify(&self, title: &str, body: &str, buttons: &[&str], sticky: bool) -> Res<u32> {
        if self.dry {
            // Numbered like real ones, so tests can press their buttons with a D-Bus signal.
            self.next_number();
            println!("[dry run] notification {}: {title}: {body}", self.shown.get());
            return Ok(self.shown.get());
        }
        // KDE renders a little HTML in the body, so reminder text must not be read as markup.
        let body = body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let hints = HashMap::from([("urgency", Value::U8(if sticky { 2 } else { 1 }))]);
        let timeout = if sticky { 0i32 } else { -1 };
        let msg = self
            .bus()
            .await?
            .call_method(
                Some("org.freedesktop.Notifications"),
                "/org/freedesktop/Notifications",
                Some("org.freedesktop.Notifications"),
                "Notify",
                &("LinkAgent", 0u32, "appointment-reminder", title, body.as_str(), buttons, hints, timeout),
            )
            .await;
        match msg {
            Ok(m) => m.body().deserialize().map_err(|e| e.to_string()),
            Err(e) => {
                self.drop_bus();
                Err(format!("Could not show a notification: {e}"))
            }
        }
    }

    /// Where the sound of a phone call is. PipeWire lists phones for which this laptop is the hands-free set.
    pub async fn call_sound(&self) -> &'static str {
        const HERE: &str = "You can talk through this laptop.";
        const THERE: &str = "The sound stays on the phone.";
        if self.dry {
            return THERE;
        }
        let Ok(bus) = self.bus().await else { return THERE };
        let name = Some("org.pipewire.Telephony");
        let r = bus.call_method(
            name,
            "/org/pipewire/Telephony",
            Some("org.freedesktop.DBus.ObjectManager"),
            "GetManagedObjects",
            &(),
        );
        let Ok(Ok(m)) = tokio::time::timeout(Duration::from_secs(1), r).await else { return THERE };
        type Objects<'a> = HashMap<zbus::zvariant::ObjectPath<'a>, HashMap<String, HashMap<String, Value<'a>>>>;
        let body = m.body();
        let phones = body
            .deserialize::<Objects>()
            .is_ok_and(|o| o.values().any(|i| i.contains_key("org.pipewire.Telephony.AudioGateway1")));
        if phones {
            HERE
        } else {
            THERE
        }
    }

    pub async fn close(&self, id: u32) {
        if self.dry {
            println!("[dry run] close notification {id}");
            return;
        }
        let Ok(bus) = self.bus().await else { return };
        let path = "/org/freedesktop/Notifications";
        let _ = bus
            .call_method(
                Some("org.freedesktop.Notifications"),
                path,
                Some("org.freedesktop.Notifications"),
                "CloseNotification",
                &(id,),
            )
            .await;
    }
}
