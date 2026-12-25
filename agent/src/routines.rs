//! Several commands under one name of the user's choice, such as "movie mode". Kept in data/routines.json.
use linkagent_core::intent::{self, Action, Intent};
use linkagent_core::messy;
use jiff::Zoned;
use std::collections::BTreeMap;
use std::path::PathBuf;

type All = BTreeMap<String, Vec<String>>;

const MOST: usize = 30;
const STEPS: usize = 12;

pub struct Routines(PathBuf);

/// What a sentence has to do with routines.
#[derive(Debug, PartialEq)]
pub enum Said {
    /// Its name, and each step in words and as an action.
    Run(String, Vec<(String, Action)>),
    /// Done already, with what to say about it.
    Say(Result<String, String>),
}

/// To begin with, and as examples. They are gone once the user changes something.
fn first() -> All {
    let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    BTreeMap::from([
        ("movie mode".into(), l(&["brightness 35", "volume 60", "mute my phone"])),
        ("focus mode".into(), l(&["pause the music", "mute my phone"])),
        ("good night".into(), l(&["pause the music", "mute my phone", "lock"])),
    ])
}

/// What may be part of a routine: things that need no answer and no file.
fn fits(a: &Action) -> bool {
    use Action::*;
    a.harmless() && !matches!(a, Screen | Watch(_) | Help) || matches!(a, Phone(_) | Lock | Power(_) | After(_) | Job(..))
}

fn title(name: &str) -> String {
    let mut c = name.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn tidy(s: &str) -> String {
    let s = s.trim().trim_matches(|c: char| matches!(c, '"' | '\'' | '“' | '”' | '.' | '!' | ',' | ':' | ' '));
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Splits "volume 60, brightness 30 and remind me at 9 to buy bread and butter" where each part is a command.
fn steps(text: &str, now: &Zoned) -> Result<Vec<(String, Action)>, String> {
    let out = pieces(text, |t| match intent::parse(t, now) {
        Intent::Do(a) => Some(a),
        _ => None,
    })?;
    if let Some((text, _)) = out.iter().find(|s| !fits(&s.1)) {
        return Err(format!("\"{text}\" cannot be part of a routine."));
    }
    match out.len() {
        0 => Err("What should it do? For example: when I say movie mode, brightness 30 and volume 60".into()),
        n if n > STEPS => Err(format!("A routine can have {STEPS} steps.")),
        _ => Ok(out),
    }
}

/// Several commands in one message, such as "vol 40 n puase the music".
pub fn several(text: &str, now: &Zoned) -> Option<Vec<(String, Action)>> {
    if text.len() > 300 {
        return None;
    }
    let l = pieces(text, |t| match intent::understand(t, now) {
        Intent::Do(a) => Some(a),
        _ => None,
    });
    // What is in the clipboard stays out of the log, which only works for a command of its own.
    l.ok().filter(|l| (2..=STEPS).contains(&l.len()) && !l.iter().any(|s| s.1 == Action::ClipboardGet))
}

/// Cuts a sentence at "and" and commas so that `read` makes sense of each piece.
fn pieces(text: &str, read: impl Fn(&str) -> Option<Action>) -> Result<Vec<(String, Action)>, String> {
    let joins = |w: &str| matches!(w.to_lowercase().as_str(), "and" | "then" | "n" | "&" | "nd" | "adn" | "thn");
    let mut words: Vec<String> = Vec::new();
    let mut cuts = vec![0];
    for w in text.split_whitespace() {
        let end = w.ends_with([',', ';']);
        if joins(w) && !words.is_empty() {
            cuts.push(words.len());
        }
        words.push(w.trim_end_matches([',', ';']).to_string());
        if end {
            cuts.push(words.len());
        }
    }
    cuts.push(words.len());
    cuts.dedup();
    let part = |a: usize, b: usize| {
        let skip = words[a..b].iter().take_while(|w| joins(w)).count();
        words[a + skip..b].join(" ")
    };
    // Tries the shortest pieces first and longer ones if the rest makes no sense then. `dead` starts lead nowhere.
    let (mut out, mut dead, mut i, mut from) = (Vec::<(usize, String, Action)>::new(), vec![false; cuts.len()], 0, 1);
    while i + 1 < cuts.len() {
        let hit = (from..cuts.len()).filter(|j| !dead[*j]).find_map(|j| read(&part(cuts[i], cuts[j])).map(|a| (j, a)));
        match hit {
            Some((j, a)) => {
                out.push((i, part(cuts[i], cuts[j]), a));
                (i, from) = (j, j + 1);
            }
            None => {
                dead[i] = true;
                let Some((before, ..)) = out.pop() else {
                    let n = (0..cuts.len() - 1).rfind(|n| dead[*n]).unwrap_or(0);
                    return Err(format!("I do not understand \"{}\".", part(cuts[n], cuts[n + 1])));
                };
                (from, i) = (i + 1, before);
            }
        }
    }
    Ok(out.into_iter().map(|(_, t, a)| (t, a)).collect())
}

/// The name and the rest of a sentence that explains a routine.
fn explains(text: &str) -> Option<(String, String)> {
    let low = text.to_lowercase();
    // Cutting by bytes only works if lower case has the same length.
    if low.len() != text.len() {
        return None;
    }
    let (start, marks): (usize, &[&str]) = ["when i say ", "whenever i say ", "if i say "]
        .iter()
        .find_map(|p| low.starts_with(p).then_some((p.len(), [", ", ": ", " do ", " then "].as_slice())))
        .or_else(|| {
            let rest = ["make ", "create ", "add ", "new "].iter().find_map(|p| low.strip_prefix(p))?;
            let rest = rest.strip_prefix("a ").or(rest.strip_prefix("a new ")).unwrap_or(rest).strip_prefix("routine ")?;
            let rest = rest.strip_prefix("called ").or(rest.strip_prefix("named ")).unwrap_or(rest);
            Some((low.len() - rest.len(), [": ", ", ", " with ", " that "].as_slice()))
        })?;
    let (at, len) = marks.iter().filter_map(|m| low[start..].find(m).map(|i| (i, m.len()))).min()?;
    Some((tidy(&text[start..start + at]), text[start + at + len..].to_string()))
}

/// The routine that is meant by "movie mode", "strat moive mdoe" or "turn on movie mode".
fn named<'a>(all: &'a All, t: &str) -> Option<&'a String> {
    let starts = |w: &str| ["start", "run", "activate", "begin", "open"].iter().any(|s| *s == w || s.len() > 3 && messy::slip(w, s) <= 0.95);
    let t = t.strip_suffix(" on").unwrap_or(t);
    let rest = t.strip_prefix("turn on ").or(t.strip_prefix("go into ")).or(t.split_once(' ').filter(|(w, _)| starts(w)).map(|(_, r)| r));
    let asked = [Some(t), rest];
    let mut asked = asked.iter().flatten();
    let exact = asked.clone().find_map(|t| all.keys().find(|n| n == t));
    exact.or_else(|| asked.find_map(|t| all.keys().find(|n| messy::close(t, n))))
}

