//! Deterministic text-to-action parser. No network, no AI.
use crate::asks::{Glass, Vital};
use crate::plan::Step;
use crate::seek::Query;
use crate::looks::look;
pub use crate::looks::{Look, Span};
use crate::chat::JobAct;
use crate::fuzzy::{command_word, distance};
use crate::timeparse::{self, When};
use crate::PhoneAct;
use jiff::Zoned;

/// Which device a message is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goal {
    /// Not the one it was written on.
    Other,
    Phone,
    Laptop,
    Both,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Remind {
        when: When,
        text: String,
    },
    ListReminders,
    /// Rings aloud, on the phone and the laptop, until somebody stops it.
    Alarm {
        when: When,
        text: String,
    },
    ListAlarms,
    /// Some words or the time of it, "all", or nothing if there is only one.
    CancelAlarm(String),
    /// An id, some words of the text, or "all".
    CancelReminder(String),
    /// Written down for later. Empty shows what is there.
    Note(String),
    Open(String),
    VolumeGet,
    VolumeSet(u8),
    VolumeStep(i8),
    /// None toggles.
    Mute(Option<bool>),
    Lock,
    BrightnessGet,
    /// Lights of the keyboard and the mouse, and the screens.
    Light(crate::glow::Light),
    BrightnessSet(u8),
    BrightnessStep(i8),
    Media(Media),
    /// For one program alone.
    Program(String, Knob),
    Battery,
    /// How much room is left.
    Disk,
    Running,
    Screenshot,
    ClipboardGet,
    Power(Power),
    /// Ask again which app is meant by this name.
    Forget(String),
    /// Put back the files that were sorted last.
    Undo,
    AiUsage,
    /// Send the file with these words in its name to a phone.
    SendFile(String),
    Phone(PhoneAct),
    /// The phone's hotspot. None asks how it is.
    Spot(Option<bool>),
    /// Whether it may turn on by itself.
    SpotAuto(bool),
    /// What happens by itself: the list, or a part of it switched on or off.
    Auto(Option<(String, bool)>),
    /// Do not disturb, on the laptop and the phone, for so many seconds. None ends it.
    Quiet(Option<i64>),
    /// Save power and stay cool, or go back to how it was.
    Saver(bool),
    /// Makes a noise so that somebody finds the laptop.
    Ring,
    /// What the phone's messages and mails are about.
    Look(Look),
    /// The phone's sound comes out of the laptop, over Bluetooth.
    Tune(bool),
    /// Go on with this page or video on the phone.
    Handoff,
    /// Send a message to somebody. Without a name it goes to whoever wrote last.
    Text(String, String),
    /// What programs on the laptop announced, or true to forget it.
    Notices(bool),
    /// How the downloads and other long jobs are going.
    Jobs,
    /// With some words of its name, or none for all.
    Job(JobAct, String),
    /// Once the running jobs are done. None forgets it.
    After(Option<Power>),
    /// Download this address.
    Fetch(String),
    /// Puts the download that waits for room on this drive.
    Place(String),
    /// Downloads something that is known by its name.
    Grab(String),
    /// Installs a game from Steam.
    Install(String),
    /// Say when this is done: a program, "render", "build", "claude", or empty for whatever runs.
    Watch(String),
    /// The same, and then turn the laptop off or let it sleep.
    Once(String, Power),
    /// Say when the battery of the phone or the laptop is at so many percent. Empty for the one that is charging.
    Level(String, u8),
    /// Show a picture of the screen in the conversation.
    Screen,
    Help,
    /// The answer itself, for example of a sum.
    Say(String),
    /// Opens this address in the browser.
    Web(String),
    Net(Net),
    /// Closes the windows of a program. Asked first.
    Close(String),
    /// Looks for a file, to open or to send it.
    Find(Query),
    /// Several steps, in which one needs what another one found.
    Plan(Vec<Step>),
    /// What is in one of the user's folders.
    Folder(String),
    /// Calls somebody. Asked first where to speak.
    Dial(String),
    /// With true it is spoken on the laptop, otherwise on the phone.
    Call(String, bool),
    /// Whatever rings goes quiet.
    Hush,
    /// Sent as an SMS, because that was asked for.
    Sms(String, String),
    /// A notification on the phone with these words.
    /// Shown as a notification on the other device, or on the one that was named.
    Ping(String, Goal),
    /// Closes the windows that show the phone and its apps.
    PhoneWindows,
    /// Closes what was opened last.
    CloseLast,
    /// The brightness of one monitor: a number, and whether it is a step.
    Glow(Glass, i32, bool),
    Games,
    Vital(Vital),
    /// How far a build, a program or another agent is. Empty for all.
    Work(String),
    /// Which AI answers here.
    Who,
    /// How the phone is connected. True connects it anew.
    Link(bool),
    /// A game or program with that name, or else a song or video.
    Play(String),
    /// Shows the desktop.
    Desk,
    PhoneBattery,
    /// Off, asleep or restarted at that time.
    Later(Power, Zoned),
}

/// The laptop's own network.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Net {
    Wifi(bool),
    Blue(bool),
    Status,
}

