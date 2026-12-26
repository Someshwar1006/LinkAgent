//! Sentences about lights: "lights out", "keyboard lights off", "lights on", "keyboard red", "mouse light 40".
use crate::chat::{BarStyle, Signal};
use crate::fuzzy::distance;

#[derive(Debug, Clone, PartialEq)]
pub enum Light {
    /// Every light and screen off, while the laptop stays on and unlocked.
    Out,
    /// The same, and the keyboard and mouse tell nothing: no progress, no heat, no signals.
    Total,
    /// Everything as it was.
    On,
    /// Only the keyboard and the mouse.
    Dark,
    /// Only the screens.
    Screens,
    /// How is everything set?
    See,
    /// The keyboard as it was before anything was chosen here.
    Mine,
    All([u8; 3]),
    /// One of the still pictures in THEMES.
    Theme(String),
    /// These colours, blended from left to right.
    Blend(Vec<[u8; 3]>),
    /// The colours of the desktop's wallpaper.
    Wallpaper,
    /// One of the keyboard's own moving effects.
    Mode(String),
    /// Out of a hundred.
    Bright(u8),
    MouseLight(u8),
    Dpi(u16),
    /// The progress on the dark keyboard: whether, its colour (none is a rainbow), and how it grows.
    Bar(bool),
    BarColour(Option<[u8; 3]>),
    BarShape(BarStyle),
    /// Whether the mouse keeps its light in "lights out".
    MouseStays(bool),
    /// These places on the keyboard in this colour, painted with a finger in the app.
    Keys(Vec<u8>, [u8; 3]),
    /// The number pad as a thermometer in the dark, and from where on it is red: graphics card, drive or memory.
    Heat(bool),
    Limit(usize, u8),
    /// What else the dark keyboard tells.
    Tell(Signal, bool),
    TellColour(Signal, [u8; 3]),
    MouseTells(bool),
    /// How bright it is in the dark, out of a hundred.
    Glow(u8),
    /// Every signal for a moment, to see whether they can be told apart.
    Show,
}

const COLOURS: &[(&str, [u8; 3])] = &[
    ("white", [255, 255, 255]), ("red", [255, 0, 0]), ("green", [0, 255, 0]), ("blue", [0, 0, 255]), ("yellow", [255, 200, 0]), ("orange", [255, 80, 0]),
    ("purple", [140, 0, 255]), ("violet", [140, 0, 255]), ("pink", [255, 0, 120]), ("cyan", [0, 255, 255]), ("teal", [0, 140, 110]), ("gold", [255, 150, 0]),
];
pub const THEMES: &[&str] = &["rainbow", "sunset", "ocean", "aurora", "forest", "candy", "lava", "gamer"];
const MODES: &[&str] = &["breathing", "spin", "spectrum", "flow", "bloom", "shuttle", "rain", "meteor", "ripple", "grid", "tide"];

fn colour(w: &str) -> Option<[u8; 3]> {
    let exact = COLOURS.iter().find(|c| c.0 == w);
    // "purpel", but not "read" for "red" or "ping" for "pink".
    exact.or_else(|| COLOURS.iter().find(|c| c.0.len() > 4 && w.len() > 4 && distance(w, c.0) == 1)).map(|c| c.1)
}

