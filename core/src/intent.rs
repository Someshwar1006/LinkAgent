//! Deterministic text-to-action parser. No network, no AI.
use crate::fuzzy::command_word;
use crate::timeparse::{self, When};
use crate::PhoneAct;
use jiff::Zoned;

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Remind {
        when: When,
        text: String,
    },
    ListReminders,
    /// An id, some words of the text, or "all".
    CancelReminder(String),
    Open(String),
    VolumeGet,
    VolumeSet(u8),
    VolumeStep(i8),
    /// None toggles.
    Mute(Option<bool>),
    Lock,
    BrightnessGet,
    BrightnessSet(u8),
    BrightnessStep(i8),
    Media(Media),
    Battery,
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
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Media {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Now,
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
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    Do(Action),
    /// Understood, but something is missing or wrong.
    Ask(String),
    Unknown,
}

fn ask(s: &str) -> Intent {
    Intent::Ask(s.into())
}

fn clean(word: &str) -> String {
    let w = word.to_lowercase();
    let w = w.trim_matches(|c: char| matches!(c, ',' | '.' | '!' | '?' | ';' | '"'));
    match w {
        "a.m" => "am".into(),
        "p.m" => "pm".into(),
        _ => w.trim_end_matches('%').to_string(),
    }
}

/// Longer than any sensible sentence, and short enough that comparing it with every app's name takes no time.
const MAX: usize = 2000;

pub fn parse(input: &str, now: &Zoned) -> Intent {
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
        for want in ["remind", "reminders", "open", "launch", "volume", "cancel", "unmute", "lock"] {
            if command_word(first, want) && first != "reminder" {
                *first = want.into();
                break;
            }
        }
    }
    let t: Vec<&str> = low.iter().map(String::as_str).collect();
    match t.as_slice() {
        [] => Intent::Unknown,
        ["remind", "me", ..] => remind(&raw[2..], &t[2..], now),
        ["remind", ..] => remind(&raw[1..], &t[1..], now),
        ["set" | "add" | "create" | "make", "a" | "an", "reminder", ..] => remind(&raw[3..], &t[3..], now),
        ["set" | "add" | "create" | "make", "reminder", ..] => remind(&raw[2..], &t[2..], now),
        ["open" | "launch" | "start" | "run", rest @ ..] => {
            let skip = usize::from(matches!(rest.first(), Some(&"the" | &"my" | &"up")));
            let end = if rest.len() > skip + 1 && matches!(rest.last(), Some(&"app" | &"application" | &"game")) { 1 } else { 0 };
            let name = rest[skip.min(rest.len())..rest.len() - end].join(" ");
            if name.is_empty() {
                ask("Open what?")
            } else {
                Intent::Do(Action::Open(name))
            }
        }
        _ => {
            // "in 30 min remind me to stretch"
            if let Some(p) = t.windows(2).position(|w| w == ["remind", "me"]) {
                if let Some(Ok((when, n))) = timeparse::parse(&t[..p], now, true) {
                    if n == p {
                        return reminder(when, &raw[p + 2..], &t[p + 2..]);
                    }
                }
            }
            simple(&t)
        }
    }
}

/// Phrases that must match as a whole, so extra words never trigger an action by accident.
fn simple(t: &[&str]) -> Intent {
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
    if let Some(a) = whole(&core) {
        return Intent::Do(a);
    }
    if core.contains(&"brightness") {
        // The same sentences as for the volume.
        let t: Vec<&str> = core.iter().map(|w| if *w == "brightness" { "volume" } else { *w }).collect();
        return match volume(&t) {
            Intent::Do(Action::VolumeGet) => Intent::Do(Action::BrightnessGet),
            Intent::Do(Action::VolumeSet(n)) => Intent::Do(Action::BrightnessSet(n)),
            Intent::Do(Action::VolumeStep(n)) => Intent::Do(Action::BrightnessStep(n)),
            Intent::Ask(q) => Intent::Ask(q.replace("volume", "brightness").replace("Volume", "Brightness")),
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
                r => Intent::Do(Action::CancelReminder(r.join(" "))),
            };
        }
        return Intent::Unknown;
    }
    volume(&core)
}

fn whole(t: &[&str]) -> Option<Action> {
    let device = |w: &str| matches!(w, "laptop" | "computer" | "pc");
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
        ["battery"] | ["battery", "status" | "level"] | ["how", "much", "battery"] => Action::Battery,
        ["screenshot"] | ["take", "screenshot"] => Action::Screenshot,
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
        ["undo"] | ["undo", "that"] => Action::Undo,
        ["ai", "usage"] => Action::AiUsage,
        ["forget", rest @ ..] if !rest.is_empty() => Action::Forget(rest.join(" ")),
        _ => return None,
    })
}

fn volume(t: &[&str]) -> Intent {
    let up = |w: &str| matches!(w, "up" | "increase" | "raise" | "louder" | "higher");
    let down = |w: &str| matches!(w, "down" | "decrease" | "lower" | "reduce" | "quieter" | "softer");
    match t {
        ["mute"] | ["mute", "laptop" | "sound" | "volume" | "audio"] => return Intent::Do(Action::Mute(Some(true))),
        ["unmute"] | ["unmute", "laptop" | "sound" | "volume" | "audio"] => return Intent::Do(Action::Mute(Some(false))),
        ["louder"] => return Intent::Do(Action::VolumeStep(10)),
        ["quieter" | "softer"] => return Intent::Do(Action::VolumeStep(-10)),
        _ => {}
    }
    if !t.contains(&"volume") {
        return Intent::Unknown;
    }
    let (mut dir, mut num, mut set) = (0i8, None, false);
    for w in t {
        match *w {
            "volume" | "turn" | "at" | "what's" | "what" | "is" | "get" => {}
            "set" => set = true,
            "max" | "maximum" | "full" => num = Some(100),
            "mute" => return Intent::Do(Action::Mute(Some(true))),
            "unmute" => return Intent::Do(Action::Mute(Some(false))),
            w if up(w) => dir = 1,
            w if down(w) => dir = -1,
            w => match w.parse::<u32>() {
                Ok(n) if num.is_none() => num = Some(n),
                _ => return Intent::Unknown,
            },
        }
    }
    match (dir, num) {
        (_, Some(n)) if n > 100 => ask("Volume goes from 0 to 100."),
        (0, Some(n)) => Intent::Do(Action::VolumeSet(n as u8)),
        (0, None) if set => ask("Set the volume to what? For example: volume 40."),
        (0, None) => Intent::Do(Action::VolumeGet),
        (d, n) => Intent::Do(Action::VolumeStep(d * n.unwrap_or(10) as i8)),
    }
}

fn remind(raw: &[&str], t: &[&str], now: &Zoned) -> Intent {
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
            ("volume 300", "ask: Volume goes from 0 to 100."),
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
            ("skip this", "unknown"),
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
            ("stop listening", "Phone(Unlisten)"),
            ("forget chrome", r#"Forget("chrome")"#),
        ] {
            assert_eq!(p(s), want, "{s}");
        }
    }

    #[test]
    fn never_guesses() {
        for s in [
            "find my keys",
            "stop the car",
            "lock the front door",
            "look",
            "clock",
            "organise my downloads folder by file type",
            "cancel my flight",
            "turn off",
            "turn off the lights",
            "shut down the project",
            "restart firefox",
            "play chess",
            "send my clipboard to the laptop",
            "volume of a sphere",
            "",
            "?!",
        ] {
            assert_eq!(p(s), "unknown", "{s}");
        }
    }
}