/// What can be set or asked about one program.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Knob {
    /// How loud is it?
    Volume,
    Set(u8),
    Step(i8),
    /// None toggles.
    Mute(Option<bool>),
    Media(Media),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Media {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Now,
    /// So many seconds ahead, or back.
    Jump(i32),
    /// To this second of it.
    To(u32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Power {
    Sleep,
    Shutdown,
    Restart,
}

impl Action {
    /// What to ask before doing it, for actions that can lose work or cut the connection.
    pub fn confirm(&self) -> Option<&'static str> {
        match self {
            Action::Power(Power::Sleep) => Some("Put the laptop to sleep? It cannot be reached until someone wakes it."),
            Action::Power(Power::Shutdown) => Some("Shut down the laptop? Unsaved work is lost."),
            Action::Power(Power::Restart) => Some("Restart the laptop? Unsaved work is lost."),
            Action::Net(Net::Wifi(false)) => Some("Turn off the laptop's Wi-Fi? Your phone then only reaches it over Bluetooth or the cable."),
            _ => None,
        }
    }

    /// Easy to put right again, so the AI may do it without asking first.
    pub fn harmless(&self) -> bool {
        use Action::*;
        matches!(
            self,
            Remind { .. }
                | ListReminders
                | Open(_)
                | VolumeGet
                | VolumeSet(_)
                | VolumeStep(_)
                | Mute(_)
                | BrightnessGet
                | BrightnessSet(_)
                | BrightnessStep(_)
                | Media(_)
                | Program(..)
                | Battery
                | Disk
                | Running
                | Jobs
                | Watch(_)
                | Level(..)
                | Screen
                | Help
                | Say(_)
                | Net(crate::intent::Net::Status)
                | Find(_)
                | Folder(_)
                | Alarm { .. }
                | ListAlarms
                | Glow(..)
                | Games
                | Vital(_)
                | Work(_)
                | Who
                | Link(_)
                | Hush
                | PhoneBattery
                | Auto(None)
                | Desk
        ) || matches!(self, Look(l) if l.harmless())
    }

    /// Whether it may be done although the sentence had to be guessed. What asks by itself is fine too.
    fn fine_as_a_guess(&self) -> bool {
        use Action::*;
        self.harmless()
            || self.confirm().is_some()
            || matches!(self, Phone(_) | Dial(_) | Ring | PhoneWindows | Handoff | Lock | Screenshot | SendFile(_) | ClipboardGet | After(None))
            || matches!(self, Job(JobAct::Pause | JobAct::Resume, _))
    }

    /// What to say while it is being done.
    pub fn doing(&self) -> &'static str {
        use Action::*;
        match self {
            Remind { .. } | CancelReminder(_) => "Changing your reminders",
            Alarm { .. } | CancelAlarm(_) => "Setting your alarms",
            ListAlarms => "Looking at your alarms",
            Vital(_) => "Asking the laptop's sensors",
            Work(_) => "Looking at what is running",
            Plan(_) => "Planning the steps",
            Folder(_) => "Looking into the folder",
            Link(_) => "Checking the connection",
            Glow(..) => "Setting the brightness",
            Call(..) => "Calling",
            Ping(..) => "Sending it",
            Sms(..) => "Sending it to your phone",
            ListReminders => "Looking at your reminders",
            Open(_) => "Opening it",
            VolumeGet | VolumeSet(_) | VolumeStep(_) | Mute(_) => "Setting the volume",
            BrightnessGet | BrightnessSet(_) | BrightnessStep(_) => "Setting the brightness",
            Media(_) | Program(_, Knob::Media(_)) => "Asking the music player",
            Program(..) => "Setting its volume",
            Battery | Level(..) => "Looking at the battery",
            Disk => "Looking at the disk",
            Running => "Looking at running programs",
            Screenshot | Screen => "Taking a picture of the screen",
            SendFile(_) => "Looking for the file",
            Phone(_) | Spot(_) | SpotAuto(_) => "Calling the phone",
            Notices(_) => "Looking at the notifications",
            Look(_) => "Looking at your messages",
            Text(..) => "Sending it",
            Handoff => "Looking at what is open",
            Tune(_) => "Calling the phone over Bluetooth",
            Ring => "Ringing",
            Jobs | Job(..) | After(_) => "Looking at the downloads",
            Watch(_) | Once(..) => "Looking at what is running",
            Install(_) => "Looking in Steam",
            Grab(_) => "Looking at what there is",
            Fetch(_) | Place(_) => "Starting the download",
            Web(_) => "Opening the page",
            Net(_) => "Looking at the network",
            Find(_) => "Looking for the file",
            Dial(_) => "Looking for the number",
            _ => "On it",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    Do(Action),
    /// Probably this, but typed so badly that it is better to ask. First how it is written properly.
    Maybe(String, Action),
    /// Understood, but something is missing or wrong.
    Ask(String),
    Unknown,
}

fn ask(s: &str) -> Intent {
    Intent::Ask(s.into())
}

pub(crate) fn clean(word: &str) -> String {
    let w = word.to_lowercase();
    let w = w.trim_matches(|c: char| matches!(c, ',' | '.' | '!' | '?' | ';' | '"'));
    match w {
        "a.m" => "am".into(),
        "p.m" => "pm".into(),
        "teh" | "hte" => "the".into(),
        _ => w.trim_end_matches('%').to_string(),
    }
}

/// Longer than any sensible sentence, and short enough that comparing it with every app's name takes no time.
const MAX: usize = 2000;

/// What somebody wants to be told.
fn told(input: &str) -> Option<&str> {
    let (one, rest) = input.trim_start().split_once(' ')?;
    let (two, mut rest) = rest.trim_start().split_once(' ')?;
    if !one.eq_ignore_ascii_case("tell") || !two.eq_ignore_ascii_case("me") {
        return None;
    }
    while let Some((w, more)) = rest.trim_start().split_once(' ').filter(|w| matches!(w.0.to_lowercase().as_str(), "about" | "the" | "my")) {
        rest = more;
        let _ = w;
    }
    (!rest.trim().is_empty()).then_some(rest)
}

/// Like `parse`, and also reads what was typed in a hurry. For what people type; steps that are kept use `parse`.
pub fn understand(input: &str, now: &Zoned) -> Intent {
    if let Some(i) = exact(input) {
        return i;
    }
    let plain = place(input);
    match gist(plain.as_deref().unwrap_or(input), now) {
        // "text mom asking when she comes" is the question itself.
        Intent::Do(Action::Text(who, text)) => Intent::Do(Action::Text(who, asked(text))),
        Intent::Do(Action::Sms(who, text)) => Intent::Do(Action::Sms(who, asked(text))),
        i => i,
    }
}

fn asked(text: String) -> String {
    match text.split_once(' ') {
        Some((a, rest)) if a.eq_ignore_ascii_case("asking") && !rest.trim().is_empty() => {
            let rest = rest.trim().trim_end_matches(['?', '.']);
            let rest = rest.strip_prefix("him ").or(rest.strip_prefix("her ")).or(rest.strip_prefix("them ")).unwrap_or(rest);
            format!("{rest}?")
        }
        _ => text,
    }
}

/// "open youtube on my laptop and then play lofi" is "play lofi on youtube": things happen on the laptop anyway.
fn place(input: &str) -> Option<String> {
    const STAGES: &[&str] = &["youtube", "yt", "spotify", "youtube music", "yt music", "netflix", "prime video", "prime", "twitch", "soundcloud", "apple music"];
    let all: Vec<&str> = input.split_whitespace().collect();
    let low: Vec<String> = all.iter().map(|w| w.trim_matches([',', '.', '!', '?']).to_lowercase()).collect();
    if !matches!(low.first()?.as_str(), "open" | "launch" | "start" | "play") {
        return None;
    }
    // Without "on my laptop", wherever that stands.
    let (mut keep, mut i) = (Vec::new(), 0);
    while i < low.len() {
        let next = |k: usize| low.get(i + k).map_or("", String::as_str);
        let device = |w: &str| matches!(w, "laptop" | "pc" | "computer");
        // "on the laptop speakers" is another thing.
        let ends = |k: usize| matches!(next(k), "" | "and" | "then" | "&" | "play" | "please");
        if i > 1 && matches!(low[i].as_str(), "on" | "in") && device(next(1)) && ends(2) {
            i += 2;
        } else if i > 1 && matches!(low[i].as_str(), "on" | "in") && matches!(next(1), "my" | "the" | "this") && device(next(2)) && ends(3) {
            i += 3;
        } else {
            keep.push(i);
            i += 1;
        }
    }
    let word = |k: usize| low[keep[k]].as_str();
    let text = |a: usize, b: usize| keep[a..b].iter().map(|i| all[*i]).collect::<Vec<_>>().join(" ");
    let n = keep.len();
    if word(0) != "play" {
        if let Some(p) = (1..n).find(|k| word(*k) == "play").filter(|p| p + 1 < n) {
            let mut end = p;
            while end > 1 && matches!(word(end - 1), "and" | "then" | "&") {
                end -= 1;
            }
            // "open and play something on youtube"
            if end == 1 && matches!(word(1), "and" | "then" | "&" | "play") {
                return Some(text(p, n));
            }
            let stage = keep[1..end].iter().map(|i| low[*i].as_str()).collect::<Vec<_>>().join(" ");
            if STAGES.contains(&stage.as_str()) {
                return Some(format!("{} on {stage}", text(p, n)));
            }
        }
    }
    (n < all.len() && n > 1).then(|| text(0, n))
}

#[cfg(test)]
mod place_tests {
    #[test]
    fn things_happen_on_the_laptop() {
        let now = "2026-12-26T13:00[Asia/Kolkata]".parse().unwrap();
        for (say, want) in [
            ("Open and play something on YouTube", r#"Do(Play("music mix on youtube"))"#),
            ("open youtube on laptop and then play something", r#"Do(Play("music mix on youtube"))"#),
            ("open youtube and play lofi beats", r#"Do(Play("lofi beats on youtube"))"#),
            ("Open YouTube on the laptop, then play Coldplay", r#"Do(Play("Coldplay on youtube"))"#),
            ("open youtube on laptop", r#"Do(Open("youtube"))"#),
            ("open spotify on my pc", r#"Do(Open("spotify"))"#),
            ("open youtube on my phone", r#"Do(Open("youtube on my phone"))"#),
            ("play lofi on youtube on my laptop", r#"Do(Play("lofi on youtube"))"#),
            ("open vlc", r#"Do(Open("vlc"))"#),
            ("text nikhil asking what the plan is today on whatsapp", r#"Do(Text("nikhil", "what the plan is today?"))"#),
        ] {
            assert_eq!(format!("{:?}", super::understand(say, &now)), want, "{say}");
        }
    }
}

fn gist(input: &str, now: &Zoned) -> Intent {
    use crate::ways::{read, When};
    if let Some(i) = read(input, now, When::Before) {
        return i;
    }
    if let Some(l) = crate::plan::read(input, now) {
        return Intent::Do(Action::Plan(l));
    }
    let strict = match strict(input, now) {
        i @ Intent::Do(_) => i,
        i => match read(input, now, When::After) {
            Some(Intent::Unknown) => return Intent::Unknown,
            Some(w) => w,
            None => i,
        },
    };
    // "tell me the battery" is "battery".
    if let (Intent::Unknown, Some(rest)) = (&strict, told(input)) {
        let i = gist(rest, now);
        if matches!(&i, Intent::Do(a) if a.harmless()) {
            return i;
        }
    }
    match &strict {
        Intent::Unknown | Intent::Ask(_) => {}
        Intent::Do(Action::Remind { text, .. }) if crate::messy::late_time(text) => {
            return match crate::messy::guess(input, now) {
                Some((_, Action::Remind { when, text: rest }, _)) if rest.len() < text.len() => Intent::Do(Action::Remind { when, text: rest }),
                _ => strict,
            };
        }
        _ => return strict,
    }
    match crate::messy::guess(input, now) {
        Some((_, a, off)) if !matches!(a, Action::Text(..) | Action::Sms(..)) && a.fine_as_a_guess() && off <= 5.0 => Intent::Do(a),
        // A message is only sent in the words that were typed.
        Some((_, Action::Text(..) | Action::Sms(..), _)) => strict,
        // "strt my hotspt" fits as a whole, a guess only by its words.
        other => match (read(input, now, When::Loose), other) {
            (Some(Intent::Do(a)), _) if a.fine_as_a_guess() && !matches!(a, Action::Text(..) | Action::Sms(..)) => Intent::Do(a),
            (_, Some((say, a, _))) => Intent::Maybe(say, a),
            _ => strict,
        },
    }
}

/// Words after "download" that do not name anything to get.
fn unnamed(rest: &str) -> bool {
    let all = |l: &[&str]| rest.split(' ').all(|w| l.contains(&w));
    all(&["how", "what", "show", "check", "see", "status", "progress", "complete", "yet", "left", "long", "speed", "list", "it", "that", "this", "on", "the", "laptop", "is", "to", "here", "over", "time", "page", "all", "them"])
}

/// What must not be read as words: a magnet link, and the name of a drive.
fn exact(input: &str) -> Option<Intent> {
    if let Some(l) = input.split_whitespace().find(|w| w.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("magnet:?"))) {
        return Some(Intent::Do(Action::Fetch(l.into())));
    }
    if let Some(l) = crate::glow::read(input) {
        return Some(Intent::Do(Action::Light(l)));
    }
    if let Some(on) = saver(input) {
        return Some(Intent::Do(Action::Saver(on)));
    }
    let low = input.trim().to_lowercase();
    let on = ["save it on ", "download it on ", "download it to ", "save it to ", "store it on "];
    if let Some(d) = on.iter().find_map(|s| low.strip_prefix(s)).filter(|d| !d.contains("phone")) {
        return Some(Intent::Do(Action::Place(d.trim().into())));
    }
    // "doenalod ubuntu". From the phone it is a file, which others know about.
    let words: Vec<String> = input.split_whitespace().map(clean).filter(|w| !w.is_empty()).collect();
    let lead = words.iter().take_while(|w| matches!(w.as_str(), "please" | "pls" | "hey" | "bro" | "can" | "could" | "u" | "you" | "and" | "linkagent" | "ok" | "okay")).count();
    let end = words.iter().rev().take_while(|w| matches!(w.as_str(), "please" | "pls" | "bro" | "lol" | "now")).count();
    if let Some((first, rest)) = words[lead..words.len().max(lead + end) - end].split_first() {
        // "instal hades from steam"
        if let [name @ .., "from" | "on" | "in" | "via" | "using" | "through", "steam"] = rest.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            let get = matches!(first.as_str(), "install" | "get" | "download") || crate::fuzzy::distance(first, "install") <= 2 || crate::fuzzy::distance(first, "download") <= 3;
            let name: Vec<&str> = name.iter().copied().skip_while(|w| matches!(*w, "the" | "game" | "me")).collect();
            if get && !name.is_empty() && first != "open" && first != "play" {
                return Some(Intent::Do(Action::Install(name.join(" "))));
            }
        }
        let is = |w: &str| w == "download" || ((6..=10).contains(&w.len()) && w.starts_with('d') && w.ends_with('d') && w != "downloaded" && crate::fuzzy::distance(w, "download") <= 3);
        let other = ["phone", "from", "photo", "folder", "done", "finished"];
        if let Some(url) = input.split_whitespace().find(|w| w.starts_with("https://") || w.starts_with("http://")).filter(|_| is(first) && rest.len() == 1) {
            return Some(Intent::Do(Action::Fetch(url.into())));
        }
        if is(first) && (1..7).contains(&rest.len()) && !rest.iter().any(|w| w.contains("://") || other.contains(&w.as_str())) {
            let what = rest.join(" ");
            // "download status" asks how it goes, and "it" needs something before it.
            if !unnamed(&what) {
                return Some(Intent::Do(Action::Grab(what)));
            }
        }
    }
    None
}

/// One order, written without mistakes. For what is kept, such as the steps of a routine.
pub fn parse(input: &str, now: &Zoned) -> Intent {
    use crate::ways::{read, When};
    if let Some(i) = exact(input) {
        return i;
    }
    let one = |i: Option<Intent>| i.filter(|i| !matches!(i, Intent::Do(Action::Plan(_))));
    if let Some(i) = one(read(input, now, When::Before)) {
        return i;
    }
    match strict(input, now) {
        i @ Intent::Do(_) => i,
        i => one(read(input, now, When::After)).unwrap_or(i),
    }
}

/// The same without the many other ways to say it.
pub(crate) fn strict(input: &str, now: &Zoned) -> Intent {
    if input.len() > MAX {
        return ask("That is too long for a command.");
    }
    let mut raw: Vec<&str> = input.split_whitespace().filter(|w| !clean(w).is_empty()).collect();
    let mut low: Vec<String> = raw.iter().map(|w| clean(w)).collect();
    loop {
        let t: Vec<&str> = low.iter().map(String::as_str).collect();
        let n = match t.as_slice() {
            ["please" | "hey" | "ok" | "okay" | "linkagent", _, ..] => 1,
            ["can" | "could" | "would", "you", _, ..] => 2,
            _ => 0,
        };
        if n == 0 {
            break;
        }
        raw.drain(..n);
        low.drain(..n);
    }
    if low.len() > 1 && low.last().is_some_and(|w| w == "please") {
        raw.pop();
        low.pop();
    }
    if let Some(first) = low.first_mut() {
        for want in ["remind", "reminders", "ping", "open", "launch", "volume", "cancel", "unmute", "lock", "send", "text", "whatsapp", "message", "call", "find", "search", "close", "play"] {
            let near = command_word(first, want) || want.len() >= 4 && crate::messy::slip(first, want) <= 0.7;
            if near && !matches!(first.as_str(), "reminder" | "rewind") && (first == want || !crate::messy::plain(first)) {
                *first = want.into();
                break;
            }
        }
    }
    let t: Vec<&str> = low.iter().map(String::as_str).collect();
    match t.as_slice() {
        [] => Intent::Unknown,
        t if crate::looks::handoff(t) => Intent::Do(Action::Handoff),
        t if let Some((who, n)) = crate::asks::level(t, input.contains('%')) => Intent::Do(Action::Level(who, n)),
        ["remind", "me", ..] => remind(&raw[2..], &t[2..], now),
        // "ping me at 6 to call mum": a time is what makes it a reminder.
        ["ping", "me", "in" | "at" | "tomorrow" | "tonight" | "every" | "on", ..] if !raw[2].starts_with('"') && timeparse::parse(&t[2..], now, true).is_some_and(|r| r.is_ok()) => remind(&raw[2..], &t[2..], now),
        ["remind", ..] => remind(&raw[1..], &t[1..], now),
        ["don't" | "dont" | "never", "let", "me", "forget", ..] if t.len() > 5 => {
            let skip = 4 + usize::from(matches!(t[4], "to" | "about" | "that"));
            remind(&raw[skip..], &t[skip..], now)
        }
        ["set" | "add" | "create" | "make", "a" | "an", "reminder", ..] => remind(&raw[3..], &t[3..], now),
        ["set" | "add" | "create" | "make", "reminder", ..] => remind(&raw[2..], &t[2..], now),
        ["download" | "get" | "fetch", _] | ["download" | "get" | "fetch", _, "on" | "to", ..]
            if raw[1].starts_with("http://") || raw[1].starts_with("https://") =>
        {
            Intent::Do(Action::Fetch(raw[1].into()))
        }
        [one] if one.starts_with("https://") => Intent::Do(Action::Fetch(raw[0].into())),
        ["start", rest @ ..] if rest.iter().any(|w| matches!(*w, "timer" | "countdown")) && crate::asks::alarm(&raw, &t, now).is_some() => crate::asks::alarm(&raw, &t, now).unwrap(),
        ["open" | "launch" | "start" | "run", rest @ ..] => {
            let skip = usize::from(matches!(rest.first(), Some(&"the" | &"my" | &"up")));
            let end = if rest.len() > skip + 1 && matches!(rest.last(), Some(&"app" | &"application" | &"game")) { 1 } else { 0 };
            // "for me", "lol"
            let chat = rest.iter().skip(skip + 1).rev().skip(end).take_while(|w| crate::messy::filler(w)).count();
            let name = rest[skip.min(rest.len())..rest.len() - end - chat].join(" ");
            if name.is_empty() {
                ask("Open what?")
            } else if let Some(url) = crate::daily::site(&name).filter(|_| name.contains('.')) {
                Intent::Do(Action::Web(url))
            } else {
                Intent::Do(Action::Open(name))
            }
        }
        _ => {
            if let Some(i) = crate::asks::read(&raw, &t, now) {
                return i;
            }
            if let Some(a) = crate::looks::text(&raw, &t) {
                return Intent::Do(a);
            }
            // "in 30 min remind me to stretch"
            if let Some(p) = t.windows(2).position(|w| w == ["remind", "me"]) {
                if let Some(Ok((when, n))) = timeparse::parse(&t[..p], now, true) {
                    if n == p {
                        return reminder(when, &raw[p + 2..], &t[p + 2..]);
                    }
                }
            }
            match simple(&t) {
                Intent::Unknown => {}
                i => return i,
            }
            // "find my fone", "wher is my phoen"
            if t.len() <= 4 && matches!(t[0], "find" | "search") && (crate::messy::slip(t[t.len() - 1], "phone") <= 1.3 || matches!(t[t.len() - 1], "fone" | "fon" | "phn" | "fne")) {
                return Intent::Do(Action::Phone(PhoneAct::Find));
            }
            if let Some(q) = crate::plan::find(&raw, &t, now) {
                return Intent::Do(Action::Find(q));
            }
            if matches!(t.as_slice(), ["play", w, "music" | "songs" | "song"] if w.len() <= 4 && !matches!(*w, "rock" | "jazz" | "folk" | "lofi" | "pop" | "rap" | "soul" | "love" | "sad")) {
                return Intent::Do(Action::Media(Media::Play));
            }
            // "play spotfy" is the program and no song.
            if let ("play", Some((_, a @ Action::Program(..), _))) = (t[0], crate::programs::read(&t, now, false)) {
                return Intent::Do(a);
            }
            if let Some((_, a, _)) = crate::programs::read(&t, now, true) {
                return Intent::Do(a);
            }
            if let Some(i) = crate::daily::read(&raw, &t, now) {
                return i;
            }
            match corrected(&t) {
                Some(l) => simple(&l),
                None => Intent::Unknown,
            }
        }
    }
}

/// The sentence with typos in its longer command words put right, if there are any.
fn corrected<'a>(t: &[&'a str]) -> Option<Vec<&'a str>> {
    const WORDS: [&str; 16] = [
        "brightness",
        "screenshot",
        "clipboard",
        "reminders",
        "downloads",
        "download",
        "downloading",
        "volume",
        "battery",
        "restart",
        "shutdown",
        "previous",
        "snooze",
        "finished",
        "laptop",
        "screen",
    ];
    let near = |w: &str, want: &str| {
        let far = distance(w, want);
        // Two slips only in words so long that nothing else comes close.
        far == 1 && want.len() >= 6 && w.len() >= 5 || far == 2 && want.len() >= 8 && w.len() >= 7
    };
    let mut changed = false;
    let fix = |w: &&'a str| {
        if WORDS.contains(w) {
            return *w;
        }
        let best = WORDS.iter().filter(|x| near(w, x)).min_by_key(|x| distance(w, x));
        best.map_or(*w, |x| {
            changed = true;
            x
        })
    };
    let out = t.iter().map(fix).collect();
    changed.then_some(out)
}

/// What is waited for in "the phone app build is done" or "claude finishes". Empty for "it" and "everything".
fn waited(l: &[&str], ends: impl Fn(&str) -> bool) -> Option<String> {
    let filler = |w: &str| matches!(w, "they" | "they're" | "theyre" | "it's" | "its" | "everything" | "has" | "have" | "gets" | "got" | "been" | "completely" | "fully" | "finally" | "with" | "its'");
    let name: Vec<&str> = l.iter().copied().filter(|w| !ends(w) && !filler(w)).collect();
    if !l.iter().any(|w| ends(w)) {
        // "sleep after the downloads"
        return matches!(name[..], ["download" | "downloads"]).then(|| "download".into());
    }
    let has = |k: &[&str]| name.iter().any(|w| k.contains(w));
    if has(crate::asks::AGENT) {
        return Some("claude".into());
    }
    if has(&["download", "downloads", "downloading", "copy", "copying"]) {
        return Some("download".into());
    }
    if let Some(w) = name.iter().find(|w| crate::asks::BUILD.contains(w)) {
        return Some(if *w == "rendering" { "render".into() } else { w.trim_end_matches('s').into() });
    }
    (name.len() < 2).then(|| name.first().map_or_else(String::new, |w| w.to_string()))
}

/// Downloads and other jobs that take a while.
fn jobs(t: &[&str]) -> Option<Action> {
    // "cancel the reminder to check the download"
    if t.iter().any(|w| matches!(*w, "reminder" | "reminders" | "remind")) {
        return None;
    }
    // Alone it is what the key does.
    if t == ["copy"] {
        return Some(Action::ClipboardGet);
    }
    let job = |w: &str| matches!(w, "download" | "downloads" | "copy" | "copying" | "job" | "jobs" | "render" | "rendering");
    let small = |w: &str| {
        matches!(
            w,
            "the"
                | "my"
                | "a"
                | "to"
                | "it"
                | "is"
                | "are"
                | "of"
                | "that"
                | "thats"
                | "that's"
                | "all"
                | "please"
                | "laptop"
                | "on"
        )
    };
    let more = t.len() > 1;
    let t: Vec<&str> = t.iter().copied().filter(|w| !small(w)).collect();
    let told = |l: &[&str]| matches!(l, ["tell" | "notify" | "ping" | "alert" | "text" | "message" | "buzz" | "inform", "me"] | ["ping" | "notify"] | ["let", "me", "know"] | ["give", "me", "ping"] | ["send", "me", "ping" | "message" | "notification"]);
    let power = |l: &[&str]| match l {
        ["shutdown"] | ["shut", "down"] | ["turn" | "switch" | "power", "off"] => Some(Power::Shutdown),
        ["sleep" | "suspend"] | ["go", "sleep"] => Some(Power::Sleep),
        ["restart" | "reboot"] => Some(Power::Restart),
        _ => None,
    };
    // "sleep once the render is done", "after claude finishes ping me". The downloads tell by themselves.
    let then = |order: &[&str], name: String| match power(order) {
        Some(p) if name == "download" || name.is_empty() => Some(Action::After(Some(p))),
        Some(p) => Some(Action::Once(name, p)),
        None => told(order).then_some(Action::Watch(name)),
    };
    // "stop the render" is not about the downloads.
    let rest = |l: &[&str]| match l.iter().copied().filter(|w| !job(w)).collect::<Vec<_>>().join(" ") {
        r if r.is_empty() && l.iter().any(|w| matches!(*w, "render" | "rendering")) => "render".into(),
        r => r,
    };
    // "shut down when it's done", "sleep after the downloads"
    if let Some(i) = t.iter().position(|w| matches!(*w, "when" | "once" | "after")) {
        let ends = |w: &str| matches!(w, "done" | "finished" | "finishes" | "finish" | "complete" | "completed" | "completes" | "over" | "ready" | "ends" | "end" | "through");
        let tail = &t[i + 1..];
        if i > 0 {
            return then(&t[..i], waited(tail, ends)?);
        }
        let cut = tail.iter().rposition(|w| ends(w))? + 1;
        let order = tail[cut..].strip_prefix(&["then"]).unwrap_or(&tail[cut..]);
        return then(order, waited(&tail[..cut], ends)?);
    }
    match t.as_slice() {
        ["don't" | "dont", "shut", "down"]
        | ["don't" | "dont", "shutdown" | "sleep"]
        | ["keep", "on"]
        | ["keep", "awake"]
        | ["stay", "on" | "awake"]
        | ["do", "not", "shut", "down"] => return Some(Action::After(None)),
        // "keep it on": the small words are gone by now.
        ["keep"] if more => return Some(Action::After(None)),
        [w] if job(w) => return Some(Action::Jobs),
        ["what's" | "whats" | "what", "downloading"] | ["downloading"] => return Some(Action::Jobs),
        ["how's" | "hows" | "how" | "show" | "check" | "list" | "what" | "status", w, rest @ ..]
            if job(w) && rest.iter().all(|w| matches!(*w, "going" | "doing" | "status" | "progress" | "running")) =>
        {
            return Some(Action::Jobs);
        }
        ["how", "long" | "much" | "far", rest @ ..] if rest.iter().any(|w| job(w)) && !rest.iter().any(|w| matches!(*w, "render" | "rendering")) => return Some(Action::Jobs),
        _ => {}
    }
    let has = t.iter().any(|w| job(w));
    Some(match t.as_slice() {
        ["pause", l @ ..] if has => Action::Job(JobAct::Pause, rest(l)),
        ["resume" | "continue" | "unpause", l @ ..] if has => Action::Job(JobAct::Resume, rest(l)),
        ["cancel" | "stop" | "abort", l @ ..] if has => Action::Job(JobAct::Cancel, rest(l)),
        _ => return None,
    })
}

/// "skip 30 seconds", "go back 10 sec", "jump to 1:30"
fn seek(t: &[&str]) -> Option<Media> {
    let small = |w: &&str| !matches!(*w, "the" | "this" | "by" | "in" | "video" | "song" | "movie" | "film" | "a" | "more" | "another" | "and" | "of" | "it" | "mark");
    let t: Vec<&str> = t.iter().copied().filter(small).collect();
    let (mut seconds, mut some, mut dir, mut to, mut i) = (0u32, false, 0, false, 0);
    while i < t.len() {
        if let Some((m, s)) = t[i].split_once(':') {
            let mut all = vec![m.parse::<u32>().ok()?];
            all.extend(s.split(':').map(|x| x.parse::<u32>().ok().filter(|x| *x < 60)).collect::<Option<Vec<_>>>()?);
            seconds = all.iter().fold(0, |a, x| a * 60 + x);
            some = true;
        } else if let (Some((n, unit)), used) = {
            // "30 seconds", "30s", "half minute"
            let digits = t[i].trim_end_matches(|c: char| c.is_alphabetic());
            let n = if t[i] == "half" { Some(0) } else { digits.parse::<u32>().ok() };
            let unit = t[i][digits.len()..].to_string();
            match (n, t[i] == "half" || unit.is_empty()) {
                (Some(n), true) => (Some((n, t.get(i + 1).copied().unwrap_or_default().to_string())), 2),
                (n, _) => (n.map(|n| (n, unit)), 1),
            }
        } {
            let one = match unit.as_str() {
                "s" | "sec" | "secs" | "second" | "seconds" => 1,
                "m" | "min" | "mins" | "minute" | "minutes" => 60,
                "h" | "hour" | "hours" => 3600,
                _ => return None,
            };
            seconds = seconds.checked_add(if t[i] == "half" { one / 2 } else { n.checked_mul(one)? })?;
            some = true;
            i += used - 1;
        } else {
            match t[i] {
                "skip" | "forward" | "ahead" | "forwards" if dir >= 0 => dir = 1,
                "back" | "rewind" | "backward" | "backwards" => dir = -1,
                "fast" | "go" | "jump" | "seek" | "move" | "bit" | "little" => {}
                "to" | "at" | "from" => to = true,
                _ => return None,
            }
        }
        i += 1;
    }
    // Longer than any film.
    if seconds > 86_400 {
        return None;
    }
    let moves = t.iter().any(|w| matches!(*w, "go" | "jump" | "seek" | "move" | "skip" | "rewind" | "forward" | "back" | "ahead" | "backward" | "backwards" | "forwards"));
    match (some, to, dir) {
        (true, true, _) if moves => Some(Media::To(seconds)),
        (true, false, 1 | -1) => Some(Media::Jump(seconds as i32 * dir)),
        (false, false, -1) if t.contains(&"rewind") => Some(Media::Jump(-10)),
        (false, false, 1) if t.contains(&"fast") => Some(Media::Jump(10)),
        _ => None,
    }
}

/// Phrases that must match as a whole, so extra words never trigger an action by accident.
pub(crate) fn simple(t: &[&str]) -> Intent {
    // "increase the brightness to 80" is not 80 more.
    let to = t.windows(2).find(|w| w[0] == "to").and_then(|w| w[1].parse::<u8>().ok()).filter(|n| u32::from(*n) <= LOUDEST);
    match (plainly(t), to) {
        (Intent::Do(Action::VolumeStep(_)), Some(n)) => Intent::Do(Action::VolumeSet(n)),
        (Intent::Do(Action::BrightnessStep(_)), Some(n)) if n <= 100 => Intent::Do(Action::BrightnessSet(n)),
        (i, _) => i,
    }
}

fn plainly(t: &[&str]) -> Intent {
    let core: Vec<&str> =
        t.iter().copied().filter(|w| !matches!(*w, "the" | "my" | "a" | "to" | "it" | "by" | "percent")).collect();
    let device = |w: &str| matches!(w, "screen" | "laptop" | "computer" | "pc" | "desktop");
    match core.as_slice() {
        ["lock"] | ["lock", "now"] => return Intent::Do(Action::Lock),
        ["lock", d] if device(d) => return Intent::Do(Action::Lock),
        ["reminders"]
        | ["list" | "show" | "what", "reminders"]
        | ["list" | "show", "all", "reminders"]
        | ["what", "are", "reminders"] => return Intent::Do(Action::ListReminders),
        _ => {}
    }
    if let Some(a) = jobs(t).or_else(|| spot(t)).or_else(|| notices(t)).or_else(|| mirror(t)).or_else(|| quiet(t)).or_else(|| bridge(t)).or_else(|| auto(t)).or_else(|| look(t).map(Action::Look)) {
        return Intent::Do(a);
    }
    if let Some(m) = seek(t) {
        return Intent::Do(Action::Media(m));
    }
    if let Some(a) = whole(&core) {
        return Intent::Do(a);
    }
    if core.contains(&"brightness") {
        // The same sentences as for the volume.
        let t: Vec<&str> = core.iter().map(|w| if *w == "brightness" { "volume" } else { *w }).collect();
        return match volume(&t) {
            Intent::Do(Action::VolumeGet) => Intent::Do(Action::BrightnessGet),
            Intent::Do(Action::VolumeSet(n)) if n > 100 => ask("Brightness goes from 0 to 100."),
            Intent::Do(Action::VolumeSet(n)) => Intent::Do(Action::BrightnessSet(n)),
            Intent::Do(Action::VolumeStep(n)) => Intent::Do(Action::BrightnessStep(n)),
            Intent::Ask(q) => Intent::Ask(q.replace("volume", "brightness").replace("Volume", "Brightness").replace("150", "100")),
            _ => Intent::Unknown,
        };
    }
    if matches!(core.first(), Some(&"cancel" | &"delete" | &"remove")) {
        let has = core.iter().any(|w| matches!(*w, "reminder" | "reminders"));
        if has {
            let rest: Vec<&str> =
                core[1..].iter().copied().filter(|w| !matches!(*w, "reminder" | "reminders" | "about" | "for")).collect();
            return match rest.as_slice() {
                [] => ask("Cancel which reminder? Use its id, some of its words, or \"all\"."),
                ["al" | "every" | "everything"] => Intent::Do(Action::CancelReminder("all".into())),
                r => Intent::Do(Action::CancelReminder(r.join(" "))),
            };
        }
        return Intent::Unknown;
    }
    volume(&core)
}

/// "hotspot on", "turn off my phone's hotspot when the wifi is back", "never turn on the hotspot by yourself".
/// Every word has to be one that belongs to it.
fn spot(t: &[&str]) -> Option<Action> {
    let two = t.windows(2).any(|w| w == ["hot", "spot"] || w == ["phone", "internet"] || w == ["phone's", "internet"] || w == ["phones", "internet"]);
    if !two && !t.iter().any(|w| matches!(*w, "hotspot" | "tether" | "tethering")) {
        return None;
    }
    let (mut on, mut auto, mut no) = (None, false, false);
    for w in t {
        match *w {
            "on" | "start" | "enable" | "use" | "connect" | "join" | "activate" | "give" => on = on.or(Some(true)),
            "off" | "stop" | "disable" | "disconnect" | "end" | "close" | "kill" | "deactivate" => on = Some(false),
            "auto" | "automatic" | "automatically" | "itself" | "yourself" | "own" => auto = true,
            "never" | "don't" | "not" | "no" => no = true,
            "hotspot" | "hot" | "spot" | "tether" | "tethering" | "phone" | "phones" | "phone's" | "mobile" | "wifi" | "wi-fi" | "internet" | "data"
            | "turn" | "switch" | "put" | "set" | "make" | "the" | "my" | "a" | "to" | "it" | "is" | "how" | "what" | "status" | "from" | "with" | "of" | "by"
            | "laptop" | "me" | "now" | "and" | "when" | "goes" | "back" | "gone" | "power" | "please" | "check" | "show" => {}
            _ => return None,
        }
    }
    if matches!(t.first(), Some(&("is" | "how" | "what" | "check" | "show"))) {
        return Some(Action::Spot(None));
    }
    // What it says about later is what happens anyway.
    let later = t.contains(&"when");
    Some(match (on, auto || later) {
        (_, true) if no => Action::SpotAuto(false),
        (Some(on), true) if !later || on => Action::SpotAuto(on),
        (None, true) => Action::SpotAuto(true),
        (Some(true), _) if no => Action::SpotAuto(false),
        (None, _) if no => Action::Spot(Some(false)),
        (on, _) => Action::Spot(on),
    })
}

/// "auto codes off", "what do you do by yourself"
fn auto(t: &[&str]) -> Option<Action> {
    const PARTS: [(&str, &[&str]); 13] = [
        ("power", &["power", "cut"]),
        ("data", &["data", "downloads", "download"]),
        ("codes", &["codes", "code", "otp", "otps"]),
        ("battery", &["battery"]),
        ("games", &["games", "game", "gaming"]),
        ("clipboard", &["clipboard", "copy"]),
        ("notices", &["notices", "notifications", "notification"]),
        ("brief", &["brief", "briefing", "overview"]),
        ("nudges", &["nudges", "nudge"]),
        ("summaries", &["summaries", "summary", "summarize"]),
        ("updates", &["updates", "update"]),
        ("commands", &["commands", "command"]),
        ("saver", &["saver", "screensaver", "dark"]),
    ];
    let itself = t.iter().any(|w| matches!(*w, "auto" | "automatic" | "automatically" | "automations" | "automation"));
    let own = t.windows(2).any(|w| w == ["by", "yourself"] || w == ["by", "itself"] || w == ["your", "own"]);
    if !itself && !own {
        return None;
    }
    let on = t.iter().rev().find_map(|w| match *w {
        "on" | "enable" | "start" => Some(true),
        "off" | "disable" | "stop" | "no" => Some(false),
        _ => None,
    });
    let part = PARTS.iter().find(|p| t.iter().any(|w| p.1.contains(w)));
    match (part, on) {
        (Some(p), Some(on)) => Some(Action::Auto(Some((p.0.into(), on)))),
        (None, None) if t.len() <= 9 && t.iter().any(|w| matches!(*w, "what" | "show" | "list" | "things" | "features" | "automations" | "which")) => Some(Action::Auto(None)),
        _ => None,
    }
}

/// "laptop to phone", "hear the laptop on my phone", "stop the soundbridge". The other direction is mostly in `whole`.
fn bridge(t: &[&str]) -> Option<Action> {
    let laptop = |w: &&str| matches!(*w, "laptop" | "laptop's" | "laptops" | "computer" | "computer's" | "pc" | "pc's");
    let phone = |w: &&str| matches!(*w, "phone" | "phones" | "headphones" | "headphone" | "earphones" | "earbuds" | "buds" | "headset");
    let sound = |w: &&str| matches!(*w, "sound" | "sounds" | "audio" | "music" | "speaker" | "speakers" | "soundbridge" | "bridge");
    let small = |w: &&str| matches!(*w, "the" | "my" | "a" | "on" | "to" | "through" | "over" | "from" | "with" | "in" | "of" | "it" | "is" | "and" | "please" | "now" | "bluetooth" | "via" | "me" | "let" | "i" | "want" | "wanna" | "can" | "off" | "back" | "sharing" | "streaming");
    let verb = |w: &&str| matches!(*w, "play" | "put" | "hear" | "listen" | "stream" | "send" | "cast" | "start" | "stop" | "end" | "turn" | "move" | "route");
    if t.len() > 12 || !t.iter().all(|w| laptop(w) || phone(w) || sound(w) || small(w) || verb(w)) {
        return None;
    }
    let ends = t.iter().any(|w| matches!(*w, "stop" | "end" | "off"));
    if t.contains(&"soundbridge") && !t.iter().any(|w| laptop(w) || phone(w)) {
        return ends.then_some(Action::Tune(false));
    }
    let (l, p) = (t.iter().position(laptop)?, t.iter().rposition(phone)?);
    let about = t.iter().any(|w| sound(w) || matches!(*w, "hear" | "listen")) || matches!(t, ["laptop", "to", "phone"] | ["phone", "to", "laptop"]);
    if !about {
        return None;
    }
    // "laptop sound on my phone", but not "phone sound on the laptop".
    if l < p {
        return Some(Action::Phone(if ends { PhoneAct::Unhear } else { PhoneAct::Hear }));
    }
    matches!(t, ["phone", "to", "laptop", ..]).then_some(Action::Tune(!ends))
}

/// "save power", "cool the laptop down", "full power"
fn saver(input: &str) -> Option<bool> {
    let low = input.to_lowercase();
    let t: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !matches!(*w, "" | "the" | "my" | "please" | "mode" | "laptop" | "turn" | "switch" | "now" | "enable")).collect();
    Some(match t.as_slice() {
        ["save" | "saving", "power" | "battery"] | ["power" | "battery", "saver" | "saving"] | ["power" | "battery", "saver" | "saving", "on"] | ["on", "power" | "battery", "saver" | "saving"] => true,
        ["cool", "down"] | ["cool", "it", "down"] | ["low", "power"] => true,
        ["power" | "battery", "saver" | "saving", "off"] | ["off" | "stop" | "disable", "power" | "battery", "saver" | "saving"] | ["stop", "saving", "power" | "battery"] => false,
        ["full" | "normal", "power" | "speed"] => false,
        _ => return None,
    })
}

/// "do not disturb for 2 hours", "dnd off"
fn quiet(t: &[&str]) -> Option<Action> {
    let hush = matches!(t, ["be" | "stay" | "keep", "quiet", "for" | "until", ..]);
    let hit = hush || t.windows(2).any(|w| matches!(w, ["not" | "don't" | "dont", "disturb"])) || t.contains(&"dnd");
    if !hit {
        return None;
    }
    let (mut n, mut secs, mut off) = (None::<i64>, None, false);
    for w in t {
        match *w {
            "off" | "end" | "stop" | "disable" => off = true,
            "do" | "not" | "don't" | "dont" | "disturb" | "dnd" | "be" | "stay" | "keep" | "quiet" | "on" | "turn" | "switch" | "enable" | "start" | "for" | "me" | "mode" | "please" | "the" | "next" | "now" | "and" | "both" => {}
            "a" | "an" | "one" => n = n.or(Some(1)),
            "half" => n = Some(-2),
            w if w.starts_with("hour") || w == "h" || w == "hr" || w == "hrs" => secs = Some(match n.unwrap_or(1) { -2 => 1800, n => n * 3600 }),
            w if w.starts_with("min") || w == "m" => secs = Some(n.unwrap_or(1) * 60),
            w => match w.parse::<i64>() {
                Ok(x) if (1..=1440).contains(&x) => n = Some(x),
                _ => return None,
            },
        }
    }
    // Without a time it ends when it is said, at the latest tomorrow.
    Some(Action::Quiet((!off).then(|| secs.unwrap_or(12 * 3600))))
}

/// "laptop notifications", "what notifications did i get on my laptop", "clear all notifications"
fn notices(t: &[&str]) -> Option<Action> {
    if !t.iter().any(|w| matches!(*w, "notification" | "notifications" | "notif" | "notifs" | "notices" | "alerts")) {
        return None;
    }
    let mut clear = false;
    for w in t {
        match *w {
            "clear" | "delete" | "remove" | "dismiss" | "forget" | "close" | "clean" => clear = true,
            "notification" | "notifications" | "notif" | "notifs" | "notices" | "alerts" | "laptop" | "computer" | "pc" | "laptop's" | "laptops" | "pc's" | "my" | "the" | "all" | "of"
            | "on" | "from" | "in" | "show" | "read" | "list" | "see" | "check" | "get" | "got" | "did" | "do" | "have" | "are" | "is" | "there" | "any" | "new" | "latest"
            | "last" | "recent" | "what" | "what's" | "whats" | "which" | "i" | "me" | "today" | "please" | "now" => {}
            _ => return None,
        }
    }
    Some(Action::Notices(clear))
}

/// "show my phone screen", "mirror my phone", "control my phone with the mouse"
fn mirror(t: &[&str]) -> Option<Action> {
    let any = |l: &[&str]| t.iter().any(|w| l.contains(w));
    if !any(&["phone", "phone's", "phones", "mobile"]) || any(&["laptop's", "volume", "on?", "camera"]) {
        return None;
    }
    let small = ["phone", "phone's", "phones", "mobile", "my", "the", "a", "with", "from", "here", "on", "to", "in", "of", "laptop", "computer", "pc", "this", "please", "and", "window", "whole", "full", "use", "let", "me", "i", "want"];
    let screen = ["show", "see", "open", "mirror", "cast", "view", "screen", "display"];
    let control = ["mouse", "keyboard", "control", "type", "typing", "trackpad", "touchpad"];
    if !t.iter().all(|w| small.contains(w) || screen.contains(w) || control.contains(w)) {
        return None;
    }
    if any(&control) {
        // The other way round, the phone is a touchpad for the laptop.
        return (!any(&["trackpad", "touchpad"]) || any(&["laptop"])).then(|| Action::Open("Mouse and keyboard on the phone".into()));
    }
    (any(&["screen", "display", "mirror", "cast"]) || t == ["show", "phone"] || t == ["see", "phone"]).then(|| Action::Open("Phone screen".into()))
}

fn whole(t: &[&str]) -> Option<Action> {
    let device = |w: &str| matches!(w, "laptop" | "computer" | "pc");
    if let ["make" | "let", d, "ring" | "beep" | "buzz"] | ["find" | "ring" | "locate", d] | ["where", "is", d] | ["where's" | "wheres", d] = t {
        if device(d) {
            return Some(Action::Ring);
        }
    }
    let track = |w: &str| matches!(w, "song" | "track" | "music" | "video" | "one");
    // "sleep" and "sleep laptop", "shut down" and "shut down computer now", "shut laptop down"
    let bare: Vec<&str> = t.iter().copied().filter(|w| !device(w) && *w != "now").collect();
    let named = t.iter().any(|w| device(w));
    // "send clipboard to laptop" means the phone's clipboard, which the app handles before it gets here.
    if t.contains(&"clipboard") && t.last().is_some_and(|w| device(w)) {
        return None;
    }
    match t {
        ["find" | "ring" | "locate", "phone"] | ["where", "is", "phone"] | ["where's" | "wheres", "phone"] => {
            return Some(Action::Phone(PhoneAct::Find));
        }
        ["stop" | "dismiss" | "silence", "alarm" | "ringing"]
        | ["stop" | "dismiss" | "silence", "phone", "alarm"]
        | ["turn", "off", "alarm"]
        | ["turn", "alarm", "off"] => return Some(Action::Phone(PhoneAct::Stop)),
        ["snooze"] | ["snooze", "alarm"] => return Some(Action::Phone(PhoneAct::Snooze)),
        ["play" | "put" | "hear" | "stream" | "send" | "connect", "phone" | "phone's" | "phones", "sound" | "audio" | "music" | "media", ..]
            if t[3..].iter().all(|w| device(w) || matches!(*w, "here" | "on" | "to" | "over" | "through" | "via" | "bluetooth")) =>
        {
            return Some(Action::Tune(true));
        }
        ["phone" | "phone's" | "phones", "sound" | "audio", rest @ ..] if !rest.is_empty() && rest.iter().all(|w| device(w) || matches!(*w, "here" | "on" | "to" | "off" | "back")) => {
            return Some(Action::Tune(!rest.contains(&"off") && !rest.contains(&"back")));
        }
        ["stop" | "end" | "disconnect", "phone" | "phone's" | "phones", "sound" | "audio" | "music"] => return Some(Action::Tune(false)),
        ["listen", "phone"]
        | ["listen", "phone", "microphone" | "mic"]
        | ["stream", "phone", "microphone" | "mic" | "audio" | "sound"] => {
            return Some(Action::Phone(PhoneAct::Listen));
        }
        ["stop", "listening" | "streaming" | "stream"] => return Some(Action::Phone(PhoneAct::Unlisten)),
        ["answer"] | ["answer", "call" | "phone"] | ["pick", "up"] => return Some(Action::Phone(PhoneAct::Answer)),
        ["reject" | "decline" | "end", "call"] | ["hang", "up"] => return Some(Action::Phone(PhoneAct::Reject)),
        ["mute" | "silence", "phone"] => return Some(Action::Phone(PhoneAct::Mute)),
        ["unmute", "phone"] => return Some(Action::Phone(PhoneAct::Unmute)),
        _ => {}
    }
    if let ["send", rest @ .., "phone"] | ["send", rest @ .., "me"] | ["send", "file", rest @ ..] | ["send", "me", rest @ ..] = t
    {
        let name: Vec<&str> = rest.iter().copied().filter(|w| *w != "file").collect();
        let picture = |w: &&str| matches!(*w, "screen" | "screenshot" | "screnshot" | "pic" | "picture" | "photo" | "image" | "of" | "laptop");
        if name.iter().any(|w| matches!(*w, "screen" | "screenshot" | "screnshot")) && name.iter().all(picture) {
            return Some(Action::Screen);
        }
        if !name.is_empty() && !name.contains(&"clipboard") {
            return Some(Action::SendFile(name.join(" ")));
        }
    }
    Some(match bare.as_slice() {
        ["sleep" | "suspend"] | ["go", "sleep"] => Action::Power(Power::Sleep),
        ["put", "sleep"] if named => Action::Power(Power::Sleep),
        ["shutdown"] | ["shut", "down"] | ["power", "off"] => Action::Power(Power::Shutdown),
        ["turn", "off"] | ["switch", "off"] if named => Action::Power(Power::Shutdown),
        ["reboot" | "restart"] => Action::Power(Power::Restart),
        ["disk"] | ["storage"] | ["disk" | "free", "space"] | ["free", "disk", "space"] => Action::Disk,
        ["battery"] | ["battery", "status" | "level"] | ["how", "much", "battery"] => Action::Battery,
        ["screenshot"] | ["take", "screenshot"] => Action::Screenshot,
        ["show", "screen"] | ["show", "me", "screen"] | ["what's" | "whats", "on", "screen"] | ["screen"] => Action::Screen,
        ["help"] | ["what", "can", "you", "do"] => Action::Help,
        ["webcam"] | ["phone", "camera" | "webcam"] | ["use", "phone", "as", "webcam" | "camera"] => {
            Action::Open("phone camera".into())
        }
        ["what's" | "whats" | "what", "using", "memory" | "ram"] | ["what", "is", "using", "memory" | "ram"] => Action::Vital(Vital::Busy),
        ["what's" | "whats", "running"] | ["what", "is", "running"] => Action::Running,
        ["clipboard"] | ["send" | "show" | "get" | "copy", "clipboard"] => Action::ClipboardGet,
        ["send", "clipboard", "phone"] | ["send", "clipboard", "me"] => Action::ClipboardGet,
        ["brighter"] => Action::BrightnessStep(10),
        ["dimmer" | "darker"] => Action::BrightnessStep(-10),
        ["play" | "resume" | "unpause"] => Action::Media(Media::Play),
        ["play" | "resume", w] if track(w) => Action::Media(Media::Play),
        ["pause"] => Action::Media(Media::Pause),
        ["pause" | "stop", w] if track(w) => Action::Media(Media::Pause),
        ["play", "pause"] => Action::Media(Media::Toggle),
        ["next" | "skip"] => Action::Media(Media::Next),
        ["next" | "skip", w] if track(w) => Action::Media(Media::Next),
        ["previous"] => Action::Media(Media::Previous),
        ["previous" | "last", w] if track(w) => Action::Media(Media::Previous),
        ["what's" | "whats", "playing"] | ["what", "is", "playing"] => Action::Media(Media::Now),
        ["undo"] | ["undo", "that"] | ["put" | "move", "files" | "them", "back"] => Action::Undo,
        ["ai", "usage"] => Action::AiUsage,
        ["forget", rest @ ..] if !rest.is_empty() => Action::Forget(rest.join(" ")),
        _ => return None,
    })
}

/// Up to here the laptop can make its sound stronger.
pub const LOUDEST: u32 = 150;

fn volume(t: &[&str]) -> Intent {
    let up = |w: &str| matches!(w, "up" | "increase" | "raise" | "louder" | "higher");
    let down = |w: &str| matches!(w, "down" | "decrease" | "lower" | "reduce" | "quieter" | "softer");
    match t {
        // "sound 40" and "make the sound 40"
        ["sound" | "audio", n] | ["set" | "make" | "turn", "sound" | "audio" | "volume", n] if n.parse::<u32>().is_ok() => return volume(&["volume", *n]),
        ["mute"] | ["mute", "laptop" | "sound" | "volume" | "audio"] => return Intent::Do(Action::Mute(Some(true))),
        ["unmute"] | ["unmute", "laptop" | "sound" | "volume" | "audio"] => return Intent::Do(Action::Mute(Some(false))),
        ["louder"] => return Intent::Do(Action::VolumeStep(10)),
        ["quieter" | "softer"] => return Intent::Do(Action::VolumeStep(-10)),
        _ => {}
    }
    if !t.contains(&"volume") {
        return Intent::Unknown;
    }
    let (mut dir, mut num, mut set, mut far, mut mute) = (0i8, None, false, false, None);
    for w in t {
        match *w {
            "volume" | "turn" | "at" | "what's" | "what" | "is" | "get" => {}
            "set" => set = true,
            "max" | "maximum" | "full" => num = Some(100),
            // "all the way up"
            "all" => {}
            "way" => far = true,
            "mute" => mute = Some(true),
            "unmute" => mute = Some(false),
            w if up(w) => dir = 1,
            w if down(w) => dir = -1,
            w => match w.parse::<u32>() {
                Ok(n) if num.is_none() => num = Some(n),
                _ => return Intent::Unknown,
            },
        }
    }
    // Only once every word is understood: "mute the lights volume" is about something else.
    if mute.is_some() {
        return Intent::Do(Action::Mute(mute));
    }
    if far && num.is_none() && dir != 0 {
        num = Some(if dir > 0 { 100 } else { 0 });
        dir = 0;
    }
    match (dir, num) {
        (_, Some(n)) if n > LOUDEST => ask("Volume goes from 0 to 150."),
        (0, Some(n)) => Intent::Do(Action::VolumeSet(n as u8)),
        (0, None) if set => ask("Set the volume to what? For example: volume 40."),
        (0, None) => Intent::Do(Action::VolumeGet),
        (d, n) => Intent::Do(Action::VolumeStep(d * n.unwrap_or(10) as i8)),
    }
}

pub(crate) fn remind(raw: &[&str], t: &[&str], now: &Zoned) -> Intent {
    let skip = usize::from(matches!(t.first(), Some(&"for")));
    let (raw, t) = (&raw[skip..], &t[skip..]);
    let mut problem = None;
    match timeparse::parse(t, now, true) {
        Some(Ok((when, n))) => return reminder(when, &raw[n..], &t[n..]),
        Some(Err(e)) => problem = Some(e),
        None => {}
    }
    // Otherwise the time is whatever time expression runs to the end of the sentence.
    for i in 1..t.len() {
        match timeparse::parse(&t[i..], now, false) {
            Some(Ok((when, n))) if i + n == t.len() => return reminder(when, &raw[..i], &t[..i]),
            Some(Err(e)) => problem = problem.or(Some(e)),
            _ => {}
        }
    }
    Intent::Ask(problem.unwrap_or_else(|| "When? For example: remind me in 30 min to stretch.".into()))
}

fn reminder(when: When, raw: &[&str], t: &[&str]) -> Intent {
    let skip = usize::from(matches!(t.first(), Some(&"to" | &"that" | &"about" | &"for")));
    let text = raw[skip.min(raw.len())..].join(" ");
    if text.is_empty() {
        return ask("Remind you about what?");
    }
    Intent::Do(Action::Remind { when, text })
}

/// For `linkagent remind "<when>" "<text>"`.
pub fn parse_when(s: &str, now: &Zoned) -> Result<When, String> {
    let low: Vec<String> = s.split_whitespace().map(clean).collect();
    let t: Vec<&str> = low.iter().map(String::as_str).collect();
    match timeparse::parse(&t, now, true) {
        Some(Ok((w, n))) if n == t.len() => Ok(w),
        Some(Err(e)) => Err(e),
        _ => Err(format!("I don't understand the time \"{s}\".")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> String {
        let now: Zoned = "2026-12-20T15:30:00[Asia/Kolkata]".parse().unwrap();
        match parse(s, &now) {
            Intent::Do(Action::Remind { when: When::At(z), text }) => format!("{} | {text}", z.strftime("%d %H:%M")),
            Intent::Do(Action::Remind { when: When::Every(r), text }) => format!("{} | {text}", r.describe()),
            Intent::Do(a) => format!("{a:?}"),
            Intent::Ask(q) => format!("ask: {q}"),
            Intent::Maybe(say, _) => format!("maybe {say}"),
            Intent::Unknown => "unknown".into(),
        }
    }

    #[test]
    fn reminders() {
        for (s, want) in [
            ("remind me in an hour to take the food out", "20 16:30 | take the food out"),
            ("Remind me to take the Food out in an hour", "20 16:30 | take the Food out"),
            ("please remind me at 5pm to call Mum.", "20 17:00 | call Mum."),
            ("remind me at 5 p.m. to call Mum", "20 17:00 | call Mum"),
            ("remind me tomorrow 9am to pay rent", "21 09:00 | pay rent"),
            ("remind me every weekday 8am to stand up", "every weekday at 08:00 | stand up"),
            ("remind me to stand up every weekday at 8am", "every weekday at 08:00 | stand up"),
            ("remind me at 8am every weekday to stand up", "every weekday at 08:00 | stand up"),
            ("in 30 min remind me to stretch", "20 16:00 | stretch"),
            ("set a reminder for 6pm to water plants", "20 18:00 | water plants"),
            ("remnd me in 10 minutes to drink water", "20 15:40 | drink water"),
            ("remind me about the 5pm train at 4pm", "20 16:00 | the 5pm train"),
            ("can you remind me tonight to call home", "20 20:00 | call home"),
            ("remind me to buy milk", "ask: When? For example: remind me in 30 min to stretch."),
            ("remind me in an hour", "ask: Remind you about what?"),
        ] {
            assert_eq!(p(s), want, "{s}");
        }
    }

    #[test]
    fn apps_volume_lock() {
        for (s, want) in [
            ("open firefox", r#"Open("firefox")"#),
            ("opne firefox", r#"Open("firefox")"#),
            ("launch steam please", r#"Open("steam")"#),
            ("open the Files app", r#"Open("files")"#),
            ("open gta v", r#"Open("gta v")"#),
            ("open", "ask: Open what?"),
            ("volume up", "VolumeStep(10)"),
            ("turn the volume down", "VolumeStep(-10)"),
            ("turn down the volume by 20%", "VolumeStep(-20)"),
            ("increase volume by 5", "VolumeStep(5)"),
            ("volume 40", "VolumeSet(40)"),
            ("set the volume to 40 percent", "VolumeSet(40)"),
            ("volume max", "VolumeSet(100)"),
            ("volume 300", "ask: Volume goes from 0 to 150."),
            ("volume", "VolumeGet"),
            ("mute", "Mute(Some(true))"),
            ("unmute", "Mute(Some(false))"),
            ("lock", "Lock"),
            ("lock my screen", "Lock"),
            ("Lock the laptop!", "Lock"),
            ("reminders", "ListReminders"),
            ("show my reminders", "ListReminders"),
            ("cancel the food reminder", r#"CancelReminder("food")"#),
            ("cancel all reminders", r#"CancelReminder("all")"#),
            ("brightness", "BrightnessGet"),
            ("brightness 30", "BrightnessSet(30)"),
            ("turn down the brightness", "BrightnessStep(-10)"),
            ("increase brightness by 20%", "BrightnessStep(20)"),
            ("brightness 300", "ask: Brightness goes from 0 to 100."),
            ("dimmer", "BrightnessStep(-10)"),
            ("pause", "Media(Pause)"),
            ("pause the music", "Media(Pause)"),
            ("next song", "Media(Next)"),
            ("skip this", "Media(Next)"),
            ("what's playing?", "Media(Now)"),
            ("battery", "Battery"),
            ("how much battery", "Battery"),
            ("take a screenshot", "Screenshot"),
            ("what's running", "Running"),
            ("send my clipboard to my phone", "ClipboardGet"),
            ("shut down", "Power(Shutdown)"),
            ("shut down the laptop now", "Power(Shutdown)"),
            ("turn the laptop off", "Power(Shutdown)"),
            ("restart", "Power(Restart)"),
            ("go to sleep", "Power(Sleep)"),
            ("put the laptop to sleep", "Power(Sleep)"),
            ("find my phone", "Phone(Find)"),
            ("where's my phone?", "Phone(Find)"),
            ("stop the alarm", "Phone(Stop)"),
            ("snooze", "Phone(Snooze)"),
            ("mute my phone", "Phone(Mute)"),
            ("answer the call", "Phone(Answer)"),
            ("hang up", "Phone(Reject)"),
            ("listen to my phone", "Phone(Listen)"),
            ("play my phone's sound on the laptop", "Tune(true)"),
            ("play my phone audio here", "Tune(true)"),
            ("phone sound off", "Tune(false)"),
            ("stop my phone's sound", "Tune(false)"),
            ("stop listening", "Phone(Unlisten)"),
            ("forget chrome", r#"Forget("chrome")"#),
            ("Set brigness at 100", "BrightnessSet(100)"),
            ("birghtness 40", "BrightnessSet(40)"),
            ("take a screnshot", "Screenshot"),
            ("hows my downlod going", "Jobs"),
            ("What's downloading?", "Jobs"),
            ("downloads", "Jobs"),
            ("how long until my download is done", "Jobs"),
            ("shut it down when thats done", "After(Some(Shutdown))"),
            ("shut down the laptop when the download is finished", "After(Some(Shutdown))"),
            ("sleep when the downloads finishes", "After(Some(Sleep))"),
            ("keep it on", "After(None)"),
            ("don't shut down", "After(None)"),
            ("pause the download", r#"Job(Pause, "")"#),
            ("pause the ubuntu download", r#"Job(Pause, "ubuntu")"#),
            ("resume all downloads", r#"Job(Resume, "")"#),
            ("cancel the download", r#"Job(Cancel, "")"#),
            ("download https://Example.com/A.iso", r#"Fetch("https://Example.com/A.iso")"#),
            ("tell me when ffmpeg is done", r#"Watch("ffmpeg")"#),
            ("Show my screen", "Screen"),
            ("show my phone screen", "Open(\"Phone screen\")"),
            ("mirror my phone", "Open(\"Phone screen\")"),
            ("control my phone", "Open(\"Mouse and keyboard on the phone\")"),
            ("use my mouse and keyboard on the phone", "Open(\"Mouse and keyboard on the phone\")"),
            ("open whatsapp on my phone", "Open(\"whatsapp on my phone\")"),
            ("ring my laptop", "Ring"),
            ("where is my laptop", "Ring"),
            ("do not disturb for 2 hours", "Quiet(Some(7200))"),
            ("dnd for half an hour", "Quiet(Some(1800))"),
            ("turn off dnd", "Quiet(None)"),
            ("Save power", "Saver(true)"),
            ("cool my laptop down", "Saver(true)"),
            ("turn on power saver", "Saver(true)"),
            ("battery saver off", "Saver(false)"),
            ("full speed", "Saver(false)"),
            ("what do you do by yourself", "Auto(None)"),
            ("auto codes off", "Auto(Some((\"codes\", false)))"),
            ("auto saver off", "Auto(Some((\"saver\", false)))"),
            ("auto commands on", "Auto(Some((\"commands\", true)))"),
            ("turn on the automatic brief", "Auto(Some((\"brief\", true)))"),
            ("laptop notifications", "Notices(false)"),
            ("what notifications did i get on my laptop", "Notices(false)"),
            ("clear laptop notifs", "Notices(true)"),
            ("clear all notifications", "Notices(true)"),
            ("hotspot", "Spot(None)"),
            ("is the hotspot on", "Spot(None)"),
            ("turn on my phone's hotspot", "Spot(Some(true))"),
            ("use my phone's internet", "Spot(Some(true))"),
            ("turn the hot spot off please", "Spot(Some(false))"),
            ("hotspot auto off", "SpotAuto(false)"),
            ("don't turn on the hotspot by yourself", "SpotAuto(false)"),
            ("turn on the hotspot automatically", "SpotAuto(true)"),
            ("What's using memory?", "Vital(Busy)"),
            ("what can you do", "Help"),
        ] {
            assert_eq!(p(s), want, "{s}");
        }
    }

    #[test]
    fn never_guesses() {
        for s in [
            "best hotspot in goa",
            "stop the car",
            "lock the front door",
            "look",
            "clock",
            "organise my downloads folder by file type",
            "cancel my flight",
            "turn off",
            "turn off the heater",
            "shut down the project",
            "restart firefox",
            "play it cool",
            "send my clipboard to the laptop",
            "volume of a sphere",
            "call me when dinner is done",
            "shut down when I say so",
            "cancel",
            "keep",
            "how much is a car",
            "",
            "?!",
        ] {
            assert_eq!(p(s), "unknown", "{s}");
        }
    }
}
