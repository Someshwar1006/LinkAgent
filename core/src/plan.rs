//! Requests with several steps that belong together: "find the latest PDF on my phone, send it to the laptop and open it".
//! What a step finds is "it" for the next ones.
use crate::intent::{self, clean, Action, Intent};
use crate::seek::{self, Query};
use jiff::Zoned;

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Looks for a file, which is "it" from here on.
    Find(Query),
    /// Takes a picture of the laptop's screen, which is "it" then.
    Shot,
    /// Brings it from the phone to the laptop.
    Bring,
    /// Sends it from the laptop to the phone.
    Phone,
    /// Sends it to somebody, with WhatsApp.
    To(String),
    /// Opens it, on the laptop.
    Open,
    /// Something that has nothing to do with it.
    Do(Action),
}

impl Step {
    pub fn describe(&self) -> String {
        match self {
            Step::Find(q) => format!("Find the {}", q.describe()),
            Step::Shot => "Take a screenshot".into(),
            Step::Bring => "Bring it to the laptop".into(),
            Step::Phone => "Send it to your phone".into(),
            Step::To(who) => format!("Send it to {who}"),
            Step::Open => "Open it".into(),
            Step::Do(a) => a.doing().into(),
        }
    }

    fn about_it(&self) -> bool {
        !matches!(self, Step::Do(_) | Step::Find(_) | Step::Shot)
    }
}

fn it(w: &str) -> bool {
    matches!(w, "it" | "them" | "that" | "this" | "these" | "those")
}

fn laptop(w: &str) -> bool {
    matches!(w, "laptop" | "pc" | "computer" | "here" | "desktop")
}

fn phone(w: &str) -> bool {
    matches!(w, "phone" | "mobile" | "me")
}

/// Where something is to go: "to my phone", "to the laptop", "with nikhil".
enum To {
    Laptop,
    Phone,
    Person(String),
}

/// The end of a sentence that says where to. Gives back how many words come before it.
fn whither(raw: &[&str], t: &[&str]) -> Option<(usize, To)> {
    if t.last() == Some(&"here") {
        let n = t.len() - 1 - usize::from(t.len() > 1 && matches!(t[t.len() - 2], "over" | "in"));
        return Some((n, To::Laptop));
    }
    // "on whatsapp" says how, not where to.
    let end = if t.len() > 2 && matches!(t[t.len() - 2], "on" | "via" | "in" | "over" | "by") && matches!(t[t.len() - 1], "whatsapp" | "wa") { t.len() - 2 } else { t.len() };
    let i = t[..end].iter().rposition(|w| matches!(*w, "to" | "with" | "onto" | "on"))?;
    let rest: Vec<&str> = t[i + 1..end].iter().copied().filter(|w| !matches!(*w, "my" | "the" | "a")).collect();
    let to = match rest.as_slice() {
        [w] if laptop(w) => To::Laptop,
        [w] if phone(w) => To::Phone,
        // Things are no people.
        [.., "headphones" | "headphone" | "earphones" | "earbuds" | "headset" | "speaker" | "speakers" | "printer" | "tv" | "trash" | "bin" | "sleep"] => return None,
        [_] | [_, _] | [_, _, _] if t[i] != "on" && !rest.iter().any(|w| laptop(w) || phone(w) || crate::seek::Kind::of(w).is_some()) => {
            let from = i + 1 + t[i + 1..end].iter().take_while(|w| matches!(**w, "my" | "the")).count();
            To::Person(raw[from..end].join(" ").trim_matches(['.', '!', ',', '?']).to_string())
        }
        _ => return None,
    };
    Some((i, to))
}

fn go(to: To, from_phone: bool) -> Option<Step> {
    Some(match to {
        To::Laptop if from_phone => Step::Bring,
        To::Laptop => return None,
        To::Phone => Step::Phone,
        To::Person(p) => Step::To(p),
    })
}

