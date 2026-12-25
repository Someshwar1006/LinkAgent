//! Things that LinkAgent does when something happens: "when my headphones connect, play music", "every day at 10pm run
//! good night". What it does is an ordinary sentence, so it can do nothing that the user could not type.
use jiff::Zoned;
use linkagent_core::timeparse::{self, Rule, When};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Event {
    Time(Rule),
    Charging,
    Unplugged,
    PhoneLow,
    Headphones,
    NoHeadphones,
    Home,
    Away,
    PowerCut,
    PowerBack,
    Game,
    GameOver,
}

const EVENTS: [(Event, &str, &[&str]); 11] = [
    (Event::Charging, "your phone starts charging", &["phone starts charging", "phone is charging", "phone charges", "i charge phone", "i plug in phone", "i plug phone in", "phone is plugged in", "phone gets plugged in"]),
    (Event::Unplugged, "your phone stops charging", &["phone stops charging", "phone is unplugged", "i unplug phone", "phone gets unplugged"]),
    (Event::PhoneLow, "your phone is almost empty", &["phone battery is low", "phone is low", "phone is almost empty", "phone battery gets low", "phone gets low"]),
    (Event::NoHeadphones, "your headphones disconnect", &["headphones disconnect", "headphones are disconnected", "i disconnect headphones", "i unplug headphones", "i take off headphones", "i take headphones off", "headphones get disconnected"]),
    (Event::Headphones, "your headphones connect", &["headphones connect", "headphones are connected", "i connect headphones", "i plug in headphones", "i plug headphones in", "headphones are plugged in", "i put on headphones", "i put headphones on", "i wear headphones", "headphones get connected"]),
    (Event::Home, "you come home", &["i get home", "i come home", "i am home", "i'm home", "im home", "i arrive home", "i reach home", "i am back", "i'm back", "im back", "i come back", "phone is near", "phone comes back", "phone connects"]),
    (Event::Away, "you leave", &["i leave home", "i leave house", "i go out", "i leave", "i'm away", "im away", "i am away", "phone is away", "phone is gone", "phone leaves", "phone disconnects"]),
    (Event::PowerCut, "the power goes out", &["power goes out", "power goes", "power is gone", "there is power cut", "power cut happens", "laptop is unplugged", "i unplug laptop"]),
    (Event::PowerBack, "the power is back", &["power comes back", "power is back", "laptop is plugged in", "i plug in laptop", "laptop starts charging", "laptop is charging"]),
    (Event::Game, "a game starts", &["game starts", "i start game", "i play game", "i open game", "i start playing"]),
    (Event::GameOver, "a game ends", &["game ends", "game is over", "i stop playing", "i quit game", "i close game", "game closes"]),
];

/// The same thing again within so many seconds is a loose cable, not a new event.
const AGAIN: i64 = 60;
const MOST: usize = 40;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trigger {
    pub id: u32,
    pub when: Event,
    pub say: String,
    #[serde(default)]
    pub off: bool,
    /// For a time: when it is due next.
    #[serde(default)]
    pub next: i64,
    #[serde(default)]
    last: i64,
}

impl Trigger {
    pub fn text(&self) -> String {
        let when = match &self.when {
            Event::Time(r) => r.describe(),
            e => format!("when {}", EVENTS.iter().find(|x| x.0 == *e).map_or("", |x| x.1)),
        };
        let mut c = when.chars();
        let when = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
        format!("{when}: {}", self.say)
    }
}

pub struct Triggers {
    path: PathBuf,
    pub list: Vec<Trigger>,
}

/// What a sentence says about automations.
#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    Add(Event, String),
    List,
    Drop(u32),
    Switch(u32, bool),
}

/// Words to compare, without those that say nothing, and for each its place in the sentence.
fn plain(raw: &[&str]) -> Vec<(usize, String)> {
    let mut l = Vec::new();
    for (i, w) in raw.iter().enumerate() {
        let w = w.to_lowercase().replace('’', "'");
        let w = w.trim_matches(|c: char| matches!(c, ',' | '.' | ':' | ';' | '!')).to_string();
        let w = match w.as_str() {
            "the" | "my" | "a" | "an" | "" => continue,
            "earphones" | "earbuds" | "buds" | "airpods" | "headset" | "headphone" => "headphones".into(),
            "mobile" => "phone".into(),
            "pc" | "computer" => "laptop".into(),
            "electricity" | "current" => "power".into(),
            _ => w,
        };
        l.push((i, w));
    }
    l
}

