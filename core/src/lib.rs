//! What the laptop and the phone agree on: keys, the pairing code, the encrypted channel, the messages.
//!
//! Pairing uses Noise XKpsk3: the phone already knows the laptop's public key from the QR code, sends its
//! own key encrypted, and proves with the one-time secret that it saw the code. Every later connection uses
//! Noise XK with the stored keys. Both give fresh keys per connection, so recorded traffic cannot be replayed.
pub mod asks;
pub mod chat;
pub mod daily;
pub mod client;
mod code;
pub mod fuzzy;
pub mod insight;
pub mod glow;
pub mod intent;
pub mod looks;
pub mod mail;
pub mod messy;
pub mod plan;
pub mod programs;
pub mod remind;
pub mod seek;
pub mod timeparse;
pub mod tools;
mod ways;

pub use code::PairCode;
use remind::{Change, Reminder};
use serde::{Deserialize, Serialize};
use snow::{Builder, HandshakeState, TransportState};

pub type Key = [u8; 32];

pub const DEFAULT_PORT: u16 = 47615;
pub const SERVICE: &str = "_linkagent._tcp";
/// The laptop knocks with this word, its id and its port in one UDP packet when it is back from sleep or on another
/// network. It is only a hint where to look: who is there is proven by the handshake.
pub const KNOCK: &str = "LinkAgent1";
/// The phone finds the laptop by this service over Bluetooth.
pub const BLUETOOTH: &str = "6c1f7a52-3b0e-4d8e-9d54-6c696e6b6167";
/// First byte of a connection.
pub const MODE_PAIR: u8 = 1;
pub const MODE_SESSION: u8 = 2;
/// Largest message before encryption.
pub const MAX_PLAIN: usize = 65535 - 16;
/// Largest file that is sent either way.
pub const MAX_FILE: u64 = 25 * 1024 * 1024;
/// Bytes of a file per message. A little over 60 000 characters once encoded.
pub const PART: usize = 45_000;
/// First byte of a frame with a piece of a file, after `Flow`.
pub const FILE: u8 = 0;

const PAIR: &str = "Noise_XKpsk3_25519_ChaChaPoly_SHA256";
const SESSION: &str = "Noise_XK_25519_ChaChaPoly_SHA256";

#[derive(Debug)]
pub enum Error {
    Crypto(snow::Error),
    Io(std::io::Error),
    Format(String),
    /// The other side answered and said no.
    Refused(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Error::Crypto(_) => write!(f, "The encrypted connection could not be set up."),
            Error::Io(e) => write!(f, "{e}"),
            Error::Format(s) | Error::Refused(s) => write!(f, "{s}"),
        }
    }
}
impl std::error::Error for Error {}
impl From<snow::Error> for Error {
    fn from(e: snow::Error) -> Self {
        Error::Crypto(e)
    }
}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Format(format!("Bad message: {e}"))
    }
}

pub fn random() -> Key {
    let mut k = [0u8; 32];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut k))
        .expect("the system random source is available");
    k
}

pub struct Pair {
    pub private: Key,
    pub public: Key,
}

pub fn generate() -> Result<Pair, Error> {
    let k = Builder::new(SESSION.parse()?).generate_keypair()?;
    Ok(Pair { private: to_key(&k.private)?, public: to_key(&k.public)? })
}

/// The public key that belongs to a private one.
pub fn public(private: &Key) -> Result<Key, Error> {
    use snow::params::DHChoice;
    use snow::resolvers::{CryptoResolver, DefaultResolver};
    let mut dh = DefaultResolver.resolve_dh(&DHChoice::Curve25519).ok_or_else(|| Error::Format("No Curve25519.".into()))?;
    dh.set(private);
    to_key(dh.pubkey())
}

