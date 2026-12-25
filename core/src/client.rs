//! The phone's side of a connection, over a plain blocking socket. The tests use the same code as the app.
use crate::*;
use std::io::{BufRead, Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::os::unix::net::UnixStream;
use std::time::Duration;

pub struct Conn {
    s: TcpStream,
    ch: Channel,
}

fn send(s: &mut TcpStream, frame: &[u8]) -> Result<(), Error> {
    let mut b = (frame.len() as u16).to_be_bytes().to_vec();
    b.extend_from_slice(frame);
    Ok(s.write_all(&b)?)
}

fn recv(s: &mut TcpStream) -> Result<Vec<u8>, Error> {
    let mut n = [0u8; 2];
    s.read_exact(&mut n)?;
    let mut b = vec![0; u16::from_be_bytes(n) as usize];
    s.read_exact(&mut b)?;
    Ok(b)
}

/// The first address that accepts a connection.
pub fn dial(addrs: &[String], port: u16, wait: Duration) -> Result<TcpStream, Error> {
    let mut last = Error::Format("No address for the laptop.".into());
    for a in addrs {
        let Ok(ip) = a.parse::<IpAddr>() else { continue };
        match TcpStream::connect_timeout(&SocketAddr::new(ip, port), wait) {
            Ok(s) => {
                s.set_nodelay(true)?;
                s.set_read_timeout(Some(Duration::from_secs(20)))?;
                s.set_write_timeout(Some(Duration::from_secs(10)))?;
                return Ok(s);
            }
            Err(e) => last = e.into(),
        }
    }
    Err(last)
}

fn shake(mut s: TcpStream, mode: u8, private: &Key, laptop: &Key, secret: Option<&Key>, hello: &[u8]) -> Result<Conn, Error> {
    let mut h = Handshake::phone(mode, private, laptop, secret)?;
    s.write_all(&[mode])?;
    send(&mut s, &h.write(&[])?)?;
    h.read(&recv(&mut s)?)?;
    send(&mut s, &h.write(hello)?)?;
    Ok(Conn { s, ch: h.finish()?.1 })
}

/// Pairs and returns the laptop's name and, if it uses one, how to reach its relay.
pub fn pair(s: TcpStream, code: &PairCode, private: &Key, name: &str) -> Result<(String, Option<RelayAccess>), Error> {
    let hello = serde_json::to_vec(&Hello { name: name.into() })?;
    let mut c = shake(s, MODE_PAIR, private, &code.laptop, Some(&code.secret), &hello)?;
    match c.read()? {
        ToPhone::Paired { name, relay } => Ok((name, relay)),
        ToPhone::Refused { why } => Err(Error::Refused(why)),
        _ => Err(Error::Format("Unexpected answer from the laptop.".into())),
    }
}

impl Conn {
    pub fn stream_ref(&self) -> &TcpStream {
        &self.s
    }

    pub fn open(s: TcpStream, private: &Key, laptop: &Key) -> Result<Conn, Error> {
        shake(s, MODE_SESSION, private, laptop, None, &[])
    }

    pub fn read(&mut self) -> Result<ToPhone, Error> {
        let f = recv(&mut self.s)?;
        self.ch.open(&f)
    }

    pub fn ask(&mut self, m: &ToLaptop) -> Result<ToPhone, Error> {
        let f = self.ch.seal(m)?;
        send(&mut self.s, &f)?;
        match self.read()? {
            ToPhone::Refused { why } => Err(Error::Refused(why)),
            r => Ok(r),
        }
    }

    /// Fetches an offered file.
    pub fn fetch(&mut self, id: &str, size: u64, out: &mut impl Write) -> Result<(), Error> {
        let mut at = 0;
        while at < size.min(MAX_FILE) {
            let data = match self.ask(&ToLaptop::Get { id: id.into(), at })? {
                ToPhone::Part { data, .. } => unbase64(&data)?,
                ToPhone::Result { msg, .. } => return Err(Error::Refused(msg)),
                _ => return Err(Error::Format("Unexpected answer from the laptop.".into())),
            };
            if data.is_empty() || at + data.len() as u64 > size {
                return Err(Error::Format("The file changed while it was being sent.".into()));
            }
            out.write_all(&data)?;
            at += data.len() as u64;
        }
        out.flush()?;
        self.ask(&ToLaptop::Drop { id: id.into(), got: true }).map(|_| ())
    }

    /// Sends a file. Returns what the laptop says about it.
    pub fn upload(&mut self, id: &str, name: &str, size: u64, from: &mut impl Read, kind: &str) -> Result<String, Error> {
        let mut at = 0;
        loop {
            let mut part = Vec::with_capacity(PART);
            from.by_ref().take(PART as u64).read_to_end(&mut part)?;
            let last = at + part.len() as u64 >= size;
            if part.is_empty() && !last {
                return Err(Error::Format("The file got shorter while it was being sent.".into()));
            }
            let m = ToLaptop::Put { id: id.into(), name: name.into(), size, at, data: base64(&part), kind: kind.into() };
            match self.ask(&m)? {
                ToPhone::Result { ok: true, msg, .. } if last => return Ok(msg),
                ToPhone::Result { ok: true, .. } => at += part.len() as u64,
                ToPhone::Result { msg, .. } => return Err(Error::Refused(msg)),
                _ => return Err(Error::Format("Unexpected answer from the laptop.".into())),
            }
        }
    }

    /// Fetches a file in one go; `m` is a `Pull`. `go` is asked all the time whether to go on. False if it did not.
    pub fn pull(&mut self, m: &ToLaptop, out: &mut impl Write, go: &dyn Fn() -> bool) -> Result<bool, Error> {
        let (size, mut at) = match self.ask(m)? {
            ToPhone::Flow { size, at, .. } => (size, at),
            ToPhone::Result { msg, .. } => return Err(Error::Refused(msg)),
            _ => return Err(Error::Format("Unexpected answer from the laptop.".into())),
        };
        // A hard drive may have to wake up first.
        self.s.set_read_timeout(Some(Duration::from_secs(30)))?;
        while at < size {
            let f = recv(&mut self.s)?;
            let plain = self.ch.open_raw(&f)?;
            let Some((&FILE, data)) = plain.split_first() else {
                return Err(match serde_json::from_slice(&plain)? {
                    ToPhone::Result { msg, .. } | ToPhone::Refused { why: msg } => Error::Refused(msg),
                    _ => Error::Format("Unexpected answer from the laptop.".into()),
                });
            };
            at += data.len() as u64;
            if data.is_empty() || at > size {
                return Err(Error::Format("The file changed while it was being sent.".into()));
            }
            out.write_all(data)?;
            if !go() {
                return Ok(false);
            }
        }
        out.flush()?;
        if let ToLaptop::Pull { id, path, .. } = m {
            if path.is_empty() {
                // It was offered, and that is settled now. The file is here even if this gets lost.
                let _ = self.ask(&ToLaptop::Drop { id: id.clone(), got: true });
            }
        }
        Ok(true)
    }

    /// Sends a file in one go; `m` is a `Push`. Returns what the laptop says about it, or none if `go` ended it.
    pub fn push(&mut self, m: &ToLaptop, from: &mut std::fs::File, go: &dyn Fn() -> bool) -> Result<Option<String>, Error> {
        let (size, mut at) = match self.ask(m)? {
            ToPhone::Flow { size, at, .. } => (size, at),
            ToPhone::Result { ok: true, msg, .. } => return Ok(Some(msg)),
            ToPhone::Result { msg, .. } => return Err(Error::Refused(msg)),
            _ => return Err(Error::Format("Unexpected answer from the laptop.".into())),
        };
        // Some apps hand out a pipe, which only goes forward.
        if from.seek(SeekFrom::Start(at)).is_err() {
            std::io::copy(&mut (&*from).take(at), &mut std::io::sink())?;
        }
        self.s.set_write_timeout(Some(Duration::from_secs(30)))?;
        let mut plain = vec![FILE; MAX_PLAIN];
        while at < size {
            let most = (size - at).min(MAX_PLAIN as u64 - 1) as usize;
            let mut n = 0;
            while n < most {
                match from.read(&mut plain[1 + n..1 + most])? {
                    0 => return Err(Error::Refused("The file got shorter while it was being sent.".into())),
                    k => n += k,
                }
            }
            let sealed = self.ch.seal_raw(&plain[..1 + n])?;
            if let Err(e) = send(&mut self.s, &sealed) {
                // Perhaps it said why before it closed.
                return match self.read() {
                    Ok(ToPhone::Result { msg, .. } | ToPhone::Refused { why: msg }) => Err(Error::Refused(msg)),
                    _ => Err(e),
                };
            }
            at += n as u64;
            if !go() {
                return Ok(None);
            }
        }
        self.s.set_read_timeout(Some(Duration::from_secs(60)))?;
        match self.read()? {
            ToPhone::Result { ok: true, msg, .. } => Ok(Some(msg)),
            ToPhone::Result { msg, .. } | ToPhone::Refused { why: msg } => Err(Error::Refused(msg)),
            _ => Err(Error::Format("Unexpected answer from the laptop.".into())),
        }
    }

    /// Hears the laptop until either side ends it. Writes the length (two bytes) before each piece of sound: stereo,
    /// 48000 samples a second of 16 bits. Returns what the laptop said if it was the one to stop.
    pub fn hear(mut self, id: &str, to: &mut impl Write) -> Result<Option<String>, Error> {
        match self.ask(&ToLaptop::Hear { id: id.into() })? {
            ToPhone::Result { ok: true, .. } => {}
            ToPhone::Result { msg, .. } => return Err(Error::Refused(msg)),
            _ => return Err(Error::Format("Unexpected answer from the laptop.".into())),
        }
        // Also while nothing plays, the laptop is heard once a second.
        self.s.set_read_timeout(Some(Duration::from_secs(5)))?;
        loop {
            let f = recv(&mut self.s)?;
            let plain = self.ch.open_raw(&f)?;
            let Some((&SOUND, sound)) = plain.split_first() else {
                return Ok(match serde_json::from_slice(&plain)? {
                    ToPhone::Result { msg, .. } | ToPhone::Refused { why: msg } => Some(msg),
                    _ => None,
                });
            };
            if sound.is_empty() {
                continue;
            }
            let mut b = (sound.len() as u16).to_be_bytes().to_vec();
            b.extend_from_slice(sound);
            if to.write_all(&b).is_err() {
                // Nobody listens any more.
                let end = self.ch.seal_raw(&[SOUND + 1])?;
                send(&mut self.s, &end)?;
                return Ok(None);
            }
        }
    }

    /// Shows the laptop's screen until either side ends it. `app` gets a byte that says what it is (0 a picture, 1 a message),
    /// the length (four bytes) and the piece itself. It gives back what the finger does: a line of JSON for each `Input`.
    pub fn view(mut self, id: &str, screen: &str, picture: bool, app: UnixStream) -> Result<Option<String>, Error> {
        match self.ask(&ToLaptop::View { id: id.into(), screen: screen.into(), picture })? {
            ToPhone::Result { ok: true, .. } => {}
            ToPhone::Result { msg, .. } => return Err(Error::Refused(msg)),
            _ => return Err(Error::Format("Unexpected answer from the laptop.".into())),
        }
        // A question on the laptop may take its time, and nothing comes while the phone is only a touchpad.
        self.s.set_read_timeout(None)?;
        self.s.set_write_timeout(Some(Duration::from_secs(5)))?;
        let _ = self.s.set_nodelay(true);
        let (mut out, mut to, from) = (self.s.try_clone()?, app.try_clone()?, app);
        let ch = std::sync::Mutex::new(&mut self.ch);
        let lock = || ch.lock().unwrap_or_else(|e| e.into_inner());
        let mut done = false;
        let r = std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut lines = std::io::BufReader::new(&from).lines();
                let mut say = |i: &Input| -> Result<(), Error> {
                    // Sealed and sent under one lock, because the other side counts.
                    let mut ch = lock();
                    let f = ch.seal(i)?;
                    send(&mut out, &f)
                };
                while let Some(Ok(l)) = lines.next() {
                    if serde_json::from_str::<Input>(&l).is_ok_and(|i| say(&i).is_err()) {
                        break;
                    }
                }
                let _ = say(&Input::End);
                // Ends the other half, which waits for the next picture.
                let _ = out.shutdown(std::net::Shutdown::Read);
            });
            let mut unit = Vec::new();
            let mut give = |kind: u8, b: &[u8]| {
                let mut head = [kind, 0, 0, 0, 0];
                head[1..].copy_from_slice(&(b.len() as u32).to_be_bytes());
                to.write_all(&head).and_then(|()| to.write_all(b)).is_ok()
            };
            let r = loop {
                let Ok(f) = recv(&mut self.s) else { break Ok(None) };
                let plain = match lock().open_raw(&f) {
                    Ok(p) => p,
                    Err(e) => break Err(e),
                };
                match plain.split_first() {
                    Some((&VIDEO, p)) => unit.extend_from_slice(p),
                    Some((&VIDEO_END, p)) => {
                        unit.extend_from_slice(p);
                        done = true;
                        if !give(0, &unit) {
                            break Ok(None);
                        }
                        unit.clear();
                    }
                    _ => match serde_json::from_slice(&plain) {
                        Ok(ToPhone::Result { msg, .. } | ToPhone::Refused { why: msg }) => break Ok(Some(msg)),
                        Ok(_) => {
                            done = true;
                            if !give(1, &plain) {
                                break Ok(None);
                            }
                        }
                        Err(e) => break Err(e.into()),
                    },
                }
            };
            // The app sees that it is over, and the thread above ends.
            let _ = from.shutdown(std::net::Shutdown::Both);
            r
        });
        match r {
            Ok(None) if !done => Err(Error::Format("The laptop ended the connection.".into())),
            r => r,
        }
    }

    /// Sends live sound until `from` ends or the laptop has enough. `from` has a length (two bytes) before each Opus
    /// packet. Returns what the laptop said if it was the one to stop.
    pub fn stream(mut self, id: &str, name: &str, channels: u8, from: &mut impl Read) -> Result<Option<String>, Error> {
        match self.ask(&ToLaptop::Sound { id: id.into(), name: name.into(), channels })? {
            ToPhone::Result { ok: true, .. } => {}
            ToPhone::Result { msg, .. } => return Err(Error::Refused(msg)),
            _ => return Err(Error::Format("Unexpected answer from the laptop.".into())),
        }
        // Sound that is seconds late is worthless.
        self.s.set_write_timeout(Some(Duration::from_secs(3)))?;
        let mut n = [0u8; 2];
        while from.read_exact(&mut n).is_ok() {
            let mut frame = vec![SOUND; 1 + u16::from_be_bytes(n) as usize];
            if from.read_exact(&mut frame[1..]).is_err() {
                break;
            }
            // The laptop only speaks to say stop.
            self.s.set_nonblocking(true)?;
            let word = self.s.peek(&mut [0]);
            self.s.set_nonblocking(false)?;
            match word {
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Ok(0) => return Err(Error::Format("The laptop ended the connection.".into())),
                _ => {
                    return Ok(match self.read()? {
                        ToPhone::Result { msg, .. } | ToPhone::Refused { why: msg } => Some(msg),
                        _ => None,
                    })
                }
            }
            let sealed = self.ch.seal_raw(&frame)?;
            send(&mut self.s, &sealed)?;
        }
        let end = self.ch.seal_raw(&[SOUND + 1])?;
        send(&mut self.s, &end)?;
        Ok(None)
    }
}