/// What can be chosen for the keyboard and the mouse. Every word has to belong to it.
fn choice(words: &[&str]) -> Option<Light> {
    let is = |l: &[&str]| words.iter().any(|w| l.contains(w));
    let board = words.iter().any(|w| near(w, "keyboard") || *w == "kb");
    let mouse = words.iter().any(|w| near(w, "mouse"));
    let number: Vec<u16> = words.iter().filter_map(|w| w.trim_end_matches(['%']).trim_end_matches("dpi").parse().ok()).collect();
    let small = |w: &&str| {
        ["turn", "switch", "make", "set", "put", "the", "my", "to", "please", "pls", "in", "a", "at", "of", "for", "only", "light", "lights", "colour", "color", "effect", "mode", "brightness", "percent", "all", "keys", "kb",
         "on", "off", "and", "bar", "progress", "whole", "top", "row", "full", "dpi", "speed", "normal", "theme", "like", "match", "wallpaper", "middle", "bottom", "from", "up", "fill", "old", "back", "keep", "keeps", "lit", "dark", "out", "stays", "stay", "when", "during", "are", "how", "show"].contains(w)
            || near(w, "keyboard") || near(w, "mouse") || near(w, "progress") || MODES.contains(w) || THEMES.contains(w) || colour(w).is_some() || w.trim_end_matches('%').trim_end_matches("dpi").parse::<u16>().is_ok()
    };
    if !(board || mouse) || !words.iter().all(|w| small(&w)) || number.len() > 1 {
        return None;
    }
    if is(&["how"]) && is(&["set", "are"]) || is(&["show"]) && board && mouse {
        return Some(Light::See);
    }
    if mouse && !board {
        if is(&["lit", "dark"]) && is(&["lights"]) && is(&["out"]) {
            return Some(Light::MouseStays(is(&["lit"])));
        }
        let n = *number.first()?;
        if is(&["dpi"]) || words.iter().any(|w| w.ends_with("dpi")) {
            return Some(Light::Dpi(n));
        }
        return (is(&["light", "lights", "brightness"]) && n <= 100).then_some(Light::MouseLight(n as u8));
    }
    if mouse {
        return None;
    }
    let paint = words.iter().find_map(|w| colour(w));
    if words.iter().any(|w| near(w, "progress")) {
        return if let Some(c) = paint { Some(Light::BarColour(Some(c))) }
            else if is(&["rainbow"]) { Some(Light::BarColour(None)) }
            else if is(&["row"]) { Some(Light::BarShape(BarStyle::Row)) }
            else if is(&["middle"]) { Some(Light::BarShape(BarStyle::Middle)) }
            else if is(&["bottom", "up"]) { Some(Light::BarShape(BarStyle::Rise)) }
            else if is(&["whole", "full", "all"]) { Some(Light::BarShape(BarStyle::Fill)) }
            else if is(&["off"]) { Some(Light::Bar(false)) }
            else { is(&["on"]).then_some(Light::Bar(true)) };
    }
    if let Some(n) = number.first() {
        return (is(&["brightness", "light", "lights"]) && *n <= 100).then_some(Light::Bright(*n as u8));
    }
    if is(&["normal", "old"]) {
        return Some(Light::Mine);
    }
    if is(&["wallpaper"]) {
        return Some(Light::Wallpaper);
    }
    if let Some(t) = words.iter().find(|w| THEMES.contains(w)) {
        return Some(Light::Theme(t.to_string()));
    }
    if let Some(m) = words.iter().find(|w| MODES.contains(w)) {
        return Some(Light::Mode(m.to_string()));
    }
    paint.map(Light::All)
}