pub fn to_key(b: &[u8]) -> Result<Key, Error> {
    b.try_into().map_err(|_| Error::Format("A key has the wrong length.".into()))
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Base64 without padding, for file contents inside JSON.
pub fn base64(b: &[u8]) -> String {
    let mut out = String::with_capacity(b.len() * 4 / 3 + 3);
    for c in b.chunks(3) {
        let n = (0..3).fold(0u32, |n, i| n << 8 | *c.get(i).unwrap_or(&0) as u32);
        (0..=c.len()).for_each(|i| out.push(B64[(n >> (18 - 6 * i)) as usize & 63] as char));
    }
    out
}

/// Also reads what others write, Android for one: with "+" and "/", and filled up with "=".
pub fn unbase64(s: &str) -> Result<Vec<u8>, Error> {
    let bad = || Error::Format("Damaged data.".into());
    let s = s.trim_end_matches('=');
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    for c in s.as_bytes().chunks(4) {
        if c.len() == 1 {
            return Err(bad());
        }
        let mut n = 0u32;
        for i in 0..4 {
            let of = |x: &u8| B64.iter().position(|b| *b == match x { b'+' => b'-', b'/' => b'_', x => *x });
            let v = c.get(i).map_or(Some(0), of).ok_or_else(bad)?;
            n = n << 6 | v as u32;
        }
        out.extend_from_slice(&n.to_be_bytes()[1..c.len()]);
    }
    Ok(out)
}

pub fn unhex(s: &str) -> Result<Key, Error> {
    let bad = || Error::Format("A key is damaged.".into());
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad());
    }
    let v: Vec<u8> = (0..32).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect();
    to_key(&v)
}

/// Short public name of a device: the start of its public key.
pub fn device_id(public: &Key) -> String {
    hex(&public[..6])
}

fn builder<'a>(mode: u8, private: &'a Key, psk: Option<&'a Key>) -> Result<Builder<'a>, Error> {
    let (pattern, prologue): (_, &[u8]) = match mode {
        MODE_PAIR => (PAIR, b"linkagent/1 pair"),
        MODE_SESSION => (SESSION, b"linkagent/1 session"),
        _ => return Err(Error::Format("Unknown connection type.".into())),
    };
    let b = Builder::new(pattern.parse()?).prologue(prologue)?.local_private_key(private)?;
    Ok(match psk {
        Some(p) => b.psk(3, p)?,
        None => b,
    })
}

/// Sans-I/O handshake: feed it frames, send what it returns.
pub struct Handshake(HandshakeState);

impl Handshake {
    pub fn phone(mode: u8, private: &Key, laptop: &Key, secret: Option<&Key>) -> Result<Handshake, Error> {
        Ok(Handshake(builder(mode, private, secret)?.remote_public_key(laptop)?.build_initiator()?))
    }

    pub fn laptop(mode: u8, private: &Key, secret: Option<&Key>) -> Result<Handshake, Error> {
        Ok(Handshake(builder(mode, private, secret)?.build_responder()?))
    }

    pub fn write(&mut self, payload: &[u8]) -> Result<Vec<u8>, Error> {
        let mut out = vec![0; payload.len() + 256];
        let n = self.0.write_message(payload, &mut out)?;
        out.truncate(n);
        Ok(out)
    }

    pub fn read(&mut self, frame: &[u8]) -> Result<Vec<u8>, Error> {
        let mut out = vec![0; frame.len()];
        let n = self.0.read_message(frame, &mut out)?;
        out.truncate(n);
        Ok(out)
    }

    /// The other device's key, proven by the handshake, and the channel to talk over.
    pub fn finish(self) -> Result<(Key, Channel), Error> {
        let remote = to_key(self.0.get_remote_static().unwrap_or_default())?;
        Ok((remote, Channel(self.0.into_transport_mode()?)))
    }
}

/// First byte of a frame of live sound: an Opus packet follows. Any other byte means the phone ended it.
pub const SOUND: u8 = 0;

/// First byte of a frame of the live screen: a piece of one H.264 picture follows, or its last one. A frame with any other
/// first byte is a message.
pub const VIDEO: u8 = 0;
pub const VIDEO_END: u8 = 1;

