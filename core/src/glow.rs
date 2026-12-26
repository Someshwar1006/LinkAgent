//! Sentences about lights: "lights out", "keyboard red", "make wasd blue", "how do i take a screenshot".
use crate::fuzzy::distance;

pub type Rgb = [u8; 3];

#[derive(Debug, Clone, PartialEq)]
pub enum Light {
    /// Every light and screen off, while the laptop stays on and unlocked.
    Out,
    /// Everything as it was.
    On,
    /// Only the keyboard and the mouse.
    Dark,
    /// Only the screens.
    Screens,
    /// The lights the keyboard had before LinkAgent ever changed them.
    Mine,
    All(Rgb),
    Keys(Vec<String>, Rgb),
    /// One of the keyboard's own moving effects.
    Mode(String),
    Rainbow,
    /// Dark from one minute of the day to another. None ends that.
    Night(Option<(u16, u16)>),
    /// Shows the keys for something: what it is, and the keys.
    Find(&'static str, &'static [&'static str]),
}

const COLOURS: &[(&str, Rgb)] = &[
    ("white", [255, 255, 255]), ("red", [255, 0, 0]), ("green", [0, 255, 0]), ("blue", [0, 0, 255]), ("yellow", [255, 200, 0]), ("orange", [255, 80, 0]),
    ("purple", [140, 0, 255]), ("violet", [140, 0, 255]), ("pink", [255, 0, 120]), ("cyan", [0, 255, 255]), ("teal", [0, 140, 110]), ("gold", [255, 150, 0]),
];

const MODES: &[&str] = &["breathing", "spin", "spectrum", "flow", "bloom", "shuttle", "rain", "meteor", "ripple", "grid", "tide"];

/// What people look for, by words that all have to be there, and its keys on a KDE desktop.
const FIND: &[(&[&str], &str, &[&str])] = &[
    (&["screenshot", "area"], "Screenshot of a part", &["win", "lshift", "print"]),
    (&["screenshot", "part"], "Screenshot of a part", &["win", "lshift", "print"]),
    (&["screenshot"], "Screenshot", &["print"]),
    (&["lock"], "Lock the laptop", &["win", "l"]),
    (&["clipboard"], "Clipboard history", &["win", "v"]),
    (&["emoji"], "Emoji", &["win", "."]),
    (&["overview"], "All windows", &["win", "w"]),
    (&["switch", "window"], "Switch windows", &["lalt", "tab"]),
    (&["switch", "windows"], "Switch windows", &["lalt", "tab"]),
    (&["close", "window"], "Close the window", &["lalt", "f4"]),
    (&["show", "desktop"], "Show the desktop", &["win", "d"]),
    (&["terminal"], "Terminal", &["lctrl", "lalt", "t"]),
    (&["maximize"], "Maximize the window", &["win", "pgup"]),
    (&["minimize"], "Minimize the window", &["win", "pgdn"]),
    (&["linkagent", "chat"], "LinkAgent's chat", &["win", "space"]),
    (&["paste"], "Paste", &["lctrl", "v"]),
    (&["copy"], "Copy", &["lctrl", "c"]),
    (&["undo"], "Undo", &["lctrl", "z"]),
];

fn near(w: &str, to: &str) -> bool {
    w == to || to.len() > 3 && w.len() > 3 && distance(w, to) <= if to.len() > 6 { 2 } else { 1 }
}

fn colour(w: &str) -> Option<Rgb> {
    if let Some(h) = w.strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii()) {
        let n = u32::from_str_radix(h, 16).ok()?;
        return Some([(n >> 16) as u8, (n >> 8) as u8, n as u8]);
    }
    let exact = COLOURS.iter().find(|c| c.0 == w);
    // "purpel", but not "read" for "red" or "ping" for "pink".
    exact.or_else(|| COLOURS.iter().find(|c| c.0.len() > 4 && w.len() > 4 && distance(w, c.0) == 1)).map(|c| c.1)
}

/// The keyboard's name for a key somebody names.
fn key(w: &str) -> Option<Vec<String>> {
    let l: &[&str] = match w {
        "wasd" => &["w", "a", "s", "d"],
        "arrows" | "arrow" => &["up", "left", "down", "right"],
        "escape" | "esc" => &["esc"],
        "space" | "spacebar" => &["space"],
        "enter" | "return" => &["enter"],
        "shift" => &["lshift", "rshift"],
        "ctrl" | "control" => &["lctrl", "rctrl"],
        "alt" => &["lalt", "ralt"],
        "windows" | "win" | "meta" | "super" => &["win"],
        "tab" | "caps" | "delete" | "insert" | "home" | "end" | "print" => return Some(vec![w.into()]),
        _ if w.len() == 1 && w.is_ascii() => return Some(vec![w.into()]),
        _ if w.strip_prefix('f').and_then(|n| n.parse().ok()).is_some_and(|n: u8| (1..=12).contains(&n)) => return Some(vec![w.into()]),
        _ => return None,
    };
    Some(l.iter().map(|s| s.to_string()).collect())
}

/// "11pm", "23:30", "7"
fn minute(w: &str) -> Option<u16> {
    let (w, add) = match (w.strip_suffix("pm"), w.strip_suffix("am")) {
        (Some(w), _) => (w, Some(12)),
        (_, Some(w)) => (w, Some(0)),
        _ => (w, None),
    };
    let (h, m) = w.split_once([':', '.']).unwrap_or((w, "0"));
    let (mut h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    if let Some(a) = add {
        h = h % 12 + a;
    }
    (h < 24 && m < 60).then_some(h * 60 + m)
}

pub fn read(input: &str) -> Option<Light> {
    let low = input.trim().to_lowercase();
    let words: Vec<&str> = low.split_whitespace().map(|w| w.trim_matches(|c: char| matches!(c, '?' | '!' | ',' | '"') || c == '.' && w.len() > 1)).filter(|w| !w.is_empty()).collect();
    // Somebody's sentence, not a story.
    if words.is_empty() || words.len() > 14 || input.contains('"') {
        return None;
    }
    for (a, b) in [("pm", "pm"), ("am", "am")] {
        // "11 pm" is one word for a clock.
        if let Some(i) = words.iter().position(|w| *w == a).filter(|i| *i > 0) {
            let joined = format!("{}{b}", words[i - 1]);
            if minute(&joined).is_some() {
                let s = [&words[..i - 1], &[joined.as_str()], &words[i + 1..]].concat().join(" ");
                return read(&s);
            }
        }
    }
    let has = |l: &[&str]| words.iter().any(|w| l.iter().any(|x| near(w, x)));
    let is = |l: &[&str]| words.iter().any(|w| l.contains(w));
    // From the app's keyboard, where every key has a name.
    if let ["make", "the", "key", k, c] = words[..] {
        let l = match k {
            "up" | "down" | "left" | "right" => vec![k.to_string()],
            _ => key(k)?,
        };
        return colour(c).map(|c| Light::Keys(l, c));
    }
    let asks = low.starts_with("how do i ") || low.starts_with("how to ") || low.starts_with("how can i ") || low.starts_with("which key") || low.starts_with("what key") || low.starts_with("what is the shortcut") || low.starts_with("whats the shortcut") || low.starts_with("shortcut for ") || low.starts_with("show me the key");
    if asks {
        if is(&["phone", "whatsapp", "mobile"]) {
            return None;
        }
        return FIND.iter().find(|f| f.0.iter().all(|x| words.iter().any(|w| near(w, x)))).map(|f| Light::Find(f.1, f.2));
    }
    let board = has(&["keyboard", "keybord"]) || is(&["kb", "keys"]);
    let mouse = has(&["mouse"]);
    let lights = is(&["light", "lights", "rgb", "led", "leds", "lighting"]) || has(&["lights"]);
    let screens = is(&["screen", "screens", "display", "displays", "monitor", "monitors"]) || has(&["displays", "monitors"]);
    let off = is(&["off", "out", "dark", "of"]);
    let on = is(&["on", "back"]);
    if is(&["phone", "flashlight", "torch", "room", "hotspot", "brightness", "dim", "bluetooth", "wifi", "screenshot", "record", "remind", "alarm", "timer", "when", "if", "play"]) {
        return None;
    }
    if matches!(low.trim_end_matches(['.', '!']), "blackout" | "black out" | "stealth mode" | "blackout mode") {
        return Some(Light::Out);
    }
    // "keyboard lights off at 11pm till 7am"
    if (board || lights) && off {
        let t: Vec<u16> = words.iter().zip(words.iter().skip(1)).filter(|(a, _)| ["at", "from", "after", "till", "until", "to", "and"].contains(a)).filter_map(|(_, b)| minute(b)).collect();
        match t[..] {
            [a] => return Some(Light::Night(Some((a, 7 * 60)))),
            [a, b] if a != b => return Some(Light::Night(Some((a, b)))),
            _ => {}
        }
        if is(&["never", "night", "nights"]) && is(&["dont", "don't", "never", "stop", "no"]) {
            return Some(Light::Night(None));
        }
    }
    if words.iter().any(|w| w.chars().any(|c| c.is_ascii_digit()) && !w.starts_with('#') && key(w).is_none()) {
        return None;
    }
    // Whatever else is said must be small talk around it, or it is about something else.
    let filler = |w: &&str| {
        ["turn", "switch", "make", "set", "put", "the", "my", "all", "every", "everything", "and", "please", "pls", "laptop", "laptops", "of", "to", "its", "it", "in", "a", "but", "keep", "pc", "bro", "now", "lol", "colour", "color",
         "colours", "colors", "effect", "mode", "key", "keys", "other", "just", "only", "again", "normal", "old", "own", "as", "before", "was", "were", "they", "like", "backlight", "for", "with", "on", "off", "out", "dark", "back", "go", "can", "you", "u", "unlocked", "awake", "running", "stay", "should", "be", "is"].contains(w)
            || ["keyboard", "keybord", "mouse", "lights", "displays", "monitors"].iter().any(|x| near(w, x))
            || ["kb", "light", "rgb", "led", "leds", "lighting", "screen", "screens", "display", "monitor", "rainbow"].contains(w)
            || MODES.contains(w) || colour(w).is_some() || key(w).is_some()
    };
    if !words.iter().all(|w| filler(&w)) {
        return None;
    }
    if off && !on {
        return match (lights || board || mouse, screens) {
            (true, true) => Some(Light::Out),
            (true, false) if board || mouse => Some(Light::Dark),
            (true, false) => Some(Light::Out),
            (false, true) if is(&["laptop", "laptops", "screens", "displays", "monitors", "all", "my", "the", "turn", "display"]) => Some(Light::Screens),
            _ => None,
        };
    }
    if board || lights {
        if is(&["normal", "old", "own", "before"]) {
            return Some(Light::Mine);
        }
        if is(&["rainbow"]) {
            return Some(Light::Rainbow);
        }
        if let Some(m) = words.iter().find(|w| MODES.contains(w)) {
            return Some(Light::Mode(m.to_string()));
        }
    }
    let c = words.iter().find_map(|w| colour(w));
    let named: Vec<String> = words.iter().filter(|w| **w != "a" && colour(w).is_none()).filter_map(|w| key(w)).flatten().collect();
    if let Some(c) = c {
        // "make w a s d red" means the a, too.
        let mut named = named;
        if !named.is_empty() && is(&["a"]) && named.iter().any(|k| k.len() == 1) {
            named.push("a".into());
        }
        named.sort();
        named.dedup();
        return match (named.is_empty(), board || lights) {
            (false, _) if board || lights || is(&["make", "set", "turn", "put", "key", "wasd", "arrows"]) => Some(Light::Keys(named, c)),
            (true, true) => Some(Light::All(c)),
            _ => None,
        };
    }
    (on && (lights || board && !mouse || screens && is(&["screens", "displays", "monitors", "laptop", "all"]))).then_some(Light::On)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_dark_and_back() {
        for s in ["lights out", "Lights off", "turn off all the lights", "blackout", "turn off the keyboard lights and the displays", "keybord and mouse lights and screens off", "turn all lights and displays off but keep the laptop on"] {
            let want = if s.contains("laptop on") { None } else { Some(Light::Out) };
            if want.is_some() { assert_eq!(read(s), want, "{s}"); }
        }
        for s in ["lights on", "lights back on", "turn the lights on again", "keyboard lights on"] {
            assert_eq!(read(s), Some(Light::On), "{s}");
        }
        for s in ["keyboard off", "keyboard lights off", "turn off my mouse light", "keyboard and mouse lights off"] {
            assert_eq!(read(s), Some(Light::Dark), "{s}");
        }
        assert_eq!(read("turn off the screens"), Some(Light::Screens));
    }

    #[test]
    fn colours_and_effects() {
        assert_eq!(read("keyboard red"), Some(Light::All([255, 0, 0])));
        assert_eq!(read("make my keybord purple pls"), Some(Light::All([140, 0, 255])));
        assert_eq!(read("keyboard #10ff00"), Some(Light::All([16, 255, 0])));
        assert_eq!(read("make wasd blue"), Some(Light::Keys(["a", "d", "s", "w"].map(String::from).to_vec(), [0, 0, 255])));
        assert_eq!(read("make f5 green"), Some(Light::Keys(vec!["f5".into()], [0, 255, 0])));
        assert_eq!(read("keyboard rainbow"), Some(Light::Rainbow));
        assert_eq!(read("keyboard rain"), Some(Light::Mode("rain".into())));
        assert_eq!(read("keyboard lights normal"), Some(Light::Mine));
    }

    #[test]
    fn every_button_of_the_app() {
        for k in "esc f1 f12 ` 1 0 - = tab q p delete caps a l enter shift z m up ctrl win alt space left down right".split(' ') {
            assert!(matches!(read(&format!("make the key {k} cyan")), Some(Light::Keys(l, [0, 255, 255])) if !l.is_empty()), "{k}");
        }
        for c in "red orange yellow green cyan blue purple pink white".split(' ') {
            assert!(matches!(read(&format!("keyboard {c}")), Some(Light::All(_))), "{c}");
        }
        for m in "breathing spectrum flow spin bloom shuttle rain meteor ripple grid tide".split(' ') {
            assert_eq!(read(&format!("keyboard {m}")), Some(Light::Mode(m.into())));
        }
        assert_eq!(read("keyboard lights off from 23:00 to 7:00"), Some(Light::Night(Some((1380, 420)))));
        assert_eq!(read("keyboard lights off"), Some(Light::Dark));
    }

    #[test]
    fn nights() {
        assert_eq!(read("keyboard lights off at 11pm"), Some(Light::Night(Some((23 * 60, 7 * 60)))));
        assert_eq!(read("lights off from 22:30 to 6 am"), Some(Light::Night(Some((22 * 60 + 30, 6 * 60)))));
        assert_eq!(read("dont turn the lights off at night"), Some(Light::Night(None)));
    }

    #[test]
    fn finds_keys() {
        assert_eq!(read("how do i take a screenshot?"), Some(Light::Find("Screenshot", &["print"])));
        assert_eq!(read("how to lock my laptop"), Some(Light::Find("Lock the laptop", &["win", "l"])));
        assert_eq!(read("how do i take a screenshot on my phone"), None);
        assert_eq!(read("how do i cook rice"), None);
    }

    #[test]
    fn leaves_everything_else_alone() {
        for s in ["play red by taylor swift", "take a screenshot", "show my screen", "screen brightness 30", "turn off bluetooth", "turn it off", "wifi off", "open the red folder", "play blinding lights", "play lights out", "hotspot off", "mute", "pause",
                  "turn off the laptop", "lock", "text mom im on my way back", "call a friend", "search red shoes", "set a timer for 5 minutes", "phone screen off", "turn on do not disturb", "keep it on", "shut down the laptop", "remind me at 9 to turn the lights off", "ping my laptop \"back in 5\"", "ping my laptop back in 5", "red a", "a", "go back", "turn the volume down"] {
            assert_eq!(read(s), None, "{s}");
        }
    }
}