/// One part of the sentence.
fn clause(raw: &[&str], t: &[&str], now: &Zoned, some: Option<bool>) -> Option<Vec<Step>> {
    let first = *t.first()?;
    let send = matches!(first, "send" | "bring" | "share" | "copy" | "transfer" | "move" | "get" | "pull" | "download" | "put" | "forward");
    let open = matches!(first, "open" | "show" | "play" | "view" | "launch");
    let find = matches!(first, "find" | "search" | "locate" | "get" | "look" | "grab" | "fetch" | "take" | "pick");
    // "send it to the laptop", "open it", "bring it here"
    if t.len() > 1 && it(t[1]) {
        let on_phone = some?;
        if open && t[2..].iter().all(|w| laptop(w) || matches!(*w, "on" | "the" | "my" | "now" | "up" | "in" | "please" | "for" | "me")) {
            return Some(if on_phone { vec![Step::Bring, Step::Open] } else { vec![Step::Open] });
        }
        if send {
            return match whither(&raw[2..], &t[2..]) {
                Some((0, to)) => go(to, on_phone).map(|s| vec![s]).or(Some(Vec::new())),
                None if t.len() == 2 && on_phone => Some(vec![Step::Bring]),
                _ => None,
            };
        }
        return None;
    }
    // "send me it"
    if send && t.len() == 3 && t[1] == "me" && it(t[2]) {
        return some.map(|p| vec![if p { Step::Bring } else { Step::Phone }]);
    }
    if first == "take" && t.iter().any(|w| matches!(*w, "screenshot" | "screnshot")) && t.len() <= 4 || matches!(t, ["screenshot"]) {
        return Some(vec![Step::Shot]);
    }
    // "send the latest pdf on my phone to the laptop", "send my resume to nikhil"
    if send && t.len() > 3 {
        if let Some((n, to)) = whither(raw, t).filter(|w| w.0 > 1) {
            let (q, strong) = seek::read(&raw[1..n], &t[1..n], now);
            let sure = strong || q.newest || matches!(to, To::Person(_)) && matches!(t[1], "my" | "the") && !q.words.is_empty();
            // A greeting is a message, and what is nameless may be anything.
            if sure && !q.empty() {
                let from_phone = q.phone || matches!(to, To::Laptop);
                let q = Query { phone: from_phone, newest: q.newest || q.words.is_empty(), ..q };
                let mut l = vec![Step::Find(q)];
                l.extend(go(to, from_phone));
                return Some(l);
            }
        }
    }
    // "open the thing where i watch videos" is about a program.
    let vague = t.iter().any(|w| matches!(*w, "thing" | "thingy" | "app" | "site" | "website" | "where" | "program" | "place"));
    if open && t.len() > 2 && !vague {
        let (q, strong) = seek::read(&raw[1..], &t[1..], now);
        // "open downloads" is a folder and "open the phone camera" an app.
        let sure = strong && (q.newest || q.from.is_some() || !q.words.is_empty() && q.kind.is_some()) || q.newest && q.downloads;
        if sure && !(first == "play" && q.from.is_none() && !q.newest) {
            let mut l = vec![Step::Find(Query { newest: true, ..q.clone() })];
            l.extend(q.phone.then_some(Step::Bring));
            l.push(Step::Open);
            return Some(l);
        }
    }
    if find {
        let skip = 1 + usize::from(matches!(t.get(1), Some(&"for" | &"up" | &"me")));
        let (q, strong) = seek::read(raw.get(skip..)?, t.get(skip..)?, now);
        if !q.empty() && (strong || q.newest || !q.words.is_empty() && first != "get" && first != "take") {
            return Some(vec![Step::Find(q)]);
        }
    }
    None
}

/// Cuts at "and", "then" and commas.
fn cut(input: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    for w in input.split_whitespace() {
        let low = clean(w);
        if matches!(low.as_str(), "and" | "then" | "&" | "after" | "also") && !out.last().unwrap().is_empty() {
            if low == "after" {
                out.last_mut().unwrap().push_str(&format!(" {w}"));
            } else {
                out.push(String::new());
            }
            continue;
        }
        if matches!(low.as_str(), "and" | "then" | "&" | "also") {
            continue;
        }
        let l = out.last_mut().unwrap();
        if !l.is_empty() {
            l.push(' ');
        }
        l.push_str(w);
        if w.ends_with(',') || w.ends_with(';') || w.ends_with('.') && w.len() > 1 {
            out.push(String::new());
        }
    }
    out.retain(|s| !s.is_empty());
    out
}

/// The steps of a request in which one step needs what another one found. None if it is not of that kind.
pub fn read(input: &str, now: &Zoned) -> Option<Vec<Step>> {
    after(input, now, None)
}

