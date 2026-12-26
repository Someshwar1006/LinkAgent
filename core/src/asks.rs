//! What people ask of a laptop and a phone that know each other: alarms, calls, which screen, how hot, how far the build is.
//! Every sentence has to fit as a whole here, too.
use crate::intent::{Action, Goal, Intent, Knob, Media};
use crate::looks::Look;
use crate::timeparse::{self, When};
use jiff::Zoned;

/// One of the laptop's own values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Vital {
    Heat,
    Memory,
    Load,
    Uptime,
    /// Kernel, Linux and LinkAgent, and which version of each.
    Version,
    /// All of them.
    All,
    /// Which programs make it busy, hot or slow.
    Busy,
}

/// Which monitor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Glass {
    /// The laptop's own.
    Inner,
    /// The one that is plugged in.
    Outer,
    Both,
}

fn act(a: Action) -> Option<Intent> {
    Some(Intent::Do(a))
}

fn any(t: &[&str], l: &[&str]) -> bool {
    t.iter().any(|w| l.contains(w))
}

fn only(t: &[&str], l: &[&[&str]]) -> bool {
    t.iter().all(|w| l.iter().any(|l| l.contains(w)))
}

const SMALL: &[&str] = &[
    "the", "my", "a", "an", "is", "are", "it", "of", "on", "in", "to", "for", "me", "please", "now", "right", "currently", "what", "what's", "whats", "how", "how's", "hows", "show", "check", "tell",
    "do", "does", "i", "have", "at", "and", "all", "any", "this", "that", "there", "with", "u", "you", "your", "much", "many", "list", "so", "bro", "lol", "still", "yet", "current", "status",
];
const LAPTOP: &[&str] = &["laptop", "laptop's", "laptops", "pc", "computer", "machine", "system", "cpu", "gpu", "processor", "graphics", "card"];
const PHONE: &[&str] = &["phone", "phone's", "phones", "mobile", "mobile's"];

/// "stop ringing", "stop my laptop ringing", "stop it", "shut up". Whatever rings right now goes quiet.
fn hush(t: &[&str]) -> bool {
    const STOP: &[&str] = &["stop", "end", "quiet", "silence", "silent", "shut", "enough", "found"];
    const RING: &[&str] = &["ringing", "ring", "rings", "noise", "beeping", "beep", "sound", "ringtone", "rinign", "ringin", "rinning", "rining", "rinigng"];
    const MORE: &[&str] = &["the", "my", "it", "up", "be", "that", "this", "please", "now", "ok", "okay", "from", "making", "is", "i", "laptop", "laptop's", "pc", "computer", "phone", "phone's", "phones"];
    let named = any(t, RING);
    match t {
        ["stop"] | ["stop", "it" | "that" | "now"] | ["shut", "up"] | ["be", "quiet"] | ["quiet"] | ["enough"] | ["stop", "stop"] | ["found", "it"] | ["i", "found", "it"] => true,
        // "stop my phone's sound" is about the music that comes from there.
        _ => named && any(t, STOP) && only(t, &[STOP, RING, MORE]) && !(t.contains(&"sound") && (t.len() < 3 || any(t, PHONE))),
    }
}

fn number(w: &str) -> Option<i32> {
    w.trim_end_matches('%').parse().ok().filter(|n| (0..=100).contains(n))
}

/// "2nd screen brightness to 0", "dim the second monitor", "both screens brighter"
fn glass(t: &[&str]) -> Option<Action> {
    const SCREEN: &[&str] = &["screen", "screens", "monitor", "monitors", "display", "displays"];
    const OUTER: &[&str] = &["2nd", "second", "other", "external", "big", "hdmi", "tv", "outer", "extra"];
    const INNER: &[&str] = &["1st", "first", "main", "inner", "internal", "own", "laptop", "laptop's", "small", "built-in"];
    const BOTH: &[&str] = &["both", "all"];
    const LIGHT: &[&str] = &["brightness", "bright", "dim", "dimmer", "darker", "brighter", "dark", "light"];
    const MORE: &[&str] = &["the", "my", "to", "of", "on", "set", "make", "turn", "put", "at", "percent", "by", "is", "increase", "decrease", "raise", "lower", "reduce", "up", "down", "full", "max", "maximum", "off", "zero", "minimum", "min", "half", "a", "bit", "little", "it"];
    let which = if any(t, BOTH) { Glass::Both } else if any(t, OUTER) { Glass::Outer } else if any(t, INNER) { Glass::Inner } else if t.contains(&"monitor") { Glass::Outer } else if t.contains(&"monitors") { Glass::Both } else { return None };
    if !any(t, SCREEN) && !(which == Glass::Outer && any(t, &["tv", "hdmi"])) || !any(t, LIGHT) {
        return None;
    }
    if !t.iter().all(|w| [SCREEN, OUTER, INNER, BOTH, LIGHT, MORE].iter().any(|l| l.contains(w)) || number(w).is_some()) {
        return None;
    }
    // "2nd" is the screen and no number.
    let n = t.iter().find_map(|w| number(w)).or_else(|| {
        t.iter().find_map(|w| match *w {
            "full" | "max" | "maximum" => Some(100),
            "zero" | "off" | "minimum" | "min" => Some(0),
            "half" => Some(50),
            _ => None,
        })
    });
    let down = any(t, &["dim", "dimmer", "darker", "dark", "decrease", "lower", "reduce", "down"]);
    let up = any(t, &["brighter", "increase", "raise", "up"]);
    Some(match (n, up, down) {
        (Some(n), true, _) if !t.contains(&"to") && any(t, &["by"]) => Action::Glow(which, n, true),
        (Some(n), _, true) if !t.contains(&"to") && any(t, &["by"]) => Action::Glow(which, -n, true),
        (Some(n), ..) => Action::Glow(which, n, false),
        (None, true, _) => Action::Glow(which, 20, true),
        (None, _, true) => Action::Glow(which, -20, true),
        _ => return None,
    })
}

