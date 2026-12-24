//! Messages that wait in the relay. The other device may be offline, so there is no handshake: each message is
//! sealed on its own with Noise K, which proves the sender and hides the content. Unlike a live connection this
//! cannot stop a recording from being sent again, so every letter carries its time and the receiver remembers ids.
use crate::{Error, Key, MAX_PLAIN};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use snow::Builder;

const MAIL: &str = "Noise_K_25519_ChaChaPoly_SHA256";
const PROLOGUE: &[u8] = b"linkagent/1 mail";
/// How far the two clocks may disagree, in seconds.
pub const SKEW: i64 = 120;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Letter<T> {
    /// Sender's clock, unix seconds.
    pub at: i64,
    /// Seconds after which it must not be acted on.
    pub ttl: i64,
    pub msg: T,
}

#[derive(Debug, PartialEq)]
pub enum Age {
    Fresh,
    Expired,
    /// The sender's clock is ahead of ours by more than `SKEW`.
    Future,
}

impl<T> Letter<T> {
    /// `max` is the receiver's own limit, so a sender cannot ask for more.
    pub fn age(&self, now: i64, max: i64) -> Age {
        if self.at > now.saturating_add(SKEW) {
            Age::Future
        } else if now > self.at.saturating_add(self.ttl.clamp(0, max)) {
            Age::Expired
        } else {
            Age::Fresh
        }
    }
}

pub fn seal<T: Serialize>(own: &Key, to: &Key, letter: &Letter<T>) -> Result<Vec<u8>, Error> {
    let plain = serde_json::to_vec(letter)?;
    if plain.len() > MAX_PLAIN - 64 {
        return Err(Error::Format("That message is too long.".into()));
    }
    let mut h =
        Builder::new(MAIL.parse()?).prologue(PROLOGUE)?.local_private_key(own)?.remote_public_key(to)?.build_initiator()?;
    let mut out = vec![0; plain.len() + 64];
    let n = h.write_message(&plain, &mut out)?;
    out.truncate(n);
    Ok(out)
}

pub fn open<T: DeserializeOwned>(own: &Key, from: &Key, sealed: &[u8]) -> Result<Letter<T>, Error> {
    let mut h =
        Builder::new(MAIL.parse()?).prologue(PROLOGUE)?.local_private_key(own)?.remote_public_key(from)?.build_responder()?;
    let mut out = vec![0; sealed.len()];
    let n = h.read_message(sealed, &mut out)?;
    Ok(serde_json::from_slice(&out[..n])?)
}

/// The relay's answer to a phone: 8 bytes number, 4 bytes length, sealed message, repeated.
pub fn unpack(mut b: &[u8]) -> Result<Vec<(u64, &[u8])>, Error> {
    let mut out = Vec::new();
    while !b.is_empty() {
        let bad = || Error::Format("The relay sent something unreadable.".into());
        let (head, rest) = b.split_at_checked(12).ok_or_else(bad)?;
        let n = u32::from_be_bytes(head[8..].try_into().unwrap()) as usize;
        let (body, rest) = rest.split_at_checked(n).ok_or_else(bad)?;
        out.push((u64::from_be_bytes(head[..8].try_into().unwrap()), body));
        b = rest;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{generate, ToLaptop};

    fn letter(at: i64, ttl: i64) -> Letter<ToLaptop> {
        Letter { at, ttl, msg: ToLaptop::Do { id: "a".into(), at, text: "lock".into(), chat: false } }
    }

    #[test]
    fn only_the_right_pair_can_open_it() {
        let (phone, laptop, other) = (generate().unwrap(), generate().unwrap(), generate().unwrap());
        let mut s = seal(&phone.private, &laptop.public, &letter(5, 600)).unwrap();
        assert!(!s.windows(4).any(|w| w == b"lock"));
        assert_eq!(open::<ToLaptop>(&laptop.private, &phone.public, &s).unwrap(), letter(5, 600));
        assert!(open::<ToLaptop>(&laptop.private, &other.public, &s).is_err(), "claims another sender");
        assert!(open::<ToLaptop>(&other.private, &phone.public, &s).is_err(), "read by somebody else");
        assert!(open::<ToLaptop>(&phone.private, &laptop.public, &s).is_err(), "sent back to its sender");
        let n = s.len();
        s[n - 1] ^= 1;
        assert!(open::<ToLaptop>(&laptop.private, &phone.public, &s).is_err(), "altered");
    }

    #[test]
    fn age() {
        let l = letter(1000, 600);
        assert_eq!(l.age(1600, 600), Age::Fresh);
        assert_eq!(l.age(1601, 600), Age::Expired);
        assert_eq!(l.age(1100, 60), Age::Expired, "the receiver's limit wins");
        assert_eq!(l.age(900, 600), Age::Fresh, "small clock difference");
        assert_eq!(l.age(800, 600), Age::Future);
        assert_eq!(letter(i64::MAX, i64::MAX).age(0, 600), Age::Future);
        assert_eq!(letter(i64::MIN, -5).age(0, 600), Age::Expired);
    }

    #[test]
    fn relay_answer() {
        let mut b = 7u64.to_be_bytes().to_vec();
        b.extend(2u32.to_be_bytes());
        b.extend(b"ab");
        assert_eq!(unpack(&b).unwrap(), [(7, &b"ab"[..])]);
        assert!(unpack(&b[..13]).is_err());
        assert!(unpack(&[]).unwrap().is_empty());
    }
}