pub fn read(text: &str, now: &Zoned) -> Option<Said> {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let t = plain(&raw);
    let words: Vec<&str> = t.iter().map(|w| w.1.as_str()).collect();
    match words.as_slice() {
        ["automations" | "triggers"] | ["show" | "list" | "what", "automations" | "triggers"] | ["what", "are", "automations"] => return Some(Said::List),
        ["delete" | "remove" | "cancel" | "stop", "automation" | "trigger", n] => return n.parse().ok().map(Said::Drop),
        ["auto", "rule", n, on @ ("on" | "off")] | [on @ ("on" | "off"), "auto", "rule", n] => return n.parse().ok().map(|n| Said::Switch(n, *on == "on")),
        _ => {}
    }
    let skip = match words.as_slice() {
        ["as", "soon", "as", ..] | ["every", "time", "when", ..] => 3,
        ["every", "time", ..] | ["each", "time", ..] => 2,
        ["when" | "if" | "whenever" | "once", ..] => 1,
        _ => 0,
    };
    let rest = |from: usize| {
        let from = from + usize::from(t.get(from).is_some_and(|w| matches!(w.1.as_str(), "then" | "do" | "please")));
        let say = raw.get(t.get(from)?.0..)?.join(" ");
        let say = say.trim().trim_matches(['"', ',']).to_string();
        (!say.is_empty()).then_some(say)
    };
    if skip > 0 {
        let w = &words[skip..];
        // The longest one that fits: "i leave home" before "i leave".
        let hit = EVENTS.iter().flat_map(|e| e.2.iter().map(move |p| (e, p.split(' ').collect::<Vec<_>>())));
        let (e, p) = hit.filter(|(_, p)| w.starts_with(p)).max_by_key(|(_, p)| p.len())?;
        return rest(skip + p.len()).map(|say| Said::Add(e.0.clone(), say));
    }
    // "every day at 10pm run good night". One with "remind" is a reminder.
    if matches!(words.first(), Some(&"every" | &"daily" | &"each")) && !words.contains(&"remind") {
        let low: Vec<String> = raw.iter().map(|w| w.to_lowercase().trim_end_matches([',', ':']).to_string()).collect();
        let low: Vec<&str> = low.iter().map(String::as_str).collect();
        if let Some(Ok((When::Every(rule), n))) = timeparse::parse(&low, now, true) {
            let n = n + usize::from(low.get(n) == Some(&"then"));
            let say = raw.get(n..)?.join(" ");
            return (!say.is_empty()).then_some(Said::Add(Event::Time(rule), say));
        }
    }
    None
}

impl Triggers {
    pub fn load(path: PathBuf, now: &Zoned) -> Triggers {
        let mut list: Vec<Trigger> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        // What was due while the laptop was off is not made up for: nobody wants the evening's routine in the morning.
        // It may also have run already, just before a restart.
        for t in &mut list {
            if let Event::Time(r) = &t.when {
                if t.next <= now.timestamp().as_second() {
                    t.next = r.next(now).timestamp().as_second();
                }
            }
        }
        Triggers { path, list }
    }

    fn save(&self) -> Result<(), String> {
        let r = serde_json::to_vec_pretty(&self.list).map_err(std::io::Error::from).and_then(|b| crate::paths::replace(&self.path, &b));
        r.map_err(|e| format!("Could not save that: {e}"))
    }

    pub fn change(&mut self, s: Said, now: &Zoned) -> Result<String, String> {
        match s {
            Said::List if self.list.is_empty() => Ok("There are none yet. Say for example \"when my headphones connect, play music\" or \"every day at 10pm run good night\".".into()),
            Said::List => Ok(self.list.iter().map(|t| format!("{}  {}{}", t.id, t.text(), if t.off { " (off)" } else { "" })).collect::<Vec<_>>().join("\n")),
            Said::Drop(id) => {
                let i = self.list.iter().position(|t| t.id == id).ok_or(format!("There is no automation {id}."))?;
                let t = self.list.remove(i);
                self.save()?;
                Ok(format!("Gone. {}", t.text()))
            }
            Said::Switch(id, on) => {
                let t = self.list.iter_mut().find(|t| t.id == id).ok_or(format!("There is no automation {id}."))?;
                t.off = !on;
                if let Event::Time(r) = &t.when {
                    t.next = r.next(now).timestamp().as_second();
                }
                let said = format!("{} is {}.", t.text(), if on { "on" } else { "off" });
                self.save()?;
                Ok(said)
            }
            Said::Add(when, say) => {
                if self.list.len() >= MOST {
                    return Err(format!("There can be {MOST} automations. Delete one first."));
                }
                if let Some(t) = self.list.iter().find(|t| t.when == when && t.say.eq_ignore_ascii_case(&say)) {
                    return Err(format!("That is automation {} already.", t.id));
                }
                let id = self.list.iter().map(|t| t.id).max().unwrap_or(0) + 1;
                let next = if let Event::Time(r) = &when { r.next(now).timestamp().as_second() } else { 0 };
                let t = Trigger { id, when, say, off: false, next, last: 0 };
                let said = format!("Okay. {}", t.text());
                self.list.push(t);
                self.save()?;
                Ok(said)
            }
        }
    }