/// "ping me when my phone is charged", "tell me when the laptop reaches 80%": which one, empty for the one that charges, and at
/// how many percent. `sign`: there is a "%" in it.
pub(crate) fn level(t: &[&str], sign: bool) -> Option<(String, u8)> {
    const TELL: &[&str] = &["tell", "ping", "notify", "alert", "text", "let", "know", "remind", "warn", "inform", "message", "buzz", "give", "send", "ring", "as", "soon", "ding"];
    const POWER: &[&str] = &["battery", "batteries", "charged", "charging", "charge", "percent", "low", "empty", "dead", "dying", "full"];
    const REST: &[&str] = &["phone", "mobile", "note", "laptop", "laptop's", "phone's", "pc", "computer", "its", "it's", "fully", "completely", "done", "gets", "get", "hits", "reaches", "reached", "goes", "drops", "falls", "below", "under", "above", "over", "almost", "nearly", "been", "has", "finished", "finishes", "stops", "down", "up", "left", "than", "less", "more", "about", "until", "level"];
    let at = t.iter().position(|w| matches!(*w, "when" | "once" | "if" | "as"))?;
    let l = t[at + 1..].iter().copied().skip_while(|w| matches!(*w, "soon" | "as")).collect::<Vec<_>>();
    if at == 0 || !any(&t[..at], TELL) || !only(&t[..at], &[TELL, SMALL]) {
        return None;
    }
    let number = |w: &str| w.trim_end_matches(['%', '.']).parse::<u8>().ok().filter(|n| (1..=100).contains(n));
    let n = l.iter().find_map(|w| number(w));
    let words: Vec<&str> = l.iter().copied().filter(|w| number(w).is_none()).collect();
    let phone = any(&words, &["phone", "mobile", "phone's", "note"]);
    let laptop = any(&words, &["laptop", "pc", "computer", "laptop's"]);
    if phone && laptop || !(sign && n.is_some() || any(&words, POWER)) || !only(&words, &[POWER, REST, SMALL]) {
        return None;
    }
    let n = n.or_else(|| {
        if any(&words, &["full", "charged"]) || any(&words, &["charging", "charge"]) && any(&words, &["done", "finished", "finishes", "stops"]) {
            Some(100)
        } else if any(&words, &["empty", "dead", "dying"]) {
            Some(10)
        } else {
            words.contains(&"low").then_some(20)
        }
    })?;
    Some((if phone { "phone" } else if laptop { "laptop" } else { "" }.into(), n))
}

/// "laptop temps", "how hot is it", "how much ram is free", "uptime"
fn vital(t: &[&str]) -> Option<Vital> {
    const HEAT: &[&str] = &["temperature", "temperatures", "temp", "temps", "hot", "heat", "overheating", "heating", "cool", "warm", "thermals", "fan", "fans", "speed"];
    const MEMORY: &[&str] = &["ram", "memory"];
    const LOAD: &[&str] = &["load", "usage", "busy", "cpu", "processor"];
    const FREE: &[&str] = &["free", "left", "used", "usage", "available", "full", "use", "being", "using", "high", "getting", "too", "running", "level", "levels", "why", "can't", "cant", "see", "degrees", "celsius"];
    const WORK: &[&str] = &["slow", "slowing", "slows", "laggy", "lagging", "lag", "lags", "hanging", "hangs", "freezing", "loud", "noisy", "eating", "eats", "using", "uses", "taking", "takes", "hogging", "hogs", "draining", "drains", "heating", "making", "makes"];
    const ABOUT: &[&str] = &["why", "what", "what's", "whats", "which", "who", "down", "up", "so", "very", "such", "all", "most", "again", "today", "suddenly", "keeps", "keep", "app", "apps", "program", "programs", "process", "processes", "battery", "noise", "are", "going", "getting"];
    // "why is my laptop so hot", "whats eating my ram", "my laptop is lagging"
    let why = t.contains(&"why") && (any(t, WORK) || any(t, HEAT) || any(t, LOAD));
    let what = any(t, &["what", "what's", "whats", "which", "who"]) && any(t, WORK) && (any(t, MEMORY) || any(t, LOAD) || any(t, LAPTOP) || t.contains(&"battery"));
    let moan = any(t, LAPTOP) && any(t, &["slow", "laggy", "lagging", "hanging", "freezing", "loud", "noisy"]);
    if (why || what || moan) && any(t, &["laptop", "pc", "computer", "fan", "fans", "ram", "memory", "cpu", "processor", "battery", "it", "system"]) && only(t, &[SMALL, LAPTOP, HEAT, MEMORY, LOAD, WORK, ABOUT]) {
        return Some(Vital::Busy);
    }
    if any(t, HEAT) && !matches!(t, ["cool"] | ["speed"] | ["warm"] | ["speed", ..]) && only(t, &[SMALL, LAPTOP, HEAT, FREE]) && !t.contains(&"i") {
        // "it is cool" is no question.
        return (!(any(t, &["cool", "warm"]) && !any(t, LAPTOP))).then_some(Vital::Heat);
    }
    if any(t, MEMORY) && any(t, &["free", "left", "used", "usage", "available", "much", "full", "status"]) && !any(t, &["disk", "what's", "whats", "who", "which", "why"]) && only(t, &[SMALL, LAPTOP, MEMORY, FREE]) {
        return Some(Vital::Memory);
    }
    if any(t, &["cpu", "processor", "laptop", "pc"]) && any(t, &["load", "usage", "busy"]) && only(t, &[SMALL, LAPTOP, LOAD, FREE]) {
        return Some(Vital::Load);
    }
    // "version?", "what kernel am i on", "which linux is this"
    const SYSTEM: &[&str] = &["kernel", "kernal", "linux", "os", "distro", "distribution", "cachyos", "linkagent", "operating", "plasma", "kde"];
    const WHICH: &[&str] = &["version", "versions", "verison", "versoin", "release", "which", "am", "running", "using", "use", "installed", "name", "number", "kind", "app", "run", "runs"];
    let names = any(t, &["version", "versions", "verison", "versoin"]);
    let asks = names || any(t, &["what", "what's", "whats", "which"]);
    if only(t, &[SMALL, LAPTOP, SYSTEM, WHICH]) && asks && !any(t, &["open", "show"]) && (names && (t.len() == 1 || any(t, SYSTEM) || any(t, LAPTOP) || only(t, &[SMALL, WHICH])) || any(t, &["kernel", "kernal", "linux", "os", "distro", "distribution"])) {
        return Some(Vital::Version);
    }
    match t {
        ["kernel"] | ["uname"] => Some(Vital::Version),
        ["uptime"] | ["laptop", "uptime"] => Some(Vital::Uptime),
        ["how", "long", ..] if any(t, &["on", "up", "running", "awake"]) && any(t, &["laptop", "pc", "computer"]) && only(t, &[SMALL, LAPTOP, &["long", "has", "been", "up", "running", "awake", "is"]]) => Some(Vital::Uptime),
        ["how", "is" | "are", ..] | ["how's" | "hows", ..] | [.., "status"] | ["status", ..] | [.., "health"]
            if any(t, &["laptop", "pc", "computer", "system"]) && only(t, &[SMALL, LAPTOP, &["doing", "health", "feeling", "going"]]) => Some(Vital::All),
        _ => None,
    }
}

