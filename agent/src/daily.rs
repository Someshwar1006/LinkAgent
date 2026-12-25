//! Everyday things of the laptop: its network, its heat, its windows and folders.
use crate::apps::App;
use crate::exec::{user_env, Exec};
use linkagent_core::intent::Net;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

const KWIN: Option<&str> = Some("org.kde.KWin");

/// What a program says, if it is done in time and all went well.
async fn tool(argv: &[&str]) -> Result<String, String> {
    let mut c = std::process::Command::new(argv[0]);
    c.args(&argv[1..]).env("LC_ALL", "C").stdin(Stdio::null()).stderr(Stdio::null());
    user_env(&mut c);
    let mut c = Command::from(c);
    c.kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(8), c.output()).await.map_err(|_| format!("{} does not answer.", argv[0]))?;
    let out = out.map_err(|_| format!("{} is not installed.", argv[0]))?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()).ok_or_else(|| format!("{} could not do that.", argv[0]))
}

/// One of the usual folders, when it is called by its name.
pub fn folder(home: &Path, name: &str) -> Option<PathBuf> {
    let low = name.to_lowercase();
    let n = low.trim_end_matches(" folder").trim_end_matches(" directory");
    let dir = match n {
        "download" | "downloads" => "Downloads",
        "document" | "documents" | "docs" => "Documents",
        "picture" | "pictures" | "photos" | "images" => "Pictures",
        "video" | "videos" => "Videos",
        "desktop" => "Desktop",
        "home" if low != n => "",
        // "music" alone is a player.
        "music" if low != n => "Music",
        _ => return None,
    };
    Some(home.join(dir)).filter(|p| p.is_dir())
}

/// The network's name, its strength and the laptop's address, from what NetworkManager says.
fn network(wifi: &str, dev: &str, state: &str) -> String {
    let on = wifi.lines().find_map(|l| l.strip_prefix("yes:"));
    let name = on.and_then(|l| l.rsplit_once(':')).map(|(n, s)| (n.replace("\\:", ":"), s.to_string()));
    let ip = dev.lines().find_map(|l| l.strip_prefix("IP4.ADDRESS[1]:")).map(|a| a.split('/').next().unwrap_or(a).to_string());
    let net = match state {
        "full" => "The internet works.",
        "limited" => "There is a network, but no internet behind it.",
        "portal" => "The network wants you to sign in on a web page first.",
        "none" => "There is no network.",
        _ => "I cannot tell whether the internet works.",
    };
    let at = ip.map(|i| format!(" The laptop's address is {i}.")).unwrap_or_default();
    match name {
        Some((n, s)) => format!("{net} Wi-Fi: {n}, {s}% strong.{at}"),
        None => format!("{net}{at}"),
    }
}

fn feels(c: i64) -> &'static str {
    match c {
        95.. => "That is very hot.",
        85.. => "That is hot, but normal while it works hard.",
        70.. => "That is warm.",
        _ => "That is fine.",
    }
}

impl Exec {
    pub fn visit(&self, name: &str, what: &str) -> Result<String, String> {
        self.open(&App::new(name.into(), vec!["xdg-open".into(), what.into()]))
    }

    pub async fn net(&self, n: Net) -> Result<String, String> {
        if self.dry {
            return Ok(format!("[dry run] network {n:?}"));
        }
        let word = |on: bool| if on { "on" } else { "off" };
        match n {
            Net::Wifi(on) => tool(&["nmcli", "radio", "wifi", word(on)]).await.map(|_| format!("The laptop's Wi-Fi is {}.", word(on))),
            Net::Blue(on) => crate::blue::power(on).await.map(|()| format!("The laptop's Bluetooth is {}.", word(on))),
            Net::Status => {
                let (wifi, state, route) = tokio::join!(
                    tool(&["nmcli", "-t", "-f", "ACTIVE,SSID,SIGNAL", "device", "wifi", "list", "--rescan", "no"]),
                    tool(&["nmcli", "-t", "networking", "connectivity", "check"]),
                    tool(&["nmcli", "-t", "-f", "DEVICE,STATE", "device"])
                );
                let route = route?;
                let dev = route.lines().find_map(|l| l.strip_suffix(":connected")).unwrap_or_default().to_string();
                let ip = if dev.is_empty() { String::new() } else { tool(&["nmcli", "-t", "-f", "IP4.ADDRESS", "device", "show", &dev]).await.unwrap_or_default() };
                Ok(network(&wifi.unwrap_or_default(), &ip, &state.unwrap_or_default()))
            }
        }
    }

