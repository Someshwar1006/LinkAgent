//! What the laptop shows of the phone: its notifications, its apps in the menu, and an app in a window of its own.
//! The window is scrcpy's. It needs USB debugging on the phone, by cable or over the Wi-Fi.
use crate::agent::Request;
use crate::exec::{user_env, Exec, Res};
use crate::paths::Paths;
use linkagent_core::{unbase64, PhoneApp};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use zbus::zvariant::Value;

const MAX_APPS: usize = 500;
const MAX_ICON: usize = 60_000;
/// All files that belong into the user's menu start with this, so that they can be found and removed again.
const MARK: &str = "linkagent-";

/// Not apps, but opened the same way: the phone's own screen, and the laptop's mouse and keyboard on the phone.
const WHOLE: [(&str, &str, &str, &str); 2] = [
    ("linkagent.screen", "Phone screen", "Your whole phone in a window", "smartphone"),
    ("linkagent.control", "Mouse and keyboard on the phone", "Use this laptop's mouse and keyboard on the phone", "input-mouse"),
];

const USUAL: [&str; 18] = [
    "com.whatsapp",
    "com.instagram.android",
    "com.google.android.youtube",
    "com.samsung.android.dialer",
    "com.google.android.dialer",
    "com.samsung.android.messaging",
    "com.google.android.apps.messaging",
    "com.sec.android.gallery3d",
    "com.google.android.apps.photos",
    "com.android.chrome",
    "com.google.android.gm",
    "com.spotify.music",
    "com.google.android.apps.maps",
    "org.telegram.messenger",
    "com.snapchat.android",
    "com.facebook.katana",
    "com.twitter.android",
    "com.sec.android.app.camera",
];

/// A notification of the phone that is on the laptop's screen.
pub struct Note {
    /// Its number on this desktop.
    pub number: u32,
    pub device: String,
    pub id: String,
    pub app: String,
    pub name: String,
    pub code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Known {
    package: String,
    name: String,
}

/// The phone's apps, kept in data/phone, with an entry for each in the desktop's menu.
pub struct PhoneApps {
    root: PathBuf,
    /// Where the desktop looks for menu entries, and for its menus.
    menu: Option<(PathBuf, PathBuf)>,
    coming: Vec<Known>,
}

pub fn whole_id(name: &str) -> Option<&'static str> {
    WHOLE.iter().find(|w| w.1.eq_ignore_ascii_case(name)).map(|w| w.0)
}

fn package_ok(p: &str) -> bool {
    (3..=200).contains(&p.len())
        && p.contains('.')
        && !p.starts_with('.')
        && !p.contains("..")
        && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_')
}

fn clean(s: &str, most: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(most).collect::<String>().trim().to_string()
}

/// One of the user's own folders. env.sh points these into the project and keeps what they were.
fn user_dir(var: &str, usual: &str) -> Option<PathBuf> {
    let inside = std::env::var_os("LINKAGENT_ENV").is_some();
    let v = std::env::var_os(if inside { format!("LINKAGENT_SAVED_{var}") } else { var.to_string() }).filter(|v| !v.is_empty());
    v.map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(usual)))
}

fn data_home() -> Option<PathBuf> {
    user_dir("XDG_DATA_HOME", ".local/share")
}

fn config_home() -> Option<PathBuf> {
    user_dir("XDG_CONFIG_HOME", ".config")
}

fn apps_file(root: &Path) -> PathBuf {
    root.join("data/phone/apps.json")
}

