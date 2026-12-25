//! What the programs on this laptop announce, for the page in the phone's app. Kept in memory only, because it may be private.
use crate::lan::Msg;
use futures_util::StreamExt;
use linkagent_core::chat::{Notice, Notices};
use std::collections::{HashMap, VecDeque};
use std::time::Duration;
use tokio::sync::mpsc;
use zbus::{message::Type, zvariant::Value, MatchRule, MessageStream};

/// How many are kept.
const KEEP: usize = 40;
/// Some programs write the same one again for every step of something.
const SAME: i64 = 600;

#[derive(Default)]
pub struct List {
    all: VecDeque<Notice>,
    cleared: u64,
}

impl List {
    /// `rev` is the number of this change.
    pub fn add(&mut self, mut n: Notice, replaces: bool, rev: u64) {
        let same = |o: &Notice| o.app == n.app && n.at - o.at < SAME && (o.title == n.title && (replaces || o.text == n.text));
        n.id = match self.all.iter().rposition(same) {
            Some(i) => self.all.remove(i).map_or(rev, |o| o.id),
            None => rev,
        };
        n.rev = rev;
        self.all.push_back(n);
        if self.all.len() > KEEP {
            self.all.pop_front();
        }
    }

    pub fn clear(&mut self, rev: u64) {
        self.all.clear();
        self.cleared = rev;
    }

    /// What changed after `since`. None if nothing did.
    pub fn since(&self, since: u64) -> Option<Notices> {
        let whole = since == 0 || self.cleared > since;
        let list: Vec<Notice> = self.all.iter().filter(|n| whole || n.rev > since).cloned().collect();
        // An empty list after a restart is no reason to forget what the phone still has.
        (!list.is_empty() || self.cleared > since).then_some(Notices { whole: whole && self.cleared > 0, list })
    }

    pub fn say(&self) -> String {
        if self.all.is_empty() {
            return "No notifications on the laptop.".into();
        }
        let one = |n: &Notice| format!("{}: {}{}", n.app, n.title, if n.text.is_empty() { String::new() } else { format!(". {}", cut(&n.text, 90)) });
        let mut l: Vec<String> = self.all.iter().rev().take(6).map(one).collect();
        if self.all.len() > 6 {
            l.push(format!("And {} more, in the app under the bell.", self.all.len() - 6));
        }
        l.join("\n")
    }
}

fn cut(s: &str, most: usize) -> String {
    match s.char_indices().nth(most) {
        Some((i, _)) => format!("{}…", s[..i].trim_end()),
        None => s.into(),
    }
}

/// Programs may write a little HTML into the text.
fn plain(s: &str) -> String {
    let (mut out, mut rest) = (String::new(), s);
    while let Some(i) = rest.find('<') {
        out += &rest[..i];
        let tag = &rest[i + 1..];
        let known = |t: &str| matches!(t.trim_start_matches('/').split([' ', '/']).next().unwrap_or("").to_ascii_lowercase().as_str(), "b" | "i" | "u" | "a" | "br" | "img" | "p" | "font" | "html" | "qt");
        match tag.find('>').filter(|e| known(&tag[..*e])) {
            Some(e) => {
                if tag[..e].starts_with("br") || tag[..e].starts_with("/p") {
                    out.push('\n');
                }
                rest = &tag[e + 1..];
            }
            None => {
                out.push('<');
                rest = tag;
            }
        }
    }
    out += rest;
    for (a, b) in [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&#39;", "'"), ("&nbsp;", " "), ("&amp;", "&")] {
        out = out.replace(a, b);
    }
    out.trim().to_string()
}

type Notify<'a> = (String, u32, String, String, String, Vec<String>, HashMap<String, Value<'a>>, i32);