/// What people wait for.
pub(crate) const BUILD: &[&str] = &["build", "builds", "compile", "compiling", "compilation", "tests", "test", "render", "rendering", "training", "script", "job", "jobs", "gradle", "cargo", "task", "tasks", "project", "process", "backup", "backups", "export", "upload", "encoding", "conversion"];

/// How far a build or another program's work is: "whats the status of the build", "is claude done", "my agents"
pub(crate) const AGENT: &[&str] = &["claude", "claude's", "claudes", "agent", "agents", "agent's", "codex"];

fn work(t: &[&str]) -> Option<String> {
    const ASK: &[&str] = &["status", "doing", "done", "finished", "ready", "going", "progress", "far", "working", "running", "complete", "completed", "up", "been", "since", "happening", "update", "updates", "still", "over", "long", "passed", "failed", "fail", "pass", "did", "has", "when", "will", "be", "finish", "building", "coming", "along", "stuck", "waiting", "need", "needs", "which", "code", "cli", "other", "sessions", "session", "background", "or", "not", "yet", "app"];
    let (agent, build) = (any(t, AGENT), any(t, BUILD));
    if !agent && !build || !only(t, &[SMALL, AGENT, BUILD, ASK, &["laptop", "pc"]]) {
        return None;
    }
    // One word alone is the name of something to open, and "run the tests" is an order.
    let asks = any(t, ASK) || any(t, &["what", "what's", "whats", "how", "how's", "hows", "is", "are", "check", "show", "list"]);
    let alone = matches!(t, ["agents"] | ["builds"] | ["my", "agents"]);
    if !(alone || t.len() > 1 && asks) || matches!(t.first(), Some(&("run" | "start" | "open" | "stop"))) {
        return None;
    }
    // "is the download done" is about something else and comes first.
    Some(if agent { "claude".into() } else { t.iter().find(|w| BUILD.contains(w)).map(|w| w.trim_end_matches('s').to_string()).unwrap_or_default() })
}

/// The last digit of what they are called when only one is meant.
const MAIL: &[&str] = &["mail", "mails", "gmail", "email", "emails", "outlook", "inbox"];

const APPS: &[(&str, &[&str])] = &[
    ("whatsapp", &["whatsapp", "wa"]), ("instagram", &["instagram", "insta", "ig"]), ("telegram", &["telegram", "tg"]), ("discord", &["discord"]), ("slack", &["slack"]), ("teams", &["teams"]),
    ("snapchat", &["snapchat", "snap"]), ("facebook", &["facebook", "fb"]), ("messenger", &["messenger"]), ("signal", &["signal"]), ("linkedin", &["linkedin"]), ("x", &["twitter"]), ("reddit", &["reddit"]),
];

/// The name of an app that brings messages.
pub(crate) fn chat(w: &str) -> bool {
    MAIL.contains(&w) || APPS.iter().any(|a| a.1.contains(&w))
}

fn mail(t: &[&str]) -> Option<Look> {
    const NOTE: &[&str] = &["notification", "notifications", "notif", "notifs", "messages", "message", "msgs", "msg", "texts", "chats", "dms", "dm", "alerts"];
    const NEW: &[&str] = &["new", "unread", "latest", "recent", "last", "today", "today's", "read", "see", "get", "got", "did", "from", "phone", "phone's", "open", "anything", "something", "important", "came"];
    if any(t, MAIL) && only(t, &[SMALL, MAIL, NOTE, NEW]) && !matches!(t, ["open", _] | ["open", "my" | "the", _]) {
        return Some(Look::App("mail".into()));
    }
    let app = APPS.iter().find(|a| any(t, a.1))?;
    (any(t, NOTE) && only(t, &[SMALL, app.1, NOTE, NEW])).then(|| Look::App(app.0.into()))
}