/// What a phone does with the laptop while it shows the live screen or is its touchpad.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Input {
    /// The pointer goes to this place on the screen that is shown, as a share of it.
    To { x: f32, y: f32 },
    /// The pointer goes this much further.
    By { x: f32, y: f32 },
    /// 1 is the left button, 2 the middle one, 3 the right one.
    Button { n: u8, down: bool },
    Scroll { x: f32, y: f32 },
    Text { s: String },
    /// Such as "enter" or "ctrl+c".
    Key { name: String },
    /// Show this monitor instead.
    Screen { name: String },
    End,
}

pub struct Channel(TransportState);

impl Channel {
    pub fn seal<T: Serialize>(&mut self, msg: &T) -> Result<Vec<u8>, Error> {
        let plain = serde_json::to_vec(msg)?;
        if plain.len() > MAX_PLAIN {
            return Err(Error::Format("That message is too long.".into()));
        }
        let mut out = vec![0; plain.len() + 16];
        let n = self.0.write_message(&plain, &mut out)?;
        out.truncate(n);
        Ok(out)
    }

    pub fn seal_raw(&mut self, plain: &[u8]) -> Result<Vec<u8>, Error> {
        let mut out = vec![0; plain.len() + 16];
        let n = self.0.write_message(plain, &mut out)?;
        out.truncate(n);
        Ok(out)
    }

    pub fn open_raw(&mut self, frame: &[u8]) -> Result<Vec<u8>, Error> {
        let mut out = vec![0; frame.len()];
        let n = self.0.read_message(frame, &mut out)?;
        out.truncate(n);
        Ok(out)
    }

    pub fn open<T: serde::de::DeserializeOwned>(&mut self, frame: &[u8]) -> Result<T, Error> {
        let mut out = vec![0; frame.len()];
        let n = self.0.read_message(frame, &mut out)?;
        Ok(serde_json::from_slice(&out[..n])?)
    }
}

/// Sent by the phone inside the last pairing message.
#[derive(Debug, Serialize, Deserialize)]
pub struct Hello {
    pub name: String,
}

