//! The one conversation that the phone and the laptop's widget both show, and what is running on the laptop.
use crate::Ask;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// The laptop has it and is on it. The text says what it is doing.
    Working,
    #[default]
    Done,
    Failed,
}

/// Says a sentence for the person who presses it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Button {
    pub label: String,
    pub say: String,
}

/// What a line shows besides its text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Card {
    /// The jobs with these ids, live.
    Jobs { ids: Vec<String> },
    /// A picture of the laptop's screen, by its name in data/screenshots.
    Picture {
        name: String,
        size: u64,
        /// Where each monitor is in it, if there are several.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        screens: Vec<Screen>,
    },
}

/// One monitor in a picture of all of them. Its place is a share of the whole picture, from 0 to 1.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Screen {
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// One message. It is sent again, with a higher `rev`, whenever something about it changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub id: String,
    #[serde(default)]
    pub rev: u64,
    pub at: i64,
    /// Written by the person, not by LinkAgent.
    #[serde(default)]
    pub me: bool,
    /// Which device it was written on.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub from: String,
    pub text: String,
    #[serde(default)]
    pub state: State,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<Ask>,
    /// What was chosen, once the question is answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<Card>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<Button>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    #[default]
    Running,
    Paused,
    Done,
    Failed,
}

/// A download, a file copy or anything else that takes a while.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    pub id: String,
    pub name: String,
    /// Who does it, such as "Chrome".
    pub by: String,
    pub phase: Phase,
    /// 0 to 100, or none while nobody knows.
    pub percent: Option<u8>,
    pub done: u64,
    pub total: u64,
    /// Bytes per second.
    pub speed: u64,
    /// Seconds.
    pub left: Option<u64>,
    /// Why it failed, or where the file is.
    pub note: String,
    pub can_pause: bool,
    pub can_cancel: bool,
}

impl Job {
    pub fn active(&self) -> bool {
        matches!(self.phase, Phase::Running | Phase::Paused)
    }
}

/// What can be done to a job.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobAct {
    Pause,
    Resume,
    Cancel,
}

/// A program on the laptop that plays something, or that makes a sound right now.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Player {
    /// As commands call it, such as "Spotify" or "YouTube".
    pub name: String,
    /// Title and artist. Empty for one that only makes a sound.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    pub playing: bool,
    /// Whether there is a next one.
    pub skips: bool,
    /// Its own volume, if it has one.
    pub volume: Option<u8>,
    pub muted: bool,
    /// How many seconds it takes, or 0 if nobody knows.
    pub long: u32,
    /// How many seconds of it are over. While it plays, when it would have begun, in seconds since 1970.
    pub at: i64,
}

/// The laptop at a glance, for sliders and the headline.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Laptop {
    pub name: String,
    pub battery: Option<u8>,
    pub charging: bool,
    pub volume: Option<u8>,
    pub muted: bool,
    pub brightness: Option<u8>,
    /// Title and artist of what plays, or is paused.
    pub song: String,
    pub playing: bool,
    /// Everything that plays, is paused or makes a sound.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub players: Vec<Player>,
    /// What the headphones are called, if sound goes to some.
    pub headphones: String,
    /// Names of the user's routines.
    pub routines: Vec<String>,
    /// Nobody wants to be disturbed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub quiet: bool,
    /// The laptop's Bluetooth address, for a phone that is near but not on the same network.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub blue: String,
    /// The picture on its desktop, by name and size, if it is one. The phone asks for it like for any picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paper: Option<(String, u64)>,
}

/// Something the laptop does without being asked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Auto {
    /// The word for its switch: "auto codes off".
    pub name: String,
    pub text: String,
    pub on: bool,
}

/// The phone at a glance, as it last said.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Phone {
    pub battery: Option<u8>,
    pub charging: bool,
    /// Its screen is locked, so it cannot show its apps on the laptop.
    pub locked: bool,
    /// The UDP port where it hears a knock, see `KNOCK`.
    pub door: Option<u16>,
    /// Android may stop the app there while the screen is off, because the user has not allowed otherwise yet.
    pub nap: bool,
    /// Whether its hotspot is on. None as long as the user has not allowed LinkAgent to switch it.
    pub spot: Option<bool>,
    /// It is on Wi-Fi, but finds no internet there.
    pub dead: bool,
    /// The app has just started, so it only knows what it had written down.
    pub fresh: bool,
}

/// Something for a phone that is listening right now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Order {
    /// Each counts once.
    pub id: String,
    pub act: crate::PhoneAct,
    pub ring: String,
    /// The answer to a message.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

/// What a program on the laptop announced. The app shows it on a page of its own and never as a notification of Android's.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notice {
    pub id: u64,
    pub rev: u64,
    pub at: i64,
    pub app: String,
    pub title: String,
    pub text: String,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notices {
    /// Whatever the other side still has besides these is gone.
    pub whole: bool,
    pub list: Vec<Notice>,
}

/// Everything that is newer than what the other side has.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct News {
    pub rev: u64,
    pub lines: Vec<Line>,
    /// All of them, when anything about them changed.
    pub jobs: Option<Vec<Job>>,
    /// What happens once they are done, such as "Shut down".
    pub after: String,
    pub laptop: Option<Box<Laptop>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub orders: Vec<Order>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notices: Option<Notices>,
    /// What the laptop does by itself, all of it, when a switch changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto: Option<Vec<Auto>>,
    /// What was copied on the laptop, for the phone's clipboard.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<String>,
    /// Grows with every change to the notes and lists. The phone asks for them when it is near.
    #[serde(skip_serializing_if = "is_zero")]
    pub lists: u64,
    /// The version of the app that the laptop has ready, for a phone with an older one.
    #[serde(skip_serializing_if = "is_zero")]
    pub app: u64,
    /// A file waits to be fetched.
    pub files: bool,
    /// Grows with every change to the reminders.
    pub reminders: u64,
    /// The laptop goes to sleep now. It knocks when it is back.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub asleep: bool,
}
fn is_zero(n: &u64) -> bool {
    *n == 0
}