/// "what alarms do i have", "cancel the 7am alarm"
fn alarms(t: &[&str]) -> Option<Action> {
    const ALARM: &[&str] = &["alarm", "alarms", "timer", "timers"];
    if !any(t, ALARM) {
        return None;
    }
    let ringing = any(t, &["ringing", "snooze"]);
    if any(t, &["cancel", "delete", "remove", "clear"]) && !ringing || any(t, &["off"]) && t.contains(&"all") {
        let rest: Vec<&str> = t.iter().copied().filter(|w| !ALARM.contains(w) && !matches!(*w, "cancel" | "delete" | "remove" | "clear" | "turn" | "switch" | "off" | "the" | "my" | "for" | "at" | "of" | "please" | "set" | "that" | "it" | "one")).collect();
        let every = matches!(rest.as_slice(), ["all" | "every" | "everything"]);
        let what = if every { "all".to_string() } else { rest.join(" ") };
        return (rest.len() <= 4).then_some(Action::CancelAlarm(what));
    }
    const LIST: &[&str] = &["next", "when", "which", "set", "active", "coming", "upcoming", "got", "ring", "rings", "go", "phone", "phone's", "laptop", "left", "long", "will"];
    let asks = any(t, &["list", "show", "what", "what's", "whats", "which", "next", "when", "any", "my", "check", "do", "how"]) || matches!(t, ["alarms"] | ["timers"]);
    (asks && !ringing && only(t, &[SMALL, ALARM, LIST])).then_some(Action::ListAlarms)
}

/// "set an alarm for 1 min", "wake me up at 10 50 pm", "timer 5 min". Gives back when, and what it is called.
pub(crate) fn alarm(raw: &[&str], t: &[&str], now: &Zoned) -> Option<Intent> {
    let wake = t.windows(2).any(|w| w == ["wake", "me"]) || t.first() == Some(&"wake") && t.get(1) == Some(&"up");
    let timer = any(t, &["timer", "countdown"]);
    let alarm = t.contains(&"alarm") && (matches!(t[0], "set" | "make" | "create" | "put" | "add" | "alarm" | "new" | "start" | "ring" | "an") || t.len() <= 5);
    if !(wake || timer || alarm) || t.len() > 14 || any(t, &["stop", "cancel", "delete", "remove", "off", "clear", "snooze", "dismiss", "ringing", "when", "how", "what", "list", "show", "is"]) {
        return None;
    }
    let unit = |w: &str| {
        let w = w.trim_start_matches(|c: char| c.is_ascii_digit());
        ["min", "hour", "hr", "sec", "day"].iter().any(|u| w.starts_with(u)) || matches!(w, "h" | "m" | "s")
    };
    let digits = |w: &str| w.starts_with(|c: char| c.is_ascii_digit());
    let half = |w: Option<&String>| w.is_some_and(|w| matches!(w.as_str(), "am" | "pm" | "a.m" | "p.m"));
    let mut words: Vec<String> = t.iter().map(|w| w.to_string()).collect();
    // "alarm for 6 30" and "10 50 pm" are times of day.
    let mut i = 0;
    while !timer && i + 1 < words.len() {
        let small = |w: &str, most: u8| w.len() <= 2 && w.parse::<u8>().is_ok_and(|n| n <= most);
        let minutes = words[i + 1].trim_end_matches("am").trim_end_matches("pm").to_string();
        if small(&words[i], 23) && minutes.len() == 2 && small(&minutes, 59) && !words.get(i + 2).is_some_and(|w| unit(w)) {
            let m = words.remove(i + 1);
            words[i] = format!("{}:{m}", words[i]);
        }
        i += 1;
    }
    // Nobody wants to be woken at five in the afternoon by accident.
    let late = words.iter().any(|w| matches!(w.as_str(), "evening" | "tonight" | "afternoon" | "pm" | "night") || w.ends_with("pm"));
    for i in 1..words.len() {
        let hour = words[i].split(':').next().and_then(|h| h.parse::<u8>().ok()).is_some_and(|h| (3..=11).contains(&h));
        let next = words.get(i + 1);
        if !timer && !late && hour && !next.is_some_and(|w| unit(w)) && !half(next) && matches!(words[i - 1].as_str(), "at" | "for" | "by" | "alarm" | "up") {
            words[i].push_str("am");
        }
    }
    // "for 1 min" is in one minute, "for 7:30" at that time.
    for i in 0..words.len() {
        let next = if i + 1 < words.len() && digits(&words[i + 1]) { i + 1 } else { continue };
        let length = unit(&words[next]) && words[next].len() > 1 || words.get(next + 1).is_some_and(|w| unit(w));
        if matches!(words[i].as_str(), "for" | "at" | "of") {
            words[i] = if length { "in".into() } else if timer { continue } else { "at".into() };
        } else if length && !matches!(words[i].as_str(), "in" | "and" | "after") {
            words[i].push_str(" in");
        }
    }
    let words: Vec<String> = words.iter().flat_map(|w| w.split(' ')).map(String::from).collect();
    let t: Vec<&str> = words.iter().map(String::as_str).collect();
    let (i, when, n) = (0..t.len()).find_map(|i| match timeparse::parse(&t[i..], now, true) {
        Some(Ok((when, n))) => Some((i, when, n)),
        _ => None,
    })?;
    // A day and a time of day can stand apart: "at 7 tomorrow" is one, "tomorrow alarm at 7" is not.
    let when = match (&when, t.iter().position(|w| *w == "tomorrow")) {
        (When::At(z), Some(d)) if !(i..i + n).contains(&d) && z.date() == now.date() => When::At(z.checked_add(jiff::ToSpan::days(1)).ok()?),
        _ => when,
    };
    let small = [
        "set", "a", "an", "the", "my", "for", "of", "timer", "countdown", "alarm", "start", "make", "create", "put", "add", "new", "me", "please", "wake", "up", "to", "called", "named", "on", "and", "give", "with", "at",
        "in", "it", "ring", "tomorrow", "just", "minute", "real",
    ];
    let taken: Vec<&str> = t[i..i + n].to_vec();
    let label: Vec<&str> = raw.iter().filter(|r| {
        let w = crate::intent::clean(r);
        let w = w.as_str();
        !small.contains(&w) && !digits(w) && !unit(w) && !matches!(w, "am" | "pm" | "morning" | "tonight" | "evening") && !taken.contains(&w)
    }).map(|w| w.trim_matches([',', '.', '"', '!', '?'])).collect();
    let what = if timer { "Timer" } else if wake { "Wake up" } else { "Alarm" };
    let text = if label.is_empty() { what.to_string() } else { format!("{what}: {}", label.join(" ")) };
    act(Action::Alarm { when, text })
}

