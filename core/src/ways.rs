//! Other ways to say what the parser knows, from `ways.txt`. A sentence has to fit one of them as a whole, so one about
//! something else is left alone.
use crate::intent::{self, Action, Intent};
use crate::seek::Kind;
use crate::{asks, messy, plan, programs, timeparse};
use jiff::Zoned;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

enum Bit {
    Word(String),
    /// One of these.
    Any(Vec<Vec<Bit>>),
    /// What may be anything of its kind: a number, a time, a name.
    Slot(&'static str),
}

struct Way {
    /// How the parser knows it. A dash is for the AI.
    say: &'static str,
    bits: Vec<Bit>,
    /// Asked before the parser, which would take it for something else.
    first: bool,
}

/// Slots that only take what is known, so they cannot swallow a sentence about something else.
const CLOSED: [&str; 8] = ["n", "a", "b", "k", "f", "j", "c", "t"];

/// Both ways to write "don't".
fn flat(w: &str) -> String {
    w.replace(['\'', '\u{2019}'], "")
}

/// Cuts at the bars that are in no inner bracket.
fn cut(s: &'static str) -> Vec<&'static str> {
    let (mut out, mut deep, mut from) = (Vec::new(), 0, 0);
    for (i, c) in s.char_indices() {
        match c {
            '{' | '[' => deep += 1,
            '}' | ']' => deep -= 1,
            '|' if deep == 0 => {
                out.push(&s[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[from..]);
    out
}

fn bits(mut s: &'static str) -> Vec<Bit> {
    let mut out = Vec::new();
    loop {
        s = s.trim_start();
        let Some(c) = s.chars().next() else { return out };
        if matches!(c, '{' | '[') {
            let mut deep = 0;
            let end = s
                .char_indices()
                .find(|(_, c)| {
                    deep += i32::from(matches!(c, '{' | '[')) - i32::from(matches!(c, '}' | ']'));
                    deep == 0
                })
                .map_or(s.len() - 1, |e| e.0);
            let mut l: Vec<Vec<Bit>> = cut(&s[1..end]).into_iter().map(bits).collect();
            // "search for" before "search", or its "for" would belong to what is searched.
            l.sort_by_key(|l| std::cmp::Reverse(l.len()));
            if c == '[' {
                l.push(Vec::new());
            }
            out.push(Bit::Any(l));
            s = &s[end + 1..];
        } else {
            let (w, rest) = s.split_once(' ').unwrap_or((s, ""));
            out.push(match w.strip_prefix('<').and_then(|w| w.strip_suffix('>')) {
                Some(slot) => Bit::Slot(slot),
                None => Bit::Word(flat(w)),
            });
            s = rest;
        }
    }
}

fn open(l: &[Bit]) -> bool {
    l.iter().any(|b| match b {
        Bit::Word(_) => false,
        Bit::Any(l) => l.iter().any(|l| open(l)),
        Bit::Slot(s) => !CLOSED.contains(s),
    })
}

fn words(l: &[Bit], out: &mut HashSet<String>) {
    for b in l {
        match b {
            Bit::Word(w) => {
                out.insert(w.clone());
            }
            Bit::Any(l) => l.iter().for_each(|l| words(l, out)),
            Bit::Slot(_) => {}
        }
    }
}

/// The words that something may start with. None if that may be anything, and whether it may also be nothing at all.
fn starts(l: &[Bit], out: &mut Vec<String>) -> Option<bool> {
    for b in l {
        match b {
            Bit::Word(w) => {
                out.push(w.clone());
                return Some(false);
            }
            Bit::Slot(_) => return None,
            Bit::Any(l) => {
                let mut nothing = false;
                for one in l {
                    nothing |= starts(one, out)?;
                }
                if !nothing {
                    return Some(false);
                }
            }
        }
    }
    Some(true)
}

struct All {
    ways: Vec<Way>,
    /// Every word they are made of.
    words: HashSet<String>,
    /// Which of them start with a word, and which with anything.
    by: HashMap<String, Vec<usize>>,
    any: Vec<usize>,
}

impl All {
    /// Those that a sentence with this first word may fit, in their order.
    fn with(&self, first: &str) -> Vec<usize> {
        let mut l = self.any.clone();
        l.extend(self.by.get(first).into_iter().flatten());
        l.sort_unstable();
        l
    }
}

fn all() -> &'static All {
    static A: OnceLock<All> = OnceLock::new();
    A.get_or_init(|| {
        let lines = include_str!("ways.txt").lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once(" := "));
        let ways: Vec<Way> = lines
            .flat_map(|(say, l)| {
                l.split(" ;; ").map(move |w| {
                    let w = w.trim();
                    let bits = bits(w.trim_start_matches(['!', '~']));
                    Way { say: say.trim(), first: w.starts_with('!') || !w.starts_with('~') && !open(&bits), bits }
                })
            })
            .collect();
        let mut l = HashSet::new();
        let (mut by, mut any) = (HashMap::<String, Vec<usize>>::new(), Vec::new());
        for (i, w) in ways.iter().enumerate() {
            words(&w.bits, &mut l);
            let mut first = Vec::new();
            if starts(&w.bits, &mut first).is_none() {
                any.push(i);
                continue;
            }
            first.sort_unstable();
            first.dedup();
            first.into_iter().for_each(|w| by.entry(w).or_default().push(i));
        }
        All { ways, words: l, by, any }
    })
}

fn number(w: &str) -> Option<u32> {
    const WORDS: [&str; 13] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    let more = [("fifteen", 15), ("twenty", 20), ("thirty", 30), ("forty", 40), ("fifty", 50), ("sixty", 60), ("seventy", 70), ("eighty", 80), ("ninety", 90), ("hundred", 100)];
    w.parse().ok().or_else(|| WORDS.iter().position(|x| *x == w).map(|n| n as u32)).or_else(|| more.iter().find(|m| m.0 == w).map(|m| m.1))
}

/// Somebody's name, or what people are called.
fn person(t: &[&str]) -> bool {
    const KIN: &[&str] = &[
        "mom", "mum", "mummy", "mama", "mother", "amma", "ammi", "dad", "daddy", "papa", "father", "appa", "abba", "brother", "bro", "bhai", "sister", "sis", "didi", "akka", "anna", "uncle", "aunt", "aunty",
        "auntie", "grandma", "grandpa", "wife", "husband", "son", "daughter", "friend", "boss", "manager", "doctor", "dentist", "teacher", "plumber", "electrician", "landlord", "neighbour", "neighbor", "driver",
        "roommate", "colleague", "cousin", "nani", "dadi", "home",
    ];
    let bad = ["someone", "somebody", "anyone", "everyone", "nobody", "gemini", "ai", "claude", "linkagent", "back", "again", "them", "they", "him", "her", "us", "me", "that", "about", "saying", "agent", "agents"];
    let own = usize::from(t.len() > 1 && matches!(t[0], "the" | "my"));
    t.len() - own <= 2 && t[own..].iter().all(|w| KIN.contains(w) || !bad.contains(w) && w.chars().all(char::is_alphabetic) && w.len() > 1 && !messy::known_word(w))
}

/// Something that is likely to be a file: "my bank statement", "the report".
fn paper(t: &[&str]) -> bool {
    const LIKE: &[&str] = &[
        "statement", "statements", "report", "reports", "invoice", "invoices", "bill", "bills", "receipt", "receipts", "contract", "letter", "resume", "cv", "thesis", "essay", "assignment", "assignments", "homework", "notes",
        "ticket", "tickets", "budget", "backup", "log", "logs", "manual", "certificate", "insurance", "card", "plan", "lyrics", "form", "forms", "scan", "scans", "paper", "papers", "syllabus", "timetable", "agreement", "marksheet", "book", "ebook",
    ];
    let bad = ["me", "it", "this", "that", "you", "i", "of", "a", "an", "is", "to"];
    t.iter().all(|w| !bad.contains(w)) && t.last().is_some_and(|w| LIKE.contains(w) || Kind::of(w).is_some())
}

/// Words of a message, not the name of a thing: "the meeting is at 5".
fn message(t: &[&str]) -> bool {
    const SAYS: &[&str] = &["is", "are", "was", "were", "am", "im", "ill", "will", "cant", "wont", "dont", "its", "thats", "lets", "happy", "sorry", "thanks", "were", "youre", "theyre", "hes", "shes", "weve", "ive"];
    let thing = |w: &str| matches!(w, "file" | "files" | "folder") || Kind::of(w).is_some() || paper(&[w]);
    const FIRST: &[&str] = &["can", "could", "should", "shall", "what", "when", "where", "how", "why", "who", "please", "ok", "okay", "yes", "no", "hi", "hey", "hello", "good", "thank", "reached", "coming", "leaving", "call", "come", "love", "miss", "on", "in", "at"];
    let says = FIRST.contains(&t[0]) || t.iter().any(|w| SAYS.contains(&flat(w).as_str()));
    t.len() > 1 && !matches!(t[0], "me" | "it" | "this" | "that" | "them") && says && !t.iter().any(|w| thing(w))
}

/// Something to listen to, and no switch.
fn song(t: &[&str]) -> bool {
    const NOT: &[&str] = &[
        "screen", "light", "lights", "tv", "phone", "laptop", "pc", "wifi", "wi-fi", "bluetooth", "hotspot", "alarm", "timer", "dnd", "disturb", "brightness", "volume", "sound", "silent", "vibrate", "mute", "it", "this",
        "that", "hold", "me", "game", "games", "fan", "hibernate", "sleep", "standby",
    ];
    let file = |w: &str| matches!(w, "latest" | "last" | "newest" | "file" | "downloaded") || Kind::of(w).is_some_and(|k| k != Kind::Music);
    !t.iter().any(|w| NOT.contains(w) || file(w))
}

fn time(t: &[&str], now: &Zoned) -> bool {
    matches!(timeparse::parse(t, now, true), Some(Ok((_, n))) if n == t.len())
}

fn good(slot: &str, t: &[&str], now: &Zoned) -> bool {
    let one = t.len() == 1;
    match slot {
        "n" => one && number(t[0]).is_some(),
        // "7 tomorrow morning" is a time after "at".
        "t" => t.len() <= 7 && (time(t, now) || t[0].parse::<f32>().is_ok() && time(&[&["at"], t].concat(), now)),
        "a" => t.len() <= 3 && programs::called(t),
        "b" => t.len() <= 4 && programs::opens(t),
        "k" => one && Kind::of(t[0]).is_some_and(|k| k != Kind::Folder),
        "f" => one && asks::FOLDERS.contains(&t[0]),
        "j" => one && asks::BUILD.contains(&t[0]),
        "c" => one && asks::chat(t[0]),
        "p" => t.len() <= 3 && person(t),
        "d" => t.len() <= 5 && paper(t),
        "m" => message(t),
        "s" => t.len() <= 9 && song(t),
        // The name of something: a few words, and none that points elsewhere.
        "o" => t.len() <= 4 && !t.iter().any(|w| matches!(*w, "it" | "this" | "that" | "them" | "me" | "you" | "i" | "everything" | "anything" | "something" | "and")),
        _ => true,
    }
}

/// What is still to be fitted, and what comes after that.
struct Rest<'a> {
    bits: &'a [Bit],
    then: Option<&'a Rest<'a>>,
}

struct Said<'a> {
    t: &'a [&'a str],
    now: &'a Zoned,
    /// How much may be misspelled in all, and which words may be.
    room: f32,
    odd: &'a [bool],
    /// Which words went into which slot.
    slots: Vec<(&'static str, usize, usize)>,
}

fn fit(r: &Rest, s: &mut Said, at: usize) -> bool {
    let Some((bit, bits)) = r.bits.split_first() else {
        return match r.then {
            Some(n) => fit(n, s, at),
            None => at == s.t.len(),
        };
    };
    let next = Rest { bits, then: r.then };
    match bit {
        Bit::Word(w) => {
            let Some(x) = s.t.get(at).copied() else { return false };
            if x == w {
                return fit(&next, s, at + 1);
            }
            // People rarely miss the first letter.
            if s.room <= 0.0 || !s.odd[at] || w.len() < 4 || x.len().abs_diff(w.len()) > 2 || x.as_bytes()[0] != w.as_bytes()[0] {
                return false;
            }
            let off = messy::slip(x, w);
            if off > (0.2 * w.len() as f32).min(s.room) {
                return false;
            }
            s.room -= off;
            let ok = fit(&next, s, at + 1);
            if !ok {
                s.room += off;
            }
            ok
        }
        Bit::Any(l) => l.iter().any(|one| {
            let n = s.slots.len();
            let ok = fit(&Rest { bits: one, then: Some(&next) }, s, at);
            if !ok {
                s.slots.truncate(n);
            }
            ok
        }),
        Bit::Slot(name) => {
            let most = s.t.len() - at.min(s.t.len());
            let mut try_with = |n: usize| {
                if !good(name, &s.t[at..at + n], s.now) {
                    return false;
                }
                s.slots.push((name, at, at + n));
                let ok = fit(&next, s, at + n);
                if !ok {
                    s.slots.pop();
                }
                ok
            };
            // A time is as long as it can be, a name as short.
            if *name == "t" { (1..=most.min(7)).rev().any(&mut try_with) } else { (1..=most).any(&mut try_with) }
        }
    }
}

/// The plain sentence, with the words that were said in the places of the slots.
fn plain(say: &str, raw: &[&str], t: &[&str], slots: &[(&'static str, usize, usize)]) -> String {
    let mut out = say.to_string();
    for (name, from, to) in slots {
        let said = match *name {
            "n" => number(t[*from]).unwrap_or_default().to_string(),
            "x" | "m" => raw[*from..*to].join(" ").trim_matches(['"', '\u{201c}', '\u{201d}']).to_string(),
            _ => raw[*from..*to].join(" ").trim_matches(|c: char| ",.!?\"\u{201c}\u{201d}".contains(c)).to_string(),
        };
        out = out.replace(&format!("<{name}>"), &said);
    }
    out
}

/// Which ways are tried.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum When {
    /// Those that the parser would take for something else.
    Before,
    /// The others, for what it does not know.
    After,
    /// All of them, with typing mistakes.
    Loose,
}

/// What a sentence means that fits one of the ways. `Unknown` inside is for the AI.
pub(crate) fn read(input: &str, now: &Zoned, when: When) -> Option<Intent> {
    thread_local!(static DEEP: Cell<u8> = const { Cell::new(0) });
    if input.len() > 600 || DEEP.get() > 2 {
        return None;
    }
    let mut raw: Vec<&str> = input.split_whitespace().filter(|w| !intent::clean(w).is_empty()).collect();
    let mut low: Vec<String> = raw.iter().map(|w| flat(&intent::clean(w))).collect();
    for w in low.iter_mut() {
        let long = match w.as_str() {
            "u" => "you",
            "ur" => "your",
            "r" => "are",
            "wi-fi" => "wifi",
            "lappy" | "laptp" | "lapto" => "laptop",
            "fone" | "phn" | "phoen" => "phone",
            "vol" => "volume",
            "ss" => "screenshot",
            _ => continue,
        };
        *w = long.into();
    }
    let all = all();
    if when == When::Loose {
        for w in low.iter_mut().filter(|w| !all.words.contains(*w)) {
            if let Some(long) = messy::whole(w) {
                *w = long.into();
            }
        }
    }
    let odd: Vec<bool> = low.iter().map(|w| w.len() > 2 && !all.words.contains(w) && !messy::known_word(w)).collect();
    // Nothing is misspelled, so it is nothing that was not tried before.
    if when == When::Loose && !odd.contains(&true) && raw.iter().zip(&low).all(|(r, l)| flat(&intent::clean(r)) == *l) {
        return None;
    }
    let mut from = 0;
    // Politeness.
    loop {
        let n = match low.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["please" | "pls" | "plz" | "hey" | "ok" | "okay" | "linkagent" | "yo" | "bro" | "so" | "and" | "just" | "hi", _, _, ..] => 1,
            ["can" | "could" | "would" | "will", "you", _, ..] => 2,
            _ => break,
        };
        raw.drain(..n);
        low.drain(..n);
        from += n;
    }
    let polite = |w: &str| matches!(w, "please" | "pls" | "plz" | "plss" | "now" | "lol" | "lmao" | "thanks" | "thx" | "bro" | "man" | "dude" | "yaar" | "haha" | "quickly" | "quick" | "asap" | "rn");
    loop {
        let t: Vec<&str> = low.iter().map(String::as_str).collect();
        if t.is_empty() {
            return None;
        }
        let near = if when == When::Loose && odd[from] { (0..all.ways.len()).collect() } else { all.with(t[0]) };
        for w in near.into_iter().map(|i| &all.ways[i]).filter(|w| when == When::Loose || w.first == (when == When::Before)) {
            let room = if when == When::Loose { (0.65 * t.len() as f32).clamp(1.6, 3.0) } else { 0.0 };
            let mut s = Said { t: &t, now, room, odd: &odd[from..], slots: Vec::new() };
            if !fit(&Rest { bits: &w.bits, then: None }, &mut s, 0) {
                continue;
            }
            if w.say == "-" {
                return Some(Intent::Unknown);
            }
            let say = plain(w.say, &raw, &t, &s.slots);
            DEEP.set(DEEP.get() + 1);
            let i = plan::read(&say, now).map(|l| Intent::Do(Action::Plan(l))).unwrap_or_else(|| intent::strict(&say, now));
            DEEP.set(DEEP.get() - 1);
            if i != Intent::Unknown {
                return Some(i);
            }
        }
        if !low.last().is_some_and(|w| polite(w)) {
            return None;
        }
        if low.len() > 2 && low[low.len() - 2] == "right" {
            low.pop();
            raw.pop();
        }
        low.pop();
        raw.pop();
        // "what is the volume right now" is known without its end.
        if when == When::After {
            let i = intent::strict(&raw.join(" "), now);
            if matches!(i, Intent::Do(_)) {
                return Some(i);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLES: &[(&str, &str)] = &[
        ("n", "20"), ("t", "in 20 minutes"), ("a", "spotify"), ("b", "slack"), ("k", "pdf"), ("f", "documents"), ("j", "build"), ("c", "whatsapp"), ("p", "nikhil"), ("d", "bank statement"), ("m", "the meeting is at 5"), ("s", "blue eyes"),
        ("o", "blender"), ("x", "eat more fruit"),
    ];

    /// Every choice at least once, not all of them with each other.
    fn spelled(l: &[Bit]) -> Vec<Vec<String>> {
        let mut out: Vec<Vec<String>> = vec![Vec::new()];
        for b in l {
            let here: Vec<Vec<String>> = match b {
                Bit::Word(w) => vec![vec![w.clone()]],
                Bit::Slot(s) => vec![SAMPLES.iter().find(|x| x.0 == *s).unwrap_or_else(|| panic!("no sample for {s}")).1.split(' ').map(String::from).collect()],
                Bit::Any(l) => l.iter().flat_map(|l| spelled(l)).collect(),
            };
            let n = out.len().max(here.len());
            out = (0..n).map(|i| [out[i % out.len()].clone(), here[i % here.len()].clone()].concat()).collect();
        }
        out
    }

    #[test]
    fn every_way_leads_where_it_says() {
        let now = "2026-12-26T00:40:00+05:30[Asia/Kolkata]".parse().unwrap();
        let (mut n, mut bad) = (0, Vec::new());
        for w in &all().ways {
            let say = SAMPLES.iter().fold(w.say.to_string(), |s, (k, v)| s.replace(&format!("<{k}>"), v));
            let want = if w.say == "-" { Intent::Unknown } else { plan::read(&say, &now).map(|l| Intent::Do(Action::Plan(l))).unwrap_or_else(|| intent::strict(&say, &now)) };
            if w.say != "-" && !matches!(want, Intent::Do(_)) {
                bad.push(format!("PLAIN {say}: {want:?}"));
                continue;
            }
            for one in spelled(&w.bits) {
                let one = one.join(" ");
                let got = intent::understand(&one, &now);
                n += 1;
                if got != want {
                    bad.push(format!("{one}: {got:?}\n        not {say}: {want:?}"));
                }
            }
        }
        println!("{} of {n}", n - bad.len());
        assert!(bad.is_empty(), "{} of {n}:\n{}", bad.len(), bad.join("\n"));
    }

    #[test]
    fn words_stay_as_they_were_typed() {
        let now = Zoned::now();
        let i = |s: &str| intent::understand(s, &now);
        assert_eq!(i("let Neha know that I'm at the Station"), Intent::Do(Action::Text("Neha".into(), "I'm at the Station".into())));
        assert_eq!(i("start my hotspot"), Intent::Do(Action::Spot(Some(true))));
        assert_eq!(i("strt plaing musc pls"), Intent::Do(Action::Media(crate::intent::Media::Play)));
        // It uses mobile data, so a guess is asked about.
        assert!(matches!(i("strt my hotspt pls"), Intent::Maybe(_, Action::Spot(Some(true)))));
        for s in ["write a poem about the sea", "let me know", "i want to talk", "put on the lights", "where is paris", "i need a holiday on my phone", "write code for a website", "i am done with work", "tell me a story"] {
            assert!(!matches!(i(s), Intent::Do(_)), "{s}: {:?}", i(s));
        }
    }
}
