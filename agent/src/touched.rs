//! Whether somebody really pressed or moved something on this laptop. The desktop tells it over Wayland, and only that:
//! never which key or where. "Lights out" needs it, because screens also come on by themselves, for example when a monitor
//! that sleeps deeply reports itself anew.
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

/// After this long without a key or a movement the desktop says that nobody is there, if every moment counts.
pub const STILL: Duration = Duration::from_millis(500);

const DISPLAY: u32 = 1;
const REGISTRY: u32 = 2;
const LISTED: u32 = 3;
const SEAT: u32 = 4;
const NOTIFIER: u32 = 5;
const NOTICE: u32 = 6;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Last {
    Now,
    At(Instant),
    Never,
}

pub struct Touched {
    last: Rc<Cell<Last>>,
    still: tokio::sync::watch::Receiver<bool>,
    reader: tokio::task::JoinHandle<()>,
}

impl Drop for Touched {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

impl Touched {
    /// Nothing if this desktop cannot tell. Nobody is there after `still` without a sign.
    pub async fn watch(still: Duration) -> Option<Self> {
        let name = PathBuf::from(std::env::var_os("WAYLAND_DISPLAY").unwrap_or("wayland-0".into()));
        let path = if name.is_absolute() { name } else { PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(name) };
        let link = UnixStream::connect(path).await.ok()?;
        tokio::time::timeout(Duration::from_secs(3), Self::over(link, still)).await.ok()?
    }

    async fn over(mut link: UnixStream, still: Duration) -> Option<Self> {
        link.write_all(&[message(DISPLAY, 1, &[Arg::N(REGISTRY)]), message(DISPLAY, 0, &[Arg::N(LISTED)])].concat()).await.ok()?;
        let (mut seat, mut notifier) = (None, None);
        loop {
            let (from, what, body) = next(&mut link).await?;
            match (from, what) {
                (DISPLAY, 0) => return None,
                (REGISTRY, 0) => {
                    let (id, kind, version) = global(&body)?;
                    match kind.as_str() {
                        "wl_seat" if seat.is_none() => seat = Some(id),
                        // The second version also listens while a program keeps the screens from going off.
                        "ext_idle_notifier_v1" if version >= 2 => notifier = Some(id),
                        _ => {}
                    }
                }
                (LISTED, 0) => break,
                _ => {}
            }
        }
        let ask = [
            message(REGISTRY, 0, &[Arg::N(seat?), Arg::S("wl_seat"), Arg::N(1), Arg::N(SEAT)]),
            message(REGISTRY, 0, &[Arg::N(notifier?), Arg::S("ext_idle_notifier_v1"), Arg::N(2), Arg::N(NOTIFIER)]),
            message(NOTIFIER, 2, &[Arg::N(NOTICE), Arg::N(still.as_millis() as u32), Arg::N(SEAT)]),
        ];
        link.write_all(&ask.concat()).await.ok()?;
        let last = Rc::new(Cell::new(Last::Never));
        let kept = last.clone();
        let (tell, still) = tokio::sync::watch::channel(false);
        let reader = tokio::task::spawn_local(async move {
            while let Some((from, what, _)) = next(&mut link).await {
                if from == NOTICE {
                    let _ = tell.send(what == 0);
                }
                match (from, what) {
                    (DISPLAY, 0) => break,
                    // The first silence only says that it listens now.
                    (NOTICE, 0) if kept.get() == Last::Now => kept.set(Last::At(Instant::now())),
                    (NOTICE, 1) => kept.set(Last::Now),
                    _ => {}
                }
            }
        });
        Some(Self { last, still, reader })
    }

    /// Waits until nobody is there, or somebody is. False if the desktop no longer tells.
    pub async fn turn(&self, still: bool) -> bool {
        self.still.clone().wait_for(|s| *s == still).await.is_ok()
    }

