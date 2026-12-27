//! Brightness, power, clipboard, screenshots and what is running. All through the desktop's own
//! D-Bus interfaces, except screenshots, which KDE only lets its own tool take.
use crate::exec::{turn, user_env, Exec, Res};
use linkagent_core::asks::Glass;
use linkagent_core::chat::Screen;
use linkagent_core::intent::Power;
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use zbus::zvariant::DynamicType;
use zbus::{Connection, Message};

const LOGIN: &str = "org.freedesktop.login1";
/// What fits in one sealed message, with room to spare.
pub const MAX_CLIP: usize = 30_000;

async fn brightness<B: serde::Serialize + DynamicType>(bus: &Connection, method: &str, body: &B) -> Res<Message> {
    let path = "/org/kde/Solid/PowerManagement/Actions/BrightnessControl";
    let interface = "org.kde.Solid.PowerManagement.Actions.BrightnessControl";
    bus.call_method(Some("org.kde.Solid.PowerManagement"), path, Some(interface), method, body)
        .await
        .map_err(|e| format!("Could not reach the brightness control: {e}"))
}

async fn klipper<B: serde::Serialize + DynamicType>(bus: &Connection, method: &str, body: &B) -> Res<Message> {
    bus.call_method(Some("org.kde.klipper"), "/klipper", Some("org.kde.klipper.klipper"), method, body)
        .await
        .map_err(|e| format!("Could not reach the clipboard: {e}"))
}

/// The laptop's own battery: percent, and whether it is plugged in.
const PROFILES: &str = "net.hadess.PowerProfiles";
const PROFILES_AT: &str = "/net/hadess/PowerProfiles";
const SAVER: &str = "power-saver";

/// "performance", "balanced" or "power-saver".
async fn profile() -> Option<String> {
    let sys = crate::exec::connect(true).await.ok()?;
    let ask = sys.call_method(Some(PROFILES), PROFILES_AT, Some("org.freedesktop.DBus.Properties"), "Get", &(PROFILES, "ActiveProfile"));
    let m = tokio::time::timeout(Duration::from_millis(700), ask).await.ok()?.ok()?;
    m.body().deserialize::<zbus::zvariant::OwnedValue>().ok()?.try_into().ok()
}

pub async fn saves() -> bool {
    profile().await.is_some_and(|p| p == SAVER)
}

/// Minutes until the battery is empty, or full while it charges.
pub fn lasts(sys: &Path) -> Option<u32> {
    let read = |d: &Path, f: &str| std::fs::read_to_string(d.join(f)).ok().map(|s| s.trim().to_string());
    let num = |d: &Path, a: &str, b: &str| read(d, a).or_else(|| read(d, b)).and_then(|s| s.parse::<i64>().ok());
    let d = std::fs::read_dir(sys).ok()?.flatten().map(|e| e.path()).find(|d| read(d, "type").as_deref() == Some("Battery") && read(d, "scope").as_deref() != Some("Device"))?;
    let (has, flow) = (num(&d, "energy_now", "charge_now")?, num(&d, "power_now", "current_now")?.abs());
    let todo = match read(&d, "status")?.as_str() {
        "Discharging" => has,
        "Charging" => num(&d, "energy_full", "charge_full")? - has,
        _ => return None,
    };
    // Next to nothing flows for a moment after the plug moves.
    let min = (todo.max(0) * 60).checked_div(flow)?;
    (1..=1440).contains(&min).then_some(min as u32)
}