fn known(root: &Path) -> Vec<Known> {
    preferred(std::fs::read(apps_file(root)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default())
}

/// Both are called YouTube. Somebody who has ReVanced means that one.
fn preferred(mut l: Vec<Known>) -> Vec<Known> {
    for (usual, own) in [
        ("com.google.android.youtube", ["app.revanced.android.youtube", "app.rvx.android.youtube"]),
        ("com.google.android.apps.youtube.music", ["app.revanced.android.apps.youtube.music", "app.rvx.android.apps.youtube.music"]),
    ] {
        if l.iter().any(|a| own.contains(&a.package.as_str())) {
            l.retain(|a| a.package != usual);
        }
    }
    l
}

/// Removes everything LinkAgent put into the menu. Returns how many entries that were.
pub fn remove_menu() -> io::Result<usize> {
    let (Some(data), Some(config)) = (data_home(), config_home()) else { return Ok(0) };
    let mut n = 0;
    for f in std::fs::read_dir(data.join("applications")).into_iter().flatten().flatten() {
        let name = f.file_name();
        let name = name.to_string_lossy();
        // Also checked inside: a file with such a name could be somebody else's.
        if name.starts_with(MARK) && std::fs::read_to_string(f.path()).is_ok_and(|t| t.contains("\nX-LinkAgent=1\n")) {
            std::fs::remove_file(f.path())?;
            n += 1;
        }
    }
    for f in [config.join("menus/applications-merged/linkagent.menu"), data.join("desktop-directories/linkagent-phone.directory")] {
        match std::fs::remove_file(f) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(n)
}

const MENU: &str = "<!DOCTYPE Menu PUBLIC \"-//freedesktop//DTD Menu 1.0//EN\" \"http://www.freedesktop.org/standards/menu-spec/menu-1.0.dtd\">
<!-- Made by LinkAgent. \"linkagent phone-apps remove\" removes it. -->
<Menu>
  <Name>Applications</Name>
  <Menu>
    <Name>LinkAgentPhone</Name>
    <Directory>linkagent-phone.directory</Directory>
    <Include><Category>X-LinkAgentPhone</Category></Include>
  </Menu>
</Menu>
";

/// Writes only what is different, so the desktop does not read its menu again for nothing.
fn write(p: &Path, text: &str) -> io::Result<()> {
    if std::fs::read_to_string(p).is_ok_and(|old| old == text) {
        return Ok(());
    }
    std::fs::create_dir_all(p.parent().unwrap())?;
    let tmp = p.with_extension("new");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, p)
}

impl PhoneApps {
    /// Dry runs keep the menu to themselves.
    pub fn new(root: &Path, dry: bool) -> PhoneApps {
        let own = root.join("data/phone/menu");
        let menu = if dry { Some((own.join("share"), own.join("config"))) } else { data_home().zip(config_home()) };
        PhoneApps { root: root.into(), menu, coming: Vec::new() }
    }

    pub fn icon(&self, package: &str) -> Option<PathBuf> {
        let p = self.root.join("data/phone/icons").join(format!("{package}.webp"));
        (package_ok(package) && p.is_file()).then_some(p)
    }

    pub fn name(&self, package: &str) -> Option<String> {
        if let Some(w) = WHOLE.iter().find(|w| w.0 == package) {
            return Some(w.1.into());
        }
        known(&self.root).into_iter().find(|a| a.package == package).map(|a| a.name)
    }

    /// For the widget: package, name and the path of the icon. The most used ones first, and those have a "used".
    pub fn list(&self) -> String {
        let dir = self.root.join("data/phone");
        let (phone, here) = (counts(&dir.join("used.json")), counts(&dir.join("opened.json")));
        let used = |p: &str| {
            let n = phone.get(p).copied().unwrap_or(0).saturating_add(here.get(p).copied().unwrap_or(0).saturating_mul(40));
            // Nothing is known yet: then the ones that most people use.
            let usual = || USUAL.iter().rev().position(|u| *u == p).map_or(0, |i| i as u32 + 1);
            if phone.is_empty() && n == 0 { usual() } else { n }
        };
        let mut l: Vec<(u32, Known)> = known(&self.root).into_iter().map(|a| (used(&a.package), a)).collect();
        l.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase())));
        let one = |(n, a): (u32, Known)| {
            let icon = self.icon(&a.package);
            serde_json::json!({"package": a.package, "name": a.name, "icon": icon, "used": n})
        };
        serde_json::Value::Array(l.into_iter().map(one).collect()).to_string()
    }

    /// Whether any phone has told its apps.
    pub fn any(&self) -> bool {
        apps_file(&self.root).is_file()
    }

    /// Android's own count. Says whether that changed anything.
    pub fn count(&self, used: &HashMap<String, u32>) -> bool {
        let p = self.root.join("data/phone/used.json");
        if used.is_empty() || counts(&p) == *used {
            return false;
        }
        // In order, so that the same numbers are the same file.
        let l: std::collections::BTreeMap<_, _> = used.iter().collect();
        write(&p, &serde_json::to_string(&l).unwrap_or_default()).map_err(|e| eprintln!("used apps: {e}")).is_ok()
    }

    /// Takes part of the list. Returns how many apps there are once it is complete.
    pub fn take(&mut self, first: bool, last: bool, list: Vec<PhoneApp>) -> Res<Option<usize>> {
        if first {
            self.coming.clear();
        }
        let io = |e: io::Error| format!("Could not save the phone's apps: {e}");
        let icons = self.root.join("data/phone/icons");
        std::fs::create_dir_all(&icons).map_err(io)?;
        for a in list {
            let name = clean(&a.name, 60);
            if !package_ok(&a.package) || name.is_empty() || self.coming.len() >= MAX_APPS {
                continue;
            }
            let b = unbase64(&a.icon).unwrap_or_default();
            // Nothing but a picture may land there, because the desktop opens it.
            if b.len() <= MAX_ICON && b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
                std::fs::write(icons.join(format!("{}.webp", a.package)), b).map_err(io)?;
            }
            self.coming.push(Known { package: a.package, name });
        }
        if !last {
            return Ok(None);
        }
        let list = preferred(std::mem::take(&mut self.coming));
        write(&apps_file(&self.root), &serde_json::to_string(&list).unwrap()).map_err(io)?;
        self.menu(&list).map_err(io)?;
        Ok(Some(list.len()))
    }

    /// Entries written while LinkAgent lived in another folder lead there. Writes them anew. Says whether that was needed.
    pub fn moved(&self) -> io::Result<bool> {
        let Some((data, _)) = &self.menu else { return Ok(false) };
        let Ok(old) = std::fs::read_to_string(data.join("applications").join(format!("{MARK}camera.desktop"))) else { return Ok(false) };
        if old.contains(&format!("Exec={} ", quote(&self.root.join("linkagent")))) {
            return Ok(false);
        }
        // Without a list every entry would look like one of an app that is gone.
        let list = known(&self.root);
        if list.is_empty() { Ok(false) } else { self.menu(&list).map(|()| true) }
    }

    /// One entry for each app, in a group called "Phone".
    fn menu(&self, list: &[Known]) -> io::Result<()> {
        let Some((data, config)) = &self.menu else { return Ok(()) };
        let dir = data.join("applications");
        let bin = self.root.join("linkagent");
        for a in list {
            let icon = self.icon(&a.package).map_or("smartphone".into(), |p| p.display().to_string());
            let text = format!(
                "[Desktop Entry]\nType=Application\nName={}\nComment=On your phone\nExec={} app {}\nIcon={icon}\nCategories=X-LinkAgentPhone;\nKeywords=phone;\nStartupWMClass={MARK}{}\nX-LinkAgent=1\n",
                a.name, quote(&bin), a.package, a.package
            );
            write(&dir.join(format!("{MARK}{}.desktop", a.package)), &text)?;
        }
        // Apps that are gone from the phone.
        for f in std::fs::read_dir(&dir)?.flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            let Some(p) = name.strip_prefix(MARK).and_then(|n| n.strip_suffix(".desktop")) else { continue };
            if p != "camera" && !WHOLE.iter().any(|w| w.0 == p) && !list.iter().any(|a| a.package == p) && std::fs::read_to_string(f.path()).is_ok_and(|t| t.contains("\nX-LinkAgent=1\n")) {
                std::fs::remove_file(f.path())?;
            }
        }
        let camera = format!(
            "[Desktop Entry]\nType=Application\nName=Phone camera\nComment=Use the phone as a webcam\nExec={} webcam\nIcon=camera-web\nCategories=X-LinkAgentPhone;\nStartupWMClass={MARK}camera\nX-LinkAgent=1\n",
            quote(&bin)
        );
        write(&dir.join(format!("{MARK}camera.desktop")), &camera)?;
        for (id, name, what, icon) in WHOLE {
            let text = format!(
                "[Desktop Entry]\nType=Application\nName={name}\nComment={what}\nExec={} app {id}\nIcon={icon}\nCategories=X-LinkAgentPhone;\nStartupWMClass={MARK}{id}\nX-LinkAgent=1\n",
                quote(&bin)
            );
            write(&dir.join(format!("{MARK}{id}.desktop")), &text)?;
        }
        write(&data.join("desktop-directories/linkagent-phone.directory"), "[Desktop Entry]\nType=Directory\nName=Phone\nIcon=smartphone\n")?;
        write(&config.join("menus/applications-merged/linkagent.menu"), MENU)
    }
}