/// The notification, and whether it takes the place of an earlier one. None for what the phone knows already.
fn read(app: &str, title: &str, text: &str, hints: &HashMap<String, Value>, at: i64) -> Option<Notice> {
    let entry = match hints.get("desktop-entry") {
        Some(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    };
    // KDE Connect shows what is on the phone.
    if entry.contains("kdeconnect") || app.eq_ignore_ascii_case("kde connect") {
        return None;
    }
    let app = if app.is_empty() || app == "notify-send" { entry.rsplit('.').next().unwrap_or("").to_string() } else { app.to_string() };
    let (title, text) = (plain(title), plain(text));
    if title.is_empty() && text.is_empty() {
        return None;
    }
    let app = if app.is_empty() { "Laptop".into() } else { cut(&app, 40) };
    Some(Notice { id: 0, rev: 0, at, app, title: cut(&title, 120), text: cut(&text, 400) })
}

/// Listens as long as the agent runs. A listener can say nothing on the bus, so it has a connection of its own.
pub async fn watch(tx: mpsc::Sender<Msg>) {
    loop {
        let go = async {
            let bus = crate::exec::connect(false).await?;
            let rule = MatchRule::builder().msg_type(Type::MethodCall).interface("org.freedesktop.Notifications")?.member("Notify")?.build();
            zbus::fdo::MonitoringProxy::new(&bus).await?.become_monitor(&[rule], 0).await?;
            let mut s = MessageStream::from(bus);
            while let Some(m) = s.next().await {
                let m = m?;
                let h = m.header();
                if h.member().is_none_or(|n| n.as_str() != "Notify") {
                    continue;
                }
                let from = h.sender().map(|s| s.to_string()).unwrap_or_default();
                let body = m.body();
                let Ok((app, old, _, title, text, _, hints, _)) = body.deserialize::<Notify>() else { continue };
                let at = jiff::Timestamp::now().as_second();
                if let Some(n) = read(&app, &title, &text, &hints, at) {
                    if tx.send(Msg::Notice(from, n, old != 0)).await.is_err() {
                        return Ok(());
                    }
                }
            }
            Ok::<_, zbus::Error>(())
        };
        if let Err(e) = go.await {
            eprintln!("notifications: {e}");
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(app: &str, title: &str, text: &str, at: i64) -> Notice {
        read(app, title, text, &HashMap::new(), at).unwrap()
    }

    #[test]
    fn reads_what_programs_write() {
        assert_eq!(plain("<b>Hi</b> &lt;3 &amp;amp; a < b<br/>x"), "Hi <3 &amp; a < b\nx");
        let hints = HashMap::from([("desktop-entry".to_string(), Value::from("org.kde.kdeconnect.daemon"))]);
        assert!(read("WhatsApp", "Mum", "hi", &hints, 1).is_none());
        assert!(read("x", "", " ", &HashMap::new(), 1).is_none());
        assert_eq!(n("", "Done", &"ä".repeat(900), 1).text.chars().count(), 401);
        assert_eq!(n("", "Done", "", 1).app, "Laptop");
    }

    #[test]
    fn sends_only_what_is_new() {
        let mut l = List::default();
        assert!(l.since(0).is_none());
        l.add(n("Firefox", "Download", "a.zip", 100), false, 5);
        l.add(n("Steam", "Update", "10%", 100), false, 6);
        l.add(n("Steam", "Update", "20%", 160), true, 7);
        let s = l.since(5).unwrap();
        assert!(!s.whole);
        assert_eq!(s.list.iter().map(|n| (n.id, n.rev, n.text.as_str())).collect::<Vec<_>>(), [(6, 7, "20%")]);
        assert!(l.since(7).is_none());
        l.clear(8);
        assert_eq!(l.since(7), Some(Notices { whole: true, list: Vec::new() }));
        assert!(l.since(8).is_none());
        for i in 0..60 {
            l.add(n("A", &i.to_string(), "", 1000 + i), false, 9 + i as u64);
        }
        assert_eq!(l.since(0).unwrap().list.len(), KEEP);
        assert!(l.say().contains("And 34 more"));
    }
}
