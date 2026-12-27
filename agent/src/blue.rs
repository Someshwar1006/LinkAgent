//! A door for phones that are near but not on the same network. It carries the same encrypted connections over one
//! Bluetooth link: each piece has the number of its connection (one byte) and a length (two bytes) before it, and a
//! length of zero ends that connection.
use crate::lan::{Msg, Shared};
use futures_util::StreamExt;
use linkagent_core::BLUETOOTH;
use std::collections::HashMap;
use std::io;
use std::net::Ipv4Addr;
use std::os::fd::OwnedFd;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpSocket, UnixStream};
use tokio::sync::{mpsc, Mutex};
use tokio::time::sleep;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::{interface, message::Type, Connection, MatchRule, MessageStream};

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
/// "Audio Source": a device that plays its sound on others.
const SOURCE: &str = "0000110a-0000-1000-8000-00805f9b34fb";
/// "Hands-free Audio Gateway": what a phone offers to headsets.
const GATEWAY: &str = "0000111f-0000-1000-8000-00805f9b34fb";
/// There is one for each device whose music arrives here, or that hears ours.
const STREAM: &str = "org.bluez.MediaTransport1";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const PATH: &str = "/app/linkagent/bluetooth";
/// Small enough that a file does not hold up a short message for long.
const PIECE: usize = 4096;
/// How long the laptop answers a phone that wants to pair over Bluetooth.
const PAIR_FOR: Duration = Duration::from_secs(180);

/// A phone that sleeps answers late. Giving up earlier leaves BlueZ busy. The app itself waits for 20 seconds.
const REACH: Duration = Duration::from_secs(17);
/// Between two tries.
const PATIENCE: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 1200 });

/// What of the phone's sound was asked for here. The rest stays on the phone.
static MUSIC: AtomicBool = AtomicBool::new(false);
static CALL: AtomicBool = AtomicBool::new(false);

struct Door(mpsc::Sender<OwnedFd>);

/// What BlueZ calls when a phone connects.
#[interface(name = "org.bluez.Profile1")]
impl Door {
    fn release(&self) {}

    async fn new_connection(&self, _device: OwnedObjectPath, fd: zbus::zvariant::OwnedFd, _more: HashMap<String, OwnedValue>) {
        let _ = self.0.send(fd.into()).await;
    }

    fn request_disconnection(&self, _device: OwnedObjectPath) {}
}

/// Keeps the door open for as long as the agent runs. A laptop without Bluetooth has none, which is fine.
pub async fn serve(shared: Rc<Shared>, tx: mpsc::Sender<Msg>) {
    loop {
        if let Err(e) = open(&shared, &tx).await {
            if std::env::var_os("LINKAGENT_DEBUG").is_some() {
                eprintln!("bluetooth: {e}");
            }
        }
        if tx.send(Msg::Blue(String::new())).await.is_err() {
            return;
        }
        sleep(Duration::from_secs(120)).await;
    }
}

async fn open(shared: &Rc<Shared>, tx: &mpsc::Sender<Msg>) -> zbus::Result<()> {
    let c = crate::exec::connect(true).await?;
    let (dtx, mut doors) = mpsc::channel(4);
    c.object_server().at(PATH, Door(dtx)).await?;
    let rule = MatchRule::builder().msg_type(Type::Signal).interface("org.freedesktop.DBus")?.member("NameOwnerChanged")?;
    let mut owners = MessageStream::for_match_rule(rule.arg(0, BLUEZ)?.build(), &c, None).await?;
    let options = HashMap::from([
        ("Name", Value::from("LinkAgent")),
        ("Role", Value::from("server")),
        // Zero lets BlueZ choose a free one.
        ("Channel", Value::from(0u16)),
        // Who is there is proven by our own handshake.
        ("RequireAuthentication", Value::from(false)),
        ("RequireAuthorization", Value::from(false)),
    ]);
    let path = zbus::zvariant::ObjectPath::try_from(PATH)?;
    let args = (path, BLUETOOTH, options);
    c.call_method(Some(BLUEZ), "/org/bluez", Some("org.bluez.ProfileManager1"), "RegisterProfile", &args).await?;
    let (_, address) = adapter(&c).await?;
    let _ = tx.send(Msg::Blue(address)).await;
    loop {
        tokio::select! {
            Some(fd) = doors.recv() => {
                let shared = shared.clone();
                tokio::task::spawn_local(async move {
                    let link = std::os::unix::net::UnixStream::from(fd);
                    if link.set_nonblocking(true).is_ok() {
                        if let Ok(link) = UnixStream::from_std(link) {
                            let (r, w) = link.into_split();
                            let _ = carry(r, w, shared).await;
                        }
                    }
                });
            }
            // BlueZ stopped, and forgot about the door.
            m = owners.next() => {
                let gone = m.and_then(|m| m.ok()).and_then(|m| m.body().deserialize::<(String, String, String)>().ok());
                if gone.is_none_or(|(_, _, new)| new.is_empty()) {
                    return Err(io::Error::other("Bluetooth was restarted.").into());
                }
            }
        }
    }
}

