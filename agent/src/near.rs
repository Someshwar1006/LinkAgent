//! Keeps phones that are near connected: knocks when this laptop is back or has moved, says when it goes to sleep, and
//! lets a phone on the cable in.
use crate::lan::{addresses, Msg};
use linkagent_core::KNOCK;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::unix::AsyncFd;
use tokio::sync::mpsc;
use tokio::time::sleep;
use zbus::{message::Type, MatchRule, MessageStream};

/// Where each phone was last heard, kept in data/phones.json so that it is found again after a restart.
pub struct Doors {
    path: PathBuf,
    list: BTreeMap<String, Door>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Door {
    ip: Ipv4Addr,
    port: u16,
}

impl Doors {
    pub fn load(path: PathBuf) -> Doors {
        let list = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Doors { path, list }
    }

    pub fn heard(&mut self, device: &str, ip: Ipv4Addr, port: u16) {
        let d = Door { ip, port };
        // Through the cable or Bluetooth it seems to be this laptop, which says nothing about where it is.
        if ip.is_loopback() && !cfg!(test) && std::env::var_os("LINKAGENT_DRY_RUN").is_none() || self.list.get(device) == Some(&d) {
            return;
        }
        self.list.insert(device.into(), d);
        self.save();
    }

    /// Where a phone was last heard on the network.
    pub fn ip(&self, device: &str) -> Option<Ipv4Addr> {
        self.list.get(device).map(|d| d.ip)
    }

    pub fn forget(&mut self, known: impl Fn(&str) -> bool) {
        let n = self.list.len();
        self.list.retain(|id, _| known(id));
        if self.list.len() != n {
            self.save();
        }
    }

    fn save(&self) {
        let r = serde_json::to_vec(&self.list).map_err(Into::into).and_then(|b| crate::devices::replace(&self.path, &b));
        if let Err(e) = r {
            eprintln!("phones: {e}");
        }
    }

    /// Tells the phones where this laptop is, a few times, because a network that is just coming up loses some.
    pub fn knock(&self, id: &str, port: u16) {
        if self.list.is_empty() {
            return;
        }
        let word = format!("{KNOCK} {id} {port}");
        let to: Vec<SocketAddrV4> = self.list.values().map(|d| SocketAddrV4::new(d.ip, d.port)).collect();
        tokio::task::spawn_local(async move {
            for wait in [0, 1500, 4000, 9000] {
                sleep(Duration::from_millis(wait)).await;
                let mut to = to.clone();
                // This laptop may be a guest in the phone's own hotspot now, where the phone is the way out.
                if let Some(g) = gateway() {
                    to.extend(to.clone().iter().map(|d| SocketAddrV4::new(g, d.port())));
                }
                to.sort();
                to.dedup();
                if let Ok(s) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) {
                    for t in to {
                        let _ = s.send_to(word.as_bytes(), t);
                    }
                }
            }
        });
    }
}

/// The router, from the kernel's table: numbers in hexadecimal, lowest byte first.
pub fn gateway() -> Option<Ipv4Addr> {
    let table = std::fs::read_to_string("/proc/net/route").ok()?;
    route(&table)
}

fn route(table: &str) -> Option<Ipv4Addr> {
    table.lines().skip(1).find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        (f.get(1) == Some(&"00000000")).then(|| u32::from_str_radix(f.get(2)?, 16).ok()).flatten().map(|n| Ipv4Addr::from(n.swap_bytes()))
    })
}

/// Says `Moved` whenever this laptop gets another address.
pub async fn addresses_change(tx: mpsc::Sender<Msg>) {
    // SAFETY: a fresh descriptor, owned from here on, and an address of the size given.
    let fd = unsafe {
        let fd = libc::socket(libc::AF_NETLINK, libc::SOCK_RAW | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK, libc::NETLINK_ROUTE);
        if fd < 0 {
            return;
        }
        let fd = OwnedFd::from_raw_fd(fd);
        let mut a: libc::sockaddr_nl = std::mem::zeroed();
        a.nl_family = libc::AF_NETLINK as u16;
        a.nl_groups = libc::RTMGRP_IPV4_IFADDR as u32;
        if libc::bind(fd.as_raw_fd(), (&raw const a).cast(), std::mem::size_of_val(&a) as u32) != 0 {
            return;
        }
        fd
    };
    // SAFETY: the OwnedFd stays inside the AsyncFd and is never closed or swapped before it.
    let Ok(fd) = (unsafe { AsyncFd::register(fd) }) else { return };
    let mut was = addresses();
    loop {
        let Ok(mut g) = fd.readable().await else { return };
        let mut b = [0u8; 4096];
        // SAFETY: reads at most the buffer's size into it. What it says does not matter, only that something changed.
        while unsafe { libc::read(fd.get_ref().as_raw_fd(), b.as_mut_ptr().cast(), b.len()) } > 0 {}
        g.clear_ready();
        drop(g);
        // Several changes come together.
        sleep(Duration::from_millis(700)).await;
        let is = addresses();
        if is != was {
            was = is;
            if !was.is_empty() && tx.send(Msg::Moved).await.is_err() {
                return;
            }
        }
    }
}

const LOGIN: (&str, &str, &str) = ("org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager");

/// Says `Sleep(true)` right before the laptop goes to sleep, and `Sleep(false)` when it is back.
pub async fn sleeping(tx: mpsc::Sender<Msg>) {
    loop {
        let _ = watch_sleep(&tx).await;
        sleep(Duration::from_secs(60)).await;
        if tx.is_closed() {
            return;
        }
    }
}