/// Phone to laptop. There is no variant that runs a shell command.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum ToLaptop {
    /// `id` names the command in both logs. `at` is the phone's clock in unix seconds.
    Do {
        id: String,
        at: i64,
        text: String,
        /// Part of the conversation, so it and its answer show on every device.
        #[serde(default)]
        chat: bool,
    },
    /// What is new in the conversation since `since`. With `wait` the answer is held back until something is.
    Chat {
        id: String,
        since: u64,
        #[serde(default)]
        wait: bool,
        /// For how many seconds at most. Zero leaves it to the laptop.
        #[serde(default)]
        hold: u32,
        /// Only what matters at once, and no slider or percentage, so that a phone in a pocket can sleep.
        #[serde(default)]
        calm: bool,
        #[serde(default)]
        phone: chat::Phone,
    },
    /// Asks for the part of a screen picture that starts at `at`.
    Picture { id: String, name: String, at: u64 },
    /// Somebody looks at the laptop's screen on the phone. Answered with a new picture, which is not part of the
    /// conversation.
    Look { id: String },
    /// Asks what the kernel said since the laptop started. Without `all` only warnings and worse.
    Kernel {
        id: String,
        #[serde(default)]
        all: bool,
    },
    Ping {
        #[serde(default)]
        id: String,
    },
    /// Pauses, resumes or cancels a job in the laptop's list.
    Job {
        id: String,
        job: String,
        act: chat::JobAct,
    },
    /// A change to the reminders. Answered with a Result.
    Rem { id: String, change: Change },
    /// Asks for the reminders.
    Sync { id: String },
    /// The answer to a question: `n` is the chosen option, or none for "no".
    Pick {
        id: String,
        ask: String,
        n: Option<usize>,
        #[serde(default)]
        chat: bool,
    },
    /// Text for the laptop's clipboard.
    Clip { id: String, text: String },
    /// The phone wants to pair over Bluetooth: the laptop lets itself be reached there for a moment, and answers with
    /// its Bluetooth address.
    Blue { id: String },
    /// Part of a file for the laptop, in order. Files only travel over the local network, never through the relay.
    Put {
        id: String,
        name: String,
        size: u64,
        at: u64,
        data: String,
        /// "photo" for a new picture that the phone sends by itself.
        #[serde(default)]
        kind: String,
    },
    /// Asks for the part of an offered file that starts at `at`.
    Get { id: String, at: u64 },
    /// What is in a folder of the laptop, from entry `from` on. An empty path asks for the places where one can begin.
    /// `deep` asks for every file below it instead.
    Folder {
        id: String,
        path: String,
        #[serde(default)]
        from: usize,
        #[serde(default)]
        deep: bool,
    },
    /// Fetches a file from `at` on, all in one go: one that was offered, or the one at `path`. After `Flow` only frames
    /// that begin with `FILE` come until it is complete, then the connection goes on as before.
    Pull {
        id: String,
        #[serde(default)]
        path: String,
        #[serde(default)]
        at: u64,
    },
    /// Sends a file in one go. `Flow` says from where on: the laptop keeps what it got when the connection was lost.
    Push {
        id: String,
        name: String,
        /// Where it goes below the folder for received files.
        #[serde(default)]
        folder: String,
        size: u64,
        #[serde(default)]
        kind: String,
        /// It is number `nth`, from 1, of so many that belong together.
        #[serde(default)]
        nth: u32,
        #[serde(default)]
        of: u32,
    },
    /// The app wants its new version. The laptop puts it there itself if it can, which asks nobody anything.
    Install { id: String },
    /// Opens a film, a song, a picture or a document on the laptop.
    Show { id: String, path: String },
    /// An alarm rings on the phone, or the phone rings to be found. Over the local network the answer is held back
    /// until somebody decides, for a short while, and the phone then asks again.
    Ringing {
        id: String,
        name: String,
        #[serde(default)]
        kind: Kind,
        snooze: bool,
        /// Whether the laptop's music pauses for a call.
        #[serde(default = "yes")]
        pause: bool,
    },
    /// Starts live sound on this connection. After "ok" the phone only sends sound frames, see `SOUND`.
    /// Only over the local network.
    Sound { id: String, name: String, channels: u8 },
    /// Starts the other direction: after "ok" the laptop only sends sound frames, with its own sound as samples.
    /// Only over the local network.
    Hear { id: String },
    /// Starts the live screen on this connection. After "ok" the laptop sends pictures, see `VIDEO`, and the phone sends
    /// `Input`. Without `picture` the phone is only a mouse and a keyboard. Only over the local network.
    View {
        id: String,
        #[serde(default)]
        screen: String,
        #[serde(default = "yes")]
        picture: bool,
    },
    /// A notification on the phone, to show it here too. Only over the local network. The same id replaces it.
    Note {
        id: String,
        /// The app's package name.
        app: String,
        name: String,
        title: String,
        text: String,
        /// It takes a written answer.
        reply: bool,
        /// A one-time code found in it.
        #[serde(default)]
        code: Option<String>,
        /// When it came, if that was while the laptop was away. Such a one is only counted, not shown.
        #[serde(default)]
        at: i64,
    },
    /// That notification is gone from the phone.
    Gone { id: String },
    /// Part of the list of the phone's apps, in order. Only over the local network.
    Apps { id: String, first: bool, last: bool, list: Vec<PhoneApp> },
    /// That ringing has ended.
    Quiet { id: String },
    /// Play the phone's sound on the laptop over Bluetooth, or end that. `name` is what the phone is called there.
    Tune {
        id: String,
        on: bool,
        #[serde(default)]
        name: String,
    },
    /// Part of the names in the phone's contacts, without any number. Only over the local network.
    People { id: String, first: bool, last: bool, list: Vec<Person> },
    /// Something to show on the laptop, such as how an Act went.
    Said { id: String, text: String },
    /// The offered file arrived, or is not wanted.
    Drop { id: String, got: bool },
}

/// The laptop needs an answer before it does something.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ask {
    pub id: String,
    /// One option means "really do this?".
    pub options: Vec<String>,
    /// Unix seconds. Later answers do nothing.
    pub until: i64,
}