    /// How hot the processor and the graphics card are. A sleeping card is not woken for that.
    pub async fn hot(&self) -> Result<String, String> {
        let cpu = crate::alerts::hottest(Path::new("/sys")).ok_or("I cannot see how hot the laptop is.")? / 1000;
        let mut say = format!("The processor is at {cpu} °C. {}", feels(cpu));
        let cards = std::fs::read_dir("/sys/bus/pci/drivers/nvidia").into_iter().flatten().flatten();
        let awake = cards.map(|c| c.path().join("power/runtime_status")).any(|p| std::fs::read_to_string(p).is_ok_and(|s| s.trim() == "active"));
        if awake {
            if let Ok(t) = tool(&["nvidia-smi", "--query-gpu=temperature.gpu", "--format=csv,noheader"]).await {
                say.push_str(&format!(" The graphics card is at {t} °C."));
            }
        }
        Ok(say)
    }

    /// Shows the desktop, or brings the windows back.
    pub async fn desk(&self) -> Result<String, String> {
        if self.dry {
            return Ok("[dry run] show the desktop".into());
        }
        let bus = self.bus().await?;
        let r = bus.call_method(Some("org.kde.kglobalaccel"), "/component/kwin", Some("org.kde.kglobalaccel.Component"), "invokeShortcut", &("Show Desktop",)).await;
        r.map(|_| "Here is your desktop. Say it again to bring the windows back.".into()).map_err(|e| format!("The desktop does not answer: {e}"))
    }

    /// The windows of a program: what to call each of them by, and its title.
    pub async fn windows(&self, name: &str) -> Vec<(String, String)> {
        if self.dry {
            return vec![("0_1".into(), name.into())];
        }
        type Found = Vec<(String, String, String, i32, f64, std::collections::HashMap<String, zbus::zvariant::OwnedValue>)>;
        let go = async {
            let m = self.bus().await.ok()?.call_method(KWIN, "/WindowsRunner", Some("org.kde.krunner1"), "Match", &name).await.ok()?;
            Some(m.body().deserialize::<Found>().ok()?.into_iter().map(|w| (w.0, w.1)).collect())
        };
        tokio::time::timeout(Duration::from_secs(2), go).await.ok().flatten().unwrap_or_default()
    }

    /// Closes them as their own button would, so a program can still ask about unsaved work.
    pub async fn shut(&self, name: &str) -> Result<String, String> {
        let l = self.windows(name).await;
        if self.dry {
            return Ok(format!("[dry run] close {name}"));
        }
        let mut n = 0;
        for (id, _) in &l {
            // KWin's search numbers what it can do with a window: 0 brings it to the front, 1 closes it.
            let Some(w) = id.strip_prefix("0_") else { continue };
            let r = self.bus().await?.call_method(KWIN, "/WindowsRunner", Some("org.kde.krunner1"), "Run", &(format!("1_{w}"), "")).await;
            n += usize::from(r.is_ok());
        }
        match n {
            0 => Err(format!("I see no window of \"{name}\".")),
            1 => Ok(format!("Closed {name}.")),
            n => Ok(format!("Closed {n} windows of {name}.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_network_says() {
        let s = network("no:Next door:90\nyes:My \\: home:72\n", "IP4.ADDRESS[1]:192.168.1.7/24", "full");
        assert_eq!(s, "The internet works. Wi-Fi: My : home, 72% strong. The laptop's address is 192.168.1.7.");
        assert_eq!(network("", "", "none"), "There is no network.");
    }

    #[test]
    fn folders() {
        let d = std::env::temp_dir().join(format!("la-daily-{}", std::process::id()));
        std::fs::create_dir_all(d.join("Downloads")).unwrap();
        assert_eq!(folder(&d, "downloads folder"), Some(d.join("Downloads")));
        assert_eq!(folder(&d, "Downloads"), Some(d.join("Downloads")));
        assert_eq!(folder(&d, "documents"), None);
        assert_eq!(folder(&d, "home"), None);
        std::fs::remove_dir_all(d).unwrap();
    }
}