/// As the desktop wants a program's path.
fn quote(p: &Path) -> String {
    format!("\"{}\"", p.display().to_string().replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%"))
}

/// Phones that adb can talk to: serial, and whether it is ready.
fn parse_devices(text: &str) -> Vec<(String, bool)> {
    let mut v: Vec<(String, bool)> = text
        .lines()
        .skip_while(|l| !l.starts_with("List of devices"))
        .skip(1)
        .filter_map(|l| l.split_once(char::is_whitespace))
        .map(|(s, rest)| (s.to_string(), rest.trim_start().starts_with("device")))
        // The virtual phone of the tests is not meant.
        .filter(|(s, _)| !s.starts_with("emulator-"))
        .collect();
    // The cable is faster than the Wi-Fi.
    v.sort_by_key(|(s, ready)| (!ready, s.contains("._tcp") || s.contains(':')));
    v
}

fn adb(args: &[&str]) -> Res<String> {
    let mut c = Command::new("adb");
    c.args(args).stdin(Stdio::null());
    user_env(&mut c);
    let out = c.output().map_err(|e| format!("Android's \"adb\" could not be started: {e}. On Arch it is in the package android-tools."))?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// What a fixed command says on the phone.
pub fn shell(root: &Path, command: &str) -> Res<String> {
    let serial = phone(root)?;
    adb(&["-s", &serial, "shell", command])
}

/// Puts the app's newest version on the phone, and opens it there again. Android asks nothing on this way.
pub fn install(root: &Path) -> Res<()> {
    let app = root.join("bin/linkagent.apk");
    let serial = phone(root)?;
    let said = adb(&["-s", &serial, "install", "-r", &app.to_string_lossy()])?;
    if !said.contains("Success") {
        return Err(format!("The laptop could not install it. {}", said.lines().last().unwrap_or_default()).trim_end().into());
    }
    let _ = adb(&["-s", &serial, "shell", "am start -n app.linkagent/.MainActivity"]);
    Ok(())
}

/// Copies a file from the phone to `to`.
pub fn pull(root: &Path, from: &str, to: &Path) -> Res<()> {
    let serial = phone(root)?;
    let to = to.to_string_lossy();
    let said = adb(&["-s", &serial, "pull", from, &to])?;
    if Path::new(&*to).is_file() { Ok(()) } else { Err(format!("The phone did not give me the file. {}", said.lines().last().unwrap_or_default())) }
}

/// Closes every window that shows the phone or one of its apps. Says how many there were.
pub fn close_all() -> usize {
    let Ok(dir) = std::fs::read_dir("/proc") else { return 0 };
    let me = format!("Uid:\t{}\t", unsafe { libc::getuid() });
    let mut n = 0;
    for p in dir.flatten().map(|p| p.path()) {
        let Some(pid) = p.file_name().and_then(|n| n.to_str()?.parse::<i32>().ok()) else { continue };
        let ours = std::fs::read_to_string(p.join("comm")).is_ok_and(|c| c.trim() == "scrcpy") && std::fs::read_to_string(p.join("status")).is_ok_and(|s| s.contains(&me));
        // SAFETY: only a polite request to end, to a program of this user that shows the phone.
        if ours && unsafe { libc::kill(pid, libc::SIGTERM) } == 0 {
            n += 1;
        }
    }
    n
}

fn phone(root: &Path) -> Res<String> {
    let kept = root.join("data/phone/serial");
    let serial = std::fs::read_to_string(&kept).unwrap_or_default();
    let until = Instant::now() + Duration::from_secs(6);
    let (mut known, mut others) = (Vec::new(), false);
    // Over the Wi-Fi adb finds the phone by itself a moment after it starts.
    while Instant::now() < until {
        known = parse_devices(&adb(&["devices"])?);
        let ready = known.iter().filter(|k| k.1);
        let said: Vec<(String, String)> = ready.map(|(s, _)| Ok((s.clone(), adb(&["-s", s, "shell", crate::adb::WHO])?))).collect::<Res<_>>()?;
        if let Some(s) = crate::adb::ours(root, &said).into_iter().next() {
            return Ok(s);
        }
        others = !said.is_empty();
        // adb only looks for phones by itself that were paired its own way, so it is told where this one is.
        // An old address is announced for a while beside the new one, so each is tried.
        let all = if serial.is_empty() { Vec::new() } else { adb(&["mdns", "services"]).map(|t| announced(&t, serial.trim())).unwrap_or_default() };
        if all.iter().any(|a| adb(&["connect", a]).is_ok_and(|t| t.contains("connected to"))) {
            continue;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    Err(if others {
        "Your paired phone is not connected here. Another phone is, and I leave that one alone.".into()
    } else if known.is_empty() {
        "Connect the phone with the cable. For the Wi-Fi, switch on \"Phone apps without the cable\" in LinkAgent on the phone.".into()
    } else {
        "Unlock the phone and allow USB debugging for this laptop there.".into()
    })
}

/// How large the window of a phone app is in pixels, and how dense: the shape of a phone, as tall as the monitor in use has
/// room for. Made larger or put on the full screen, the same density makes it a tablet, and the app shows its tablet form.
/// scrcpy opens a window of this size as the desktop counts, which scales it, and then makes the app's screen as large as the
/// window is in real pixels. So the size is the desktop's and the density that of the pixels. With both in pixels an app on a
/// monitor at 70% had only 70% of a phone's width, and some then leave out what has no room.
fn shape(monitor: Option<(f32, f32)>) -> (u32, u32, u32) {
    let (px, scale) = monitor.unwrap_or((1080.0, 1.0));
    // scrcpy keeps 96 pixels free, and would squeeze a window that is taller.
    let high = (930.0 * scale).min(px - 100.0).max(320.0);
    let wide = high * 9.0 / 19.0;
    let even = |n: f32| (n / 2.0).round() as u32 * 2;
    // Phones are around 390 of Android's units wide.
    (even(wide / scale), even(high / scale), (wide * 160.0 / 391.0).round() as u32)
}

/// Decoding on the graphics card leaves the window black where that card does not draw the desktop, as in many laptops with
/// two of them. The processor always manages, and a window of this size is little work.
const SAFE: &str = "--hwdec=disabled";

/// With sound, a window would take that of the whole phone and leave the phone itself silent, whatever is pressed there.
/// Soundbridge is for the sound.
const MUTE: &str = "--no-audio";

/// How scrcpy shows one app in a window of its own, on a screen that exists only for it. The phone's own screen is left
/// alone: it stays as it is and can be used meanwhile, and `recent` keeps it so when the window is closed. `held` is true if the app there keeps the phone from sleeping.
fn window(serial: &str, package: &str, name: &str, held: bool, (wide, high, dpi): (u32, u32, u32)) -> Vec<String> {
    let mut a = vec![format!("--new-display={wide}x{high}/{dpi}")];
    let same = ["--flex-display", "--no-power-on", "--no-vd-destroy-content", "--display-ime-policy=hide", SAFE];
    a.extend(same.map(String::from));
    if !held {
        a.push("--keep-active".into());
    }
    a.push(format!("--serial={serial}"));
    a.push(format!("--start-app={package}"));
    a.push(format!("--window-title={name}"));
    a.push(MUTE.into());
    a
}

/// The phone's own screen, or only a small window that catches the mouse and the keyboard for it.
fn whole(serial: &str, control: bool, held: bool) -> Vec<String> {
    let a: &[&str] = if control {
        // To the phone these are a real mouse and a real keyboard, so its own pointer appears and nothing has to be shown here.
        &["--no-video", MUTE, "--keyboard=uhid", "--mouse=uhid", "--window-width=460", "--window-height=120", "--window-title=Phone has the mouse. Left Alt gives it back"]
    } else {
        &["--window-title=Phone screen", MUTE, SAFE]
    };
    let mut a: Vec<String> = a.iter().map(|s| s.to_string()).collect();
    if !held {
        a.push("--keep-active".into());
    }
    a.push(format!("--serial={serial}"));
    a
}

/// The arguments of every scrcpy that runs.
fn windows() -> Vec<Vec<String>> {
    let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
    let one = |p: PathBuf| {
        let ours = std::fs::read_to_string(p.join("comm")).is_ok_and(|c| c.trim() == "scrcpy");
        let all = ours.then(|| std::fs::read(p.join("cmdline")).ok()).flatten()?;
        Some(all.split(|b| *b == 0).map(|a| String::from_utf8_lossy(a).into_owned()).collect())
    };
    dir.flatten().filter_map(|p| one(p.path())).collect()
}

/// Whether the phone shows its lock screen.
#[derive(Debug, PartialEq, Clone, Copy)]
enum Lock {
    Open,
    /// Anybody gets past it, or the phone trusts its surroundings right now.
    Trusted,
    /// Only its owner does.
    Owner,
}

fn parse_lock(text: &str) -> Lock {
    if !text.contains("isKeyguardShowing=true") {
        Lock::Open
    } else if text.lines().any(|l| l.contains("(current)") && l.contains("deviceLocked=1")) {
        Lock::Owner
    } else {
        Lock::Trusted
    }
}

fn lock(serial: &str) -> Res<Lock> {
    let ask = "dumpsys window 2>/dev/null | grep isKeyguardShowing; dumpsys trust 2>/dev/null | grep deviceLocked";
    adb(&["-s", serial, "shell", ask]).map(|t| parse_lock(&t))
}

/// Android shows no app while the phone is locked. So its lock screen goes away first: by itself if the phone allows that,
/// or as soon as its owner touches the fingerprint sensor or enters the code on the phone.
fn unlock(serial: &str, name: &str) -> Res<()> {
    let state = lock(serial)?;
    if state == Lock::Open {
        return Ok(());
    }
    adb(&["-s", serial, "shell", "input keyevent KEYCODE_WAKEUP; wm dismiss-keyguard"])?;
    let note = (state == Lock::Owner).then(|| {
        let text = format!("Your phone is locked. Unlock it, and {name} opens here by itself. Then you can put the phone away again.");
        let shown = crate::block_on(async { Exec::new(false).notify("Unlock your phone", &text, &[], true).await });
        shown.ok().and_then(Result::ok)
    });
    let until = Instant::now() + Duration::from_secs(if state == Lock::Owner { 90 } else { 5 });
    let mut now = state;
    while now != Lock::Open && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(500));
        now = lock(serial)?;
    }
    if let Some(id) = note.flatten() {
        let _ = crate::block_on(async { Exec::new(false).close(id).await });
    }
    match now {
        Lock::Open => Ok(()),
        _ => Err(format!("Your phone stayed locked, so {name} was not opened. Android shows no apps before you unlock it.")),
    }
}

/// While this lives, LinkAgent on the phone keeps it from sleeping: a sleeping phone locks itself, and then Android shows its
/// apps nowhere. Its screen gets dim like always, and a touch makes it bright again.
struct Awake {
    /// The thread ends when this is dropped.
    _end: std::sync::mpsc::Sender<()>,
}

impl Awake {
    const FOR: u64 = 90;

    /// None if the phone's app is not listening.
    fn new(root: &Path) -> Option<Awake> {
        let root = root.to_path_buf();
        let say = move |secs| crate::ask_daemon(&Paths { root: root.clone() }, &Request::Awake { secs }).is_ok_and(|r| r.ok);
        if !say(Self::FOR) {
            return None;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            while rx.recv_timeout(Duration::from_secs(Self::FOR / 2)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                say(Self::FOR);
            }
        });
        Some(Awake { _end: tx })
    }
}

/// The number of the screen that scrcpy has just made for an app.
fn made(line: &str) -> Option<u32> {
    line.split_once("New display: ")?.1.split_once("(id=")?.1.split(')').next()?.parse().ok()
}

/// An app that wants to be upright would turn its wide screen, scrcpy would make the window fit, and that would turn it again,
/// for ever. So this screen never turns: such an app stands upright in the middle of a wide window, as on a tablet.
fn steady(serial: &str, screen: u32) {
    let _ = adb(&["-s", serial, "shell", &format!("wm set-ignore-orientation-request -d {screen} true; wm fixed-to-user-rotation -d {screen} enabled")]);
}

/// Which screens have an app, as pairs of the screen's number and the app, and whether it is to be seen there.
fn places(list: &str) -> Vec<(u32, &str, bool)> {
    let mut screen = None;
    let mut all = Vec::new();
    for l in list.lines().map(str::trim) {
        if l.starts_with("RootTask id=") {
            screen = l.split_once("displayId=").and_then(|(_, r)| r.split_whitespace().next()?.parse().ok());
        } else if let (Some(s), Some((_, r))) = (screen, l.strip_prefix("taskId=").and_then(|r| r.split_once(": "))) {
            all.push((s, r.split('/').next().unwrap_or_default(), r.contains("visible=true")));
        }
    }
    all
}

/// The app of this window is in use on the phone itself now.
static MOVED: AtomicBool = AtomicBool::new(false);

/// An app can leave its window: some end themselves when they are moved here, and one that is opened on the phone goes there.
/// What stays is a black window. This opens the app here again, or closes the window. Returns why it was closed.
fn stay(serial: &str, screen: u32, package: &str, name: &str, over: &AtomicBool) -> Option<String> {
    let (mut gone, mut last) = (0, None::<Instant>);
    loop {
        std::thread::sleep(Duration::from_secs(3));
        if over.load(Relaxed) {
            return None;
        }
        let list = adb(&["-s", serial, "shell", "cmd activity stack list"]).unwrap_or_default();
        let all = places(&list);
        // Nothing at all is a bad connection. Another app here was opened by this one, for example a browser.
        if all.is_empty() || all.iter().any(|p| p.0 == screen) {
            gone = 0;
            continue;
        }
        gone += 1;
        if gone < 2 || over.load(Relaxed) {
            continue;
        }
        if all.iter().any(|p| *p == (0, package, true)) {
            MOVED.store(true, Relaxed);
            return Some(String::new());
        }
        if last.is_some_and(|l| l.elapsed() < Duration::from_secs(20)) {
            return Some(format!("{name} closes itself in its window. Open it on the phone once, then try again."));
        }
        (gone, last) = (0, Some(Instant::now()));
        let open = format!("a=$(cmd package resolve-activity --brief -c android.intent.category.LAUNCHER {package} | tail -1); cmd activity start-activity --display {screen} -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -f 0x10000000 -n \"$a\"");
        let _ = adb(&["-s", serial, "shell", &open]);
    }
}

/// An app whose window is closed goes on running, but Android then puts it on the phone's own screen. This brings back at once
/// what was there before, so that the app only waits among the recent ones. It is for the phone's shell; $1 is the app.
const RECENT: &str = r##"
n=0
while [ $n -lt 15 ]; do
  l=$(dumpsys activity activities 2>/dev/null | awk '/^Display #/{on=($2=="#0")} on&&/^ *RootTask #/{t=$3} on&&/^ *intent=\{/&&t!=""{print t, $0; t=""; if(++c==2) exit}')
  top=$(echo "$l" | head -1); next=$(echo "$l" | sed -n 2p)
  case "$top" in *"cmp=$1/"*)
    act=$(echo "$next" | sed -n 's/.*act=\([^ }]*\).*/\1/p'); cat=$(echo "$next" | sed -n 's/.*cat=\[\([^],]*\)\].*/\1/p'); cmp=$(echo "$next" | sed -n 's/.*cmp=\([^ }]*\).*/\1/p')
    case "$next" in
      *type=home*|*dat=*|*cat=\[*,*|"") ;;
      *) cmd activity start-activity ${act:+-a "$act"} ${cat:+-c "$cat"} -n "$cmp" -f 0x10010000 2>&1 | grep -qiE "error|exception" || exit 0;;
    esac
    cmd activity start-activity -a android.intent.action.MAIN -c android.intent.category.HOME -f 0x10000000 >/dev/null 2>&1
    exit 0;;
  esac
  n=$((n+1)); sleep 0.1