    /// Something was pressed or moved within this time. Nothing if the desktop no longer tells.
    pub fn within(&self, time: Duration) -> Option<bool> {
        (!self.reader.is_finished()).then(|| match self.last.get() {
            Last::Now => true,
            Last::At(t) => t.elapsed() < time,
            Last::Never => false,
        })
    }
}

enum Arg<'a> {
    N(u32),
    S(&'a str),
}

fn message(to: u32, what: u16, args: &[Arg]) -> Vec<u8> {
    let mut body = Vec::new();
    for a in args {
        match a {
            Arg::N(n) => body.extend(n.to_ne_bytes()),
            Arg::S(s) => {
                body.extend((s.len() as u32 + 1).to_ne_bytes());
                body.extend(s.as_bytes());
                body.resize(body.len() + 4 - s.len() % 4, 0);
            }
        }
    }
    let head = ((body.len() as u32 + 8) << 16) | what as u32;
    [&to.to_ne_bytes()[..], &head.to_ne_bytes()[..], &body].concat()
}

async fn next(link: &mut UnixStream) -> Option<(u32, u16, Vec<u8>)> {
    let from = link.read_u32_le().await.ok()?;
    let head = link.read_u32_le().await.ok()?;
    let mut body = vec![0; (head >> 16).checked_sub(8)? as usize];
    link.read_exact(&mut body).await.ok()?;
    Some((from, head as u16, body))
}

/// Number, kind and version of something the desktop offers.
fn global(b: &[u8]) -> Option<(u32, String, u32)> {
    let n = |at: usize| Some(u32::from_ne_bytes(b.get(at..at + 4)?.try_into().ok()?));
    let len = n(4)? as usize;
    let kind = String::from_utf8(b.get(8..8 + len.checked_sub(1)?)?.to_vec()).ok()?;
    Some((n(0)?, kind, n(8 + len.next_multiple_of(4))?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "current_thread")]
    async fn only_what_somebody_did_counts() {
        let work = async {
            let (us, mut desk) = UnixStream::pair().unwrap();
            let desktop = async {
                for (n, kind, v) in [(3, "wl_seat", 9), (8, "ext_idle_notifier_v1", 2)] {
                    desk.write_all(&message(REGISTRY, 0, &[Arg::N(n), Arg::S(kind), Arg::N(v)])).await.unwrap();
                }
                desk.write_all(&message(LISTED, 0, &[Arg::N(0)])).await.unwrap();
                let mut got = Vec::new();
                for _ in 0..5 {
                    got.push(next(&mut desk).await.unwrap());
                }
                (desk, got)
            };
            let (t, (mut desk, got)) = tokio::join!(Touched::over(us, STILL), desktop);
            let t = t.unwrap();
            assert_eq!(global(&got[2].2).map(|g| (g.0, g.1)), Some((3, "wl_seat".into())));
            assert_eq!((got[4].0, got[4].1, got[4].2.len()), (NOTIFIER, 2, 12));
            let long = Duration::from_secs(60);
            let mut say = async |what| {
                desk.write_all(&message(NOTICE, what, &[])).await.unwrap();
                tokio::time::sleep(Duration::from_millis(30)).await;
            };
            say(0).await;
            assert_eq!(t.within(long), Some(false), "silence is nobody");
            assert!(t.turn(true).await);
            say(1).await;
            assert_eq!(t.within(Duration::ZERO), Some(true));
            say(0).await;
            assert_eq!(t.within(long), Some(true), "just now");
            assert_eq!(t.within(Duration::ZERO), Some(false), "long ago");
            drop(desk);
            tokio::time::sleep(Duration::from_millis(30)).await;
            assert_eq!(t.within(long), None, "the desktop is gone");
            assert!(!t.turn(false).await);
        };
        tokio::task::LocalSet::new().run_until(work).await;
    }

    #[tokio::test(flavor = "current_thread")]
    #[ignore = "asks the real desktop, and changes nothing"]
    async fn the_real_desktop_tells() {
        let work = async {
            let t = Touched::watch(STILL).await.expect("this desktop tells");
            for _ in 0..8 {
                tokio::time::sleep(Duration::from_secs(1)).await;
                println!("touched in the last second: {:?}", t.within(Duration::from_secs(1)));
            }
        };
        tokio::task::LocalSet::new().run_until(work).await;
    }
}
