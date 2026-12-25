//! A live picture of this screen for a phone, and the phone as this laptop's mouse and keyboard. Both go through the
//! desktop's own portal, which asks the user once and shows in the tray when it is in use.
use crate::exec::{user_env, Res};
use crate::lan::{recv, send, tell};
use linkagent_core::{Channel, Input, ToPhone, VIDEO, VIDEO_END};
use std::collections::HashMap;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio::process::Child;
use tokio::sync::mpsc;
use tokio::time::timeout;
use zbus::zvariant::{as_value, ObjectPath, OwnedObjectPath, Type, Value};
use zbus::{message::Flags, message::Type as Kind, Connection, MatchRule, Message, MessageStream};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const AT: &str = "/org/freedesktop/portal/desktop";
const REMOTE: &str = "org.freedesktop.portal.RemoteDesktop";
const CAST: &str = "org.freedesktop.portal.ScreenCast";
/// How long the user has for the portal's question.
const DECIDE: Duration = Duration::from_secs(90);
const PIECE: usize = 60_000;
/// No picture is this big. More means that the encoder's output was misread.
const MAX_UNIT: usize = 8_000_000;
/// GStreamer's own header before each piece of its output.
const HEAD: usize = 62;

type Options<'a> = HashMap<&'a str, Value<'a>>;

#[derive(serde::Deserialize, Type, Debug, Default)]
#[zvariant(signature = "dict")]
struct Place {
    #[serde(default, with = "as_value::optional")]
    size: Option<(i32, i32)>,
    #[serde(default, with = "as_value::optional")]
    position: Option<(i32, i32)>,
}

#[derive(serde::Deserialize, Type, Debug, Default)]
#[zvariant(signature = "dict")]
struct Answer {
    #[serde(default, with = "as_value::optional")]
    session_handle: Option<String>,
    #[serde(default, with = "as_value::optional")]
    restore_token: Option<String>,
    #[serde(default, with = "as_value::optional")]
    streams: Option<Vec<(u32, Place)>>,
}

#[derive(Debug, Clone, PartialEq)]
struct Stream {
    node: u32,
    name: String,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

pub struct Session {
    /// None in a dry run.
    bus: Option<(Connection, OwnedObjectPath)>,
    streams: Vec<Stream>,
    now: usize,
    /// What is pressed and has to be let go in the end.
    held: Vec<(bool, i32)>,
}

/// Calls a method of the portal and waits for what the user or the portal decides.
async fn request<B: serde::Serialize + zbus::zvariant::DynamicType>(bus: &Connection, part: &str, method: &str, token: &str, body: &B, wait: Duration) -> Res<Answer> {
    let me = bus.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
    let go = async {
        let rule = MatchRule::builder().msg_type(Kind::Signal).interface("org.freedesktop.portal.Request")?.member("Response")?;
        let rule = rule.path(format!("{AT}/request/{me}/{token}"))?.build();
        let mut s = MessageStream::for_match_rule(rule, bus, Some(4)).await?;
        bus.call_method(Some(PORTAL), AT, Some(part), method, body).await?;
        use futures_util::StreamExt;
        let m = s.next().await.ok_or(zbus::Error::InvalidReply)??;
        m.body().deserialize::<(u32, Answer)>()
    };
    match timeout(wait, go).await {
        Err(_) => Err("Nobody allowed it on the laptop in time. Its screen has the question \"Remote control\".".into()),
        Ok(Err(e)) => Err(format!("The desktop did not allow it: {e}")),
        Ok(Ok((0, a))) => Ok(a),
        Ok(Ok((1, _))) => Err("It was not allowed on the laptop.".into()),
        Ok(Ok(_)) => Err("The desktop ended the question.".into()),
    }
}

fn token_file(root: &Path) -> PathBuf {
    root.join("data/live.token")
}

/// Whether the user has allowed it before, so that nothing will be asked.
fn allowed_before(root: &Path) -> bool {
    std::fs::metadata(token_file(root)).is_ok_and(|m| m.len() > 0)
}

impl Session {
    fn pretend() -> Session {
        let one = |node, name: &str, x| Stream { node, name: name.into(), x, y: 0, w: 1920, h: 1080 };
        Session { bus: None, streams: vec![one(1, "Laptop", 0), one(2, "Monitor", 1920)], now: 0, held: Vec::new() }
    }