type Objects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>;

async fn objects(c: &Connection) -> zbus::Result<Objects> {
    let m = c.call_method(Some(BLUEZ), "/", Some("org.freedesktop.DBus.ObjectManager"), "GetManagedObjects", &()).await?;
    m.body().deserialize()
}

/// The first Bluetooth radio and its address.
async fn adapter(c: &Connection) -> zbus::Result<(OwnedObjectPath, String)> {
    let all = objects(c).await?;
    let mut found: Vec<_> = all
        .into_iter()
        .filter_map(|(path, mut i)| {
            let address = String::try_from(i.get_mut(ADAPTER)?.remove("Address")?).ok()?;
            Some((path, address))
        })
        .collect();
    found.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
    found.into_iter().next().ok_or_else(|| io::Error::other("This laptop has no Bluetooth.").into())
}

/// Turns the laptop's radio on or off.
pub async fn power(on: bool) -> Result<(), String> {
    let bad = |e: zbus::Error| format!("Bluetooth on the laptop does not answer: {e}");
    let c = crate::exec::connect(true).await.map_err(bad)?;
    let (path, _) = adapter(&c).await.map_err(bad)?;
    c.call_method(Some(BLUEZ), &path, Some(PROPERTIES), "Set", &("org.bluez.Adapter1", "Powered", Value::from(on))).await.map(drop).map_err(bad)
}

/// Of the paired devices, the one that is the phone: the one with this name, or one that is connected, or any phone.
fn phone(all: Objects, name: &str) -> Option<(OwnedObjectPath, String)> {
    let text = |v: Option<&OwnedValue>| v.and_then(|v| v.downcast_ref::<String>().ok()).unwrap_or_default();
    let yes = |v: Option<&OwnedValue>| v.and_then(|v| v.downcast_ref::<bool>().ok()).unwrap_or(false);
    let l = all.into_iter().filter_map(|(path, i)| {
        let d = i.get(DEVICE)?;
        let plays = d.get("UUIDs").and_then(|v| Vec::<String>::try_from(v.try_clone().ok()?).ok()).is_some_and(|l| l.iter().any(|u| u == SOURCE));
        if !plays || !yes(d.get("Paired")) {
            return None;
        }
        let n = text(d.get("Alias"));
        // Another laptop can also play music, but it is no phone.
        let like = (!name.is_empty() && (n == name || text(d.get("Name")) == name), text(d.get("Icon")) == "phone", yes(d.get("Connected")));
        (like.0 || like.1).then_some((like, path, n))
    });
    l.max_by(|a, b| a.0.cmp(&b.0).then(b.1.as_str().cmp(a.1.as_str()))).map(|(_, p, n)| (p, n))
}

/// A paired phone takes this laptop for a speaker and a headset, connects to both as soon as it is near, and is silent
/// itself from then on. This gives it its sound back, unless somebody here or there asked for it.
pub async fn guard(shared: Rc<Shared>) {
    loop {
        if let Err(e) = watch(&shared).await {
            if std::env::var_os("LINKAGENT_DEBUG").is_some() {
                eprintln!("bluetooth sound: {e}");
            }
        }
        sleep(Duration::from_secs(120)).await;
    }
}

