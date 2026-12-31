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
    /// A picture of the laptop's screen, or one that a program sent, by its name in data/screenshots.
    Picture {
        name: String,
        size: u64,
        /// Where each monitor is in it, if there are several.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        screens: Vec<Screen>,
        /// How long it plays, if it is a sound. An older app takes it for a picture that never comes, and shows the text.
        #[serde(default, skip_serializing_if = "nothing")]
        secs: f32,
        /// How loud a sound is from its start to its end, each from 0 to 100.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        wave: Vec<u8>,
    },
    /// A request with several steps, and how far it is.
    Steps { list: Vec<Step> },
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    pub text: String,
    /// None until its turn has come.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<State>,
    /// What came of it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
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

fn nothing(x: &f32) -> bool {
    *x <= 0.0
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
    /// Which device it was written on, or which program says it, such as "Claude". Empty for LinkAgent itself.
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
    /// Shown as a notification even while the app is open.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ping: bool,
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

/// One line of the kernel's log. `level` is 0 to 7, the lower the worse, and `n` how often it came in a row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KernelLine {
    pub level: u8,
    pub at: i64,
    pub text: String,
    pub n: u32,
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
    /// How hot, how busy and how full it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vitals: Option<Vitals>,
    /// Nobody wants to be disturbed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub quiet: bool,
    /// The laptop's Bluetooth address, for a phone that is near but not on the same network.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub blue: String,
    /// The picture on its desktop, by name and size, if it is one. The phone asks for it like for any picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paper: Option<(String, u64)>,
    /// The recorded names of who may write, in one file that is asked for in the same way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voices: Option<(String, u64)>,
    /// The lights of its keyboard and mouse.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lights: Option<Lights>,
    /// The program in front, if one is. Never what its window shows.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub front: String,
}

/// How the progress grows over the keyboard.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarStyle {
    /// All keys, from the left.
    #[default]
    Fill,
    /// F1 to F12.
    Row,
    /// From the middle to both sides.
    Middle,
    /// From the space bar up.
    Rise,
}

/// What the dark keyboard can tell, the most urgent first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Signal {
    Call,
    Failed,
    /// An agent asks something, or wrote.
    Claude,
    Message,
}

/// Whether the keyboard shows it, and in which colour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tell {
    pub what: Signal,
    pub on: bool,
    pub colour: [u8; 3],
}

impl Tell {
    /// Nothing is on before the user wants it.
    pub fn all() -> Vec<Tell> {
        [(Signal::Call, [255, 255, 255]), (Signal::Failed, [255, 0, 0]), (Signal::Claude, [255, 80, 0]), (Signal::Message, [0, 0, 255])]
            .map(|(what, colour)| Tell { what, on: false, colour }).into()
    }
}

/// Whether everything is dark, or only the keyboard and the mouse, and what can be chosen for them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lights {
    pub out: bool,
    /// Out, and the keyboard shows nothing at all.
    pub total: bool,
    pub dark: bool,
    /// There is a keyboard whose lights can be set. The rest is only known once somebody asked for it.
    pub keyboard: bool,
    pub mode: u8,
    pub colour: Option<[u8; 3]>,
    /// Both out of a hundred.
    pub bright: u8,
    pub mouse: Option<u8>,
    pub dpi: Option<u16>,
    /// There is a mouse that only the administrator may set.
    pub asks: bool,
    /// In "lights out" the keyboard shows the progress of what runs, in this colour. None is a rainbow.
    pub bar: bool,
    pub bar_colour: Option<[u8; 3]>,
    pub bar_style: BarStyle,
    pub mouse_stays: bool,
    /// In the dark the number pad goes from blue to red. Pure red is above these limits: graphics card, drive, memory.
    pub heat: bool,
    pub limits: [u8; 3],
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub signals: Vec<Tell>,
    /// The mouse glows with them.
    pub mouse_tells: bool,
    /// How bright the keyboard is in the dark, out of a hundred.
    pub glow: u8,
    /// The colour of each key, six letters each, in the keyboard's own order.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub keys: String,
}

/// The laptop's own values. Only measured while somebody looks at them.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Vitals {
    /// In °C: the processor, the graphics card if it is awake, and the drive.
    pub cpu: Option<i16>,
    pub gpu: Option<i16>,
    pub drive: Option<i16>,
    /// Turns per minute, for each fan that can be read.
    pub fans: Vec<u32>,
    /// How busy the processor is, in percent.
    pub load: Option<u8>,
    /// In MB.
    pub memory: u32,
    pub of: u32,
    /// Memory on the drive or packed, and the graphics card's own, also in MB.
    pub swap: u32,
    pub swap_of: u32,
    pub video: u32,
    pub video_of: u32,
    /// Seconds since it was started.
    pub up: u64,
    /// The Wi-Fi's name, and how strong it is in percent.
    pub wifi: String,
    pub signal: Option<u8>,
    /// The program that works hardest while the laptop is busy, its part of the processor in percent, and whether it has a
    /// window that can be closed.
    pub top: String,
    pub part: u8,
    pub closes: bool,
    /// Minutes until the battery is empty, or full while it charges.
    pub lasts: Option<u32>,
    /// Free space in GB, only when there is little.
    pub room: Option<u32>,
    /// It saves power, which also keeps it cool.
    pub saver: bool,
}

impl Vitals {
    /// Hot enough that something should be done about it.
    pub fn hot(&self) -> bool {
        self.cpu.is_some_and(|c| c >= 88) || self.gpu.is_some_and(|c| c >= 85)
    }
}

/// What another program, such as an AI agent, says about its work.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    /// Who works, and on what. A new report of the same two replaces the last one.
    pub from: String,
    pub task: String,
    pub text: String,
    pub phase: Phase,
    pub percent: Option<u8>,
    pub at: i64,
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
    /// The app's version there. An old one does not know every order.
    pub app: u32,
    /// How strong its Wi-Fi is, in percent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signal: Option<u8>,
    /// What the user has not allowed there yet, in plain words.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub off: Vec<String>,
    /// When its own clock rings next, in seconds since 1970.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alarm: Option<i64>,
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
    /// What other programs say about their work, all of it, when something about that changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reports: Option<Vec<Report>>,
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