    /// `names` are the monitors with their places on the desktop.
    async fn open(root: &Path, names: &[(String, i32, i32)]) -> Res<Session> {
        let bus = crate::exec::connect(false).await.map_err(|e| format!("The desktop does not answer: {e}"))?;
        let quick = Duration::from_secs(8);
        let make = HashMap::from([("handle_token", Value::from("la1")), ("session_handle_token", Value::from("la"))]);
        let a = request(&bus, REMOTE, "CreateSession", "la1", &(make,), quick).await?;
        let path = a.session_handle.and_then(|p| OwnedObjectPath::try_from(p).ok()).ok_or("The desktop gave no session.")?;
        let mut s = Session { bus: Some((bus.clone(), path.clone())), streams: Vec::new(), now: 0, held: Vec::new() };
        let old = std::fs::read_to_string(token_file(root)).unwrap_or_default();
        // The mouse and the keyboard, until the user takes it back.
        let mut o: Options = HashMap::from([("handle_token", "la2".into()), ("types", 3u32.into()), ("persist_mode", 2u32.into())]);
        if !old.is_empty() {
            o.insert("restore_token", old.as_str().into());
        }
        request(&bus, REMOTE, "SelectDevices", "la2", &(&path, o), quick).await?;
        // All monitors, with the mouse pointer in the picture.
        let o: Options = HashMap::from([("handle_token", "la3".into()), ("types", 1u32.into()), ("multiple", true.into()), ("cursor_mode", 2u32.into())]);
        request(&bus, CAST, "SelectSources", "la3", &(&path, o), quick).await?;
        let o: Options = HashMap::from([("handle_token", "la4".into())]);
        let a = request(&bus, REMOTE, "Start", "la4", &(&path, "", o), DECIDE).await;
        let a = match a {
            Ok(a) => a,
            Err(e) => {
                s.close().await;
                return Err(e);
            }
        };
        if let Some(t) = a.restore_token {
            if let Err(e) = crate::paths::replace(&token_file(root), t.as_bytes()) {
                eprintln!("live: {e}");
            }
        }
        for (i, (node, p)) in a.streams.unwrap_or_default().into_iter().enumerate() {
            let ((x, y), (w, h)) = (p.position.unwrap_or_default(), p.size.unwrap_or((1920, 1080)));
            let name = names.iter().find(|n| (n.1, n.2) == (x, y)).map_or_else(|| format!("Screen {}", i + 1), |n| n.0.clone());
            s.streams.push(Stream { node, name, x, y, w, h });
        }
        if s.streams.is_empty() {
            s.close().await;
            return Err("No screen was chosen on the laptop.".into());
        }
        s.streams.sort_by_key(|s| (s.x, s.y));
        Ok(s)
    }

    fn choose(&mut self, name: &str) -> bool {
        let Some(i) = self.streams.iter().position(|s| s.name == name) else { return false };
        std::mem::replace(&mut self.now, i) != i
    }

    fn shown(&self) -> &Stream {
        &self.streams[self.now]
    }

    fn describe(&self) -> ToPhone {
        let s = self.shown();
        ToPhone::Live { screens: self.streams.iter().map(|s| s.name.clone()).collect(), shown: s.name.clone(), w: s.w as u32, h: s.h as u32, asking: false }
    }

    /// Without waiting for an answer, or a finger would leave the pointer behind.
    async fn notify<B: serde::Serialize + zbus::zvariant::DynamicType>(&self, method: &str, body: &B) {
        let Some((bus, _)) = &self.bus else { return };
        let go = async {
            let b = Message::method_call(AT, method)?.destination(PORTAL)?.interface(REMOTE)?.with_flags(Flags::NoReplyExpected)?;
            bus.send(&b.build(body)?).await
        };
        if let Err(e) = go.await {
            eprintln!("live: {method}: {e}");
        }
    }

    fn path(&self) -> ObjectPath<'_> {
        self.bus.as_ref().map_or_else(|| ObjectPath::from_static_str_unchecked("/"), |b| b.1.as_ref())
    }

    async fn press(&mut self, key: bool, code: i32, down: bool) {
        self.held.retain(|h| *h != (key, code));
        if down {
            self.held.push((key, code));
        }
        let what = if key { "NotifyKeyboardKeysym" } else { "NotifyPointerButton" };
        self.notify(what, &(self.path(), Options::new(), code, down as u32)).await;
    }