async fn watch(shared: &Rc<Shared>) -> zbus::Result<()> {
    let c = crate::exec::connect(true).await?;
    let rule = MatchRule::builder().msg_type(Type::Signal).sender(BLUEZ)?.build();
    let mut news = MessageStream::for_match_rule(rule, &c, None).await?;
    // The profiles come one after another, for some seconds after the phone itself.
    const LOOKS: [u64; 4] = [1, 3, 5, 8];
    let mut left: &[u64] = &LOOKS;
    loop {
        tokio::select! {
            m = news.next() => {
                let Some(m) = m else { return Ok(()) };
                let m = m?;
                let head = m.header();
                match head.member().map(|n| n.as_str()) {
                    Some("PropertiesChanged") => {
                        let body = m.body();
                        let Ok((of, new, _)) = body.deserialize::<(String, HashMap<String, Value>, Vec<String>)>() else { continue };
                        let Some(Value::Bool(here)) = new.get("Connected").filter(|_| of == DEVICE) else { continue };
                        let at = head.path().map(|p| p.to_string()).unwrap_or_default();
                        if !here && objects(&c).await.is_ok_and(|all| ours(&all, shared).iter().any(|(p, _)| p.as_str() == at)) {
                            // What was asked for ends with the connection.
                            MUSIC.store(false, Relaxed);
                            CALL.store(false, Relaxed);
                        }
                    }
                    Some("InterfacesAdded") => {}
                    _ => continue,
                }
                left = &LOOKS;
            }
            _ = sleep(Duration::from_secs(left.first().copied().unwrap_or(0))), if !left.is_empty() => {
                left = &left[1..];
                calm(&c, shared).await?;
                // What broke off on the way is over by now, and must not keep the next one out.
                if left.is_empty() {
                    let all = objects(&c).await?;
                    for (path, _) in ours(&all, shared) {
                        let is = |k: &str| all.get(&path).and_then(|i| i.get(DEVICE)?.get(k)?.downcast_ref::<bool>().ok()).unwrap_or(false);
                        if is("Paired") && !is("Connected") {
                            free(&c, &path).await;
                        }
                    }
                }
            }
        }
    }
}

/// The phones of LinkAgent that are connected over Bluetooth, and whether their music arrives here.
fn ours(all: &Objects, shared: &Rc<Shared>) -> Vec<(OwnedObjectPath, bool)> {
    let names: Vec<String> = shared.devices.borrow().list.iter().map(|d| d.name.clone()).collect();
    known(all, &names)
}

fn known(all: &Objects, names: &[String]) -> Vec<(OwnedObjectPath, bool)> {
    let text = |v: Option<&OwnedValue>| v.and_then(|v| v.downcast_ref::<String>().ok()).unwrap_or_default();
    let named = |d: &HashMap<String, OwnedValue>| names.iter().any(|n| !n.is_empty() && (text(d.get("Alias")) == *n || text(d.get("Name")) == *n));
    let plays = |path: &OwnedObjectPath| all.iter().any(|(p, i)| i.contains_key(STREAM) && p.as_str().starts_with(&format!("{}/", path.as_str())));
    all.iter().filter(|(_, i)| i.get(DEVICE).is_some_and(named)).map(|(p, _)| (p.clone(), plays(p))).collect()
}

async fn calm(c: &Connection, shared: &Rc<Shared>) -> zbus::Result<()> {
    let all = objects(c).await?;
    for (path, plays) in ours(&all, shared) {
        let here = all.get(&path).and_then(|i| i.get(DEVICE)?.get("Connected")?.downcast_ref::<bool>().ok()).unwrap_or(false);
        if plays && !MUSIC.load(Relaxed) {
            let _ = c.call_method(Some(BLUEZ), &path, Some(DEVICE), "DisconnectProfile", &(SOURCE,)).await;
            eprintln!("bluetooth: the phone's sound stays on the phone");
        }
        // Whether it is a headset right now is told nowhere, and ending what is not there does no harm.
        if here && !CALL.load(Relaxed) {
            let _ = c.call_method(Some(BLUEZ), &path, Some(DEVICE), "DisconnectProfile", &(GATEWAY,)).await;
        }
    }
    Ok(())
}

