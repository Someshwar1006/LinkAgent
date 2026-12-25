//! The ways to the laptop. A connection that worked is kept for a moment and used again, because a new one takes several
//! trips, which is slow over Bluetooth. The wait for news can be cut short from outside.
use linkagent_core::client::Conn;
use linkagent_core::{Error, Key, ToLaptop, ToPhone};
use serde::Deserialize;
use std::io;
use std::net::{Shutdown, SocketAddr, SocketAddrV4, TcpStream};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// One way to the laptop: an address on this phone's network `net`, or on any if that is zero.
#[derive(Debug, Clone, Deserialize)]
pub struct To {
    pub at: SocketAddrV4,
    #[serde(default)]
    pub net: u64,
}

/// How long an address may take to accept.
const DIAL: Duration = Duration::from_millis(1500);
/// The laptop closes a connection on which nothing is said for a minute.
const KEEP: Duration = Duration::from_secs(45);
const SPARE: usize = 3;

struct Spare {
    laptop: Key,
    at: SocketAddrV4,
    conn: Conn,
    since: Instant,
}

static SPARES: Mutex<Vec<Spare>> = Mutex::new(Vec::new());
/// The connection on which this phone waits for news.
static HELD: Mutex<Option<TcpStream>> = Mutex::new(None);
static WAS_CUT: AtomicBool = AtomicBool::new(false);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn option<T>(s: &impl AsRawFd, level: i32, name: i32, v: T) {
    let size = std::mem::size_of_val(&v) as libc::socklen_t;
    // SAFETY: a valid socket, and a pointer to a value of the size given.
    unsafe { libc::setsockopt(s.as_raw_fd(), level, name, (&raw const v).cast(), size) };
}

pub fn give_up_after(s: &TcpStream, ms: libc::c_uint) {
    option(s, libc::IPPROTO_TCP, libc::TCP_USER_TIMEOUT, ms);
}

/// Makes a socket use one of the phone's networks, even if Android prefers another, for example because the laptop's
/// Wi-Fi has no internet.
#[cfg(target_os = "android")]
fn use_network(s: &OwnedFd, net: u64) {
    #[link(name = "android")]
    extern "C" {
        fn android_setsocknetwork(network: u64, fd: libc::c_int) -> libc::c_int;
    }
    // SAFETY: a valid descriptor. A network that is gone is an error, and the socket then takes the usual way.
    unsafe { android_setsocknetwork(net, s.as_raw_fd()) };
}
#[cfg(not(target_os = "android"))]
fn use_network(_: &OwnedFd, _: u64) {}

fn dial(to: &To) -> io::Result<TcpStream> {
    // SAFETY: plain socket calls on a fresh descriptor that this function owns, with an address of the size given.
    unsafe {
        let fd = libc::socket(libc::AF_INET, libc::SOCK_STREAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK, 0);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let fd = OwnedFd::from_raw_fd(fd);
        if to.net != 0 {
            use_network(&fd, to.net);
        }
        let mut a: libc::sockaddr_in = std::mem::zeroed();
        a.sin_family = libc::AF_INET as _;
        a.sin_port = to.at.port().to_be();
        a.sin_addr.s_addr = u32::from(*to.at.ip()).to_be();
        if libc::connect(fd.as_raw_fd(), (&raw const a).cast(), std::mem::size_of_val(&a) as _) != 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() != Some(libc::EINPROGRESS) {
                return Err(e);
            }
            let until = Instant::now() + DIAL;
            loop {
                let mut p = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLOUT, revents: 0 };
                let left = until.saturating_duration_since(Instant::now()).as_millis() as i32;
                match libc::poll(&mut p, 1, left) {
                    0 => return Err(io::ErrorKind::TimedOut.into()),
                    n if n < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted => {
                        return Err(io::Error::last_os_error())
                    }
                    n if n < 0 => {}
                    _ => break,
                }
            }
        }
        let s = TcpStream::from(fd);
        if let Some(e) = s.take_error()? {
            return Err(e);
        }
        s.set_nonblocking(false)?;
        s.set_nodelay(true)?;
        s.set_read_timeout(Some(Duration::from_secs(20)))?;
        s.set_write_timeout(Some(Duration::from_secs(10)))?;
        Ok(s)
    }
}