/// The same, after something was found: "send it to nikhil". `some` says whether that is on the phone.
pub fn after(input: &str, now: &Zoned, some: Option<bool>) -> Option<Vec<Step>> {
    if input.len() > 400 {
        return None;
    }
    // Politeness and typos in the words that steer.
    let mut words: Vec<&str> = input.split_whitespace().collect();
    while words.len() > 1 && matches!(clean(words[0]).as_str(), "please" | "pls" | "plz" | "hey" | "ok" | "okay" | "can" | "could" | "you" | "u" | "linkagent" | "just" | "yo" | "bro") {
        words.remove(0);
    }
    let text = words.join(" ");
    // "play the latest video by mkbhd on youtube" is no file of the user's.
    if clean(words.first()?) == "play" && (words.iter().any(|w| clean(w) == "by") || crate::daily::stage(&text).is_some()) {
        return None;
    }
    let parts = cut(&text);
    if parts.is_empty() || parts.len() > 8 {
        return None;
    }
    // "..., biggest first" is how to say it, and not one more thing to do.
    let order = |p: &String| matches!(p.split_whitespace().map(clean).collect::<Vec<_>>().as_slice(), [w, e] if w.ends_with("est") && matches!(e.as_str(), "first" | "last"));
    if parts.iter().any(order) {
        return None;
    }
    let mut steps: Vec<Step> = Vec::new();
    let mut some = some;
    // "get the last video on my phone and bring it here": that is where it lies, and not where it is to go.
    let here = |s: &str| s.split_whitespace().any(|w| laptop(&clean(w)));
    let from_phone = parts.len() > 1 && !here(&parts[0]) && here(&parts[1]);
    for (i, p) in parts.iter().enumerate() {
        let raw: Vec<&str> = p.split_whitespace().collect();
        let mut low: Vec<String> = raw.iter().map(|w| steer(&clean(w))).collect();
        if i == 0 && from_phone && matches!(low[0].as_str(), "get" | "take" | "pull") {
            low[0] = "find".into();
        }
        let t: Vec<&str> = low.iter().map(String::as_str).collect();
        let l = match clause(&raw, &t, now, some) {
            Some(l) => l,
            // The whole sentence, which is of another kind.
            None if parts.len() == 1 => return None,
            None => match intent::understand(p, now) {
                Intent::Do(Action::Plan(l)) => l,
                Intent::Do(a) => vec![Step::Do(a)],
                _ => return None,
            },
        };
        for s in &l {
            match s {
                Step::Find(q) => some = Some(q.phone),
                Step::Shot | Step::Bring => some = Some(false),
                _ => {}
            }
        }
        steps.extend(l);
    }
    steps.iter().any(Step::about_it).then_some(steps)
}

/// The few words that steer a sentence, typed in a hurry. Everything else may be a name.
pub(crate) fn steer(w: &str) -> String {
    const WANT: [&str; 20] = [
        "send", "find", "open", "search", "latest", "phone", "laptop", "screenshot", "download", "downloaded", "yesterday", "last", "bring", "share", "then", "newest", "whatsapp", "photos", "photo", "resume",
    ];
    if w.len() < 3 || WANT.contains(&w) || crate::messy::known_word(w) || w.contains('.') {
        return w.into();
    }
    let best = WANT.iter().map(|x| (crate::messy::slip(w, x), *x)).min_by(|a, b| a.0.total_cmp(&b.0));
    best.filter(|(n, x)| *n <= if x.len() < 5 { 0.7 } else { 1.0 }).map_or(w.into(), |(_, x)| x.into())
}

