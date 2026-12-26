//! Sentences about lights: "lights out", "keyboard lights off", "lights on".
use crate::fuzzy::distance;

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
}

fn near(w: &str, to: &str) -> bool {
    w == to || to.len() > 3 && w.len() > 3 && distance(w, to) <= if to.len() > 6 { 2 } else { 1 }
}

pub fn read(input: &str) -> Option<Light> {
    let low = input.trim().to_lowercase();
    let words: Vec<&str> = low.split_whitespace().map(|w| w.trim_matches(|c: char| matches!(c, '?' | '!' | ',' | '.'))).filter(|w| !w.is_empty()).collect();
    // Somebody's sentence, not a story.
    if words.is_empty() || words.len() > 14 || input.contains('"') {
        return None;
    }
    let has = |l: &[&str]| words.iter().any(|w| l.iter().any(|x| near(w, x)));
    let is = |l: &[&str]| words.iter().any(|w| l.contains(w));
    if matches!(low.trim_end_matches(['.', '!']), "blackout" | "black out" | "stealth mode" | "blackout mode") {
        return Some(Light::Out);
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
    fn only_dark_and_lit_again() {
        for s in ["lights out", "Lights out!", "turn off all the lights", "blackout", "keyboard mouse and screens off", "Lights off", "turn off the keyboard lights and the displays"] {
            assert_eq!(read(s), Some(Light::Out), "{s}");
        }
        for s in ["keyboard lights off", "turn off the keybord and mouse lights", "mouse light off", "keyboard off", "turn off my mouse light"] { assert_eq!(read(s), Some(Light::Dark), "{s}"); }
        for s in ["turn off my screens", "displays off"] { assert_eq!(read(s), Some(Light::Screens), "{s}"); }
        for s in ["lights on", "keyboard lights on", "turn the lights back on", "screens on"] { assert_eq!(read(s), Some(Light::On), "{s}"); }
        for s in ["keyboard red", "keyboard rainbow", "make wasd blue", "lights off at 11pm", "play red by taylor swift", "take a screenshot", "screen brightness 30", "turn off bluetooth", "turn it off", "wifi off", "play blinding lights", "hotspot off", "turn off the laptop", "lock", "text mom im on my way back", "call a friend", "keep it on", "ping my laptop back in 5", "a", "go back", "turn the volume down", "turn on do not disturb", "how do i take a screenshot", "turn off the bedroom lights", "phone screen off", "is the light red", "play lights out", "remind me at 9 to turn the lights off", "say \"lights out\""] {
            assert_eq!(read(s), None, "{s}");
        }
    }
}
