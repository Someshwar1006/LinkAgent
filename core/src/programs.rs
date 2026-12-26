//! Which program a sentence about sound or playing is about: "set spotify volume to 30", "puase yt", "next on spotify".
//! A name counts only if it is a common one or belongs to something that runs, so "mute the baby" stays not understood.
use crate::intent::{self, Action, Intent, Knob, Media};
use crate::messy::{self, slip};
use jiff::Zoned;
use std::cell::RefCell;
use std::collections::HashSet;

/// How people write them, and what they are called here.
const COMMON: &[(&str, &str)] = &[
    ("youtube music", "YouTube Music"),
    ("yt music", "YouTube Music"),
    ("apple music", "Apple Music"),
    ("prime video", "Prime Video"),
    ("amazon prime", "Prime Video"),
    ("google chrome", "Chrome"),
    ("spotify", "Spotify"),
    ("spoti", "Spotify"),
    ("spoty", "Spotify"),
    ("youtube", "YouTube"),
    ("utube", "YouTube"),
    ("yt", "YouTube"),
    ("netflix", "Netflix"),
    ("hotstar", "Hotstar"),
    ("jiohotstar", "Hotstar"),
    ("twitch", "Twitch"),
    ("soundcloud", "SoundCloud"),
    ("jiosaavn", "JioSaavn"),
    ("saavn", "JioSaavn"),
    ("chrome", "Chrome"),
    ("chromium", "Chromium"),
    ("firefox", "Firefox"),
    ("brave", "Brave"),
    ("browser", "browser"),
    ("discord", "Discord"),
    ("telegram", "Telegram"),
    ("whatsapp", "WhatsApp"),
    ("steam", "Steam"),
    ("vlc", "VLC"),
    ("mpv", "mpv"),
    ("haruna", "Haruna"),
];

