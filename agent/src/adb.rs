//! Android's debugging service on this laptop ("adb"), spoken to directly: which phones it reaches, and one command on
//! one of them. It is never started from here, so without it nothing happens at all.
use crate::lan::Msg;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time::{sleep, timeout};

/// How often it is looked for while it does not run. A closed port on the laptop itself answers at once.
const AGAIN: Duration = Duration::from_secs(30);

async fn open(what: &str) -> io::Result<TcpStream> {
    let port = std::env::var("ANDROID_ADB_SERVER_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(5037);
    let mut s = TcpStream::connect(("127.0.0.1", port)).await?;
    ask(&mut s, what).await?;
    Ok(s)
}

/// A question is its length in four hexadecimal digits and then the text. "OKAY" comes back, or "FAIL" and why.
async fn ask(s: &mut TcpStream, what: &str) -> io::Result<()> {
    s.write_all(format!("{:04x}{what}", what.len()).as_bytes()).await?;
    let mut b = [0; 4];
    s.read_exact(&mut b).await?;
    if &b == b"OKAY" {
        return Ok(());
    }
    Err(io::Error::other(text(s).await.unwrap_or_default()))
}

async fn text(s: &mut TcpStream) -> io::Result<String> {
    let mut b = [0; 4];
    s.read_exact(&mut b).await?;
    let n = std::str::from_utf8(&b).ok().and_then(|n| usize::from_str_radix(n, 16).ok()).ok_or(io::ErrorKind::InvalidData)?;
    let mut b = vec![0; n];
    s.read_exact(&mut b).await?;
    Ok(String::from_utf8_lossy(&b).into_owned())
}

/// Phones that are ready, the ones on a cable first. The virtual phone of the tests is not meant.
fn ready(list: &str) -> Vec<String> {
    let one = |l: &str| l.split_once('\t').filter(|(s, how)| *how == "device" && !s.starts_with("emulator-")).map(|(s, _)| s.to_string());
    let mut v: Vec<String> = list.lines().filter_map(one).collect();
    v.sort_by_key(|s| wireless(s));
    v
}

/// Asks a phone who it is, for `ours`.
pub const WHO: &str = "getprop ro.serialno; pm path app.linkagent";

/// Which of these phones is the paired one, from what each said to `WHO`. Others may be connected as well, for example a spare
/// one that is being repaired, and nothing is ever done on those. A phone is known by its own number. Before that number is
/// known it is the one with the app, if there is no other with it.
pub fn ours(root: &Path, said: &[(String, String)]) -> Vec<String> {
    let kept = std::fs::read_to_string(root.join("data/phone/serial")).unwrap_or_default();
    ours_of(kept.trim(), said)
}

fn ours_of(kept: &str, said: &[(String, String)]) -> Vec<String> {
    let number = |t: &str| t.lines().next().unwrap_or_default().trim().to_string();
    let l: Vec<&(String, String)> = if kept.is_empty() {
        said.iter().filter(|(_, t)| !number(t).is_empty() && t.lines().skip(1).any(|l| l.starts_with("package:"))).collect()
    } else {
        said.iter().filter(|(_, t)| number(t) == kept).collect()
    };
    if l.windows(2).any(|w| number(&w[0].1) != number(&w[1].1)) {
        return Vec::new();
    }
    l.into_iter().map(|x| x.0.clone()).collect()
}

pub fn wireless(serial: &str) -> bool {
    serial.contains(':') || serial.contains("._tcp")
}

/// What each phone says of itself. One that has only just come may need a moment.
async fn who(list: Vec<String>) -> Vec<(String, String)> {
    let mut l = Vec::new();
    for s in list {
        for again in 0..3 {
            if again > 0 {
                sleep(Duration::from_secs(1)).await;
            }
            if let Some(t) = shell(&s, WHO).await.filter(|t| !t.trim().is_empty()) {
                l.push((s, t));
                break;
            }
        }
    }
    l
}

/// Says over which ways the paired phone can be reached, now and whenever that changes.
pub async fn watch(root: PathBuf, tx: mpsc::Sender<Msg>) {
    let mut was = Vec::new();
    loop {
        if let Ok(mut s) = open("host:track-devices").await {
            while let Ok(l) = text(&mut s).await {
                let is = ours(&root, &who(ready(&l)).await);
                if is != was {
                    was = is;
                    if tx.send(Msg::Adb(was.clone())).await.is_err() {
                        return;
                    }
                }
            }
        }
        if !std::mem::take(&mut was).is_empty() && tx.send(Msg::Adb(Vec::new())).await.is_err() {
            return;
        }
        sleep(AGAIN).await;
    }
}

/// Runs a command in the phone's own shell. `None` if that did not work or took too long.
pub async fn shell(serial: &str, command: &str) -> Option<String> {
    let go = async {
        let mut s = open(&format!("host:transport:{serial}")).await?;
        ask(&mut s, &format!("shell:{command}")).await?;
        let mut out = Vec::new();
        s.read_to_end(&mut out).await?;
        Ok::<_, io::Error>(String::from_utf8_lossy(&out).into_owned())
    };
    timeout(Duration::from_secs(8), go).await.ok()?.ok()
}

/// How much each app on the phone is used. Android counts that anyway: only names of apps, with two numbers for each.
pub async fn used(serial: String, tx: mpsc::Sender<Msg>) {
    const ASK: &str = "dumpsys usagestats 2>/dev/null | sed -n '/In-memory monthly stats/,/ChooserCounts/p' | grep -oE 'package=[^ ]+|totalTimeUsed=\"[^\"]*\"|appLaunchCount=[0-9]+'";
    if let Some(t) = shell(&serial, ASK).await {
        let _ = tx.send(Msg::Used(crate::mirror::parse_used(&t))).await;
    }
}

/// Lets a phone on the cable reach this laptop as if the program ran on the phone itself.
pub async fn reverse(serial: &str, port: u16) -> bool {
    let go = async {
        let mut s = open(&format!("host:transport:{serial}")).await?;
        ask(&mut s, &format!("reverse:forward:tcp:{port};tcp:{port}")).await?;
        // The first yes is for the question, the second for having done it.
        let mut b = [0; 4];
        s.read_exact(&mut b).await?;
        Ok::<_, io::Error>(&b == b"OKAY")
    };
    timeout(Duration::from_secs(8), go).await.is_ok_and(|r| r.unwrap_or(false))
}

/// Wakes LinkAgent on the phone. Some phones freeze an app soon after the screen is off, together with its line to this
/// laptop. Only Android's own shell may send this, see WakeReceiver in the app.
pub async fn wake(serial: String) {
    const APP: &str = "app.linkagent";
    let line = format!("am broadcast --include-stopped-packages -n {APP}/.WakeReceiver; am start-foreground-service -n {APP}/.LinkService");
    let said = shell(&serial, &line).await;
    if std::env::var_os("LINKAGENT_DEBUG").is_some() {
        eprintln!("wake {serial}: {}", said.as_deref().unwrap_or("no answer").trim());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_paired_phone() {
        let l: Vec<(String, String)> = [("1.1.1.13:1", "SPARE\r\n"), ("CABLE", "MINE\n"), ("1.1.1.8:1", "MINE\r\npackage:/data/app/base.apk\n")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        assert_eq!(ours_of("MINE", &l), ["CABLE", "1.1.1.8:1"]);
        assert!(ours_of("GONE", &l).is_empty(), "no other phone steps in");
        assert_eq!(ours_of("", &l), ["1.1.1.8:1"], "the one with the app");
        let two = [("a".to_string(), "A\npackage:x\n".to_string()), ("b".to_string(), "B\npackage:x\n".to_string())];
        assert!(ours_of("", &two).is_empty(), "a guess is not good enough");
        assert!(ours_of("", &[("a".to_string(), String::new())]).is_empty());
    }

    #[test]
    fn lists_phones() {
        let l = "192.168.1.8:4000\tdevice\nR58M1\tdevice\nemulator-5554\tdevice\nX2\tunauthorized\nadb-Q-1._adb-tls-connect._tcp\toffline\n";
        assert_eq!(ready(l), ["R58M1", "192.168.1.8:4000"]);
        assert!(ready("").is_empty());
    }
}