    /// What is to be said now that this happened.
    pub fn happened(&mut self, e: &Event, now: i64) -> Vec<Trigger> {
        let hit = |t: &&mut Trigger| !t.off && t.when == *e && now - t.last >= AGAIN;
        let l: Vec<Trigger> = self.list.iter_mut().filter(hit).map(|t| {
            t.last = now;
            t.clone()
        }).collect();
        l
    }

    pub fn due(&mut self, now: &Zoned) -> Vec<Trigger> {
        let at = now.timestamp().as_second();
        let mut l = Vec::new();
        for t in &mut self.list {
            let Event::Time(r) = &t.when else { continue };
            if t.next > at {
                continue;
            }
            // After a sleep it is late by hours, and then it waits for the next time.
            if !t.off && at - t.next < 600 {
                l.push(t.clone());
            }
            t.next = r.next(now).timestamp().as_second();
        }
        l
    }

    /// When the next one is due.
    pub fn next(&self) -> Option<i64> {
        self.list.iter().filter(|t| !t.off && matches!(t.when, Event::Time(_))).map(|t| t.next).min()
    }

    /// The wall clock is another one now.
    pub fn retime(&mut self, now: &Zoned) {
        for t in &mut self.list {
            if let Event::Time(r @ Rule::Days { .. }) = &t.when {
                t.next = r.next(now).timestamp().as_second();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences() {
        let now: Zoned = "2026-12-25T21:00:00+05:30[Asia/Kolkata]".parse().unwrap();
        for (s, want) in [
            ("when my headphones connect, play music", "Headphones|play music"),
            ("When I plug in my earphones open Spotify", "Headphones|open Spotify"),
            ("when i leave home lock the laptop", "Away|lock the laptop"),
            ("if I leave, pause the music", "Away|pause the music"),
            ("whenever my phone starts charging then turn on do not disturb", "Charging|turn on do not disturb"),
            ("as soon as i get home run home mode", "Home|run home mode"),
            ("when the power goes out turn on the hotspot", "PowerCut|turn on the hotspot"),
            ("when I start a game volume 60", "Game|volume 60"),
            ("every day at 10pm run good night", "Time|run good night"),
            ("every weekday at 8am open Slack", "Time|open Slack"),
        ] {
            let Some(Said::Add(e, say)) = read(s, &now) else { panic!("{s}: {:?}", read(s, &now)) };
            assert_eq!(format!("{}|{say}", format!("{e:?}").split('(').next().unwrap()), want, "{s}");
        }
        assert_eq!(read("my automations", &now), Some(Said::List));
        assert_eq!(read("delete automation 2", &now), Some(Said::Drop(2)));
        assert_eq!(read("auto rule 3 off", &now), Some(Said::Switch(3, false)));
        for s in ["when I say movie mode, brightness 30", "when the download is done shut down", "remind me every day at 9 to stretch", "every day at 9am remind me to stretch", "when is my next reminder", "when my headphones connect"] {
            assert_eq!(read(s, &now), None, "{s}");
        }
    }

    #[test]
    fn they_fire_once() {
        let dir = std::env::temp_dir().join(format!("linkagent-triggers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let now: Zoned = "2026-12-25T21:00:00+05:30[Asia/Kolkata]".parse().unwrap();
        let at = now.timestamp().as_second();
        let mut t = Triggers::load(dir.join("t.json"), &now);
        for s in ["when my headphones connect, play music", "every day at 10pm run good night"] {
            t.change(read(s, &now).unwrap(), &now).unwrap();
        }
        assert!(t.change(read("when my buds connect play music", &now).unwrap(), &now).is_err());
        assert_eq!(t.happened(&Event::Headphones, at).len(), 1);
        assert_eq!(t.happened(&Event::Headphones, at + 5).len(), 0);
        assert_eq!(t.happened(&Event::Home, at).len(), 0);
        assert!(t.due(&now).is_empty() && t.next() == Some(at + 3600));
        let later: Zoned = "2026-12-25T22:00:01+05:30[Asia/Kolkata]".parse().unwrap();
        assert_eq!(t.due(&later)[0].say, "run good night");
        assert_eq!((t.due(&later).len(), t.next()), (0, Some(at + 25 * 3600)));
        t.change(Said::Switch(1, false), &now).unwrap();
        // Kept, and what was missed for hours stays missed.
        let mut t = Triggers::load(dir.join("t.json"), &"2026-12-27T12:00:00+05:30[Asia/Kolkata]".parse().unwrap());
        assert!(t.happened(&Event::Headphones, at + 9999).is_empty());
        assert!(t.due(&"2026-12-27T12:00:01+05:30[Asia/Kolkata]".parse().unwrap()).is_empty());
        assert_eq!(t.change(Said::Drop(2), &now).unwrap(), "Gone. Every day at 22:00: run good night");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
