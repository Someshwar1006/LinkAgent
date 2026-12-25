//! The phone's side of a connection, over a plain blocking socket. The tests use the same code as the app.
use crate::*;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream};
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
