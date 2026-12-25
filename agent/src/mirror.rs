//! What the laptop shows of the phone: its notifications, its apps in the menu, and an app in a window of its own.
//! The window is scrcpy's. It needs USB debugging on the phone, by cable or over the Wi-Fi.
use crate::exec::{user_env, Exec, Res};
use linkagent_core::{unbase64, PhoneApp};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use zbus::zvariant::Value;

const MAX_APPS: usize = 500;
const MAX_ICON: usize = 60_000;
/// All files that belong into the user's menu start with this, so that they can be found and removed again.
const MARK: &str = "linkagent-";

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
    std::fs::read(apps_file(root)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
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
        known(&self.root).into_iter().find(|a| a.package == package).map(|a| a.name)
    }

    /// For the widget: package, name and the path of the icon.
    pub fn list(&self) -> String {
        let one = |a: Known| {
            let icon = self.icon(&a.package);
            serde_json::json!({"package": a.package, "name": a.name, "icon": icon})
        };
        serde_json::Value::Array(known(&self.root).into_iter().map(one).collect()).to_string()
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
        let list = std::mem::take(&mut self.coming);
        write(&apps_file(&self.root), &serde_json::to_string(&list).unwrap()).map_err(io)?;
        self.menu(&list).map_err(io)?;
        Ok(Some(list.len()))
    }

    /// One entry for each app, in a group called "Phone".
    fn menu(&self, list: &[Known]) -> io::Result<()> {
        let Some((data, config)) = &self.menu else { return Ok(()) };
        let dir = data.join("applications");
        let bin = self.root.join("linkagent");
        let quote = |p: &Path| format!("\"{}\"", p.display().to_string().replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%"));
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
            if p != "camera" && !list.iter().any(|a| a.package == p) && std::fs::read_to_string(f.path()).is_ok_and(|t| t.contains("\nX-LinkAgent=1\n")) {
                std::fs::remove_file(f.path())?;
            }
        }
        let camera = format!(
            "[Desktop Entry]\nType=Application\nName=Phone camera\nComment=Use the phone as a webcam\nExec={} webcam\nIcon=camera-web\nCategories=X-LinkAgentPhone;\nStartupWMClass={MARK}camera\nX-LinkAgent=1\n",
            quote(&bin)
        );
        write(&dir.join(format!("{MARK}camera.desktop")), &camera)?;
        write(&data.join("desktop-directories/linkagent-phone.directory"), "[Desktop Entry]\nType=Directory\nName=Phone\nIcon=smartphone\n")?;
        write(&config.join("menus/applications-merged/linkagent.menu"), MENU)
    }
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