/// What a Ringing is about.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Alarm,
    /// An incoming call.
    Call,
    /// A call that was answered.
    Talking,
    /// Sound from the phone plays on the laptop.
    Sound,
}

fn yes() -> bool {
    true
}

/// An app on the phone, with its icon as WebP in Base64.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhoneApp {
    pub package: String,
    pub name: String,
    #[serde(default)]
    pub icon: String,
}

/// What a phone can be told to do.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PhoneAct {
    /// Nothing yet.
    Wait,
    Stop,
    Snooze,
    Find,
    Mute,
    Unmute,
    Answer,
    /// Rejects a call, or hangs up.
    Reject,
    /// Silences the ringer for this call only.
    Hush,
    /// Asks the person at the phone to share its microphone.
    Listen,
    /// Ends the live sound.
    Unlisten,
    /// Answers the message in a notification.
    Reply,
    /// Removes a notification.
    Dismiss,
    /// The phone's hotspot. It ends by itself if the laptop does not show up in it.
    SpotOn,
    SpotOff,
    /// Do not disturb on the phone.
    QuietOn,
    QuietOff,
    /// Sends `text` to the person whose name is in `ring`, as an SMS.
    Text,
    /// Opens the address in `text`.
    Link,
    /// Shows the number of the person in `ring`, ready to be called.
    Dial,
    /// Calls the person in `ring` right away.
    Call,
    /// Sends `text` to the person in `ring` with WhatsApp.
    Whats,
    /// Gives the offered file with the id `text` to the person in `ring` with WhatsApp.
    Share,
    /// Opens the app `ring` on the phone itself. `text` is its name.
    Launch,
    /// For so many seconds as `text` says the phone does not go to sleep, because one of its apps is in a window on the
    /// laptop. Its screen gets dim as usual, and nothing else about it changes.
    Awake,
    /// The laptop's sound comes out of the phone.
    Hear,
    /// Ends that.
    Unhear,
}

/// Somebody in the phone's contacts.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    pub name: String,
    /// WhatsApp knows them.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub whats: bool,
    /// A favourite.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub star: bool,
}

/// A file the laptop has for a phone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    pub id: String,
    pub name: String,
    pub size: u64,
    /// The person asked for it on this phone, so there is nothing left to confirm.
    pub ready: bool,
}

/// A file or a folder on the laptop.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub name: String,
    pub path: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dir: bool,
    pub size: u64,
    /// When it was changed last.
    pub at: i64,
}

/// Laptop to phone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum ToPhone {
    Paired {
        name: String,
        relay: Option<RelayAccess>,
    },
    Result {
        id: String,
        ok: bool,
        msg: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ask: Option<Ask>,
    },
    /// Also brings the phone up to date on how to reach the laptop.
    Pong {
        id: String,
        name: String,
        relay: Option<RelayAccess>,
        addrs: Vec<String>,
        port: u16,
        /// Battery, volume and what is playing, in words.
        #[serde(default)]
        status: String,
        /// Files waiting for this phone.
        #[serde(default)]
        offers: Vec<Offer>,
    },
    Part {
        id: String,
        data: String,
    },
    /// `name` is the folder's own. `up` is the one above it, if the phone may look there.
    Folder {
        id: String,
        name: String,
        #[serde(default)]
        up: Option<String>,
        list: Vec<Entry>,
        more: bool,
    },
    /// A file goes over this connection now, from `at` on.
    Flow {
        id: String,
        name: String,
        size: u64,
        at: u64,
    },
    Chat {
        id: String,
        news: chat::News,
    },
    /// The live screen: the monitors, and the one that is shown with its size. `asking` while the user has to allow it on the
    /// laptop first.
    Live {
        screens: Vec<String>,
        shown: String,
        w: u32,
        h: u32,
        #[serde(default)]
        asking: bool,
    },
    /// A new picture of the screen. Its parts are asked for with Picture.
    Look {
        id: String,
        name: String,
        size: u64,
        #[serde(default)]
        screens: Vec<chat::Screen>,
    },
    /// The kernel's log, the newest line last, and how many lines of the firewall are not in it.
    Kernel {
        id: String,
        list: Vec<chat::KernelLine>,
        firewall: u32,
    },
    /// `ring` says which ringing is meant; empty means any. Each id counts once.
    Act {
        id: String,
        act: PhoneAct,
        ring: String,
    },
    /// Something to show on the phone.
    Notice {
        id: String,
        title: String,
        text: String,
    },
    Refused {
        why: String,
    },
    /// All reminders. `rev` only grows, so an older list never replaces a newer one.
    Reminders {
        rev: i64,
        list: Vec<Reminder>,
        /// Rung on the laptop in the last day and not dismissed yet. A phone that has not rung them does so.
        rung: Vec<Reminder>,
        /// The laptop's time zone, which repeating reminders follow on every device.
        tz: String,
    },
    /// The time at `due` was dismissed on the laptop.
    Dismiss {
        rid: String,
        due: i64,
    },
}