done"##;

fn recent(serial: &str, package: &str) {
    let _ = adb(&["-s", serial, "shell", &format!("set -- {package}\n{RECENT}")]);
}

/// The addresses of the phone among those that Android's wireless debugging announces on this network. A name that is there
/// twice ends in " (2)", and that is the newer one.
fn announced(services: &str, serial: &str) -> Vec<String> {
    let mine = format!("adb-{serial}-");
    let one = |l: &str| {
        let w: Vec<&str> = l.split_whitespace().collect();
        let n = w.len().checked_sub(2)?;
        (w[0].starts_with(&mine) && n > 0 && w[n].starts_with("_adb-tls-connect")).then(|| (n == 1, w[n + 1].to_string()))
    };
    let mut l: Vec<_> = services.lines().filter_map(one).collect();
    l.sort_by_key(|a| a.0);
    l.into_iter().map(|a| a.1).collect()
}

/// Lets the app on the phone switch on wireless debugging, which Android only allows over the cable, once.
pub fn without_cable(root: &Path) -> Res<String> {
    let list = parse_devices(&adb(&["devices"])?);
    // Of several phones on cables it is the one with the app.
    let app = |s: &str| adb(&["-s", s, "shell", "pm path app.linkagent"]).is_ok_and(|t| t.starts_with("package:"));
    let Some((serial, _)) = list.iter().find(|(s, ready)| *ready && !s.contains(':') && !s.contains("._tcp") && app(s)) else {
        return Err("Connect the phone that has LinkAgent with the cable, with USB debugging on, and allow this laptop on the phone.".into());
    };
    let out = adb(&["-s", serial, "shell", "pm", "grant", "app.linkagent", "android.permission.WRITE_SECURE_SETTINGS", "2>&1"])?;
    if !out.trim().is_empty() {
        return Err(format!("The phone said no: {}", clean(&out, 300)));
    }
    write(&root.join("data/phone/serial"), serial).map_err(|e| e.to_string())?;
    Ok("Done. Now switch on \"Phone apps without the cable\" in LinkAgent on the phone.".into())
}