fn phone(root: &Path) -> Res<String> {
    let kept = root.join("data/phone/serial");
    let serial = std::fs::read_to_string(&kept).unwrap_or_default();
    let until = Instant::now() + Duration::from_secs(6);
    let mut known = Vec::new();
    // Over the Wi-Fi adb finds the phone by itself a moment after it starts.
    while Instant::now() < until {
        known = parse_devices(&adb(&["devices"])?);
        if let Some((s, true)) = known.first() {
            return Ok(s.clone());
        }
        // adb only looks for phones by itself that were paired its own way, so it is told where this one is.
        if let Some(a) = (!serial.is_empty()).then(|| adb(&["mdns", "services"]).ok()).flatten().and_then(|t| announced(&t, serial.trim())) {
            adb(&["connect", &a])?;
            continue;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    Err(if known.is_empty() {
        "Connect the phone with the cable. For the Wi-Fi, switch on \"Phone apps without the cable\" in LinkAgent on the phone.".into()
    } else {
        "Unlock the phone and allow USB debugging for this laptop there.".into()
    })
}

/// How scrcpy shows one app in a window of its own, on a screen that exists only for it.
fn window(serial: &str, package: &str, name: &str, quiet: bool) -> Vec<String> {
    let mut a: Vec<String> = ["--new-display", "--flex-display", "--keep-active", "--no-vd-destroy-content"].map(Into::into).to_vec();
    a.push(format!("--serial={serial}"));
    a.push(format!("--start-app={package}"));
    a.push(format!("--window-title={name}"));
    // The sound of the whole phone comes with one window. A second one would play it twice.
    if quiet {
        a.push("--no-audio".into());
    }
    a
}

fn running(program: &str) -> bool {
    let Ok(dir) = std::fs::read_dir("/proc") else { return false };
    dir.flatten().any(|p| std::fs::read_to_string(p.path().join("comm")).is_ok_and(|c| c.trim() == program))
}

/// The address of the phone among those that Android's wireless debugging announces on this network.
fn announced(services: &str, serial: &str) -> Option<String> {
    let mine = format!("adb-{serial}-");
    services.lines().find_map(|l| {
        let w: Vec<&str> = l.split_whitespace().collect();
        let hit = w.len() == 3 && w[0].starts_with(&mine) && w[1].starts_with("_adb-tls-connect");
        hit.then(|| w[2].to_string())
    })
}

/// Lets the app on the phone switch on wireless debugging, which Android only allows over the cable, once.
pub fn without_cable(root: &Path) -> Res<String> {
    let list = parse_devices(&adb(&["devices"])?);
    let Some((serial, _)) = list.iter().find(|(s, ready)| *ready && !s.contains(':') && !s.contains("._tcp")) else {
        return Err("Connect the phone with the cable, with USB debugging on, and allow this laptop on the phone.".into());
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
    c.arg(format!("--serial={}", phone(&root)?));
    show(c, &format!("{MARK}camera"), "The phone's camera")
}

/// Shows an app of the phone until its window is closed. This is what the menu entries start.
pub fn open_app(root: &Path, package: &str) -> Res<()> {
    if !package_ok(package) {
        return Err("That is not the name of an app.".into());
    }
    let name = known(root).into_iter().find(|a| a.package == package).map_or(package.to_string(), |a| a.name);
    if std::env::var_os("LINKAGENT_DRY_RUN").is_some_and(|v| v == "1") {
        println!("[dry run] scrcpy {}", window("SERIAL", package, &name, false).join(" "));
        return Ok(());
    }
    let serial = phone(root)?;
    let mut c = Command::new("scrcpy");
    c.args(window(&serial, package, &name, running("scrcpy")));
    show(c, &format!("{MARK}{package}"), &name)
}

/// Runs scrcpy until its window is closed. `id` ties the window to its entry in the menu, and so to its icon.
fn show(mut c: Command, id: &str, name: &str) -> Res<()> {
    c.env("SDL_APP_ID", id).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    user_env(&mut c);
    let mut child = c.spawn().map_err(|e| format!("\"scrcpy\" could not be started: {e}. It is in the package scrcpy."))?;
    let mut why = String::new();
    for l in BufReader::new(child.stderr.take().unwrap()).lines().map_while(Result::ok) {
        if let Some(e) = l.trim().strip_prefix("ERROR: ").or_else(|| l.trim().strip_prefix("[server] ERROR: ")) {
            why = clean(e, 200);
        }
        let _ = writeln!(io::stderr(), "{l}");
    }
    let done = child.wait().map_err(|e| e.to_string())?;
    // 2 means that the connection to the phone ended, which is what pulling the cable does.
    match done.code() {
        Some(0) => Ok(()),
        Some(2) if why.is_empty() => Err(format!("The connection to the phone ended, so {name} was closed here.")),
        _ => Err(format!("{name} could not be shown. {why}")),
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
    fn devices() {
        let t = "* daemon started successfully\nList of devices attached\nadb-R58M1234-abc._adb-tls-connect._tcp\tdevice\nR58M1234\tdevice\nemulator-5554\tdevice\n\n";
        assert_eq!(parse_devices(t)[0], ("R58M1234".into(), true));
        assert_eq!(parse_devices(t).len(), 2);
        assert_eq!(parse_devices("List of devices attached\nR58M1234\tunauthorized\n"), [("R58M1234".into(), false)]);
        assert!(parse_devices("List of devices attached\n\n").is_empty());
    }

    #[test]
    fn finds_the_phone_on_the_network() {
        let t = "List of discovered mdns services\nadb-OTHER-x1\t_adb-tls-connect._tcp\t192.168.1.9:4000\nadb-R58M1234-Ab3d\t_adb-tls-pairing._tcp\t192.168.1.5:4100\nadb-R58M1234-Ab3d\t_adb-tls-connect._tcp\t192.168.1.5:37123\n";
        assert_eq!(announced(t, "R58M1234").as_deref(), Some("192.168.1.5:37123"));
        assert_eq!(announced(t, "R58"), None);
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
}
