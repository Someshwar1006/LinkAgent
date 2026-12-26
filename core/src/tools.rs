//! What the small AI on the laptop answers with: calls of tools, such as `call:volume{level:40}`. Each one becomes a plain
//! sentence, which the parser has to understand like one that was typed. So the AI can do nothing that a person could not
//! type, and whatever has to be asked first is asked first. The model learns the same tools from tools/train/sentences.txt.
use std::collections::BTreeMap;

pub type Args = BTreeMap<String, String>;

/// Takes the calls out of an answer.
pub fn calls(answer: &str) -> Vec<(String, Args)> {
    let mut out = Vec::new();
    for part in answer.split("call:").skip(1).take(4) {
        let Some((name, rest)) = part.split_once('{') else { continue };
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
            continue;
        }
        let (mut args, mut rest) = (Args::new(), rest);
        while let Some((k, v)) = rest.split_once(':') {
            let k = k.trim_start_matches(',').trim();
            if k.is_empty() || !k.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
                break;
            }
            let (value, after) = match v.strip_prefix("<escape>") {
                Some(v) => match v.split_once("<escape>") {
                    Some(x) => x,
                    None => break,
                },
                None => v.split_at(v.find([',', '}']).unwrap_or(v.len())),
            };
            args.insert(k.into(), value.trim().chars().take(300).collect());
            rest = after;
            if rest.starts_with('}') {
                break;
            }
        }
        out.push((name.to_string(), args));
    }
    out
}