/// A call is over: the next one belongs to the phone again.
pub async fn spoken(shared: Rc<Shared>) {
    if CALL.swap(false, Relaxed) {
        if let Ok(c) = crate::exec::connect(true).await {
            let _ = calm(&c, &shared).await;
        }
    }
}

/// Plays the phone's sound here, as a Bluetooth speaker would, or ends that. Android asks nothing for it.
pub async fn tune(name: &str, on: bool) -> Result<String, String> {
    MUSIC.store(on, Relaxed);
    let r = switch(name, on).await;
    if r.is_err() {
        MUSIC.store(false, Relaxed);
    }
    r
}

/// BlueZ has two names for it.
fn is_busy(e: &zbus::Error) -> bool {
    matches!(e, zbus::Error::MethodError(n, m, _) if n.ends_with(".InProgress") || m.as_deref().is_some_and(|m| m.contains("connection-busy")))
}

/// Tries again while BlueZ is busy. An attempt that broke off can leave it busy for good, although nothing is connected:
/// then only `free` ends that.
async fn patient(ask: impl AsyncFn(&'static str) -> zbus::Result<()>, free: impl AsyncFn(), method: &'static str) -> zbus::Result<()> {
    for n in 0..6 {
        match ask(method).await {
            Err(e) if is_busy(&e) => {
                if n == 2 {
                    eprintln!("bluetooth: stuck, so it starts over");
                    free().await;
                }
                sleep(PATIENCE).await;
            }
            r => return r,
        }
    }
    Err(io::Error::other("Bluetooth stays busy.").into())
}

/// Ends every connection to one device, and every attempt at one.
async fn free(c: &Connection, path: &OwnedObjectPath) {
    let _ = c.call_method(Some(BLUEZ), path, Some(DEVICE), "Disconnect", &()).await;
}

async fn switch(name: &str, on: bool) -> Result<String, String> {
    let bad = |e: zbus::Error| format!("Bluetooth on the laptop does not answer: {e}");
    let c = crate::exec::connect_for(true, REACH).await.map_err(bad)?;
    let (path, name) = phone(objects(&c).await.map_err(bad)?, name)
        .ok_or("No phone is paired with this laptop over Bluetooth yet. In the app: Settings, then \"Bluetooth, for when there is no Wi-Fi\".")?;
    let all = patient(async |method| c.call_method(Some(BLUEZ), &path, Some(DEVICE), method, &(SOURCE,)).await.map(drop), async || free(&c, &path).await, if on { "ConnectProfile" } else { "DisconnectProfile" });
    let Ok(r) = tokio::time::timeout(REACH, all).await else {
        free(&c, &path).await;
        return Err(format!("{name} does not answer over Bluetooth."));
    };
    match r {
        Ok(_) => {}
        Err(zbus::Error::MethodError(n, ..)) if n.ends_with(".AlreadyConnected") || !on && n.ends_with(".NotConnected") => {}
        Err(e) => {
            eprintln!("bluetooth sound: {e}");
            return Err(format!("{name} is not in reach over Bluetooth, or its Bluetooth is off."));
        }
    }
    Ok(if on { format!("The sound of {name} plays on this laptop.") } else { format!("The sound of {name} is back on the phone.") })
}

/// Makes this laptop the phone's headset, so that a call can be spoken here.
pub async fn speak(name: &str) -> Result<(), String> {
    CALL.store(true, Relaxed);
    let r = headset(name).await;
    if r.is_err() {
        CALL.store(false, Relaxed);
    }
    r
}

async fn headset(name: &str) -> Result<(), String> {
    let bad = |e: zbus::Error| format!("Bluetooth on the laptop does not answer: {e}");
    let c = crate::exec::connect_for(true, REACH).await.map_err(bad)?;
    let (path, name) = phone(objects(&c).await.map_err(bad)?, name).ok_or("Your phone is not paired with this laptop over Bluetooth yet. In the app: Settings, then \"Bluetooth\".")?;
    let call = patient(async |method| c.call_method(Some(BLUEZ), &path, Some(DEVICE), method, &(GATEWAY,)).await.map(drop), async || free(&c, &path).await, "ConnectProfile");
    match tokio::time::timeout(REACH, call).await {
        Err(_) => {
            free(&c, &path).await;
            Err(format!("{name} does not answer over Bluetooth."))
        }
        Ok(Ok(_)) => Ok(()),
        Ok(Err(zbus::Error::MethodError(n, ..))) if n.ends_with(".AlreadyConnected") => Ok(()),
        Ok(Err(e)) => {
            eprintln!("bluetooth headset: {e}");
            Err(format!("{name} does not take this laptop as a headset. Its Bluetooth may be off, or \"Calls\" is switched off for the laptop in the phone's Bluetooth settings."))
        }
    }
}

/// Lets a new phone reach the laptop over Bluetooth for three minutes, so that the two can pair. After that, only
/// devices that are paired can, as before. Returns the laptop's address.
/// A phone asks for this only when it does not know the laptop any more, so an old pairing here is worthless, and as long
/// as it is there every new one fails.
pub async fn invite(name: &str) -> Result<String, String> {
    let bad = |e: zbus::Error| format!("Bluetooth on the laptop does not answer: {e}");
    let c = crate::exec::connect(true).await.map_err(bad)?;
    let (path, address) = adapter(&c).await.map_err(|_| "This laptop has no Bluetooth, or it is switched off.".to_string())?;
    let get = async |name: &str| -> zbus::Result<bool> {
        let m = c.call_method(Some(BLUEZ), &path, Some(PROPERTIES), "Get", &(ADAPTER, name)).await?;
        Ok(m.body().deserialize::<Value>()?.downcast::<bool>()?)
    };
    if !get("Powered").await.map_err(bad)? {
        return Err("Bluetooth is switched off on the laptop.".into());
    }
    if let Some(old) = objects(&c).await.ok().and_then(|all| stale(&all, name)) {
        eprintln!("bluetooth: the phone starts over, so its old pairing goes");
        let _ = c.call_method(Some(BLUEZ), &path, Some(ADAPTER), "RemoveDevice", &(&old,)).await;
    }
    if !get("Connectable").await.unwrap_or(true) {
        set(&c, &path, true).await.map_err(bad)?;
        let path = path.clone();
        tokio::task::spawn_local(async move {
            sleep(PAIR_FOR).await;
            let _ = set(&c, &path, false).await;
        });
    }
    Ok(address)
}

/// The one paired phone with exactly this name. With two of them nobody knows which is meant.
fn stale(all: &Objects, name: &str) -> Option<OwnedObjectPath> {
    let is = |d: &HashMap<String, OwnedValue>| {
        let text = |k: &str| d.get(k).and_then(|v| v.downcast_ref::<String>().ok()).unwrap_or_default();
        !name.is_empty() && text("Icon") == "phone" && (text("Alias") == name || text("Name") == name) && d.get("Paired").and_then(|v| v.downcast_ref::<bool>().ok()) == Some(true)
    };
    let mut l = all.iter().filter(|(_, i)| i.get(DEVICE).is_some_and(is)).map(|(p, _)| p.clone());
    l.next().filter(|_| l.next().is_none())
}

async fn set(c: &Connection, path: &OwnedObjectPath, on: bool) -> zbus::Result<()> {
    c.call_method(Some(BLUEZ), path, Some(PROPERTIES), "Set", &(ADAPTER, "Connectable", Value::from(on))).await.map(|_| ())
}

async fn piece<W: AsyncWrite + Unpin>(w: &Mutex<W>, n: u8, data: &[u8]) -> io::Result<()> {
    let mut b = Vec::with_capacity(3 + data.len());
    b.push(n);
    b.extend((data.len() as u16).to_be_bytes());
    b.extend(data);
    w.lock().await.write_all(&b).await
}

/// Passes on what comes over one link until it breaks.
async fn carry<R, W>(mut r: R, w: W, shared: Rc<Shared>) -> io::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin + 'static,
{
    let w = Rc::new(Mutex::new(w));
    let mut open: HashMap<u8, OwnedWriteHalf> = HashMap::new();
    let mut tasks = tokio::task::JoinSet::new();
    loop {
        let n = r.read_u8().await?;
        let mut data = vec![0; r.read_u16().await? as usize];
        r.read_exact(&mut data).await?;
        while tasks.try_join_next().is_some() {}
        if data.is_empty() {
            open.remove(&n);
            continue;
        }
        if let std::collections::hash_map::Entry::Vacant(e) = open.entry(n) {
            // Its port is known before it connects, so that the listener can tell where it comes from.
            let s = TcpSocket::new_v4()?;
            s.bind((Ipv4Addr::LOCALHOST, 0).into())?;
            let from = s.local_addr()?.port();
            shared.blue.borrow_mut().insert(from);
            match s.connect((Ipv4Addr::LOCALHOST, shared.port.get()).into()).await {
                Ok(s) => {
                    let (tr, tw) = s.into_split();
                    e.insert(tw);
                    tasks.spawn_local(back(tr, n, w.clone(), shared.clone(), from));
                }
                Err(_) => {
                    shared.blue.borrow_mut().remove(&from);
                    piece(&w, n, &[]).await?;
                    continue;
                }
            }
        }
        if let Some(t) = open.get_mut(&n) {
            if t.write_all(&data).await.is_err() {
                open.remove(&n);
            }
        }
    }
}

/// The other direction of one connection.
async fn back<W: AsyncWrite + Unpin>(mut r: OwnedReadHalf, n: u8, w: Rc<Mutex<W>>, shared: Rc<Shared>, from: u16) {
    struct Known(Rc<Shared>, u16);
    impl Drop for Known {
        fn drop(&mut self) {
            self.0.blue.borrow_mut().remove(&self.1);
        }
    }
    let _known = Known(shared, from);
    let mut b = vec![0; PIECE];
    loop {
        match r.read(&mut b).await {
            Ok(k) if k > 0 => {
                if piece(&w, n, &b[..k]).await.is_err() {
                    return;
                }
            }
            _ => {
                let _ = piece(&w, n, &[]).await;
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::Devices;
    use crate::lan::{Config, Lan};
    use crate::paths::Paths;
    use std::cell::RefCell;
    use tokio::net::TcpListener;

    /// Two connections at the same time over one link, and what happens when one of them ends.
    #[test]
    fn which_is_the_phone() {
        let dev = |alias: &str, icon: &str, paired: bool, uuids: &[&str]| {
            let v = |v: Value<'static>| OwnedValue::try_from(v).unwrap();
            let l: Vec<String> = uuids.iter().map(|u| u.to_string()).collect();
            let d = HashMap::from([("Alias".to_string(), v(alias.to_string().into())), ("Icon".into(), v(icon.to_string().into())), ("Paired".into(), v(paired.into())), ("UUIDs".into(), v(l.into()))]);
            HashMap::from([(DEVICE.to_string(), d)])
        };
        let all = || {
            let l = [("a", dev("My buds", "audio-headset", true, &["0000110b-0000-1000-8000-00805f9b34fb"])), ("b", dev("Old laptop", "computer", true, &[SOURCE])), ("c", dev("Tab", "phone", true, &[SOURCE])), ("d", dev("Note", "phone", true, &[SOURCE])), ("e", dev("Stranger", "phone", false, &[SOURCE]))];
            l.into_iter().map(|(p, d)| (OwnedObjectPath::try_from(format!("/{p}")).unwrap(), d)).collect::<Objects>()
        };
        assert_eq!(phone(all(), "Note").unwrap().1, "Note");
        // Only that phone's old pairing goes, and none if two have the name.
        assert_eq!(stale(&all(), "Note").unwrap().as_str(), "/d");
        assert!(["", "My buds", "Old laptop", "Stranger", "Nobody"].iter().all(|n| stale(&all(), n).is_none()));
        let mut two = all();
        two.insert(OwnedObjectPath::try_from("/f").unwrap(), dev("Note", "phone", true, &[SOURCE]));
        assert!(stale(&two, "Note").is_none());
        // Only a phone of LinkAgent is told to keep its sound, never headphones or somebody else's phone.
        let mut l = all();
        let stream = |p: &str| (OwnedObjectPath::try_from(p).unwrap(), HashMap::from([(STREAM.to_string(), HashMap::new())]));
        l.extend([stream("/a/fd0"), stream("/c/fd1")]);
        let mine = |l: &Objects, n: &str| known(l, &[n.to_string()]).into_iter().map(|(p, on)| (p.to_string(), on)).collect::<Vec<_>>();
        assert_eq!(mine(&l, "Note"), [("/d".to_string(), false)]);
        l.extend([stream("/d/sep1/fd0")]);
        assert_eq!(mine(&l, "Note"), [("/d".to_string(), true)]);
        assert!(mine(&l, "").is_empty() && mine(&l, "Nobody").is_empty());
        assert_eq!(phone(all(), "").unwrap().1, "Tab");
        assert_eq!(phone(all(), "Old laptop").unwrap().1, "Old laptop");
        assert!(phone(all().into_iter().filter(|(p, _)| ["/a", "/b", "/e"].contains(&p.as_str())).collect(), "").is_none());
    }

    #[test]
    fn a_stuck_bluetooth_is_freed() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let error = |name: &'static str, text: Option<&str>| zbus::Error::MethodError(name.try_into().unwrap(), text.map(Into::into), zbus::Message::method_call("/", "X").unwrap().build(&()).unwrap());
        let busy = || error("org.bluez.Error.Failed", Some("br-connection-busy"));
        assert!(is_busy(&error("org.bluez.Error.InProgress", None)) && !is_busy(&error("org.bluez.Error.Failed", Some("br-connection-page-timeout"))));
        // How many tries it takes, and how often it was freed: busy for a moment, stuck until freed, stuck for good.
        for (until, helps, tries, freed, ok) in [(1, false, 2, 0, true), (99, true, 4, 1, true), (99, false, 6, 1, false)] {
            let (n, f) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
            let ask = async |_| {
                n.set(n.get() + 1);
                if n.get() > until || helps && f.get() > 0 { Ok(()) } else { Err(busy()) }
            };
            let r = rt.block_on(patient(ask, async || f.set(f.get() + 1), "ConnectProfile"));
            assert_eq!((n.get(), f.get(), r.is_ok()), (tries, freed, ok));
        }
    }

    #[test]
    fn carries_several_connections() {
        let root = std::env::temp_dir().join(format!("linkagent-test-{}-blue", std::process::id()));
        for d in ["data", "logs"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        tokio::task::LocalSet::new().block_on(&rt, async {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let paths = Paths { root: root.clone() };
            let devices = Rc::new(RefCell::new(Devices::load(&root.join("data")).unwrap()));
            let config = Config { lan_port: l.local_addr().unwrap().port(), ..Default::default() };
            let shared = Lan::new(&paths, &config, devices, None).unwrap().shared;
            let (phone, laptop) = UnixStream::pair().unwrap();
            let (r, w) = laptop.into_split();
            let s = shared.clone();
            let link = tokio::task::spawn_local(async move { carry(r, w, s).await });
            let (mut r, w) = phone.into_split();
            let w = Mutex::new(w);
            piece(&w, 1, b"one").await.unwrap();
            let (mut a, from) = l.accept().await.unwrap();
            assert!(shared.blue.borrow().contains(&from.port()));
            piece(&w, 2, b"two").await.unwrap();
            let (mut b, _) = l.accept().await.unwrap();
            let mut t = [0; 3];
            b.read_exact(&mut t).await.unwrap();
            assert_eq!(&t, b"two");
            a.read_exact(&mut t).await.unwrap();
            assert_eq!(&t, b"one");
            let mut frame = async || {
                let n = r.read_u8().await.unwrap();
                let mut d = vec![0; r.read_u16().await.unwrap() as usize];
                r.read_exact(&mut d).await.unwrap();
                (n, d)
            };
            b.write_all(b"back").await.unwrap();
            assert_eq!(frame().await, (2, b"back".to_vec()));
            // Ended on the laptop, then on the phone.
            drop(b);
            assert_eq!(frame().await, (2, vec![]));
            piece(&w, 1, &[]).await.unwrap();
            assert_eq!(a.read(&mut t).await.unwrap(), 0);
            drop(a);
            assert_eq!(frame().await, (1, vec![]));
            assert!(shared.blue.borrow().is_empty());
            drop((w, r));
            assert!(link.await.unwrap().is_err());
        });
        std::fs::remove_dir_all(root).unwrap();
    }
}