    async fn act(&mut self, i: Input) {
        if self.bus.is_none() {
            println!("[dry run] {i:?}");
        }
        match i {
            Input::To { x, y } => {
                let s = self.shown();
                let at = |v: f32, most: i32| (v.clamp(0.0, 1.0) as f64 * most as f64).min(most as f64 - 1.0);
                self.notify("NotifyPointerMotionAbsolute", &(self.path(), Options::new(), s.node, at(x, s.w), at(y, s.h))).await;
            }
            Input::By { x, y } => self.notify("NotifyPointerMotion", &(self.path(), Options::new(), x as f64, y as f64)).await,
            Input::Scroll { x, y } => self.notify("NotifyPointerAxis", &(self.path(), Options::new(), x as f64, y as f64)).await,
            Input::Button { n, down } => {
                let code = match n {
                    1 => 272,
                    2 => 274,
                    3 => 273,
                    _ => return,
                };
                self.press(false, code, down).await;
            }
            Input::Text { s } => {
                for c in s.chars().take(2000) {
                    if let Some(k) = letter(c) {
                        self.press(true, k, true).await;
                        self.press(true, k, false).await;
                    }
                }
            }
            Input::Key { name } => {
                let keys: Option<Vec<i32>> = name.split('+').map(key).collect();
                let Some(keys) = keys.filter(|k| k.len() <= 4) else { return };
                for k in &keys {
                    self.press(true, *k, true).await;
                }
                for k in keys.iter().rev() {
                    self.press(true, *k, false).await;
                }
            }
            Input::Screen { .. } | Input::End => {}
        }
    }

    async fn close(&mut self) {
        for (key, code) in std::mem::take(&mut self.held) {
            self.press(key, code, false).await;
        }
        if let Some((bus, path)) = &self.bus {
            let _ = bus.call_method(Some(PORTAL), path, Some("org.freedesktop.portal.Session"), "Close", &()).await;
        }
    }
}

/// The number that X gave this letter, and that Wayland still uses.
fn letter(c: char) -> Option<i32> {
    match c {
        '\n' => Some(0xff0d),
        '\t' => Some(0xff09),
        ' '..='~' | '\u{a0}'..='\u{ff}' => Some(c as i32),
        c if c.is_control() => None,
        c => Some(0x0100_0000 | c as i32),
    }
}

fn key(name: &str) -> Option<i32> {
    Some(match name {
        "enter" => 0xff0d,
        "backspace" => 0xff08,
        "tab" => 0xff09,
        "escape" => 0xff1b,
        "delete" => 0xffff,
        "home" => 0xff50,
        "left" => 0xff51,
        "up" => 0xff52,
        "right" => 0xff53,
        "down" => 0xff54,
        "pageup" => 0xff55,
        "pagedown" => 0xff56,
        "end" => 0xff57,
        "shift" => 0xffe1,
        "ctrl" => 0xffe3,
        "alt" => 0xffe9,
        "super" => 0xffeb,
        "f5" => 0xffc2,
        "f11" => 0xffc8,
        "space" => 0x20,
        _ => {
            let mut c = name.chars();
            return c.next().filter(|x| x.is_ascii_graphic() && c.next().is_none()).map(|x| x as i32);
        }
    })
}

/// The picture, encoded by the graphics chip in the processor if it can, so that it costs next to nothing.
struct Video {
    units: mpsc::Receiver<Vec<u8>>,
    _child: Option<Child>,
}

const ENCODERS: [&str; 2] = [
    "vapostproc ! video/x-raw(memory:VAMemory),format=NV12,width=WIDE,height=HIGH ! vah264enc rate-control=vbr bitrate=8000 key-int-max=90 b-frames=0 ref-frames=1 target-usage=6",
    "videoconvertscale ! video/x-raw,format=I420,width=WIDE,height=HIGH ! x264enc tune=zerolatency speed-preset=ultrafast bitrate=5000 key-int-max=90",
];

/// No larger than a phone can show, in even numbers.
fn fitting(w: i32, h: i32) -> (i32, i32) {
    let by = (1920.0 / w.max(h) as f32).min(1.0);
    let even = |n: i32| ((n as f32 * by / 2.0).round() as i32 * 2).max(2);
    (even(w), even(h))
}