thread_local! {
    static HERE: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    static APPS: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

/// What can be opened on this laptop, so that "i am done with blender" is known to be about a program.
pub fn installed(names: impl Iterator<Item = String>) {
    let l = names.map(|n| n.to_lowercase()).filter(|n| n.len() > 2).collect();
    APPS.with(|a| *a.borrow_mut() = l);
}

/// Whether these words are something that can be opened: a program, a site, an app for messages.
pub(crate) fn opens(t: &[&str]) -> bool {
    let name = t.join(" ");
    called(t) || crate::daily::known(&name).is_some() || crate::asks::chat(&name) || matches!(name.as_str(), "settings" | "calculator" | "terminal") || APPS.with(|a| a.borrow().contains(&name))
}

/// What runs right now, which nobody can know beforehand: a game, an odd player, a site.
pub fn here(names: impl Iterator<Item = String>) {
    let l = names.map(|n| (n.to_lowercase(), n)).filter(|(n, _)| n.len() > 2 && !messy::plain(n)).collect();
    HERE.with(|h| *h.borrow_mut() = l);
}

/// Whether these words are the name of a program, and nothing else.
pub(crate) fn called(t: &[&str]) -> bool {
    find(t, true).is_some_and(|f| f.1 == 0 && f.2 == t.len())
}

/// The program's name, and which words it is made of.
fn find(t: &[&str], strict: bool) -> Option<(String, usize, usize, f32)> {
    HERE.with(|h| {
        let here = h.borrow();
        let all = || COMMON.iter().map(|(a, b)| (*a, *b)).chain(here.iter().map(|(a, b)| (a.as_str(), b.as_str())));
        let own = |w: &str| w.strip_suffix("'s").unwrap_or(w).to_string();
        for n in (1..=3.min(t.len())).rev() {
            for i in 0..=t.len() - n {
                let w = own(&t[i..i + n].join(" "));
                if let Some((_, name)) = all().find(|(k, _)| *k == w) {
                    return Some((name.to_string(), i, i + n, 0.0));
                }
            }
        }
        if strict {
            return None;
        }
        let mut best: Option<(String, usize, usize, f32)> = None;
        for (i, w) in t.iter().enumerate() {
            let w = own(w);
            if w.len() < 4 || messy::known_word(&w) {
                continue;
            }
            for (k, name) in all().filter(|(k, _)| k.len() >= 5 && !k.contains(' ')) {
                let off = slip(&w, k);
                if off <= 0.24 * k.len() as f32 && best.as_ref().is_none_or(|b| off < b.3) {
                    best = Some((name.to_string(), i, i + 1, off));
                }
            }
        }
        best
    })
}

const LEVEL: [&str; 29] = [
    "up", "down", "turn", "set", "make", "put", "louder", "quieter", "softer", "lower", "raise", "increase", "decrease", "reduce", "higher", "max",
    "maximum", "full", "at", "all", "way", "vol", "sound", "level", "volume", "a", "bit", "little", "more",
];

/// "turn down", "30", "louder": what is left of a sentence about a volume without that word.
fn level(t: &[&str]) -> bool {
    let word = |w: &&str| LEVEL.contains(w) || w.parse::<u8>().is_ok();
    !t.is_empty() && t.iter().all(word) && t.iter().any(|w| !matches!(*w, "a" | "all" | "set" | "make" | "put" | "more"))
}

fn knob(a: Action) -> Option<Knob> {
    Some(match a {
        Action::VolumeGet => Knob::Volume,
        Action::VolumeSet(n) => Knob::Set(n),
        Action::VolumeStep(n) => Knob::Step(n),
        Action::Mute(on) => Knob::Mute(on),
        Action::Media(m) => Knob::Media(m),
        _ => return None,
    })
}

/// What a sentence wants of one program, how it is written properly, and how much had to be put right.
pub(crate) fn read(t: &[&str], now: &Zoned, strict: bool) -> Option<(String, Action, f32)> {
    let (name, from, to, off) = find(t, strict)?;
    // "to" and "in" matter for a place in a song.
    let around: Vec<&str> = t[..from].iter().chain(&t[to..]).copied().filter(|w| !matches!(*w, "on" | "the" | "my")).collect();
    let small = |w: &&str| !matches!(*w, "on" | "in" | "of" | "for" | "from" | "app" | "the" | "my" | "only" | "just" | "to" | "it" | "is" | "'s" | "by" | "percent" | "please" | "tab");
    let rest: Vec<&str> = t[..from].iter().chain(&t[to..]).copied().filter(small).collect();
    let done = |k: Knob, off: f32| {
        let say = match k {
            Knob::Volume => format!("{name} volume"),
            Knob::Set(n) => format!("{name} volume {n}"),
            Knob::Step(n) => format!("{name} volume {} by {}", if n < 0 { "down" } else { "up" }, n.unsigned_abs()),
            Knob::Mute(Some(false)) => format!("unmute {name}"),
            Knob::Mute(_) => format!("mute {name}"),
            Knob::Media(Media::Now) => format!("what's playing on {name}"),
            Knob::Media(Media::Jump(n)) => format!("{} {} seconds on {name}", if n < 0 { "rewind" } else { "skip" }, n.unsigned_abs()),
            Knob::Media(Media::To(n)) => format!("jump to {n} seconds on {name}"),
            Knob::Media(m) => format!("{} {name}", format!("{m:?}").to_lowercase()),
        };
        Some((say, Action::Program(name.clone(), k), off))
    };
    match rest.as_slice() {
        [] => return None,
        ["stop"] | ["turn" | "switch" | "shut", "off" | "down" | "up"] if rest[0] == "stop" || rest[1] == "off" => return done(Knob::Media(Media::Pause), off),
        ["song" | "music" | "video"] | ["what", ..] | ["what's" | "whats"] if rest.len() == 1 => return done(Knob::Media(Media::Now), off),
        _ => {}
    }
    if let Intent::Do(a @ Action::Media(Media::Jump(_) | Media::To(_))) = intent::simple(&around) {
        return done(knob(a)?, off);
    }
    // "trun dwon"
    fn near(w: &str) -> &str {
        let best = LEVEL.iter().filter(|l| l.len() > 3).map(|l| (slip(w, l), *l)).min_by(|a, b| a.0.total_cmp(&b.0));
        best.filter(|b| !messy::known_word(w) && b.0 <= 0.9).map_or(w, |b| b.1)
    }
    let typed = rest;
    let rest: Vec<&str> = typed.iter().map(|w| if strict { *w } else { near(w) }).collect();
    // Without the word "volume" a number or "down" says what is meant all the same.
    if level(&rest) {
        let mut l: Vec<&str> = rest.iter().copied().filter(|w| !matches!(*w, "make" | "put" | "sound" | "vol" | "level" | "a" | "bit" | "little" | "more")).collect();
        if !l.contains(&"volume") {
            l.push("volume");
        }
        for w in &mut l {
            *w = match *w {
                "louder" => "up",
                "quieter" | "softer" => "down",
                w => w,
            };
        }
        if let Intent::Do(a) = intent::simple(&l) {
            return done(knob(a)?, off);
        }
    }
    if let Intent::Do(a) = intent::simple(&rest) {
        return done(knob(a)?, off);
    }
    if strict {
        return None;
    }
    let (_, a, more) = messy::guess_general(&typed.join(" "), now)?;
    done(knob(a)?, off + more)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> String {
        let now: Zoned = "2026-12-20T15:30:00[Asia/Kolkata]".parse().unwrap();
        match intent::understand(s, &now) {
            Intent::Do(Action::Program(n, k)) => format!("{n} {k:?}"),
            Intent::Do(a) => format!("{a:?}"),
            i => format!("{i:?}"),
        }
    }

    #[test]
    fn one_program() {
        here(["SuperTuxKart".to_string(), "aniwatch.to".to_string(), "the".to_string()].into_iter());
        let all = [
            ("set spotify volume to 100", "Spotify Set(100)"),
            ("set the spoty volume to 30", "Spotify Set(30)"),
            ("Set Spotify volume to 100", "Spotify Set(100)"),
            ("spotify volume 40%", "Spotify Set(40)"),
            ("volume of spotify", "Spotify Volume"),
            ("vol 20 on spotfy", "Spotify Set(20)"),
            ("spotfy vol 30 pls", "Spotify Set(30)"),
            ("spotify to 55", "Spotify Set(55)"),
            ("turn spotify down", "Spotify Step(-10)"),
            ("turn down spotify by 25", "Spotify Step(-25)"),
            ("trun dwon spotfy", "Spotify Step(-10)"),
            ("make spotify louder", "Spotify Step(10)"),
            ("spotify is too loud", "Spotify Step(-10)"),
            ("youtube louder", "YouTube Step(10)"),
            ("lower the youtube volume", "YouTube Step(-10)"),
            ("spotify full volume", "Spotify Set(100)"),
            ("mute youtube", "YouTube Mute(Some(true))"),
            ("unmute chrome", "Chrome Mute(Some(false))"),
            ("mtue yt", "YouTube Mute(Some(true))"),
            ("pause youtube", "YouTube Media(Pause)"),
            ("puase yt", "YouTube Media(Pause)"),
            ("puase the youtub video", "YouTube Media(Pause)"),
            ("stop spotify", "Spotify Media(Pause)"),
            ("turn off spotify", "Spotify Media(Pause)"),
            ("stop the music on spotify", "Spotify Media(Pause)"),
            ("play spotify", "Spotify Media(Play)"),
            ("ply spotfy", "Spotify Media(Play)"),
            ("resume netflix", "Netflix Media(Play)"),
            ("next on spotify", "Spotify Media(Next)"),
            ("nxt song on spotfy", "Spotify Media(Next)"),
            ("skip this song on spotify", "Spotify Media(Next)"),
            ("previous song on yt music", "YouTube Music Media(Previous)"),
            ("what's playing on spotify", "Spotify Media(Now)"),
            ("wats plyaing on youtube", "YouTube Media(Now)"),
            ("skip 30 seconds on youtube", "YouTube Media(Jump(30))"),
            ("go back 10 sec on spotfy", "Spotify Media(Jump(-10))"),
            ("jump to 1:30 on spotify", "Spotify Media(To(90))"),
            ("youtube forward 1 min", "YouTube Media(Jump(60))"),
            ("skip 30 seconds", "Media(Jump(30))"),
            ("go 10 seconds back", "Media(Jump(-10))"),
            ("go to 2 min 5 sec", "Media(To(125))"),
            ("skip to 1:02:03", "Media(To(3723))"),
            ("rewind", "Media(Jump(-10))"),
            ("fast forward", "Media(Jump(10))"),
            ("rewind half a minute", "Media(Jump(-30))"),
            ("skip", "Media(Next)"),
            ("mute supertuxkart", "SuperTuxKart Mute(Some(true))"),
            ("pause aniwatch.to", "aniwatch.to Media(Pause)"),
            // Without a program it is about everything.
            ("volume 40", "VolumeSet(40)"),
            ("pause", "Media(Pause)"),
            // Something else is meant.
            ("open spotify", r#"Open("spotify")"#),
            ("start youtube", r#"Open("youtube")"#),
            ("download spotify", "Grab(\"spotify\")"),
            ("is spotify free", "Unknown"),
            ("who made spotify", "Unknown"),
            ("spotify", "Unknown"),
            ("mute the baby", "Unknown"),
            ("30 seconds to mars", "Unknown"),
            ("go back to work", "Unknown"),
            ("see you at 5:30", "Unknown"),
            ("restart firefox", "Unknown"),
        ];
        let bad: Vec<_> = all.iter().map(|(s, want)| (s, want, p(s))).filter(|(_, want, got)| *want != got).collect();
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// What it says it understood has to be understood the same way again: routines keep the words.
    #[test]
    fn said_properly() {
        let now: Zoned = "2026-12-20T15:30:00[Asia/Kolkata]".parse().unwrap();
        for s in ["spotfy vol 30", "turn spotfy down by 20", "spotfy louder", "puase yt", "mtue yt", "unmute yt", "wats playing on yt", "nxt song on yt", "ply spotfy", "volume of yt", "skip 30 sec on yt", "rewind yt 5 sec", "jump to 2:10 on spotfy"] {
            let words: Vec<&str> = s.split(' ').collect();
            let (say, a, _) = read(&words, &now, false).unwrap_or_else(|| panic!("{s}"));
            assert_eq!(intent::parse(&say, &now), Intent::Do(a), "{s}: {say}");
        }
    }
}