/// "call mom", "call nikhil from the laptop". Without a place it is asked for.
fn call(raw: &[&str], t: &[&str]) -> Option<Action> {
    // "phone nikhil", but not "phone battery"
    let phone = t.len() == 2 && t[0] == "phone" && t[1].len() > 2 && !crate::messy::known_word(t[1]) && !crate::messy::plain(t[1]);
    if !(phone || matches!(t.first(), Some(&("call" | "dial" | "ring")))) || t.len() < 2 {
        return None;
    }
    let mut end = t.len();
    let mut here = None;
    // "from the laptop", "on my phone", "here"
    let place = |w: &str| if matches!(w, "laptop" | "pc" | "computer" | "here") { Some(true) } else if matches!(w, "phone" | "mobile") { Some(false) } else { None };
    if end > 2 {
        if let Some(p) = place(t[end - 1]) {
            let mut i = end - 1;
            while i > 2 && matches!(t[i - 1], "my" | "the") {
                i -= 1;
            }
            if t[i - 1] == "here" || t[end - 1] == "here" || i > 1 && matches!(t[i - 1], "from" | "on" | "with" | "using" | "through" | "via") {
                here = Some(p);
                end = if t[end - 1] == "here" { end - 1 } else { i - 1 };
            }
        }
    }
    let from = 1 + usize::from(matches!(t[1], "my" | "the") && end > 2);
    let name = t.get(from..end)?;
    let bad = ["me", "phone", "laptop", "laptop's", "pc", "computer", "back", "off", "it", "is", "alarm", "the", "bell", "them", "him", "her", "a", "again", "when", "my", "you", "this", "that", "now", "and", "someone", "somebody"];
    if name.is_empty() || name.len() > 3 || name.iter().any(|w| bad.contains(w)) {
        return None;
    }
    // "ring my laptoo" looks for the laptop.
    if t[0] != "call" && t[0] != "dial" && ["laptop", "phone"].iter().any(|d| crate::messy::slip(name[0], d) <= 1.3) {
        return Some(if crate::messy::slip(name[0], "laptop") <= 1.3 { Action::Ring } else { Action::Phone(crate::PhoneAct::Find) });
    }
    let who = raw[from..end].join(" ").trim_matches([',', '.', '?', '!', '"', ' ']).to_string();
    Some(match here {
        None => Action::Dial(who),
        Some(here) => Action::Call(who, here),
    })
}