impl Video {
    fn pretend() -> Video {
        let (tx, units) = mpsc::channel(2);
        tokio::task::spawn_local(async move {
            for n in 0u8.. {
                // The second one is so big that it takes several frames.
                let unit = vec![n; if n == 1 { 150_000 } else { 900 }];
                if tx.send(unit).await.is_err() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        });
        Video { units, _child: None }
    }

    async fn start(s: &Session, encoder: &str) -> Res<Video> {
        let Some((bus, path)) = &s.bus else { return Ok(Video::pretend()) };
        let m = bus.call_method(Some(PORTAL), AT, Some(CAST), "OpenPipeWireRemote", &(path, Options::new())).await;
        let fd: OwnedFd = m.and_then(|m| m.body().deserialize::<zbus::zvariant::OwnedFd>()).map_err(|e| format!("The desktop gave no picture: {e}"))?.into();
        let (w, h) = fitting(s.shown().w, s.shown().h);
        let encoder = encoder.replace("WIDE", &w.to_string()).replace("HIGH", &h.to_string());
        let line = format!(
            "pipewiresrc fd=3 path={} do-timestamp=true keepalive-time=500 ! videorate drop-only=true max-rate=40 ! queue leaky=downstream max-size-buffers=1 ! {encoder} ! h264parse config-interval=-1 ! video/x-h264,stream-format=byte-stream,alignment=au ! gdppay ! fdsink fd=1 sync=false",
            s.shown().node
        );
        let mut c = std::process::Command::new("gst-launch-1.0");
        c.arg("-q").args(line.split(' ')).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        user_env(&mut c);
        let raw = fd.as_raw_fd();
        // SAFETY: dup2 and fcntl may be called between fork and exec, and touch nothing but this descriptor.
        unsafe {
            std::os::unix::process::CommandExt::pre_exec(&mut c, move || {
                let ok = if raw == 3 { libc::fcntl(3, libc::F_SETFD, 0) } else { libc::dup2(raw, 3) };
                if ok < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
            });
        }
        let mut child = tokio::process::Command::from(c).kill_on_drop(true).spawn().map_err(|e| format!("The laptop needs GStreamer for this: {e}"))?;
        let mut out = child.stdout.take().ok_or("No output.")?;
        let (tx, units) = mpsc::channel(2);
        tokio::task::spawn_local(async move {
            let mut head = [0u8; HEAD];
            while out.read_exact(&mut head).await.is_ok() {
                let Some((data, len)) = unpack(&head) else { break };
                let mut b = vec![0; len];
                if out.read_exact(&mut b).await.is_err() {
                    break;
                }
                if data && !b.is_empty() && tx.send(b).await.is_err() {
                    break;
                }
            }
        });
        Ok(Video { units, _child: Some(child) })
    }
}

/// Whether a picture follows this header, and how many bytes do.
fn unpack(h: &[u8; HEAD]) -> Option<(bool, usize)> {
    let kind = u16::from_be_bytes([h[4], h[5]]);
    let len = u32::from_be_bytes([h[6], h[7], h[8], h[9]]) as usize;
    (h[0] <= 1 && len <= MAX_UNIT).then_some((kind == 1, len))
}

/// What the phone wants to see and do.
pub struct Wanted {
    pub screen: String,
    /// Without a picture the phone is only a mouse and a keyboard.
    pub picture: bool,
}

/// Runs until either side ends it. Returns how it ended.
pub async fn serve(s: &mut TcpStream, ch: &mut Channel, root: &Path, dry: bool, names: &[(String, i32, i32)], want: Wanted, known: impl Fn() -> bool) -> String {
    let _ = s.set_nodelay(true);
    let mut ses = if dry {
        Session::pretend()
    } else {
        if !allowed_before(root) {
            let m = ToPhone::Live { screens: Vec::new(), shown: String::new(), w: 0, h: 0, asking: true };
            if tell(s, ch, &m).await.is_err() {
                return "The connection to the phone was lost.".into();
            }
        }
        match Session::open(root, names).await {
            Ok(s) => s,
            Err(e) => {
                let _ = tell(s, ch, &ToPhone::Result { id: String::new(), ok: false, msg: e.clone(), ask: None }).await;
                return e;
            }
        }
    };
    ses.choose(&want.screen);
    let (ok, why) = run(s, ch, &mut ses, want.picture, known).await;
    ses.close().await;
    if !ok {
        let _ = timeout(Duration::from_secs(3), tell(s, ch, &ToPhone::Result { id: String::new(), ok, msg: why.clone(), ask: None })).await;
    }
    why
}

async fn run(s: &mut TcpStream, ch: &mut Channel, ses: &mut Session, picture: bool, known: impl Fn() -> bool) -> (bool, String) {
    let lost = || (true, "The connection to the phone was lost.".to_string());
    if tell(s, ch, &ses.describe()).await.is_err() {
        return lost();
    }
    let mut which = 0;
    let mut video = match picture {
        false => None,
        true => match Video::start(ses, ENCODERS[0]).await {
            Ok(v) => Some(v),
            Err(e) => return (false, e),
        },
    };
    let mut any = false;
    let (mut r, mut w) = s.split();
    // Reading in a place of its own: half a frame must not get lost when a picture comes in between.
    let (tx, mut frames) = mpsc::channel::<Vec<u8>>(32);
    let read = async move {
        while let Ok(f) = recv(&mut r).await {
            if tx.send(f).await.is_err() {
                break;
            }
        }
        drop(tx);
        std::future::pending::<()>().await
    };
    tokio::pin!(read);
    loop {
        let unit = async {
            match &mut video {
                Some(v) => v.units.recv().await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = &mut read => {}
            f = frames.recv() => {
                let Some(f) = f else { return lost() };
                let i = match ch.open::<Input>(&f) {
                    Ok(i) => i,
                    Err(_) => return (false, "The connection to the phone was damaged.".into()),
                };
                if !known() {
                    return (false, "This phone was removed.".into());
                }
                match i {
                    Input::End => return (true, "Ended on the phone.".into()),
                    Input::Screen { name } => {
                        if ses.choose(&name) && picture {
                            video = match Video::start(ses, ENCODERS[which]).await {
                                Ok(v) => Some(v),
                                Err(e) => return (false, e),
                            };
                        }
                        let Ok(b) = ch.seal(&ses.describe()) else { return lost() };
                        if send(&mut w, &b).await.is_err() {
                            return lost();
                        }
                    }
                    i => ses.act(i).await,
                }
            }
            u = unit => {
                let Some(u) = u else {
                    // The graphics chip could not do it, or the user has ended it in the tray.
                    if any || which + 1 == ENCODERS.len() {
                        return (false, "The laptop stopped showing its screen.".into());
                    }
                    which += 1;
                    video = match Video::start(ses, ENCODERS[which]).await {
                        Ok(v) => Some(v),
                        Err(e) => return (false, e),
                    };
                    continue;
                };
                any = true;
                if !known() {
                    return (false, "This phone was removed.".into());
                }
                let last = u.len().div_ceil(PIECE) - 1;
                for (n, p) in u.chunks(PIECE).enumerate() {
                    let mut plain = Vec::with_capacity(p.len() + 1);
                    plain.push(if n == last { VIDEO_END } else { VIDEO });
                    plain.extend_from_slice(p);
                    let Ok(b) = ch.seal_raw(&plain) else { return lost() };
                    if !matches!(timeout(Duration::from_secs(5), send(&mut w, &b)).await, Ok(Ok(()))) {
                        return lost();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_and_keys() {
        assert_eq!((letter('a'), letter('é'), letter('\n'), letter('न')), (Some(97), Some(0xe9), Some(0xff0d), Some(0x0100_0928)));
        assert_eq!(letter('\u{7}'), None);
        assert_eq!("ctrl+c".split('+').map(key).collect::<Option<Vec<_>>>(), Some(vec![0xffe3, 99]));
        assert_eq!(key("nonsense"), None);
    }

    #[test]
    fn sizes() {
        assert_eq!(fitting(1920, 1080), (1920, 1080));
        assert_eq!(fitting(3840, 2160), (1920, 1080));
        assert_eq!(fitting(1366, 768), (1366, 768));
        assert_eq!(fitting(1951, 1097), (1920, 1080));
    }

    #[test]
    fn heads() {
        let mut h = [0u8; HEAD];
        h[0] = 1;
        h[5] = 1;
        h[8] = 2;
        assert_eq!(unpack(&h), Some((true, 512)));
        h[5] = 2;
        assert_eq!(unpack(&h), Some((false, 512)));
        h[6] = 200;
        assert_eq!(unpack(&h), None);
    }
}
