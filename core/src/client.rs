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
}