pub fn charge(sys: &Path) -> Option<(u8, bool)> {
    let read = |d: &Path, f: &str| std::fs::read_to_string(d.join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
    let mut all: Vec<_> = std::fs::read_dir(sys).ok()?.flatten().map(|e| e.path()).collect();
    all.sort();
    let d = all.iter().find(|d| read(d, "type") == "Battery" && read(d, "scope") != "Device")?;
    Some((read(d, "capacity").parse().ok()?, read(d, "status") != "Discharging"))
}

pub fn battery(sys: &Path) -> Res<String> {
    let read = |d: &Path, f: &str| std::fs::read_to_string(d.join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
    let all = std::fs::read_dir(sys).map_err(|e| e.to_string())?.flatten().map(|e| e.path());
    // Mice and headsets report batteries too; the laptop's own has no "Device" scope.
    let own = all.filter(|d| read(d, "type") == "Battery" && read(d, "scope") != "Device");
    let mut lines: Vec<String> = own
        .map(|d| {
            let state = match read(&d, "status").as_str() {
                "Full" | "Not charging" => "plugged in".to_string(),
                s => s.to_lowercase(),
            };
            format!("Battery {}%, {state}", read(&d, "capacity"))
        })
        .collect();
    lines.sort();
    if lines.is_empty() {
        return Err("This computer has no battery.".into());
    }
    Ok(lines.join("\n"))
}

/// The user's programs that use the most memory.
pub fn running() -> Res<String> {
    // SAFETY: neither call can fail.
    let (me, page) = unsafe { (libc::getuid(), libc::sysconf(libc::_SC_PAGESIZE) as u64) };
    let mut sum: HashMap<String, u64> = HashMap::new();
    for p in std::fs::read_dir("/proc").map_err(|e| e.to_string())?.flatten() {
        use std::os::unix::fs::MetadataExt;
        let pid = p.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit());
        if !pid || p.metadata().map_or(true, |m| m.uid() != me) {
            continue;
        }
        let read = |f: &str| std::fs::read_to_string(p.path().join(f)).unwrap_or_default();
        // Shared pages counted once per process would make browsers look several times bigger than they are.
        let mem: Vec<u64> = read("statm").split_whitespace().filter_map(|n| n.parse().ok()).collect();
        let [_, all, shared, ..] = mem[..] else { continue };
        *sum.entry(read("comm").trim().to_string()).or_default() += all.saturating_sub(shared) * page;
    }
    let mut l: Vec<_> = sum.into_iter().collect();
    l.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let line = |(name, bytes): &(String, u64)| format!("{name}: {} MB", bytes / 1_000_000);
    Ok(format!("Using the most memory:\n{}", l.iter().take(8).map(line).collect::<Vec<_>>().join("\n")))
}

/// Finds the default output in pactl's list and says what it is called if it is a pair of headphones.
fn ears(list: &str, default: &str) -> Option<String> {
    let all: serde_json::Value = serde_json::from_str(list).ok()?;
    let s = all.as_array()?.iter().find(|s| s["name"] == default)?;
    let p = |k: &str| s["properties"][k].as_str().unwrap_or("").to_lowercase();
    let port = s["active_port"].as_str().unwrap_or("").to_lowercase();
    let form = p("device.form_factor");
    let on = port.contains("headphone") || port.contains("headset") || ["headphone", "headset", "hands-free", "earbud"].contains(&form.as_str());
    // Bluetooth devices that do not say what they are could be a loudspeaker, but those do say so.
    let on = on || (p("device.bus") == "bluetooth" && form.is_empty());
    let name = s["description"].as_str().unwrap_or("Headphones");
    on.then(|| if p("device.bus") == "bluetooth" { name.chars().take(60).collect() } else { "Headphones".into() })
}

/// How the pictures for somebody who is looking right now are called.
const LIVE: &str = "live-";

/// When such a picture was made, in milliseconds, if this is the name of one.
pub fn live(name: &str) -> Option<i64> {
    let n = name.strip_prefix(LIVE)?.strip_suffix(".jpg")?;
    n.bytes().all(|b| b.is_ascii_digit()).then(|| n.parse().ok())?
}

/// Reads kscreen-doctor's list. Only their order and size count, so this works for every scale.
/// Every monitor in use, with its place and size on the desktop.
fn placed(list: &str) -> Vec<(String, [f32; 4])> {
    let all: serde_json::Value = serde_json::from_str(list).unwrap_or_default();
    let mut l: Vec<(String, [f32; 4])> = Vec::new();
    for o in all["outputs"].as_array().into_iter().flatten().filter(|o| o["enabled"] == true) {
        let n = |v: &serde_json::Value| v.as_f64().unwrap_or(0.0) as f32;
        let scale = n(&o["scale"]).max(0.1);
        let (mut w, mut h) = (n(&o["size"]["width"]) / scale, n(&o["size"]["height"]) / scale);
        // Turned on its side.
        if matches!(o["rotation"].as_i64(), Some(2 | 8)) {
            (w, h) = (h, w);
        }
        l.push((o["name"].as_str().unwrap_or_default().into(), [n(&o["pos"]["x"]), n(&o["pos"]["y"]), w, h]));
    }
    l
}

/// The corner of all of them together, and how large that is.
fn around(l: &[(String, [f32; 4])]) -> (f32, f32, f32, f32) {
    let most = |f: fn(&[f32; 4]) -> f32| l.iter().map(|m| f(&m.1)).fold(f32::MIN, f32::max);
    let (left, top) = (-most(|m| -m[0]), -most(|m| -m[1]));
    (left, top, most(|m| m[0] + m[2]) - left, most(|m| m[1] + m[3]) - top)
}

fn monitors(list: &str, used: &str) -> Vec<Screen> {
    let mut l = placed(list);
    if l.len() < 2 {
        return Vec::new();
    }
    let (left, top, wide, high) = around(&l);
    if wide <= 0.0 || high <= 0.0 {
        return Vec::new();
    }
    let built_in = |n: &str| ["eDP", "LVDS", "DSI"].iter().any(|k| n.starts_with(k));
    l.sort_by(|a, b| a.1[0].total_cmp(&b.1[0]));
    let others = l.iter().filter(|m| !built_in(&m.0)).count();
    let mut n = 0;
    let mut out: Vec<(bool, Screen)> = Vec::new();
    for (id, [x, y, w, h]) in l {
        let name = if built_in(&id) {
            "Laptop".to_string()
        } else {
            n += 1;
            if others > 1 { format!("Monitor {n}") } else { "Monitor".into() }
        };
        out.push((id == used, Screen { name, x: (x - left) / wide, y: (y - top) / high, w: w / wide, h: h / high }));
    }
    out.sort_by_key(|s| !s.0);
    out.into_iter().map(|s| s.1).collect()
}

fn height(list: &str, used: &str) -> Option<(f32, f32)> {
    let all: serde_json::Value = serde_json::from_str(list).ok()?;
    let on = || all["outputs"].as_array().into_iter().flatten().filter(|o| o["enabled"] == true);
    let o = on().find(|o| o["name"] == used).or_else(|| on().next())?;
    let side = if matches!(o["rotation"].as_i64(), Some(2 | 8)) { "width" } else { "height" };
    let (px, scale) = (o["size"][side].as_f64()? as f32, o["scale"].as_f64()? as f32);
    (px > 0.0 && scale > 0.0).then_some((px, scale))
}

pub async fn switch(on: bool) -> Res<()> {
    let mut c = std::process::Command::new("kscreen-doctor");
    c.args(["--dpms", if on { "on" } else { "off" }]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    user_env(&mut c);
    match tokio::time::timeout(Duration::from_secs(5), Command::from(c).kill_on_drop(true).status()).await {
        Ok(Ok(s)) if s.success() => Ok(()),
        _ => Err("The screens could not be switched.".into()),
    }
}

pub async fn key_light(to: Option<u32>) -> Option<u32> {
    const LED: &str = "dell::kbd_backlight";
    let now = std::fs::read_to_string(format!("/sys/class/leds/{LED}/brightness")).ok()?.trim().parse().ok()?;
    if let Some(n) = to.filter(|n| *n != now) {
        let sys = crate::exec::connect(true).await.ok()?;
        let login = Some("org.freedesktop.login1.Session");
        sys.call_method(Some("org.freedesktop.login1"), "/org/freedesktop/login1/session/auto", login, "SetBrightness", &("leds", LED, n)).await.ok()?;
    }
    Some(now)
}

impl Exec {
    /// `change` is a percentage, relative or not.
    pub async fn brightness(&self, change: Option<(i32, bool)>) -> Res<String> {
        if let (true, Some((n, relative))) = (self.dry, change) {
            return Ok(format!("[dry run] brightness {}{n}%", if relative { "by " } else { "" }));
        }
        let newest = self.wish(change.is_some_and(|c| !c.1));
        let _turn = turn(&self.screen, "The screen's brightness control").await?;
        if !newest(self) {
            // A slider that moved on already.
            return Ok(format!("Brightness {}%", change.map_or(0, |c| c.0)));
        }
        let all = self.set_brightness(change);
        // KDE's service was seen to hang for twenty seconds.
        tokio::time::timeout(Duration::from_secs(4), all)
            .await
            .unwrap_or_else(|_| Err("The screen's brightness control is not answering right now. Try again in a moment.".into()))
            .map(|n| format!("Brightness {n}%"))
    }

    /// Counts a wish for a certain brightness. What it returns says whether no newer one has come since.
    fn wish(&self, counts: bool) -> impl Fn(&Exec) -> bool {
        let n = self.wishes.get().wrapping_add(u32::from(counts));
        self.wishes.set(n);
        move |e| !counts || e.wishes.get() == n
    }

    /// The brightness of one monitor, or of all.
    pub async fn glow(&self, which: Glass, n: i32, relative: bool) -> Res<String> {
        if self.dry {
            return Ok(format!("[dry run] brightness of {which:?} {}{n}%", if relative { "by " } else { "" }));
        }
        let newest = self.wish(!relative);
        let _turn = turn(&self.screen, "The brightness control").await?;
        if !newest(self) {
            return Ok(format!("Brightness {n}%"));
        }
        let all = async {
            const TO: &str = "org.kde.ScreenBrightness";
            const ONE: &str = "org.kde.ScreenBrightness.Display";
            let bus = self.bus().await?;
            let gone = |e: String| format!("Could not reach the brightness control: {e}");
            let get = async |path: &str, of: &str, name: &str| -> Res<zbus::zvariant::OwnedValue> {
                let m = bus.call_method(Some(TO), path, Some("org.freedesktop.DBus.Properties"), "Get", &(of, name)).await.map_err(|e| gone(e.to_string()))?;
                m.body().deserialize::<zbus::zvariant::OwnedValue>().map_err(|e| gone(e.to_string()))
            };
            let names: Vec<String> = get("/org/kde/ScreenBrightness", TO, "DisplaysDBusNames").await?.try_into().map_err(|e: zbus::zvariant::Error| gone(e.to_string()))?;
            let mut said = Vec::new();
            for d in names {
                let path = format!("/org/kde/ScreenBrightness/{d}");
                let inner: bool = get(&path, ONE, "IsInternal").await?.try_into().unwrap_or(false);
                if which != Glass::Both && inner != (which == Glass::Inner) {
                    continue;
                }
                let max: i32 = get(&path, ONE, "MaxBrightness").await?.try_into().unwrap_or(0);
                if max <= 0 {
                    continue;
                }
                let now: i32 = get(&path, ONE, "Brightness").await?.try_into().unwrap_or(max);
                let part = (i64::from(max) * i64::from(n) / 100) as i32;
                let to = (if relative { now + part } else { part }).clamp((max / 50).max(1), max);
                bus.call_method(Some(TO), path.as_str(), Some(ONE), "SetBrightness", &(to, 0u32)).await.map_err(|e| gone(e.to_string()))?;
                said.push(format!("{} {}%", if inner { "Laptop screen" } else { "Monitor" }, (i64::from(to) * 100 + i64::from(max) / 2) / i64::from(max)));
            }
            match said.is_empty() {
                true if which == Glass::Outer => Err("No monitor is connected whose brightness I can change.".into()),
                true => Err("This screen's brightness cannot be changed.".into()),
                false => Ok(said.join(", ")),
            }
        };
        tokio::time::timeout(Duration::from_secs(4), all).await.unwrap_or_else(|_| Err("The brightness control is not answering right now. Try again in a moment.".into()))
    }

    /// Songs in Spotify: a search, or the ones the user liked.
    pub async fn spotify(&self, what: &str) -> Res<String> {
        let url = if what.is_empty() { "spotify:collection:tracks".to_string() } else { format!("spotify:search:{}", linkagent_core::daily::escape(what)) };
        if self.dry {
            return Ok(format!("[dry run] open {url}"));
        }
        self.visit("Spotify", &url)?;
        Ok(if what.is_empty() { "Your liked songs are open in Spotify.".into() } else { format!("Spotify shows what it has for \u{201c}{what}\u{201d}.") })
    }

    /// Changes it if asked to, and says how bright it is in percent.
    pub async fn set_brightness(&self, change: Option<(i32, bool)>) -> Res<u8> {
        let bus = self.bus().await?;
        let number = |m: Message| m.body().deserialize::<i32>().map_err(|e| e.to_string());
        let max = number(brightness(&bus, "brightnessMax", &()).await?)?;
        if max <= 0 {
            return Err("This screen's brightness cannot be changed.".into());
        }
        let mut now = number(brightness(&bus, "brightness", &()).await?)?;
        if let Some((n, relative)) = change {
            let part = (max as i64 * n as i64 / 100) as i32;
            // Never fully dark: from the sofa that looks like a broken laptop.
            now = (if relative { now + part } else { part }).clamp((max / 50).max(1), max);
            brightness(&bus, "setBrightness", &(now,)).await?;
        }
        Ok(((now as i64 * 100 + max as i64 / 2) / max as i64).clamp(0, 100) as u8)
    }

    /// For the headline and the sliders. What does not answer quickly is left out.
    pub async fn glance(&self, name: &str) -> linkagent_core::chat::Laptop {
        let mut l = linkagent_core::chat::Laptop { name: name.into(), ..Default::default() };
        if let Some((n, plugged)) = charge(Path::new("/sys/class/power_supply")) {
            (l.battery, l.charging) = (Some(n), plugged);
        }
        if self.dry {
            return l;
        }
        let quick = Duration::from_millis(700);
        let (sound, bright, programs, ears) = tokio::join!(
            tokio::time::timeout(quick, self.loudness()),
            tokio::time::timeout(quick, self.set_brightness(None)),
            tokio::time::timeout(quick, self.programs()),
            tokio::time::timeout(quick, self.headphones()),
        );
        l.headphones = ears.ok().flatten().unwrap_or_default();
        if let Ok(Ok((v, muted))) = sound {
            (l.volume, l.muted) = (Some(v), muted);
        }
        l.brightness = bright.ok().and_then(Result::ok);
        if let Ok(Ok(all)) = programs {
            l.players = all.into_iter().map(|p| p.show).collect();
        }
        if let Some(p) = l.players.iter().find(|p| !p.title.is_empty()) {
            (l.song, l.playing) = (p.title.clone(), p.playing);
        }
        l
    }

    /// What the headphones are called that sound goes to right now, if it goes to some.
    async fn headphones(&self) -> Option<String> {
        let mut c = std::process::Command::new("pactl");
        c.args(["--format=json", "list", "sinks"]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        crate::exec::user_env(&mut c);
        let list = tokio::process::Command::from(c).kill_on_drop(true).output();
        let mut c = std::process::Command::new("pactl");
        c.arg("get-default-sink").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        crate::exec::user_env(&mut c);
        let name = tokio::process::Command::from(c).kill_on_drop(true).output();
        let (list, name) = tokio::join!(list, name);
        ears(&String::from_utf8_lossy(&list.ok()?.stdout), String::from_utf8_lossy(&name.ok()?.stdout).trim())
    }

    /// Saves power, which also cools the laptop, or goes back to what was set before.
    pub async fn saver(&self, on: bool, root: &Path) -> Res<String> {
        let said = if on { "The laptop saves power now. It is slower, but cooler. Say \"full power\" to end it." } else { "The laptop has its full power again." };
        if self.dry {
            return Ok(format!("[dry run] {said}"));
        }
        let kept = root.join("data/profile");
        let now = profile().await.ok_or("This laptop has no power saving that I can switch.")?;
        let to = if on {
            if now == SAVER {
                return Ok("The laptop saves power already.".into());
            }
            let _ = std::fs::write(&kept, &now);
            SAVER.to_string()
        } else {
            let old = std::fs::read_to_string(&kept).unwrap_or_default();
            if ["performance", "balanced"].contains(&old.trim()) { old.trim().into() } else { "balanced".into() }
        };
        let sys = crate::exec::connect(true).await.map_err(|e| format!("No system bus: {e}"))?;
        let v = zbus::zvariant::Value::from(to.as_str());
        let r = sys.call_method(Some(PROFILES), PROFILES_AT, Some("org.freedesktop.DBus.Properties"), "Set", &(PROFILES, "ActiveProfile", v)).await;
        r.map(|_| said.into()).map_err(|e| format!("The laptop did not switch: {e}"))
    }

    /// `later` leaves time for the answer to reach the phone first.
    /// The titles of one program's windows, as KWin gives them to the search bar. Nothing if it does not answer.
    pub async fn titles(&self, program: &str) -> Option<Vec<String>> {
        if self.dry {
            return Some(Vec::new());
        }
        type Hit = (String, String, String, i32, f64, std::collections::HashMap<String, zbus::zvariant::OwnedValue>);
        let bus = self.bus().await.ok()?;
        let body = (program,);
        let ask = bus.call_method(Some("org.kde.KWin"), "/WindowsRunner", Some("org.kde.krunner1"), "Match", &body);
        let m = tokio::time::timeout(std::time::Duration::from_secs(1), ask).await.ok()?.ok()?;
        let l: Vec<Hit> = m.body().deserialize().ok()?;
        Some(l.into_iter().filter(|h| h.2 == program).map(|h| h.1).collect())
    }

    pub async fn power(&self, what: Power, later: bool) -> Res<String> {
        let (method, doing) = match what {
            Power::Sleep => ("Suspend", "Going to sleep"),
            Power::Shutdown => ("PowerOff", "Shutting down"),
            Power::Restart => ("Reboot", "Restarting"),
        };
        if self.dry {
            return Ok(format!("[dry run] {method}"));
        }
        if self.titles("partitionmanager").await.is_some_and(|l| crate::disks::working(&l)) {
            return Err("Partition Manager is changing a drive right now. Stopping in the middle can destroy what is on it, so I leave the laptop on.".into());
        }
        let sys = crate::exec::connect(true).await.map_err(|e| format!("No system bus: {e}"))?;
        let (path, manager) = ("/org/freedesktop/login1", "org.freedesktop.login1.Manager");
        let can = sys.call_method(Some(LOGIN), path, Some(manager), format!("Can{method}").as_str(), &()).await;
        let can: String = can.map_err(|e| e.to_string())?.body().deserialize().map_err(|e| e.to_string())?;
        if can != "yes" {
            return Err(format!("The system does not allow this right now ({can})."));
        }
        let go = async move { sys.call_method(Some(LOGIN), path, Some(manager), method, &(false,)).await };
        if later {
            tokio::task::spawn_local(async move {
                tokio::time::sleep(Duration::from_secs(4)).await;
                if let Err(e) = go.await {
                    eprintln!("{method}: {e}");
                }
            });
        } else {
            go.await.map_err(|e| format!("That did not work: {e}"))?;
        }
        Ok(doing.into())
    }

    pub async fn clipboard(&self) -> Res<String> {
        if self.dry {
            return Ok("[dry run] clipboard text".into());
        }
        let m = klipper(&self.bus().await?, "getClipboardContents", &()).await?;
        let text: String = m.body().deserialize().map_err(|e| e.to_string())?;
        match text.len() {
            0 => Err("The laptop's clipboard has no text.".into()),
            n if n > MAX_CLIP => Err("The laptop's clipboard holds too much text to send.".into()),
            _ => Ok(text),
        }
    }

    /// Asks the desktop to show no notifications for now. Gives back a number with which that ends.
    pub async fn quiet(&self) -> Res<u32> {
        if self.dry {
            println!("[dry run] quiet");
            return Ok(1);
        }
        let args = ("app.linkagent", "Do not disturb", HashMap::<String, zbus::zvariant::Value>::new());
        let to = Some("org.freedesktop.Notifications");
        let m = self.bus().await?.call_method(to, "/org/freedesktop/Notifications", to, "Inhibit", &args).await.map_err(|e| e.to_string())?;
        m.body().deserialize().map_err(|e| e.to_string())
    }

    pub async fn loud(&self, n: u32) -> Res<()> {
        if self.dry {
            println!("[dry run] loud");
            return Ok(());
        }
        let to = Some("org.freedesktop.Notifications");
        self.bus().await?.call_method(to, "/org/freedesktop/Notifications", to, "UnInhibit", &(n,)).await.map(|_| ()).map_err(|e| e.to_string())
    }

    /// Rings for a while, or until what this returns is asked to end. To be found it is loud, as an alarm at least audible.
    pub async fn ring(&self, loud: bool) -> Res<Option<tokio::process::Child>> {
        if self.dry {
            println!("[dry run] ring");
            return Ok(None);
        }
        let sound = ["ocean", "freedesktop"].map(|t| format!("/usr/share/sounds/{t}/stereo/alarm-clock-elapsed.oga")).into_iter().find(|p| Path::new(p).exists());
        let sound = sound.ok_or("This laptop has no alarm sound.")?;
        // Out loud, whatever the volume was, and as it was before afterwards.
        let script = "v=$(pactl get-sink-volume @DEFAULT_SINK@ | grep -o '[0-9]*%' | head -1); m=$(pactl get-sink-mute @DEFAULT_SINK@ | grep -c yes); \
            back() { pactl set-sink-volume @DEFAULT_SINK@ $v; [ $m = 1 ] && pactl set-sink-mute @DEFAULT_SINK@ 1; exit; }; trap back TERM INT; \
            pactl set-sink-mute @DEFAULT_SINK@ 0; [ ${v%\\%} -lt $1 ] && pactl set-sink-volume @DEFAULT_SINK@ $1%; \
            for i in $(seq $2); do pw-play \"$0\" & wait $!; done; back";
        let mut c = std::process::Command::new("bash");
        let (level, times) = if loud { ("85", "15") } else { ("60", "40") };
        c.args(["-c", script, &sound, level, times]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).env("LC_ALL", "C");
        user_env(&mut c);
        Command::from(c).spawn().map(Some).map_err(|e| e.to_string())
    }

    pub async fn set_clipboard(&self, text: &str) -> Res<String> {
        if self.dry {
            return Ok(format!("[dry run] clipboard set, {} characters", text.chars().count()));
        }
        klipper(&self.bus().await?, "setClipboardContents", &(text,)).await?;
        Ok("Copied to the laptop's clipboard".into())
    }

    /// All screens off or on. The laptop itself goes on as before.
    pub async fn screens_lit(&self, on: bool) -> Res<()> {
        if self.dry {
            println!("[dry run] screens {}", if on { "on" } else { "off" });
            return Ok(());
        }
        self.peek.forget();
        switch(on).await
    }

    /// Keeps the desktop from locking on its own. Ends with the number it gives back.
    pub async fn stay_open(&self) -> Res<u32> {
        if self.dry {
            return Ok(1);
        }
        let to = Some("org.freedesktop.ScreenSaver");
        let m = self.bus().await?.call_method(to, "/ScreenSaver", to, "Inhibit", &("app.linkagent", "Lights out: on and unlocked, but dark")).await.map_err(|e| e.to_string())?;
        m.body().deserialize().map_err(|e| e.to_string())
    }

    pub async fn may_lock(&self, n: u32) {
        if self.dry {
            return;
        }
        let to = Some("org.freedesktop.ScreenSaver");
        if let Ok(b) = self.bus().await {
            let _ = b.call_method(to, "/ScreenSaver", to, "UnInhibit", &(n,)).await;
        }
    }

    /// The light under the laptop's own keys: sets it, and tells how it was.
    pub async fn key_light(&self, to: Option<u32>) -> Option<u32> {
        if self.dry {
            return None;
        }
        key_light(to).await
    }

    /// What kscreen-doctor says about the monitors, and the name of the one in use.
    async fn outputs(&self) -> (String, String) {
        let mut c = std::process::Command::new("kscreen-doctor");
        c.arg("-j").stdin(Stdio::null()).stderr(Stdio::null());
        user_env(&mut c);
        let list = tokio::time::timeout(Duration::from_secs(2), Command::from(c).kill_on_drop(true).output());
        let used = async {
            let m = self.bus().await.ok()?.call_method(Some("org.kde.KWin"), "/KWin", Some("org.kde.KWin"), "activeOutputName", &()).await.ok()?;
            m.body().deserialize::<String>().ok()
        };
        let (list, used) = tokio::join!(list, used);
        let list = list.ok().and_then(Result::ok).map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        (list, used.unwrap_or_default())
    }

    /// Where each monitor is in a picture of all of them, the one in use first. Nothing if there is only one.
    async fn screens(&self) -> Vec<Screen> {
        let (list, used) = self.outputs().await;
        monitors(&list, &used)
    }

    /// What each monitor is called, and where its corner is on the desktop.
    pub async fn places(&self) -> Vec<(String, i32, i32)> {
        if self.dry {
            return Vec::new();
        }
        let (list, used) = self.outputs().await;
        let l = placed(&list);
        if let [one] = l.as_slice() {
            return vec![("Laptop".into(), one.1[0].round() as i32, one.1[1].round() as i32)];
        }
        let (left, top, wide, high) = around(&l);
        monitors(&list, &used).into_iter().map(|s| (s.name, (s.x * wide + left).round() as i32, (s.y * high + top).round() as i32)).collect()
    }

    /// How many pixels high the monitor in use is, and how much larger everything is drawn there.
    pub async fn height(&self) -> Option<(f32, f32)> {
        let (list, used) = self.outputs().await;
        height(&list, &used)
    }

    /// Brings the window with this title to the front, the way KDE's search does it.
    pub async fn front(&self, title: &str) -> bool {
        type Found = Vec<(String, String, String, i32, f64, HashMap<String, zbus::zvariant::OwnedValue>)>;
        let go = async {
            let (bus, at, who) = (self.bus().await.ok()?, "/WindowsRunner", Some("org.kde.krunner1"));
            let m = bus.call_method(Some("org.kde.KWin"), at, who, "Match", &title).await.ok()?;
            let id = m.body().deserialize::<Found>().ok()?.into_iter().find(|w| w.1 == title)?.0;
            bus.call_method(Some("org.kde.KWin"), at, who, "Run", &(id, "")).await.ok()
        };
        tokio::time::timeout(Duration::from_secs(2), go).await.is_ok_and(|r| r.is_some())
    }

    /// A picture of the screen for somebody who is looking right now. Those before the last one are of no use any more.
    pub async fn look(&self, root: &Path) -> Res<(String, u64, Vec<Screen>)> {
        let ms = jiff::Timestamp::now().as_millisecond();
        // The next one comes soon, and the screens must not go off and on in between.
        let _open = self.opened(Duration::from_secs(4)).await;
        let made = self.picture(root, &format!("{LIVE}{ms}")).await?;
        for f in std::fs::read_dir(root.join("data/screenshots")).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            let at = live(&name);
            if at.is_some_and(|at| at < ms - 20_000) {
                let _ = std::fs::remove_file(f.path());
            }
        }
        Ok(made)
    }

    /// A picture of the screen for the conversation: its name in data/screenshots, and its size. A JPEG, which is
    /// small enough for a phone far away.
    pub async fn picture(&self, root: &Path, name: &str) -> Res<(String, u64, Vec<Screen>)> {
        let name = format!("{name}.jpg");
        let file = root.join("data/screenshots").join(&name);
        if self.dry {
            std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
            std::fs::write(&file, "picture").map_err(|e| e.to_string())?;
        }
        let screens = match self.dry {
            true => Vec::new(),
            false => {
                let _open = self.opened(Duration::ZERO).await;
                let (shot, screens) = tokio::join!(self.shoot(root, &file), self.screens());
                shot?;
                screens
            }
        };
        Ok((name, std::fs::metadata(&file).map_err(|e| e.to_string())?.len(), screens))
    }

    pub async fn screenshot(&self, root: &Path, name: &str) -> Res<String> {
        let file = root.join("data/screenshots").join(format!("{name}.png"));
        if self.dry {
            return Ok(format!("[dry run] screenshot {}", file.display()));
        }
        let _open = self.opened(Duration::ZERO).await;
        self.shoot(root, &file).await?;
        Ok(format!("Saved {}", file.display()))
    }

    /// Lights screens that are off, for as long as the result is kept and `hold` after that.
    async fn opened(&self, hold: Duration) -> Option<crate::peek::Held> {
        if self.dry {
            return None;
        }
        Some(self.peek.open(hold).await)
    }

    async fn shoot(&self, root: &Path, file: &Path) -> Res<()> {
        std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
        let mut c = std::process::Command::new("spectacle");
        c.args(["--background", "--nonotify", "--fullscreen", "--output"]).arg(file);
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        user_env(&mut c);
        // It would save its window settings in the user's home folder otherwise.
        for k in ["XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME"] {
            c.env(k, root.join("run/spectacle"));
        }
        let mut c = Command::from(c);
        c.kill_on_drop(true);
        let r = tokio::time::timeout(Duration::from_secs(15), c.status()).await;
        if file.is_file() {
            return Ok(());
        }
        Err(match r {
            Ok(Err(e)) => format!("Could not run spectacle: {e}"),
            Err(_) => "The screenshot took too long.".into(),
            _ => "Spectacle did not make a screenshot.".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_headphones() {
        let l = r#"[{"name":"spk","description":"Built-in","active_port":"analog-output-speaker","properties":{"device.bus":"pci"}},
            {"name":"jack","description":"Built-in","active_port":"analog-output-headphones","properties":{"device.bus":"pci"}},
            {"name":"buds","description":"My earbuds","active_port":"headset-output","properties":{"device.bus":"bluetooth","device.form_factor":"headset"}},
            {"name":"box","description":"Party box","active_port":"speaker-output","properties":{"device.bus":"bluetooth","device.form_factor":"speaker"}}]"#;
        assert_eq!((ears(l, "spk"), ears(l, "box"), ears(l, "none")), (None, None, None));
        assert_eq!(ears(l, "jack").as_deref(), Some("Headphones"));
        assert_eq!(ears(l, "buds").as_deref(), Some("My earbuds"));
        assert_eq!(ears("", "x"), None);
    }

    #[test]
    fn where_the_monitors_are() {
        let l = r#"{"outputs":[{"name":"DP-3","enabled":true,"pos":{"x":1920,"y":0},"size":{"width":1366,"height":768},"scale":0.7,"rotation":1},
            {"name":"eDP-1","enabled":true,"pos":{"x":0,"y":0},"size":{"width":1920,"height":1080},"scale":1,"rotation":1},
            {"name":"HDMI-A-1","enabled":false,"pos":{"x":0,"y":0},"size":{"width":800,"height":600},"scale":1}]}"#;
        let m = monitors(l, "DP-3");
        assert_eq!(m.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Monitor", "Laptop"]);
        assert!((m[0].x - 0.496).abs() < 0.001 && (m[0].w - 0.504).abs() < 0.001 && m[0].h == 1.0, "{m:?}");
        assert!(m[1].x == 0.0 && (m[1].w - 0.496).abs() < 0.001 && (m[1].h - 0.984).abs() < 0.001, "{m:?}");
        assert_eq!(monitors(l, "eDP-1")[0].name, "Laptop");
        assert_eq!((height(l, "DP-3"), height("", "")), (Some((768.0, 0.7)), None));
        assert!(monitors("", "").is_empty() && monitors(r#"{"outputs":[]}"#, "").is_empty());
        assert_eq!((live("live-1798182658123.jpg"), live("live-../x.jpg"), live("2026-12-25_13-16-25.jpg")), (Some(1798182658123), None, None));
    }

    #[test]
    fn batteries() {
        let d = std::env::temp_dir().join(format!("linkagent-test-{}-battery", std::process::id()));
        let put = |name: &str, all: &[(&str, &str)]| {
            std::fs::create_dir_all(d.join(name)).unwrap();
            all.iter().for_each(|(f, v)| std::fs::write(d.join(name).join(f), format!("{v}\n")).unwrap());
        };
        put("AC", &[("type", "Mains")]);
        assert!(battery(&d).is_err());
        put("mouse", &[("type", "Battery"), ("scope", "Device"), ("capacity", "5")]);
        put("BAT0", &[("type", "Battery"), ("capacity", "83"), ("status", "Discharging")]);
        assert_eq!(battery(&d).unwrap(), "Battery 83%, discharging");
        std::fs::remove_dir_all(d).unwrap();
        assert!(running().unwrap().lines().count() > 1);
    }
}