/// "ping "dinner is ready"", "send hi to my phone", "tell my laptop the pizza is here". The words stay as they were written, and
/// are empty if there are none.
fn ping(raw: &[&str], t: &[&str]) -> Option<Action> {
    let n = t.len();
    let words = |from: usize, to: usize| raw.get(from..to).map(|w| w.join(" ").trim_matches(|c: char| matches!(c, ':' | ',' | '-') || c.is_whitespace() || QUOTES.contains(&c)).to_string()).unwrap_or_default();
    // Whose screen it is for, and how many words said so.
    let goal = |w: &[&str]| -> (Goal, usize) {
        let own = usize::from(matches!(w.first(), Some(&("my" | "the" | "both" | "all"))));
        match w.get(own) {
            Some(&("phone" | "mobile" | "cell" | "fone" | "phoen" | "phoine")) => (Goal::Phone, own + 1),
            Some(&("laptop" | "pc" | "computer" | "lapto" | "laptp" | "desktop")) => (Goal::Laptop, own + 1),
            Some(&("devices" | "everywhere" | "everything")) => (Goal::Both, own + 1),
            _ if matches!(w.first(), Some(&("both" | "everywhere"))) => (Goal::Both, 1),
            _ => (Goal::Other, 0),
        }
    };
    let verb = match t {
        ["send", "a" | "me" | "me a", "ping", ..] | ["send", "ping", ..] => t.iter().position(|w| *w == "ping")? + 1,
        ["send", "a", "message" | "notification", "to", ..] => 4,
        ["ping" | "buzz" | "notify" | "tell" | "message", ..] => 1,
        ["send" | "say", w @ .., _] if !w.is_empty() => {
            // "send hi to my phone" is a message, "send the photo to my phone" is a file.
            let at = t.iter().rposition(|w| *w == "to").filter(|at| *at > 1)?;
            let (g, k) = goal(&t[at + 1..]);
            let greeting = matches!(t[1], "hi" | "hello" | "hey" | "test" | "yo" | "hii" | "hiii" | "sup" | "thanks" | "ok" | "okay" | "good" | "love");
            let quoted = raw[1].starts_with(QUOTES);
            return (k > 0 && at + 1 + k == n && (quoted || greeting && at <= 7)).then(|| Action::Ping(words(1, at), g));
        }
        _ => return None,
    };
    let own = matches!(t[0], "ping" | "buzz") || t[..verb].contains(&"ping");
    let mut at = verb;
    if own && at < n && matches!(t[at], "to" | "on" | "me") && !raw[at].starts_with(QUOTES) {
        at += 1;
    }
    let (mut g, k) = if raw.get(at).is_some_and(|w| w.starts_with(QUOTES)) { (Goal::Other, 0) } else { goal(&t[at.min(n)..]) };
    at += k;
    // "tell mum I'm late" is not for a device.
    if k == 0 && !own {
        return None;
    }
    if at < n && matches!(t[at], "saying" | "that" | "with" | "say") && at + 1 < n && !raw[at].starts_with(QUOTES) {
        at += 1;
    }
    let mut end = n;
    // "ping "back soon" on my laptop"
    if k == 0 {
        if let Some(to) = t.iter().rposition(|w| matches!(*w, "to" | "on")).filter(|to| *to > at) {
            let (h, k) = goal(&t[to + 1..]);
            let closed = raw[at].starts_with(QUOTES) && raw[to - 1].ends_with(QUOTES);
            if k > 0 && to + 1 + k == n && (closed || t[to + 1] == "my") {
                (g, end) = (h, to);
            }
        }
    }
    Some(Action::Ping(words(at, end), g))
}

const QUOTES: [char; 6] = ['"', '\'', '\u{201c}', '\u{201d}', '\u{2018}', '\u{2019}'];

/// "what files do i have in my downloads", "show files in documents"
pub(crate) const FOLDERS: &[&str] = &["downloads", "documents", "desktop", "pictures", "music", "videos", "home", "download"];

fn folder(t: &[&str]) -> Option<String> {
    const NAMES: &[&str] = FOLDERS;
    let name = t.iter().find(|w| NAMES.contains(w))?;
    let files = any(t, &["files", "file", "folder", "inside", "content", "contents", "in"]);
    let asks = any(t, &["what", "what's", "whats", "list", "show", "which", "see", "check"]);
    // One word may be unknown, because of a typo in a word that says nothing: "what files do i havve in my downloads".
    let odd = t.iter().filter(|w| !SMALL.contains(w) && !NAMES.contains(w) && !matches!(**w, "files" | "file" | "folder" | "inside" | "content" | "contents" | "see" | "which" | "everything" | "stuff")).count();
    let whole = odd == 0 || odd == 1 && t.contains(&"files") && t.len() > 5 && matches!(t[0], "what" | "which" | "list" | "show");
    (files && asks && whole).then(|| if *name == "download" { "downloads".into() } else { name.to_string() })
}

/// Connection questions: Some(true) asks for a new connection.
fn link(t: &[&str]) -> Option<bool> {
    const WORD: &[&str] = &["connection", "connected", "connect", "connecting", "reconnect", "disconnected", "latency", "link", "linked", "signal", "strength", "online", "offline", "reachable"];
    const MORE: &[&str] = &["phone", "phone's", "mobile", "laptop", "pc", "again", "good", "bad", "slow", "fast", "via", "over", "wifi", "wi-fi", "bluetooth", "usb", "cable", "why", "isn't", "isnt", "not", "between", "devices", "device", "still", "or"];
    if !any(t, WORD) || !only(t, &[SMALL, WORD, MORE]) {
        return if matches!(t, ["phone", "status"] | ["status", "of", "my", "phone"] | ["how", "is", "my", "phone"] | ["my", "phone", "status"]) { Some(false) } else { None };
    }
    let order = matches!(t.first(), Some(&("reconnect" | "connect"))) || t.contains(&"reconnect") && !any(t, &["how", "why", "is"]);
    // "is the internet connected" and "connect to wifi" are about the network.
    if !order && any(t, &["wifi", "wi-fi"]) && !any(t, PHONE) {
        return None;
    }
    if order && any(t, &["wifi", "wi-fi", "bluetooth"]) && !any(t, PHONE) {
        return None;
    }
    Some(order)
}

fn liked(raw: &[&str], t: &[&str]) -> Option<Action> {
    if !matches!(t.first(), Some(&("play" | "start" | "shuffle"))) || t.len() < 2 {
        return None;
    }
    let l: Vec<&str> = t[1..].iter().copied().filter(|w| !matches!(*w, "my" | "the" | "all" | "some" | "on" | "in" | "from" | "please" | "spotify" | "me" | "of")).collect();
    if matches!(l.as_slice(), ["liked" | "favourite" | "favorite" | "favorites" | "favourites" | "saved", "songs" | "song" | "music" | "tracks"] | ["liked" | "favourites" | "favorites" | "likes"]) {
        return Some(Action::Play("liked songs".into()));
    }
    // "play bohemian rhapsody on spotify"
    if t.len() > 3 && matches!(t[t.len() - 2], "on" | "in") && t[t.len() - 1] == "spotify" && !matches!(l.as_slice(), ["music" | "song" | "songs" | "something"]) {
        let what = raw[1..t.len() - 2].join(" ");
        return Some(Action::Play(format!("{} on spotify", what.trim_matches(['"', ' ']))));
    }
    None
}