/// The virtual camera that programs on the laptop see.
fn camera(sys: &Path) -> Option<String> {
    let l = std::fs::read_dir(sys.join("devices/virtual/video4linux")).ok()?;
    l.flatten().map(|d| d.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("video")).min()
}

/// Shows the phone's camera in a window and to every program that wants a webcam, until the window is closed.
pub fn webcam(front: bool) -> Res<()> {
    let to = camera(Path::new("/sys")).ok_or(
        "The laptop needs a virtual camera first. Run this once after each start: sudo modprobe v4l2loopback card_label=\"Phone camera\" exclusive_caps=1",
    )?;
    let root = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.parent()?.to_path_buf())).unwrap_or_default();
    let mut c = Command::new("scrcpy");
    c.args(["--video-source=camera", "--no-audio", "--camera-size=1280x720", "--window-title=Phone camera", "--window-width=480"]);
    c.arg(format!("--camera-facing={}", if front { "front" } else { "back" }));
    c.arg(format!("--v4l2-sink=/dev/{to}"));
    if std::env::var_os("LINKAGENT_DRY_RUN").is_some_and(|v| v == "1") {
        println!("[dry run] {c:?}");
        return Ok(());
    }
    let serial = phone(&root)?;
    c.arg(format!("--serial={serial}"));
    show(c, &format!("{MARK}camera"), "The phone's camera", &root, &serial)
}

/// Shows an app of the phone until its window is closed. This is what the menu entries and the widget start. Nobody reads
/// what they print, so a notification says what went wrong.
pub fn open_app(root: &Path, package: &str) -> Res<()> {
    let r = open(root, package);
    if let (Err(e), false, None) = (&r, io::stderr().is_terminal(), std::env::var_os("LINKAGENT_DRY_RUN")) {
        let name = known(root).into_iter().find(|a| a.package == package).map_or("The phone".to_string(), |a| a.name);
        let _ = crate::block_on(async { Exec::new(false).notify(&format!("{name} is not open"), e, &[], false).await });
    }
    r
}