/// "#ff8800", or a name.
fn any_colour(w: &str) -> Option<[u8; 3]> {
    let Some(h) = w.strip_prefix('#') else { return if w == "off" || w == "black" { Some([0; 3]) } else { colour(w) } };
    let n = u32::from_str_radix(h, 16).ok().filter(|_| h.len() == 6)?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

/// How the app says what the dark keyboard shows, and which keys were painted.
fn told(words: &[&str]) -> Option<Light> {
    let part = |w: &str| ["gpu", "ssd", "ram"].iter().position(|x| *x == w);
    let what = |w: &str| Some(match w {
        "call" | "calls" => Signal::Call,
        "failed" | "failure" => Signal::Failed,
        "claude" | "agents" => Signal::Claude,
        "message" | "messages" => Signal::Message,
        _ => return None,
    });
    let switch = |w: &str| match w { "on" => Some(true), "off" => Some(false), _ => None };
    match words {
        ["show", "keyboard", "signals"] => Some(Light::Show),
        ["paint", "keys", l @ .., c] if !l.is_empty() => {
            let l: Option<Vec<u8>> = l.iter().map(|w| w.parse().ok().filter(|n| *n < 126)).collect();
            Some(Light::Keys(l?, any_colour(c)?))
        }
        ["keyboard", "heat", w] => switch(w).map(Light::Heat),
        ["keyboard", "heat", "limit", p, n] => Some(Light::Limit(part(p)?, n.parse().ok().filter(|n| (40..=110).contains(n))?)),
        ["keyboard", "signal", "brightness", n] => n.parse().ok().filter(|n| *n <= 100).map(Light::Glow),
        ["keyboard", "signal", "mouse", w] => switch(w).map(Light::MouseTells),
        ["keyboard", "signal", s, w] => {
            let s = what(s)?;
            switch(w).map(|on| Light::Tell(s, on)).or_else(|| any_colour(w).map(|c| Light::TellColour(s, c)))
        }
        _ => None,
    }
}

fn near(w: &str, to: &str) -> bool {
    w == to || to.len() > 3 && w.len() > 3 && distance(w, to) <= if to.len() > 6 { 2 } else { 1 }
}

pub fn read(input: &str) -> Option<Light> {
    let low = input.trim().to_lowercase();
    let words: Vec<&str> = low.split_whitespace().map(|w| w.trim_matches(|c: char| matches!(c, '?' | '!' | ',' | '.'))).filter(|w| !w.is_empty()).collect();
    if let Some(l) = told(&words) {
        return Some(l);
    }
    // Somebody's sentence, not a story.
    if words.is_empty() || words.len() > 14 || input.contains('"') {
        return None;
    }
    if let Some(l) = choice(&words) {
        return Some(l);
    }
    let has = |l: &[&str]| words.iter().any(|w| l.iter().any(|x| near(w, x)));
    let is = |l: &[&str]| words.iter().any(|w| l.contains(w));
    if matches!(low.trim_end_matches(['.', '!']), "blackout" | "black out" | "stealth mode" | "blackout mode") {
        return Some(Light::Out);
    }
    let plain = low.trim_end_matches(['.', '!']).trim_start_matches("really ");
    if matches!(plain, "no lights" | "no lights at all" | "no light at all" | "absolutely no lights" | "total darkness" | "complete darkness" | "pitch black" | "completely dark" | "totally dark" | "lights out completely" | "all lights out completely") {
        return Some(Light::Total);
    }
    let board = has(&["keyboard", "keybord"]) || is(&["kb", "keys"]);
    let mouse = has(&["mouse"]);
    let lights = is(&["light", "rgb", "led", "leds", "lighting"]) || has(&["lights"]);
    let screens = is(&["screen", "screens", "display", "displays", "monitor", "monitors"]) || has(&["displays", "monitors"]);
    let off = is(&["off", "out", "dark", "of"]);
    let on = is(&["on", "back"]);
    // Whatever else is said must be small talk around it, or it is about something else: another light, a time, a colour.
    let filler = |w: &&str| {
        ["turn", "switch", "make", "set", "put", "the", "my", "all", "every", "everything", "and", "please", "pls", "laptop", "laptops", "of", "to", "its", "it", "in", "a", "but", "keep", "pc", "bro", "now", "lol",
         "key", "keys", "other", "just", "only", "again", "normal", "old", "own", "as", "before", "was", "were", "they", "like", "backlight", "for", "with", "on", "off", "out", "dark", "back", "go", "can", "you", "u",
         "unlocked", "awake", "running", "stay", "should", "be", "is", "kb", "light", "rgb", "led", "leds", "lighting", "screen", "screens", "display", "monitor"].contains(w)
            || ["keyboard", "keybord", "mouse", "lights", "displays", "monitors"].iter().any(|x| near(w, x))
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
    (on && (lights || board && !mouse || screens && is(&["screens", "displays", "monitors", "laptop", "all"]))).then_some(Light::On)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_the_app_offers() {
        for (s, l) in [
            ("show keyboard and mouse", Light::See), ("keyboard lights normal", Light::Mine), ("keyboard red", Light::All([255, 0, 0])), ("make my keybord purpel pls", Light::All([140, 0, 255])),
            ("keyboard rainbow", Light::Theme("rainbow".into())), ("keyboard like my wallpaper", Light::Wallpaper), ("keyboard sunset", Light::Theme("sunset".into())), ("keyboard progress rainbow", Light::BarColour(None)), ("keyboard progress from the middle", Light::BarShape(BarStyle::Middle)), ("keyboard progress from the bottom", Light::BarShape(BarStyle::Rise)), ("keyboard rain", Light::Mode("rain".into())), ("keyboard brightness 50", Light::Bright(50)), ("mouse light 40", Light::MouseLight(40)), ("mouse brightness 40%", Light::MouseLight(40)),
            ("mouse dpi 1600", Light::Dpi(1600)), ("set my mouse to 800 dpi", Light::Dpi(800)), ("keyboard progress on", Light::Bar(true)), ("keyboard progress off", Light::Bar(false)),
            ("keyboard progress bar blue", Light::BarColour(Some([0, 0, 255]))), ("keyboard progress top row", Light::BarShape(BarStyle::Row)), ("keyboard progress whole keyboard", Light::BarShape(BarStyle::Fill)),
            ("keep the mouse lit when lights out", Light::MouseStays(true)), ("mouse dark when lights out", Light::MouseStays(false)),
        ] { assert_eq!(read(s), Some(l), "{s}"); }
        for c in "red orange yellow green cyan blue purple pink white".split(' ') {
            assert!(matches!((read(&format!("keyboard {c}")), read(&format!("keyboard progress {c}"))), (Some(Light::All(_)), Some(Light::BarColour(_)))), "{c}");
        }
        for m in MODES { assert_eq!(read(&format!("keyboard {m}")), Some(Light::Mode(m.to_string()))); }
    }

    #[test]
    fn what_the_dark_keyboard_tells() {
        for (s, l) in [
            ("paint keys 44 64 65 66 #ff8800", Light::Keys(vec![44, 64, 65, 66], [255, 136, 0])), ("paint keys 0 off", Light::Keys(vec![0], [0; 3])),
            ("keyboard heat on", Light::Heat(true)), ("keyboard heat limit ssd 78", Light::Limit(1, 78)), ("show keyboard signals", Light::Show),
            ("keyboard signal message on", Light::Tell(Signal::Message, true)), ("keyboard signal claude #ff5000", Light::TellColour(Signal::Claude, [255, 80, 0])),
            ("keyboard signal call white", Light::TellColour(Signal::Call, [255; 3])), ("keyboard signal mouse on", Light::MouseTells(true)), ("keyboard signal brightness 50", Light::Glow(50)),
        ] { assert_eq!(read(s), Some(l), "{s}"); }
        for s in ["paint keys 126 red", "paint keys red", "paint the wall red", "keyboard heat limit cpu 90", "keyboard heat limit gpu 300", "keyboard signal door on"] { assert_eq!(read(s), None, "{s}"); }
    }

    #[test]
    fn only_dark_and_lit_again() {
        for s in ["lights out", "Lights out!", "turn off all the lights", "blackout", "keyboard mouse and screens off", "Lights off", "turn off the keyboard lights and the displays"] {
            assert_eq!(read(s), Some(Light::Out), "{s}");
        }
        for s in ["no lights at all", "Really no lights", "total darkness", "pitch black!"] { assert_eq!(read(s), Some(Light::Total), "{s}"); }
        for s in ["keyboard lights off", "turn off the keybord and mouse lights", "mouse light off", "keyboard off", "turn off my mouse light"] { assert_eq!(read(s), Some(Light::Dark), "{s}"); }
        for s in ["turn off my screens", "displays off"] { assert_eq!(read(s), Some(Light::Screens), "{s}"); }
        for s in ["lights on", "keyboard lights on", "turn the lights back on", "screens on"] { assert_eq!(read(s), Some(Light::On), "{s}"); }
        for s in ["make wasd blue", "mouse 40", "keyboard 3", "mouse red", "buy a red keyboard", "show keyboard", "how are you", "play rain sounds", "set the mouse speed", "clean my keyboard and mouse", "lights off at 11pm", "play red by taylor swift", "take a screenshot", "screen brightness 30", "turn off bluetooth", "turn it off", "wifi off", "play blinding lights", "hotspot off", "turn off the laptop", "lock", "text mom im on my way back", "call a friend", "keep it on", "ping my laptop back in 5", "a", "go back", "turn the volume down", "turn on do not disturb", "how do i take a screenshot", "turn off the bedroom lights", "phone screen off", "is the light red", "play lights out", "remind me at 9 to turn the lights off", "say \"lights out\""] {
            assert_eq!(read(s), None, "{s}");
        }
    }
}