/// Says when the laptop is plugged in or unplugged, for as long as the agent runs.
pub async fn mains_change(tx: mpsc::Sender<Msg>) {
    use futures_util::StreamExt;
    loop {
        let go = async {
            let c = crate::exec::connect(true).await?;
            let rule = MatchRule::builder().msg_type(Type::Signal).interface("org.freedesktop.DBus.Properties")?.member("PropertiesChanged")?;
            let mut s = MessageStream::for_match_rule(rule.path("/org/freedesktop/UPower")?.build(), &c, None).await?;
            while s.next().await.is_some() {
                if tx.send(Msg::Mains).await.is_err() {
                    return Ok(());
                }
            }
            Ok::<_, zbus::Error>(())
        };
        if let Err(e) = go.await {
            eprintln!("mains: {e}");
        }
        sleep(Duration::from_secs(30)).await;
    }
}

/// Says when something was copied, for as long as the agent runs. KDE leaves out what a password manager copies.
pub async fn copies(tx: mpsc::Sender<Msg>) {
    use futures_util::StreamExt;
    loop {
        let go = async {
            let c = crate::exec::connect(false).await?;
            let rule = MatchRule::builder().msg_type(Type::Signal).interface("org.kde.klipper.klipper")?.member("clipboardHistoryUpdated")?.build();
            let mut s = MessageStream::for_match_rule(rule, &c, None).await?;
            while s.next().await.is_some() {
                if tx.send(Msg::Copied).await.is_err() {
                    return Ok(());
                }
            }
            Ok::<_, zbus::Error>(())
        };
        if let Err(e) = go.await {
            eprintln!("clipboard: {e}");
        }
        sleep(Duration::from_secs(30)).await;
    }
}

async fn watch_sleep(tx: &mpsc::Sender<Msg>) -> zbus::Result<()> {
    use futures_util::StreamExt;
    let c = crate::exec::connect(true).await?;
    let rule = MatchRule::builder().msg_type(Type::Signal).interface(LOGIN.2)?.member("PrepareForSleep")?.build();
    let mut s = MessageStream::for_match_rule(rule, &c, None).await?;
    loop {
        // While this is held, the system waits up to five seconds for us before it sleeps.
        let args = ("sleep", "LinkAgent", "Tells the phone that the laptop goes to sleep", "delay");
        let m = c.call_method(Some(LOGIN.0), LOGIN.1, Some(LOGIN.2), "Inhibit", &args).await?;
        let mut held = Some(m.body().deserialize::<zbus::zvariant::OwnedFd>()?);
        loop {
            let Some(m) = s.next().await else { return Ok(()) };
            let down: bool = m?.body().deserialize()?;
            let _ = tx.send(Msg::Sleep(down)).await;
            if !down {
                break;
            }
            // The phones get it within a moment.
            sleep(Duration::from_millis(400)).await;
            held = None;
        }
        drop(held);
    }
}

/// Whether a device with USB debugging is on a cable, without starting anything: class 255, subclass 66, protocol 1.
pub fn on_cable(sys: &Path) -> bool {
    let Ok(dir) = std::fs::read_dir(sys.join("bus/usb/devices")) else { return false };
    dir.flatten().any(|d| {
        let is = |f: &str, v: &str| std::fs::read_to_string(d.path().join(f)).is_ok_and(|t| t.trim() == v);
        is("bInterfaceClass", "ff") && is("bInterfaceSubClass", "42") && is("bInterfaceProtocol", "01")
    })
}

/// Lets a phone on the cable reach this laptop as if the program ran on the phone itself. Needs USB debugging.
pub async fn cable(port: u16) -> bool {
    let port = format!("tcp:{port}");
    let mut c = std::process::Command::new("adb");
    c.args(["-d", "reverse", &port, &port]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    crate::exec::user_env(&mut c);
    let mut c = tokio::process::Command::from(c);
    c.kill_on_drop(true);
    matches!(tokio::time::timeout(Duration::from_secs(8), c.status()).await, Ok(Ok(s)) if s.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_router() {
        let t = "Iface\tDestination\tGateway \tFlags\nwlan0\t0002A8C0\t00000000\t0001\nwlan0\t00000000\t0102A8C0\t0003\n";
        assert_eq!(route(t), Some(Ipv4Addr::new(192, 168, 2, 1)));
        assert_eq!(route("Iface\tDestination\tGateway\n"), None);
    }

    #[test]
    fn notices_a_phone_on_the_cable() {
        let root = std::env::temp_dir().join(format!("linkagent-test-{}-usb", std::process::id()));
        let d = root.join("bus/usb/devices/1-2:1.1");
        std::fs::create_dir_all(&d).unwrap();
        for (f, v) in [("bInterfaceClass", "ff\n"), ("bInterfaceSubClass", "42\n"), ("bInterfaceProtocol", "00\n")] {
            std::fs::write(d.join(f), v).unwrap();
        }
        assert!(!on_cable(&root));
        std::fs::write(d.join("bInterfaceProtocol"), "01\n").unwrap();
        assert!(on_cable(&root));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn remembers_where_phones_are() {
        let f = std::env::temp_dir().join(format!("linkagent-test-{}-doors.json", std::process::id()));
        let mut d = Doors::load(f.clone());
        d.heard("a", Ipv4Addr::new(192, 168, 1, 8), 4000);
        d.heard("b", Ipv4Addr::new(192, 168, 1, 9), 4001);
        d.forget(|id| id == "a");
        let d = Doors::load(f.clone());
        assert_eq!(d.list.len(), 1);
        assert_eq!(d.list["a"], Door { ip: Ipv4Addr::new(192, 168, 1, 8), port: 4000 });
        std::fs::remove_file(f).unwrap();
    }
}