/// A request for files alone: "find the camera logs I downloaded last Tuesday", "latest download".
pub(crate) fn find(raw: &[&str], t: &[&str], now: &Zoned) -> Option<Query> {
    let skip = match t {
        ["find" | "locate", "me" | "for", _, ..] | ["search" | "look", "for", _, ..] => 2,
        ["find" | "locate", _, ..] => 1,
        ["where's" | "wheres", _, ..] => 1,
        ["where", "is" | "are" | "did", _, ..] => 2,
        ["show" | "get" | "give", "me", _, ..] => 2,
        ["show" | "search" | "list", _, ..] => 1,
        ["what's" | "whats", _, ..] => 1,
        ["what", "is" | "was" | "are" | "were" | "did", _, ..] => 2,
        ["which" | "what", _, ..] => 1,
        ["latest" | "last" | "newest" | "recent" | "biggest" | "largest", ..] => 0,
        ["my", "latest" | "last" | "newest" | "recent" | "biggest" | "largest", _, ..] => 1,
        _ => return None,
    };
    let (q, strong) = seek::read(&raw[skip..], &t[skip..], now);
    // "newest file" is any file at all.
    let any = q.newest && t.iter().any(|w| matches!(*w, "file" | "files"));
    if q.empty() && !any || q.words.len() > 5 {
        return None;
    }
    let web = t.iter().any(|w| matches!(*w, "near" | "nearby" | "recipe" | "restaurant" | "restaurants" | "cheap" | "best" | "how" | "online" | "google" | "youtube" | "flight" | "flights" | "hotel" | "hotels" | "price" | "out" | "commit" | "commits" | "commited" | "committed" | "branch" | "meaning" | "difference"));
    if web && q.kind.is_none() && !t.iter().any(|w| matches!(*w, "file" | "files")) {
        return None;
    }
    let clear = q.newest || q.from.is_some() || q.downloads;
    let ok = match t[0] {
        "find" | "locate" => true,
        "search" | "look" => strong || t.get(2).is_some_and(|w| matches!(*w, "my" | "the")) || t[1] == "my",
        "where's" | "wheres" | "where" => strong && !q.words.is_empty() || clear && strong,
        "biggest" | "largest" => q.words.len() <= 2 && (q.kind.is_some() || q.downloads || any),
        "latest" | "last" | "newest" | "recent" | "my" => strong && q.words.len() <= 2 && !t.iter().any(|w| matches!(*w, "song" | "songs" | "video" | "music" | "track")),
        // "show my photos" opens the program for them, "what's playing" is something else.
        _ => strong && clear && (q.kind.is_some() || q.downloads || t.iter().any(|w| matches!(*w, "file" | "files"))),
    };
    ok.then_some(q)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> String {
        let now: Zoned = "2026-12-26T00:40:00+05:30[Asia/Kolkata]".parse().unwrap();
        let short = |s: &Step| match s {
            Step::Find(q) => format!("find {}", q.describe()),
            Step::To(w) => format!("to {w}"),
            Step::Do(a) => format!("do {a:?}"),
            s => format!("{s:?}").to_lowercase(),
        };
        read(s, &now).map_or("-".into(), |l| l.iter().map(short).collect::<Vec<_>>().join(" > "))
    }

    #[test]
    fn steps_that_belong_together() {
        for (s, want) in [
            ("Find the latest PDF on my phone, send it to the laptop and open it.", "find latest PDF on your phone > bring > open"),
            ("fnd teh latest pdf on my phoen and send it to my laptop then open it", "find latest PDF on your phone > bring > open"),
            ("find my resume and send it to my phone", "find file called \"resume\" > phone"),
            ("find my cv, send it to nikhil", "find file called \"cv\" > to nikhil"),
            ("send my resume to nikhil", "find file called \"resume\" > to nikhil"),
            ("send the latest pdf to mom on whatsapp", "find latest PDF > to mom"),
            ("send the latest screenshot to my phone", "find latest screenshot > phone"),
            ("open the last file i downloaded", "find latest download > open"),
            ("open my latest screenshot", "find latest screenshot > open"),
            ("take a screenshot and send it to my phone", "shot > phone"),
            ("get the latest photo from my phone and open it", "find latest photo on your phone > bring > open"),
            ("find the camera logs from yesterday, open it and turn the volume down to 20", "find file called \"camera logs\" > open > do VolumeSet(20)"),
            ("find my ticket and share it with ravi kumar", "find file called \"ticket\" > to ravi kumar"),
            // Not of this kind.
            ("turn the volume down to 20 and open spotify", "-"),
            ("send hi to mom", "-"),
            ("open spotify", "-"),
            ("open the thing where i watch videos", "-"),
            ("open it", "-"),
            ("text mom that i find it and send it later", "-"),
            ("open the phone camera", "-"),
            ("play despacito", "-"),
        ] {
            assert_eq!(p(s), want, "{s}");
        }
    }
}