/// It holds words of the user's own, which must stay as they were typed.
pub(crate) fn wordy(a: &Action) -> bool {
    matches!(a, Action::Text(..) | Action::Sms(..) | Action::Ping(..) | Action::Dial(_) | Action::Call(..) | Action::Play(_)) || matches!(a, Action::Alarm { text, .. } if text.contains(':'))
}

/// Sentences that belong to the everyday use of both devices.
pub(crate) fn read(raw: &[&str], t: &[&str], now: &Zoned) -> Option<Intent> {
    // A message may be long.
    if matches!(t, ["ping", "me", "when" | "once" | "after" | "if", ..] | ["ping", "when" | "once", ..]) && !raw[1].starts_with(QUOTES) {
        return None;
    }
    if let ["ping", ..] | ["send", "a", "ping", ..] = t {
        return ping(raw, t).map(Intent::Do);
    }
    if t.is_empty() || t.len() > 16 {
        return None;
    }
    // What comes after these words is a message, whatever it says.
    if matches!(t[0], "text" | "tell" | "message" | "send" | "say" | "reply" | "whatsapp" | "sms" | "msg" | "ping" | "notify" | "buzz" | "write") && t.len() > 1 {
        let whom = matches!(t, ["text" | "message" | "whatsapp" | "msg", "someone" | "somebody"]);
        return if whom { Some(Intent::Ask("Text whom? For example: text mom I'm late.".into())) } else { ping(raw, t).or_else(|| mail(t).map(Action::Look)).map(Intent::Do) };
    }
    if hush(t) {
        return act(Action::Hush);
    }
    if let Some(i) = alarm(raw, t, now) {
        return Some(i);
    }
    if let Some(a) = alarms(t).or_else(|| glass(t)).or_else(|| call(raw, t)).or_else(|| liked(raw, t)) {
        return act(a);
    }
    if let Some(v) = vital(t) {
        return act(Action::Vital(v));
    }
    if let Some(l) = mail(t) {
        return act(Action::Look(l));
    }
    if let Some(on) = link(t) {
        return act(Action::Link(on));
    }
    if let Some(f) = folder(t) {
        return act(Action::Folder(f));
    }
    if let Some(w) = work(t) {
        return act(Action::Work(w));
    }
    let bare: Vec<&str> = t.iter().copied().filter(|w| !matches!(*w, "the" | "my" | "a" | "please" | "me" | "all" | "now" | "of")).collect();
    let windows = any(t, PHONE) && any(t, &["app", "apps", "window", "windows", "screen", "mirroring", "using", "use"]) && any(t, &["close", "stop", "quit", "exit", "end", "leave"]) && only(t, &[SMALL, PHONE, &["app", "apps", "window", "windows", "screen", "mirroring", "using", "use", "close", "stop", "quit", "exit", "end", "leave", "from", "laptop", "here", "alone"]]);
    if windows || matches!(bare.as_slice(), ["give", "phone", "back"] | ["leave", "phone", "alone"]) {
        return act(Action::PhoneWindows);
    }
    const AI: &[&str] = &["model", "llm", "ai", "gemini", "chatgpt", "gpt", "claude", "qwen", "gemma"];
    if any(t, AI) && any(t, &["you", "u", "using", "this"]) && any(t, &["what", "which", "are", "what's", "whats", "is", "who"]) && t.len() <= 8 && only(t, &[SMALL, AI, &["which", "using", "use", "running", "who", "or", "no", "like", "powered", "by", "r", "local", "version"]]) {
        return act(Action::Who);
    }
    let i = match bare.as_slice() {
        ["games"] | ["list" | "show" | "see", "games"] | ["what" | "which", "games", ..] | ["how", "many", "games", ..] | ["installed", "games"] | ["list" | "show", "installed", "games"]
            if only(t, &[SMALL, &["games", "installed", "which", "play", "can", "got", "steam", "see"]]) => Action::Games,
        ["news"] | ["latest" | "today's" | "todays" | "show" | "read" | "world", "news"] | ["what's" | "whats" | "what", .., "news"] | ["news", "today"] => Action::Web("https://news.google.com".into()),
        ["close"] | ["close" | "quit", "it" | "that" | "this"] | ["close", "last", "one" | "window" | "app"] => Action::CloseLast,
        ["boost", "volume" | "sound"] => Action::VolumeStep(20),
        ["cancel" | "stop" | "abort", "sleep" | "sleeping" | "restart" | "reboot" | "shutdown"] | ["cancel" | "stop" | "abort", "shut", "down"] => Action::After(None),
        ["reopen" | "resume", "youtube"] => Action::Program("YouTube".into(), Knob::Media(Media::Play)),
        ["call", "someone" | "somebody"] | ["call"] => return Some(Intent::Ask("Call whom? For example: call mom.".into())),
        _ => return None,
    };
    act(i)
}

#[cfg(test)]
mod tests {
    use crate::intent::{understand, Action, Intent};
    use crate::timeparse::When;
    use jiff::Zoned;

    fn p(s: &str) -> String {
        let now: Zoned = "2026-12-26T00:40:00+05:30[Asia/Kolkata]".parse().unwrap();
        match understand(s, &now) {
            Intent::Do(Action::Alarm { when: When::At(z), text }) => format!("Alarm {} {text}", z.strftime("%d %H:%M")),
            Intent::Do(a) => format!("{a:?}"),
            i => format!("{i:?}"),
        }
    }