/// Opens the first way that leads to this laptop. Somebody else at one of the addresses fails the handshake.
pub fn open(key: &Key, laptop: &Key, to: &[To]) -> Result<(Conn, SocketAddrV4), Error> {
    let mut last = Error::Format("The laptop is not near.".into());
    for t in to {
        let r = dial(t).map_err(Error::from).and_then(|s| {
            // A handshake is quick wherever the laptop is.
            s.set_read_timeout(Some(Duration::from_secs(6)))?;
            let c = Conn::open(s, key, laptop)?;
            c.stream_ref().set_read_timeout(Some(Duration::from_secs(20)))?;
            Ok(c)
        });
        match r {
            Ok(c) => return Ok((c, t.at)),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn alive(s: &TcpStream) -> bool {
    let quiet = s.set_nonblocking(true).is_ok()
        && matches!(s.peek(&mut [0]), Err(e) if e.kind() == io::ErrorKind::WouldBlock);
    s.set_nonblocking(false).is_ok() && quiet
}

/// A connection from before, if one of the wanted ways still has one.
fn spare(laptop: &Key, to: &[To]) -> Option<(Conn, SocketAddrV4)> {
    let mut l = lock(&SPARES);
    l.retain(|s| s.since.elapsed() < KEEP && s.laptop == *laptop && to.iter().any(|t| t.at == s.at) && alive(s.conn.stream_ref()));
    // The best way is the first one, and no other is used while there may be a better one.
    let i = l.iter().rposition(|s| to.first().is_some_and(|t| t.at == s.at))?;
    let s = l.remove(i);
    Some((s.conn, s.at))
}

pub enum Got {
    Answer(Result<Box<ToPhone>, Error>, String),
    /// Nothing was sent.
    Nobody(Error),
    Cut,
}

pub fn cut() {
    if let Some(s) = lock(&HELD).take() {
        WAS_CUT.store(true, Ordering::SeqCst);
        let _ = s.shutdown(Shutdown::Both);
    }
}

pub fn ask(key: &Key, laptop: &Key, to: &[To], m: &ToLaptop, patience: Duration) -> Got {
    let waits = matches!(m, ToLaptop::Chat { wait: true, .. });
    let mut used = spare(laptop, to);
    loop {
        let again = used.is_some();
        let (mut c, at) = match used.take() {
            Some(c) => c,
            None => match open(key, laptop, to) {
                Ok(c) => c,
                Err(e) => return Got::Nobody(e),
            },
        };
        let _ = c.stream_ref().set_read_timeout(Some(patience));
        // Words that are never acknowledged were not heard.
        give_up_after(c.stream_ref(), 15_000);
        if waits {
            WAS_CUT.store(false, Ordering::SeqCst);
            *lock(&HELD) = c.stream_ref().try_clone().ok();
        }
        let r = c.ask(m);
        if waits {
            lock(&HELD).take();
            if r.is_err() && WAS_CUT.swap(false, Ordering::SeqCst) {
                return Got::Cut;
            }
        }
        match r {
            Ok(r) => {
                let mut l = lock(&SPARES);
                if l.len() >= SPARE {
                    l.remove(0);
                }
                l.push(Spare { laptop: *laptop, at, conn: c, since: Instant::now() });
                return Got::Answer(Ok(Box::new(r)), SocketAddr::from(at).to_string());
            }
            // One that lay around may have died unnoticed. The laptop knows a message it had already by its id.
            Err(Error::Io(_)) if again => {}
            Err(e) => return Got::Answer(Err(e), SocketAddr::from(at).to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use linkagent_core::{generate, Handshake, MODE_SESSION};
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn recv(s: &mut TcpStream) -> io::Result<Vec<u8>> {
        let mut n = [0; 2];
        s.read_exact(&mut n)?;
        let mut b = vec![0; u16::from_be_bytes(n) as usize];
        s.read_exact(&mut b)?;
        Ok(b)
    }
    fn send(s: &mut TcpStream, f: &[u8]) {
        s.write_all(&(f.len() as u16).to_be_bytes()).unwrap();
        s.write_all(f).unwrap();
    }

    /// A laptop that answers `most` times on each connection, and keeps quiet when asked to wait.
    fn laptop(l: TcpListener, key: Key, most: usize) {
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                std::thread::spawn(move || -> io::Result<()> {
                    let mut mode = [0];
                    s.read_exact(&mut mode)?;
                    assert_eq!(mode[0], MODE_SESSION);
                    let mut h = Handshake::laptop(MODE_SESSION, &key, None).unwrap();
                    if h.read(&recv(&mut s)?).is_err() {
                        return Ok(());
                    }
                    send(&mut s, &h.write(&[]).unwrap());
                    h.read(&recv(&mut s)?).unwrap();
                    let mut ch = h.finish().unwrap().1;
                    let from = s.peer_addr()?.port();
                    for _ in 0..most {
                        let m: ToLaptop = ch.open(&recv(&mut s)?).unwrap();
                        if matches!(m, ToLaptop::Chat { wait: true, .. }) {
                            continue;
                        }
                        // Says from which port it was asked, so a test can tell connections apart.
                        let r = ToPhone::Result { id: String::new(), ok: true, msg: from.to_string(), ask: None };
                        send(&mut s, &ch.seal(&r).unwrap());
                    }
                    Ok(())
                });
            }
        });
    }

    fn said(g: Got) -> String {
        match g {
            Got::Answer(Ok(r), _) => match *r {
                ToPhone::Result { msg, .. } => msg,
                r => panic!("{r:?}"),
            },
            Got::Answer(Err(e), _) => panic!("{e}"),
            Got::Nobody(e) => panic!("{e}"),
            Got::Cut => panic!("cut"),
        }
    }

    #[test]
    fn ways_to_the_laptop() {
        let (me, it, other) = (generate().unwrap(), generate().unwrap(), generate().unwrap());
        let (a, b) = (TcpListener::bind("127.0.0.1:0").unwrap(), TcpListener::bind("127.0.0.1:0").unwrap());
        let to = |l: &TcpListener| match l.local_addr().unwrap() {
            SocketAddr::V4(at) => To { at, net: 0 },
            _ => unreachable!(),
        };
        let (stranger, right, nobody) = (to(&a), to(&b), To { at: "127.0.0.1:1".parse().unwrap(), net: 0 });
        laptop(a, other.private, 9);
        laptop(b, it.private, 3);
        let ask = |ways: &[To]| ask(&me.private, &it.public, ways, &ToLaptop::Ping { id: "x".into() }, Duration::from_secs(5));
        assert!(matches!(ask(std::slice::from_ref(&nobody)), Got::Nobody(_)));
        // A closed door and somebody else's laptop come first, and still the right one is found.
        let first = said(ask(&[nobody.clone(), stranger, right.clone()]));
        // That way is now the best one, and its connection is used again until the laptop closes it.
        let ways = [right.clone(), nobody];
        assert_eq!(said(ask(&ways)), first);
        assert_eq!(said(ask(&ways)), first);
        let second = said(ask(&ways));
        assert_ne!(second, first, "a new one after the old one was closed");
        assert_eq!(said(ask(&ways)), second);

        // Waiting for news ends at once when it is cut, and nothing else is disturbed.
        let wait = ToLaptop::Chat { id: "s".into(), since: 0, wait: true, hold: 60, calm: true, phone: Default::default() };
        std::thread::scope(|s| {
            let (me, it, ways) = (&me, &it, &ways);
            let t = Instant::now();
            let h = s.spawn(move || super::ask(&me.private, &it.public, ways, &wait, Duration::from_secs(30)));
            std::thread::sleep(Duration::from_millis(300));
            cut();
            assert!(matches!(h.join().unwrap(), Got::Cut));
            assert!(t.elapsed() < Duration::from_secs(3));
        });
        cut();
        said(ask(&ways));
    }
}