impl Routines {
    pub fn new(file: PathBuf) -> Routines {
        Routines(file)
    }

    fn all(&self) -> All {
        match std::fs::read(&self.0) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_default(),
            Err(_) => first(),
        }
    }

    fn save(&self, all: &All) -> Result<(), String> {
        let b = serde_json::to_vec_pretty(all).map_err(|e| e.to_string())?;
        crate::devices::replace(&self.0, &b).map_err(|e| format!("Could not save: {e}"))
    }

    pub fn names(&self) -> Vec<String> {
        self.all().into_keys().map(|n| title(&n)).collect()
    }

    pub fn understand(&self, text: &str, now: &Zoned) -> Option<Said> {
        if text.len() > 1000 {
            return None;
        }
        let t = tidy(text);
        let w: Vec<&str> = t.split(' ').filter(|w| !matches!(*w, "my" | "the" | "all" | "please")).collect();
        match w.as_slice() {
            ["routines"] | ["list" | "show", "routines"] | ["what" | "which", "routines", ..] => {
                let l: Vec<_> = self.all().iter().map(|(n, s)| format!("{}: {}", title(n), s.join(", "))).collect();
                let how = "To make one: when I say movie mode, brightness 30 and volume 60";
                return Some(Said::Say(Ok(if l.is_empty() { how.into() } else { format!("{}\n\n{how}", l.join("\n")) })));
            }
            ["forget" | "delete" | "remove", "routine", name @ ..] | ["forget" | "delete" | "remove", name @ .., "routine"]
                if !name.is_empty() =>
            {
                let (name, mut all) = (name.join(" "), self.all());
                return Some(Said::Say(match all.remove(&name) {
                    Some(_) => self.save(&all).map(|()| format!("{} is gone.", title(&name))),
                    None => Err(format!("There is no routine called \"{name}\".")),
                }));
            }
            _ => {}
        }
        if let Some((name, rest)) = explains(text.trim()) {
            return Some(Said::Say(self.learn(name, &rest, now)));
        }
        let all = self.all();
        let name = named(&all, &t)?;
        // Each step was understood when it was made. A later version may see it differently.
        Some(match steps(&all[name].join(", "), now) {
            Ok(s) => Said::Run(title(name), s),
            Err(e) => Said::Say(Err(format!("{} does not work any more. {e}", title(name)))),
        })
    }

    /// Whether a sentence is about routines, without doing anything.
    pub fn understand_only(&self, text: &str) -> bool {
        explains(text.trim()).is_some() || named(&self.all(), &tidy(text)).is_some()
    }

    fn learn(&self, name: String, rest: &str, now: &Zoned) -> Result<String, String> {
        if name.is_empty() || name.len() > 40 {
            return Err("Give it a short name, such as movie mode.".into());
        }
        if !matches!(intent::parse(&name, now), Intent::Unknown) {
            return Err(format!("\"{name}\" already means something. Choose another name."));
        }
        let s: Vec<String> = steps(rest, now)?.into_iter().map(|s| s.0).collect();
        let mut all = self.all();
        if all.len() >= MOST && !all.contains_key(&name) {
            return Err(format!("There are {MOST} routines already. Delete one first."));
        }
        let msg = format!("Okay. When you say \"{name}\": {}.", s.join(", "));
        all.insert(name, s);
        self.save(&all).map(|()| msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routines() {
        let f = std::env::temp_dir().join(format!("linkagent-test-{}-routines.json", std::process::id()));
        let _ = std::fs::remove_file(&f);
        let r = Routines::new(f.clone());
        let now = Zoned::now();
        let say = |t: &str| r.understand(t, &now);
        assert_eq!(r.names(), ["Focus mode", "Good night", "Movie mode"]);
        let Some(Said::Run(n, s)) = say("start movie mode") else { panic!() };
        assert_eq!((n.as_str(), s.len(), &s[0].1), ("Movie mode", 3, &Action::BrightnessSet(35)));
        for near in ["Movie mod!", "strat moive mdoe", "turn on movie mode", "stat movei mode", "movie mod on", "gud night", "focs mode"] {
            assert!(matches!(say(near), Some(Said::Run(..))), "{near}");
        }

        // The words between "and" belong together if they only mean something that way.
        let t = "When I say gym time, volume 80 and open spotify, then remind me in 1 hour to buy bread and butter";
        assert!(matches!(say(t), Some(Said::Say(Ok(_)))));
        let Some(Said::Run(_, s)) = say("gym time") else { panic!() };
        let words: Vec<_> = s.iter().map(|s| s.0.as_str()).collect();
        assert_eq!(words, ["volume 80", "open spotify", "remind me in 1 hour to buy bread and butter"]);
        assert!(matches!(say("make a routine called night shift: brightness 10; lock"), Some(Said::Say(Ok(_)))));
        assert!(r.names().contains(&"Night shift".into()));

        for bad in ["when i say pause, lock", "when i say x, frobnicate", "when i say x, send my clipboard to my phone", "when i say , lock"] {
            assert!(matches!(say(bad), Some(Said::Say(Err(_)))), "{bad}");
        }
        for other in ["volume 40", "when is my next reminder", "open movie", "good morning", ""] {
            assert_eq!(say(other), None, "{other}");
        }
        let l = |t: &str| several(t, &now).map(|l| l.into_iter().map(|s| s.1).collect::<Vec<_>>());
        use linkagent_core::intent::Media;
        assert_eq!(l("vol 40 n puase teh musci"), Some(vec![Action::VolumeSet(40), Action::Media(Media::Pause)]));
        assert_eq!(l("opn spotfy, brigtness 30 and lcok"), Some(vec![Action::Open("spotfy".into()), Action::BrightnessSet(30), Action::Lock]));
        for one in ["show my clipboard and lock", "open tom and jerry", "play music and chill", "volume 40", "salt and pepper", ""] {
            assert_eq!(l(one), None, "{one}");
        }
        assert!(matches!(say("delete the gym time routine"), Some(Said::Say(Ok(_)))));
        assert_eq!(say("gym time"), None);
        std::fs::remove_file(f).unwrap();
    }
}