/// The call as somebody would type it. None if the tool or what it was given is unknown, or if the large AI should answer.
pub fn sentence(name: &str, args: &Args) -> Option<String> {
    let get = |k: &str| args.get(k).map(String::as_str).filter(|v| !v.is_empty());
    let need = |k: &str| get(k);
    let number = |k: &str| get(k)?.parse::<u32>().ok();
    let is = |k: &str| get(k).unwrap_or_default();
    let fixed = |s: &str| Some(s.to_string());
    match name {
        "volume" => match (get("app"), number("level"), is("change")) {
            (Some(a), Some(n), _) => Some(format!("{a} volume {n}")),
            (Some(a), _, "mute") => Some(format!("mute {a}")),
            (Some(a), _, c @ ("up" | "down")) => Some(format!("turn {a} {c}")),
            (None, Some(n), _) => Some(format!("volume {n}")),
            (None, _, "up") => fixed("louder"),
            (None, _, "down") => fixed("quieter"),
            (None, _, c @ ("mute" | "unmute")) => fixed(c),
            (None, _, "ask") => fixed("what is the volume"),
            _ => None,
        },
        "brightness" => match (is("screen"), number("level"), is("change")) {
            ("monitor", Some(n), _) => Some(format!("second screen brightness {n}")),
            ("monitor", _, "down") => fixed("dim the monitor"),
            ("monitor", _, "up") => fixed("make the monitor brighter"),
            (_, Some(n), _) => Some(format!("brightness {n}")),
            (_, _, "up") => fixed("brighter"),
            (_, _, "down") => fixed("dim the screen"),
            _ => None,
        },
        "music" => match (get("app"), is("action")) {
            (Some(a), v @ ("pause" | "play")) => Some(format!("{v} {a}")),
            (_, "pause") => fixed("pause the music"),
            (_, "play") => fixed("resume"),
            (_, "next") => fixed("next song"),
            (_, "previous") => fixed("previous song"),
            (_, "now") => fixed("what is playing"),
            _ => None,
        },
        "play" => need("what").map(|w| get("app").map_or(format!("play {w}"), |a| format!("play {w} on {a}"))),
        "open" => need("name").map(|n| format!("open {n}")),
        "close" => need("name").map(|n| format!("close {n}")),
        "lock" => fixed("lock"),
        "power" => {
            let verb = match is("action") {
                "sleep" => "sleep",
                "shutdown" => "shut down",
                "restart" => "restart",
                "cancel" => return fixed("cancel the shutdown"),
                _ => return None,
            };
            Some(match get("when") {
                None => verb.into(),
                Some("after the downloads") => format!("{verb} when the download is done"),
                Some(w) => format!("{verb} {w}"),
            })
        }
        // Says when something is done, and may then turn the laptop off.
        "wait" => match (number("level"), get("for"), get("then")) {
            (Some(n), ..) => Some(format!("tell me when my {} is at {n}%", if is("device") == "phone" { "phone" } else { "laptop" })),
            (_, Some(what), None) => Some(format!("tell me when the {what} is done")),
            (_, Some(what), Some("shutdown")) => Some(format!("shut down when the {what} is done")),
            (_, Some(what), Some(v @ ("sleep" | "restart"))) => Some(format!("{v} when the {what} is done")),
            _ => None,
        },
        "battery" => fixed(if is("device") == "phone" { "phone battery" } else { "battery" }),
        "status" => fixed(match is("what") {
            "temperature" => "how hot is my laptop",
            "busy" => "why is my laptop slow",
            "memory" => "how much ram is free",
            "disk" => "disk space",
            "all" => "how is my laptop",
            "uptime" => "uptime",
            "wifi" => "wifi status",
            "ip" => "whats my ip",
            _ => return None,
        }),
        "downloads" => fixed(match is("action") {
            "list" => "downloads",
            "pause" => "pause the download",
            "resume" => "resume the download",
            "cancel" => "cancel the download",
            _ => return None,
        }),
        "find_file" => {
            let mut s = String::from("find the");
            for w in [get("which").filter(|w| matches!(*w, "latest" | "biggest")), get("words"), get("kind")].into_iter().flatten() {
                s.push_str(&format!(" {w}"));
            }
            if get("kind").is_none() {
                s.push_str(" file");
            }
            if let Some(w) = get("when") {
                // "from on friday"
                s.push_str(&format!(" from {}", w.trim_start_matches("on ").trim_start_matches("in ")));
            }
            let phone = is("where") == "phone";
            if phone {
                s.push_str(" on my phone");
            }
            match get("then") {
                None => {}
                Some("open") => s.push_str(if phone { ", send it to the laptop and open it" } else { " and open it" }),
                Some("phone") => s.push_str(" and send it to my phone"),
                Some("laptop") => s.push_str(" and send it to the laptop"),
                Some(who) => s.push_str(&format!(" and send it to {who}")),
            }
            Some(s)
        }
        "folder" => need("name").map(|n| format!("list my {n} folder")),
        "screen" => fixed(if is("action") == "shot" { "take a screenshot" } else { "show my screen" }),
        "ring" => fixed(if is("device") == "laptop" { "ring my laptop" } else { "ring my phone" }),
        "stop_ringing" => fixed("stop ringing"),
        "snooze" => fixed("snooze"),
        "mute_phone" => fixed(if is("on") == "no" { "unmute my phone" } else { "mute my phone" }),
        "alarm" => match (get("time"), number("minutes")) {
            (Some(t), _) => Some(format!("set an alarm for {t}")),
            (_, Some(n)) => Some(format!("set a timer for {n} minutes")),
            _ => None,
        },
        "alarms" => fixed(if is("action") == "cancel" { "cancel my alarm" } else { "list alarms" }),
        "remind" => Some(format!("remind me {} to {}", need("when")?, need("text")?)),
        "reminders" => match (is("action"), get("text")) {
            ("cancel", Some(t)) => Some(format!("cancel the reminder to {t}")),
            ("list", _) => fixed("reminders"),
            _ => None,
        },
        "message" => {
            let (who, text) = (need("person")?, need("text")?);
            Some(if is("app") == "sms" { format!("send an sms to {who} saying {text}") } else { format!("send a message to {who} saying {text}") })
        }
        "call" => need("person").map(|p| match is("where") {
            "laptop" => format!("call {p} from the laptop"),
            "phone" => format!("call {p} on my phone"),
            _ => format!("call {p}"),
        }),
        "messages" => Some(match (get("person"), get("app")) {
            (Some(p), _) => format!("any messages from {p}"),
            (_, Some(a)) => format!("show my {a} messages"),
            _ => "what did i miss".into(),
        }),
        "notifications" => fixed("laptop notifications"),
        "ping" => need("text").map(|t| match is("device") {
            d @ ("phone" | "laptop") => format!("ping my {d} \"{t}\""),
            _ => format!("ping \"{t}\""),
        }),
        "work" => Some(get("what").map_or("what is claude doing".into(), |w| format!("is the {w} done"))),
        "hotspot" => fixed(match is("state") {
            "on" => "hotspot on",
            "off" => "hotspot off",
            "auto_on" => "hotspot auto on",
            "auto_off" => "hotspot auto off",
            _ => return None,
        }),
        "sound" => fixed(match is("to") {
            "laptop" => "phone to laptop",
            "phone" => "laptop to phone",
            "off" => "soundbridge off",
            _ => return None,
        }),
        "quiet" => match (is("state"), number("minutes")) {
            ("off", _) => fixed("turn off do not disturb"),
            (_, Some(n)) => Some(format!("do not disturb for {n} minutes")),
            _ => fixed("do not disturb"),
        },
        "handoff" => fixed("continue this on my phone"),
        "clipboard" => fixed("whats in my clipboard"),
        "search" => need("query").map(|q| if is("site") == "youtube" { format!("youtube {q}") } else { format!("google {q}") }),
        "undo" => fixed("undo"),
        "desktop" => fixed("show desktop"),
        "games" => fixed("list games"),
        "connection" => fixed(if is("action") == "reconnect" { "reconnect" } else { "is my phone connected" }),
        "phone_apps" => fixed("close the phone apps"),
        "help" => fixed("help"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intent::{understand, Intent};

    #[test]
    fn reads_calls() {
        let l = calls("<start_function_call>call:message{person:<escape>uncle raj<escape>,text:<escape>ok, see you: at 5<escape>}<end_function_call><start_function_call>call:volume{level:40}<end_function_call>");
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].0.as_str(), l[0].1["person"].as_str(), l[0].1["text"].as_str()), ("message", "uncle raj", "ok, see you: at 5"));
        assert_eq!((l[1].0.as_str(), l[1].1["level"].as_str()), ("volume", "40"));
        assert!(calls("nothing here").is_empty() && calls("call:x{").len() == 1 && calls("call:Bad Name{a:1}").is_empty() && calls("call:a{b:<escape>open").len() == 1);
        assert_eq!(sentence("rm", &Args::new()), None);
        assert_eq!(sentence("ask", &Args::new()), None);
        assert_eq!(sentence("volume", &Args::from([("level".into(), "loud".into())])), None);
    }

    #[test]
    fn every_tool_is_understood() {
        let now: jiff::Zoned = "2026-12-26T00:40:00+05:30[Asia/Kolkata]".parse().unwrap();
        for (call, want) in [
            ("volume{level:40}", "VolumeSet(40)"), ("volume{app:<escape>spotify<escape>,change:<escape>down<escape>}", "Program(\"Spotify\""), ("brightness{change:<escape>down<escape>}", "BrightnessStep"),
            ("brightness{screen:<escape>monitor<escape>,level:30}", "Glow("), ("music{action:<escape>next<escape>}", "Media(Next)"), ("play{what:<escape>lofi<escape>}", "Play("), ("open{name:<escape>gimp<escape>}", "Open("),
            ("close{name:<escape>gimp<escape>}", "Close("), ("power{action:<escape>shutdown<escape>,when:<escape>in 30 min<escape>}", "Later("), ("power{action:<escape>sleep<escape>,when:<escape>after the downloads<escape>}", "After("),
            ("wait{for:<escape>app build<escape>}", "Watch(\"build\")"), ("wait{for:<escape>claude<escape>}", "Watch(\"claude\")"), ("wait{for:<escape>render<escape>,then:<escape>shutdown<escape>}", "Once(\"render\", Shutdown)"),
            ("wait{device:<escape>phone<escape>,level:100}", "Level(\"phone\", 100)"), ("battery{device:<escape>phone<escape>}", "PhoneBattery"), ("status{what:<escape>busy<escape>}", "Vital(Busy)"), ("status{what:<escape>temperature<escape>}", "Vital(Heat)"), ("downloads{action:<escape>list<escape>}", "Jobs"),
            ("find_file{words:<escape>camera logs<escape>,when:<escape>last tuesday<escape>}", "Find("), ("find_file{kind:<escape>pdf<escape>,which:<escape>latest<escape>,where:<escape>phone<escape>,then:<escape>open<escape>}", "Plan("),
            ("find_file{words:<escape>resume<escape>,then:<escape>nikhil<escape>}", "Plan("), ("folder{name:<escape>downloads<escape>}", "Folder("), ("screen{action:<escape>shot<escape>}", "Screenshot"), ("ring{device:<escape>laptop<escape>}", "Ring"),
            ("alarm{time:<escape>6 30 am<escape>}", "Alarm"), ("alarm{minutes:10}", "Alarm"), ("remind{text:<escape>pay rent<escape>,when:<escape>tomorrow at 9<escape>}", "Remind"), ("message{person:<escape>uncle raj<escape>,text:<escape>im late<escape>}", "Text(\"uncle raj\", \"im late\")"),
            ("message{person:<escape>ravi<escape>,text:<escape>hi<escape>,app:<escape>sms<escape>}", "Sms("), ("call{person:<escape>mom<escape>}", "Dial("), ("call{person:<escape>mom<escape>,where:<escape>laptop<escape>}", "Call(\"mom\", true)"),
            ("messages{person:<escape>priya<escape>}", "Look("), ("ping{text:<escape>dinner is ready<escape>,device:<escape>phone<escape>}", "Ping("), ("work{what:<escape>render<escape>}", "Work("), ("hotspot{state:<escape>on<escape>}", "Spot(Some(true))"),
            ("sound{to:<escape>phone<escape>}", "Phone(Hear)"), ("sound{to:<escape>laptop<escape>}", "Tune(true)"), ("sound{to:<escape>off<escape>}", "Tune(false)"), ("quiet{state:<escape>on<escape>,minutes:20}", "Quiet(Some(1200))"), ("handoff{}", "Handoff"),
            ("clipboard{}", "ClipboardGet"), ("search{query:<escape>gpu prices<escape>}", "Web("), ("undo{}", "Undo"), ("desktop{}", "Desk"), ("games{}", "Games"), ("connection{action:<escape>reconnect<escape>}", "Link(true)"), ("phone_apps{action:<escape>close<escape>}", "PhoneWindows"),
            ("notifications{}", "Notices(false)"), ("stop_ringing{}", "Hush"), ("snooze{minutes:5}", "Phone(Snooze)"), ("mute_phone{on:<escape>yes<escape>}", "Phone(Mute)"), ("reminders{action:<escape>cancel<escape>,text:<escape>pay rent<escape>}", "CancelReminder("),
            ("alarms{action:<escape>cancel<escape>}", "CancelAlarm("), ("help{}", "Help"), ("lock{}", "Lock"),
        ] {
            let l = calls(&format!("<start_function_call>call:{call}<end_function_call>"));
            let s = sentence(&l[0].0, &l[0].1).unwrap_or_else(|| panic!("{call} has no sentence"));
            let got = match understand(&s, &now) {
                Intent::Do(a) => format!("{a:?}"),
                i => format!("{i:?}"),
            };
            assert!(got.starts_with(want) || got.starts_with("Maybe") && got.contains(want), "{call}\n  {s}\n  {got}");
        }
    }
}
