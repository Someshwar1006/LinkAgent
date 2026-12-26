//! The links that the owner sent from a phone, for programs that need only those and not the whole conversation.
use linkagent_core::chat::Line;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Serialize, PartialEq)]
pub struct Link {
    pub at: i64,
    pub time: String,
    pub url: String,
    pub from: String,
}

/// "2h", "3d", seconds since 1970, or a time such as 2026-12-26T18:00:00+05:30.
pub fn since(text: &str, now: i64) -> Result<i64, String> {
    let unit = |n: &str, by: i64| n.parse::<i64>().ok().filter(|n| *n >= 0).and_then(|n| n.checked_mul(by)).map(|s| now.saturating_sub(s));
    let t = match text.char_indices().last() {
        Some((i, 'm')) => unit(&text[..i], 60),
        Some((i, 'h')) => unit(&text[..i], 3600),
        Some((i, 'd')) => unit(&text[..i], 86400),
        _ => text.parse().ok(),
    };
    t.or_else(|| text.parse::<jiff::Timestamp>().ok().map(|t| t.as_second()))
        .ok_or_else(|| format!("\"{text}\" is no time. Use 2h, 3d, seconds since 1970, or 2026-12-26T18:00:00+05:30."))
}

/// From the saved conversation, the newest last.
pub fn list(chat: &str, since: i64) -> Vec<Link> {
    let mut last: HashMap<String, Line> = HashMap::new();
    for l in chat.lines().filter_map(|l| serde_json::from_str::<Line>(l).ok()) {
        last.insert(l.id.clone(), l);
    }
    // What was written on the laptop itself was not shared from a phone.
    let mut l: Vec<Line> = last.into_values().filter(|l| l.me && l.at >= since && !l.from.is_empty() && l.from != "Laptop").collect();
    l.sort_by(|a, b| (a.at, a.rev).cmp(&(b.at, b.rev)));
    let mut out = Vec::new();
    for l in l {
        let time = jiff::Timestamp::from_second(l.at).map(|t| t.to_zoned(jiff::tz::TimeZone::system()).strftime("%Y-%m-%dT%H:%M:%S%:z").to_string()).unwrap_or_default();
        for w in l.text.split_whitespace() {
            let Some(i) = w.find("https://").or_else(|| w.find("http://")) else { continue };
            let url = w[i..].trim_end_matches(['.', ',', ')', ']', '>', '"', '\'', '!', ';']);
            if url.len() > 10 {
                out.push(Link { at: l.at, time: time.clone(), url: url.into(), from: l.from.clone() });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_links_from_a_phone() {
        let chat = r#"{"id":"b","at":200,"me":true,"from":"Pixel","text":"look (https://a.example/reel/1/?x=2). and http://b.example/2"}
{"id":"a","at":100,"me":true,"from":"Pixel","text":"https://old.example/"}
{"id":"c","at":210,"me":true,"from":"Pixel","text":"my secret plan"}
{"id":"d","at":220,"me":true,"from":"Laptop","text":"https://laptop.example/"}
{"id":"e","at":230,"from":"Claude","text":"https://claude.example/"}
broken
{"id":"b","rev":9,"at":200,"me":true,"from":"Pixel","text":"look (https://a.example/reel/1/?x=2). and http://b.example/2"}"#;
        let urls = |s| list(chat, s).into_iter().map(|l| l.url).collect::<Vec<_>>();
        assert_eq!(urls(0), ["https://old.example/", "https://a.example/reel/1/?x=2", "http://b.example/2"]);
        assert_eq!(urls(150).len(), 2);
        assert_eq!(list(chat, 150)[0].from, "Pixel");
    }

    #[test]
    fn times() {
        assert_eq!(since("2h", 10_000), Ok(2800));
        assert_eq!(since("1d", 100_000), Ok(13_600));
        assert_eq!(since("1700000000", 0), Ok(1_700_000_000));
        assert_eq!(since("1970-01-01T01:00:00+01:00", 0), Ok(0));
        assert!(since("yesterday", 0).is_err() && since("h", 0).is_err() && since("", 0).is_err());
    }
}