    /// Mostly what was really typed, typos included, and went wrong once.
    #[test]
    fn everyday_use_of_two_devices() {
        let all = [
            ("stop ringing", "Hush"), ("stop rinign", "Hush"), ("stop my laptop ringing", "Hush"), ("shut up", "Hush"), ("found it", "Hush"), ("stop", "Hush"),
            ("ring my laptoo", "Ring"), ("Stop using my phone", "PhoneWindows"), ("close the phone apps", "PhoneWindows"), ("give me my phone back", "PhoneWindows"),
            ("2nd screen brightness to 0", "Glow(Outer, 0, false)"), ("dim the second screen", "Glow(Outer, -20, true)"), ("monitor brightness 40", "Glow(Outer, 40, false)"), ("laptop screen brightness 30", "Glow(Inner, 30, false)"), ("both screens brighter", "Glow(Both, 20, true)"),
            ("Play youtube", r#"Program("YouTube", Media(Play))"#), ("play yt", r#"Program("YouTube", Media(Play))"#), ("play liked songs", r#"Play("liked songs")"#), ("play lofi beats on spotify", r#"Play("lofi beats on spotify")"#),
            ("list games", "Games"), ("Temprature?", "Vital(Heat)"), ("is my laptop overheating", "Vital(Heat)"), ("how much ram is free", "Vital(Memory)"), ("Version?", "Vital(Version)"), ("what is the kernel version", "Vital(Version)"), ("kernel verison", "Vital(Version)"), ("which linux am i on", "Vital(Version)"), ("whats my os", "Vital(Version)"), ("linkagent version", "Vital(Version)"), ("uptime", "Vital(Uptime)"), ("how is my laptop doing", "Vital(All)"),
            ("Mail", r#"Look(App("mail"))"#), ("Gmail notifications", r#"Look(App("mail"))"#), ("show my whatsapp messages", r#"Look(App("whatsapp"))"#),
            ("what is claudes status", r#"Work("claude")"#), ("whats the status of the build", r#"Work("build")"#), ("is the build done", r#"Work("build")"#), ("what mmodel are u in", "Who"),
            ("what files do i havve in my downloads", r#"Folder("downloads")"#), ("cancel sleep", "After(None)"), ("Close", "CloseLast"),
            ("sned hi to my phone", r#"Ping("hi", Phone)"#), ("ping my phone", r#"Ping("", Phone)"#), ("tell my phone the pizza is here", r#"Ping("the pizza is here", Phone)"#),
            (r#"ping "Dinner is ready""#, r#"Ping("Dinner is ready", Other)"#), ("ping im on my way home, open the door", r#"Ping("im on my way home, open the door", Other)"#),
            (r#"pign "msg""#, r#"Ping("msg", Other)"#), (r#"ping my laptop "back in 5""#, r#"Ping("back in 5", Laptop)"#), (r#"ping "back in 5" on my laptop"#, r#"Ping("back in 5", Laptop)"#),
            ("ping both devices saying lunch", r#"Ping("lunch", Both)"#), ("send a ping to my laptop", r#"Ping("", Laptop)"#), ("ping me", r#"Ping("", Other)"#), ("ping me when ffmpeg is done", r#"Watch("ffmpeg")"#), ("ping me the render is done", r#"Ping("the render is done", Other)"#),
            ("send \"look at this\" to my laptop", r#"Ping("look at this", Laptop)"#), ("tell my laptop the kettle is on", r#"Ping("the kettle is on", Laptop)"#),
            ("text nikhil hi", r#"Text("nikhil", "hi")"#), ("sned hi to suresh", r#"Text("suresh", "hi")"#), ("send a whatsapp to ravi saying im on my way", r#"Text("ravi", "im on my way")"#), ("text nikhil hi on whatsapp", r#"Text("nikhil", "hi")"#),
            ("call mom", r#"Dial("mom")"#), ("call nikhil from the laptop", r#"Call("nikhil", true)"#), ("call mom on my phone", r#"Call("mom", false)"#), ("ring mom", r#"Dial("mom")"#),
            ("wake me up at 10 50 pm", "Alarm 26 22:50 Wake up"), ("set an alarm for 1 min", "Alarm 26 00:41 Alarm"), ("set an alarm for 6 30 tomorrow", "Alarm 27 06:30 Alarm"), ("timer 5 min", "Alarm 26 00:45 Timer"), ("pasta timer 10 min", "Alarm 26 00:50 Timer: pasta"),
            ("list alarmms", "ListAlarms"), ("cancel alarm", r#"CancelAlarm("")"#), ("delete the 7am alarm", r#"CancelAlarm("7am")"#), ("cancel all alarms", r#"CancelAlarm("all")"#),
            ("volume 150", "VolumeSet(150)"), ("set volume to 150%", "VolumeSet(150)"), ("volume up to 130", "VolumeSet(130)"), ("boost the volume", "VolumeStep(20)"),
            ("reconnect", "Link(true)"), ("is my phone connected", "Link(false)"), ("phone status", "Link(false)"),
        ];
        let bad: Vec<_> = all.iter().map(|(s, want)| (s, want, p(s))).filter(|(_, want, got)| *want != got).collect();
        assert!(bad.is_empty(), "{bad:#?}");
        for s in ["call me when it is done", "cool", "alarming news", "the build of the house", "i found it in the car", "ring", "agents of shield", "play it cool", "stop the car"] {
            let got = p(s);
            assert!(got == "Unknown" || got.starts_with("Maybe") || got.starts_with("Play"), "{s}: {got}");
        }
    }
}