/// What a phone needs to use the relay. The token is only for this phone and dies with its pairing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RelayAccess {
    pub url: String,
    pub room: String,
    pub token: String,
    /// Seconds a command may wait for the laptop.
    pub ttl: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(mut phone: Handshake, mut laptop: Handshake) -> Result<(Key, Channel, Key, Channel), Error> {
        laptop.read(&phone.write(&[])?)?;
        phone.read(&laptop.write(&[])?)?;
        laptop.read(&phone.write(b"hi")?)?;
        let (a, b) = (phone.finish()?, laptop.finish()?);
        Ok((a.0, a.1, b.0, b.1))
    }

    #[test]
    fn pairing_and_session() {
        let (p, l, s) = (generate().unwrap(), generate().unwrap(), random());
        for (mode, psk) in [(MODE_PAIR, Some(&s)), (MODE_SESSION, None)] {
            let (seen_l, mut a, seen_p, mut b) = run(
                Handshake::phone(mode, &p.private, &l.public, psk).unwrap(),
                Handshake::laptop(mode, &l.private, psk).unwrap(),
            )
            .unwrap();
            assert_eq!((seen_l, seen_p), (l.public, p.public));
            let frame = a.seal(&ToLaptop::Ping { id: String::new() }).unwrap();
            assert_eq!(b.open::<ToLaptop>(&frame).unwrap(), ToLaptop::Ping { id: String::new() });
            assert!(b.open::<ToLaptop>(&frame).is_err(), "the same frame twice is rejected");
        }
    }

    #[test]
    fn wrong_secret_or_laptop_fails() {
        let (p, l, other) = (generate().unwrap(), generate().unwrap(), generate().unwrap());
        let (s1, s2) = (random(), random());
        assert!(run(
            Handshake::phone(MODE_PAIR, &p.private, &l.public, Some(&s1)).unwrap(),
            Handshake::laptop(MODE_PAIR, &l.private, Some(&s2)).unwrap()
        )
        .is_err());
        assert!(run(
            Handshake::phone(MODE_SESSION, &p.private, &l.public, None).unwrap(),
            Handshake::laptop(MODE_SESSION, &other.private, None).unwrap()
        )
        .is_err());
    }

    #[test]
    fn public_from_private() {
        let k = generate().unwrap();
        assert_eq!(public(&k.private).unwrap(), k.public);
    }

    #[test]
    fn recorded_session_cannot_be_replayed() {
        let (p, l) = (generate().unwrap(), generate().unwrap());
        let mut phone = Handshake::phone(MODE_SESSION, &p.private, &l.public, None).unwrap();
        let mut laptop = Handshake::laptop(MODE_SESSION, &l.private, None).unwrap();
        let first = phone.write(&[]).unwrap();
        laptop.read(&first).unwrap();
        phone.read(&laptop.write(&[]).unwrap()).unwrap();
        let third = phone.write(&[]).unwrap();
        laptop.read(&third).unwrap();
        // The attacker sends the same bytes to a new connection.
        let mut again = Handshake::laptop(MODE_SESSION, &l.private, None).unwrap();
        again.read(&first).unwrap();
        again.write(&[]).unwrap();
        assert!(again.read(&third).is_err());
    }

    #[test]
    fn altered_bytes_are_rejected() {
        let (p, l) = (generate().unwrap(), generate().unwrap());
        let (_, mut a, _, mut b) = run(
            Handshake::phone(MODE_SESSION, &p.private, &l.public, None).unwrap(),
            Handshake::laptop(MODE_SESSION, &l.private, None).unwrap(),
        )
        .unwrap();
        let mut frame = a.seal(&ToLaptop::Ping { id: String::new() }).unwrap();
        frame[3] ^= 1;
        assert!(b.open::<ToLaptop>(&frame).is_err());
    }

    /// The app has the same line in its tests. What it packs itself looked different before, and still has to be read.
    #[test]
    fn pictures_in_messages() {
        let b = [0xfb, 0xef, 0xbe, 0xff, 0xff, 0xff, 1];
        assert_eq!(base64(&b), "----____AQ");
        for s in ["----____AQ", "++++////AQ=="] {
            assert_eq!(unbase64(s).unwrap(), b);
        }
        assert!(unbase64("a").is_err() && unbase64("ab c").is_err());
    }

    /// A panic would stop the agent, or the app. Overflow counts as one in test builds.
    #[test]
    fn strange_input_does_no_harm() {
        const WORDS: &str = "remind me in at on every next to 5 5pm 25:61 12:60am 0 -1 99999999999999999999 1e9 ½ 𝟝 half an a \
            hour minutes days weeks years weekday monday tomorrow tonight noon 31 30th february feb 2026-02-30 29.02 and until \
            open volume brightness up down set cancel reminder reminders all send file phone clipboard \
            İİİ ß ﬁn \u{0} \u{202e} a.m p.m % \"\" … ' 🙂 é : / 4294967296 256 101 0x10 please hey can you";
        let words: Vec<&str> = WORDS.split(' ').filter(|w| !w.is_empty()).collect();
        // Side by side, as each takes a while.
        std::thread::scope(|all| {
            for seed in [0x2545_f491_4f6c_dd1du64, 0x9e37_79b9_7f4a_7c15, 0xd1b5_4a32_d192_ed03, 0x94d0_49bb_1331_11eb] {
                let words = &words;
                all.spawn(move || {
                    let mut x = seed;
                    let mut next = move |n: usize| {
                        x ^= x << 13;
                        x ^= x >> 7;
                        x ^= x << 17;
                        (x % n as u64) as usize
                    };
                    let zones = ["Asia/Kolkata", "America/New_York", "Pacific/Apia", "UTC"];
                    for _ in 0..5_000 {
                        let mut s = String::new();
                        for _ in 0..next(12) {
                            s += words[next(words.len())];
                            // Mostly spaces, sometimes glued together or cut anywhere.
                            s += ["", " ", " ", " ", " ", "\n", "-"][next(7)];
                        }
                        let at = [0, 951_782_400, 1_774_746_000, 4_102_444_799, next(1 << 32) as i64][next(5)];
                        let now = remind::zoned(at, &jiff::tz::TimeZone::get(zones[next(4)]).unwrap());
                        if let intent::Intent::Do(intent::Action::Remind { when, text }) = intent::parse(&s, &now) {
                            let r = remind::Reminder::new("0".repeat(32), text, when, &now);
                            let _ = (r.valid(), r.describe(&now), r.after(at, &now));
                        }
                        let _ = intent::parse_when(&s, &now);
                        let _ = (PairCode::decode(&s), PairCode::decode(&format!("LINKAGENT:1:{s}")), unhex(&s), unbase64(&s));
                        let _ = mail::unpack(s.as_bytes());
                    }
                });
            }
        });
        assert!(matches!(intent::parse(&"a".repeat(60_000), &jiff::Zoned::now()), intent::Intent::Ask(_)));
    }
}