fn open(root: &Path, package: &str) -> Res<()> {
    if !package_ok(package) {
        return Err("That is not the name of an app.".into());
    }
    if let Some((id, name, ..)) = WHOLE.iter().find(|w| w.0 == package) {
        let control = *id == "linkagent.control";
        if std::env::var_os("LINKAGENT_DRY_RUN").is_some_and(|v| v == "1") {
            println!("[dry run] scrcpy {}", whole("SERIAL", control, true).join(" "));
            return Ok(());
        }
        // This works on a locked phone too: its lock screen is in the window, for the owner's code.
        let serial = phone(root)?;
        adb(&["-s", &serial, "shell", "input keyevent KEYCODE_WAKEUP"])?;
        let mut c = Command::new("scrcpy");
        let awake = Awake::new(root);
        c.args(whole(&serial, control, awake.is_some()));
        return show(c, &format!("{MARK}{id}"), name, root, &serial);
    }
    let name = known(root).into_iter().find(|a| a.package == package).map_or(package.to_string(), |a| a.name);
    if std::env::var_os("LINKAGENT_DRY_RUN").is_some_and(|v| v == "1") {
        println!("[dry run] scrcpy {}", window("SERIAL", package, &name, true, shape(None)).join(" "));
        return Ok(());
    }
    // An app can only be in one window, so one that is open already comes to the front.
    let start = format!("--start-app={package}");
    if windows().iter().any(|w| w.contains(&start)) && crate::block_on(async { Exec::new(false).front(&name).await }).unwrap_or(false) {
        return Ok(());
    }
    let serial = phone(root)?;
    unlock(&serial, &name)?;
    opened(root, package);
    let monitor = crate::block_on(async { Exec::new(false).height().await }).ok().flatten();
    let mut c = Command::new("scrcpy");
    let awake = Awake::new(root);
    c.args(window(&serial, package, &name, awake.is_some(), shape(monitor)));
    let r = show(c, &format!("{MARK}{package}"), &name, root, &serial);
    if let Some(serial) = phone(root).ok().filter(|_| !MOVED.load(Relaxed)) {
        recent(&serial, package);
    }
    r
}

fn counts(p: &Path) -> HashMap<String, u32> {
    std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Counts what is opened on the laptop, so that it comes first in the list there.
fn opened(root: &Path, package: &str) {
    let p = root.join("data/phone/opened.json");
    let mut all = counts(&p);
    *all.entry(package.into()).or_default() += 1;
    if let Err(e) = write(&p, &serde_json::to_string(&all).unwrap_or_default()) {
        eprintln!("opened apps: {e}");
    }
}

/// How much each app is used, from what Android counts itself: a line with the app, one with the time, one with how often.
pub fn parse_used(text: &str) -> HashMap<String, u32> {
    let mut all: HashMap<String, u32> = HashMap::new();
    let mut app = "";
    for l in text.lines() {
        let add = if let Some(p) = l.strip_prefix("package=") {
            app = p.trim();
            0
        } else if let Some(t) = l.strip_prefix("totalTimeUsed=") {
            // 1:02:03 or 02:03. Whole days of one app say no more than ten hours do.
            t.trim().trim_matches('"').split(':').fold(0u32, |s, n| s.saturating_mul(60).saturating_add(n.parse().unwrap_or(0))).min(36_000) / 60
        } else if let Some(n) = l.strip_prefix("appLaunchCount=") {
            n.trim().parse::<u32>().unwrap_or(0).min(1000) * 4
        } else {
            0
        };
        if add > 0 && package_ok(app) {
            *all.entry(app.into()).or_default() += add;
        }
    }
    all
}

/// Why a window closed by itself.
#[derive(PartialEq)]
enum End {
    /// The way to the phone ended, for example because the cable was pulled.
    Gone,
    Other,
}

/// Runs scrcpy until its window is closed. Without the cable it comes back over the Wi-Fi.
fn show(c: Command, id: &str, name: &str, root: &Path, serial: &str) -> Res<()> {
    let mut args: Vec<String> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    let (mut serial, mut again) = (serial.to_string(), 3);
    loop {
        let mut c = Command::new("scrcpy");
        c.args(&args);
        let (why, end) = match run(c, id, name, root, &serial) {
            Ok(()) => return Ok(()),
            Err(e) => e,
        };
        again -= 1;
        match end {
            End::Gone if again > 0 => {
                let Some(other) = other_way(root, &serial) else { return Err(why) };
                for a in args.iter_mut().filter(|a| a.starts_with("--serial=")) {
                    *a = format!("--serial={other}");
                }
                serial = other;
            }
            _ => return Err(why),
        }
    }
}

/// Another way to the phone than the one that just ended.
fn other_way(root: &Path, gone: &str) -> Option<String> {
    let until = Instant::now() + Duration::from_secs(8);
    while Instant::now() < until {
        if let Some(s) = phone(root).ok().filter(|s| s != gone) {
            return Some(s);
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    None
}

/// One run of scrcpy. `id` ties the window to its entry in the menu, and so to its icon. What it says goes to
/// logs/windows.log.
fn run(mut c: Command, id: &str, name: &str, root: &Path, serial: &str) -> Result<(), (String, End)> {
    c.env("SDL_APP_ID", id).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    user_env(&mut c);
    let package = c.get_args().find_map(|a| a.to_str()?.strip_prefix("--start-app=").map(String::from));
    let mut child = c.spawn().map_err(|e| (format!("\"scrcpy\" could not be started: {e}. It is in the package scrcpy."), End::Other))?;
    let (over, left, pid) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(None::<String>)), child.id());
    let watch = {
        let (over, left, serial, name) = (over.clone(), left.clone(), serial.to_string(), name.to_string());
        move |screen: u32| {
            let Some(package) = package.clone() else { return };
            let (over, left, serial, name) = (over.clone(), left.clone(), serial.clone(), name.clone());
            std::thread::spawn(move || {
                if let Some(why) = stay(&serial, screen, &package, &name, &over) {
                    if !over.load(Relaxed) {
                        *left.lock().unwrap() = Some(why);
                        let _ = Command::new("kill").arg(pid.to_string()).status();
                    }
                }
            });
        }
    };
    let watch2 = watch.clone();
    let log = root.join("logs/windows.log");
    if std::fs::metadata(&log).is_ok_and(|m| m.len() > 200_000) {
        let _ = std::fs::remove_file(&log);
    }
    let note = move |l: &str| drop(crate::paths::append(&log, &format!("{} {l}", jiff::Zoned::now().strftime("%d.%m. %H:%M:%S"))));
    note(&format!("{name} on {serial}"));
    let (out, wide, tell) = (child.stdout.take().unwrap(), serial.to_string(), note.clone());
    std::thread::spawn(move || {
        for l in BufReader::new(out).lines().map_while(Result::ok) {
            if let Some(n) = made(&l) {
                steady(&wide, n);
                watch2(n);
            }
            tell(&l);
        }
    });
    let mut why = String::new();
    for l in BufReader::new(child.stderr.take().unwrap()).lines().map_while(Result::ok) {
        if let Some(n) = made(&l) {
            steady(serial, n);
            watch(n);
        }
        if let Some(e) = l.trim().strip_prefix("ERROR: ").or_else(|| l.trim().strip_prefix("[server] ERROR: ")) {
            // Some phones refuse a wish of scrcpy that changes nothing for the picture.
            if e != "Could not invoke method" {
                why = clean(e, 200);
            }
        }
        note(&l);
    }
    let done = child.wait().map_err(|e| (e.to_string(), End::Other))?;
    over.store(true, Relaxed);
    if let Some(why) = left.lock().unwrap().take() {
        return if why.is_empty() { Ok(()) } else { Err((why, End::Other)) };
    }
    // 2 means that the connection to the phone ended, which is what pulling the cable does.
    match done.code() {
        Some(0) => Ok(()),
        Some(2) => Err((format!("The connection to the phone ended, so {name} was closed here."), End::Gone)),
        _ => Err((format!("{name} could not be shown. {why}"), End::Other)),
    }
}

impl Exec {
    /// A notification of the phone. `old` is replaced, 0 if there is none.
    #[allow(clippy::too_many_arguments)]
    pub async fn phone_note(&self, old: u32, app: &str, title: &str, text: &str, buttons: &[&str], icon: Option<&Path>) -> Res<u32> {
        if self.dry {
            let n = if old == 0 { self.next_number() } else { old };
            println!("[dry run] notification {n} from the phone: {app}: {title}: {} chars, buttons {buttons:?}", text.chars().count());
            return Ok(n);
        }
        let text = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let icon = icon.map_or("smartphone".into(), |p| p.display().to_string());
        let mut hints = HashMap::from([("urgency", Value::U8(1)), ("x-kde-reply-placeholder-text", Value::from("Answer")), ("x-kde-reply-submit-button-text", Value::from("Send"))]);
        if Path::new(&icon).is_absolute() {
            hints.insert("image-path", Value::from(icon.as_str()));
        }
        let m = self
            .bus()
            .await?
            .call_method(
                Some("org.freedesktop.Notifications"),
                "/org/freedesktop/Notifications",
                Some("org.freedesktop.Notifications"),
                "Notify",
                &(app, old, "smartphone", title, text.as_str(), buttons, hints, -1i32),
            )
            .await;
        match m {
            Ok(m) => m.body().deserialize().map_err(|e| e.to_string()),
            Err(e) => {
                self.drop_bus();
                Err(format!("Could not show a notification: {e}"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "asks the real phones who they are, and changes nothing"]
    fn the_real_phone() {
        println!("chosen: {:?}", phone(Path::new(&std::env::var("LINKAGENT_REAL").unwrap())));
    }

    #[test]
    fn devices() {
        let t = "* daemon started successfully\nList of devices attached\nadb-R58M1234-abc._adb-tls-connect._tcp\tdevice\nR58M1234\tdevice\nemulator-5554\tdevice\n\n";
        assert_eq!(parse_devices(t)[0], ("R58M1234".into(), true));
        assert_eq!(parse_devices(t).len(), 2);
        assert_eq!(parse_devices("List of devices attached\nR58M1234\tunauthorized\n"), [("R58M1234".into(), false)]);
        assert!(parse_devices("List of devices attached\n\n").is_empty());
    }

    #[test]
    fn windows_have_the_shape_of_a_phone() {
        assert_eq!(shape(None), (440, 930, 180));
        assert_eq!(shape(Some((768.0, 0.7))), (440, 930, 126));
        for m in [(1080.0, 1.0), (768.0, 0.7), (768.0, 1.0), (2160.0, 1.5), (1600.0, 1.25)] {
            let (w, h, dpi) = shape(Some(m));
            // What the app's screen ends up with: the window's real pixels.
            let (w, h, unit) = (w as f32 * m.1, h as f32 * m.1, 160.0 / dpi as f32);
            assert!(h <= m.0 - 96.0 && (w / h - 9.0 / 19.0).abs() < 0.01, "{m:?}");
            assert!((375.0..=410.0).contains(&(w * unit)), "a phone for the app: {}", w * unit);
            // The whole monitor is a tablet: at least 600 of Android's units on its shorter side.
            assert!(m.0 * unit >= 600.0, "{m:?}");
        }
    }

    #[test]
    fn sees_where_an_app_is() {
        let list = "RootTask id=1 bounds=[0,0][1080,2280] displayId=0 userId=0\n configuration={0.9 displayId=7}\n  taskId=37909: com.home/com.home.Main bounds=[0,0][1080,2280] userId=0 visible=true topActivity=x\n\nRootTask id=40 bounds=[0,0][308,652] displayId=18 userId=0\n  taskId=40: com.a/com.a.Main bounds=[0,0][308,652] userId=0 visible=false\n";
        assert_eq!(places(list), [(0, "com.home", true), (18, "com.a", false)]);
        assert!(places("").is_empty() && places("error: device offline").is_empty());
    }

    #[test]
    fn knows_a_locked_phone() {
        let text = |shown: bool, locked: u8| format!("    isKeyguardShowing={shown}\n User \"Me\" (id=0, flags=0xc13) (current): trusted=0, trustManaged=1, deviceLocked={locked}, strongAuthRequired=0x0\n User \"Work\" (id=10, flags=0x30): trusted=0, deviceLocked=1\n");
        assert_eq!(parse_lock(&text(true, 1)), Lock::Owner);
        assert_eq!(parse_lock(&text(true, 0)), Lock::Trusted);
        assert_eq!(parse_lock(&text(false, 0)), Lock::Open);
        assert_eq!(parse_lock(""), Lock::Open);
    }

    #[test]
    fn one_youtube() {
        let l = |p: &[&str]| p.iter().map(|p| Known { package: p.to_string(), name: "YouTube".into() }).collect::<Vec<_>>();
        let left = |p: &[&str]| preferred(l(p)).into_iter().map(|a| a.package).collect::<Vec<_>>();
        assert_eq!(left(&["com.google.android.youtube", "app.revanced.android.youtube", "com.b"]), ["app.revanced.android.youtube", "com.b"]);
        assert_eq!(left(&["com.google.android.youtube", "com.b"]), ["com.google.android.youtube", "com.b"]);
    }

    #[test]
    fn most_used_apps_first() {
        let u = parse_used("package=com.a\ntotalTimeUsed=\"1:02:03\"\nappLaunchCount=2\npackage=com.b\ntotalTimeUsed=\"00:50\"\nappLaunchCount=0\npackage=com.c\ntotalTimeUsed=\"99:00:00\"\npackage=../x\nappLaunchCount=9\n");
        assert_eq!(u, HashMap::from([("com.a".into(), 70), ("com.c".into(), 600)]));
        let dir = std::env::temp_dir().join(format!("linkagent-test-{}-used", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut p = PhoneApps::new(&dir, true);
        assert!(!p.any());
        let app = |package: &str, name: &str| PhoneApp { package: package.into(), name: name.into(), icon: String::new() };
        p.take(true, true, vec![app("com.a", "alpha"), app("com.b", "Beta"), app("com.c", "Gamma"), app("com.whatsapp", "WhatsApp")]).unwrap();
        let names = |p: &PhoneApps| {
            let l: serde_json::Value = serde_json::from_str(&p.list()).unwrap();
            l.as_array().unwrap().iter().map(|a| a["name"].as_str().unwrap().to_string()).collect::<Vec<_>>()
        };
        assert_eq!(names(&p), ["WhatsApp", "alpha", "Beta", "Gamma"], "a guess to begin with");
        assert!(p.count(&u) && !p.count(&u) && !p.count(&HashMap::new()));
        assert_eq!(names(&p), ["Gamma", "alpha", "Beta", "WhatsApp"]);
        (0..20).for_each(|_| opened(&dir, "com.b"));
        assert_eq!(names(&p)[0], "Beta", "what is opened here counts more");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn finds_the_phone_on_the_network() {
        let t = "List of discovered mdns services\nadb-OTHER-x1\t_adb-tls-connect._tcp\t192.168.1.9:4000\nadb-R58M1234-Ab3d\t_adb-tls-pairing._tcp\t192.168.1.5:4100\nadb-R58M1234-Ab3d\t_adb-tls-connect._tcp\t192.168.1.5:37123\n";
        assert_eq!(announced(t, "R58M1234"), ["192.168.1.5:37123"]);
        let twice = "adb-R58M1234-Ab3d\t_adb-tls-connect._tcp\t192.168.1.7:4000\nadb-R58M1234-Ab3d (2)\t_adb-tls-connect._tcp\t192.168.1.7:5000";
        assert_eq!(announced(twice, "R58M1234"), ["192.168.1.7:5000", "192.168.1.7:4000"]);
        assert!(announced(t, "R58").is_empty());
    }

    #[test]
    fn the_phone_itself_stays_as_it_is() {
        for held in [true, false] {
            let a = window("S", "com.a", "A", held, shape(None));
            assert!(a.iter().any(|a| a == "--no-audio"), "the phone keeps its sound");
            assert!(!a.iter().any(|a| a.contains("turn-screen-off")), "its own screen must not go dark");
            assert_eq!(a.iter().any(|a| a == "--keep-active"), !held);
        }
        assert_eq!(made("[server] INFO: New display: 440x930/180 (id=12)"), Some(12));
        assert_eq!(made("[server] INFO: Device: [samsung] SM-N970F (Android 12)"), None);
    }

    #[test]
    fn the_whole_phone() {
        let a = whole("S", false, false).join(" ");
        assert!(a.contains("--serial=S") && a.contains("--no-audio") && !a.contains("--no-video"));
        let a = whole("S", true, true).join(" ");
        assert!(a.contains("--mouse=uhid") && a.contains("--no-video") && a.matches("--no-audio").count() == 1);
        assert_eq!(whole_id("phone screen"), Some("linkagent.screen"));
    }

    #[test]
    fn packages() {
        assert!(package_ok("com.whatsapp") && package_ok("org.example.App_2"));
        for bad in ["", "whatsapp", "../../x.y", "a b.c", "com.x;rm", ".a.b", "com.x\nExec=evil", "--foo.bar"] {
            assert!(!package_ok(bad), "{bad}");
        }
    }

    #[test]
    fn a_broken_list_does_no_harm() {
        let dir = std::env::temp_dir().join(format!("linkagent-test-{}-apps", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut p = PhoneApps::new(&dir, true);
        let app = |package: &str, name: &str, icon: &[u8]| PhoneApp { package: package.into(), name: name.into(), icon: linkagent_core::base64(icon) };
        let list = vec![app("com.a", "A\nExec=evil", b"RIFF1234WEBPxx"), app("../../b.c", "B", b""), app("com.c", "C", b"#!/bin/sh"), app("com.d", "\n", b"")];
        assert_eq!(p.take(true, false, list), Ok(None));
        assert!(p.icon("com.a").is_some() && p.icon("com.c").is_none());
        assert_eq!(p.coming.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["AExec=evil", "C"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_menu_follows_the_folder() {
        let top = std::env::temp_dir().join(format!("linkagent-test-{}-moved", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        let (old, new) = (top.join("old"), top.join("new place"));
        let menu = Some((top.join("share"), top.join("config")));
        let mut p = PhoneApps { root: old.clone(), menu: menu.clone(), coming: Vec::new() };
        assert!(!p.moved().unwrap(), "nothing was ever written");
        p.take(true, true, vec![PhoneApp { package: "com.a".into(), name: "A".into(), icon: String::new() }]).unwrap();
        assert!(!p.moved().unwrap());
        let p = PhoneApps { root: new.clone(), menu, coming: Vec::new() };
        assert!(!p.moved().unwrap() && top.join("share/applications/linkagent-com.a.desktop").is_file(), "without a list all stays");
        std::fs::create_dir_all(new.join("data")).unwrap();
        std::fs::rename(old.join("data/phone"), new.join("data/phone")).unwrap();
        assert!(p.moved().unwrap() && !p.moved().unwrap());
        let text = std::fs::read_to_string(top.join("share/applications/linkagent-com.a.desktop")).unwrap();
        assert!(text.contains(&format!("Exec=\"{}\" app com.a", new.join("linkagent").display())), "{text}");
        std::fs::remove_dir_all(top).unwrap();
    }
}
