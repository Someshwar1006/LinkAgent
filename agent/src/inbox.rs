//! What the phone's messages and mails are about. They come as notifications, are read by the rules in
//! `linkagent_core::insight`, and stay on this laptop: the words for three days, sums of money for forty.
use jiff::{ToSpan, Zoned};
use linkagent_core::insight::{self, Fact, Money, Trip};
use linkagent_core::intent::{Look, Span};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

const DAY: i64 = 86_400;
const WORDS: i64 = 3 * DAY;
const SUMS: i64 = 40 * DAY;
const MOST: usize = 400;
/// The same payment is told by the bank and by the app that made it.
const TWICE: i64 = 900;
/// Somebody important waits this long before there is a nudge.
const PATIENCE: i64 = 2 * 3600;

/// Messages of one notification: a person, a group, or a mail.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Talk {
    id: String,
    /// The app's package, and its name.
    app: String,
    name: String,
    who: String,
    /// It can be answered.
    reply: bool,
    said: Vec<(i64, String)>,
    gone: bool,
    /// Since when somebody waits for an answer.
    asks: Option<i64>,
    nudged: bool,
    advert: bool,
}

impl Talk {
    fn last(&self) -> i64 {
        self.said.last().map_or(0, |s| s.0)
    }
    fn words(&self) -> &str {
        self.said.last().map_or("", |s| s.1.as_str())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Paid {
    at: i64,
    money: Money,
    /// Away from the user.
    out: bool,
    who: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Pack {
    at: i64,
    shop: String,
    what: String,
    trip: Trip,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Bill {
    at: i64,
    from: String,
    money: Option<Money>,
    by: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    talks: Vec<Talk>,
    money: Vec<Paid>,
    packs: Vec<Pack>,
    bills: Vec<Bill>,
    /// On how many days somebody wrote, and the last of them.
    people: BTreeMap<String, (u32, i64)>,
    /// Chosen by the user: true is important, false is not.
    chosen: BTreeMap<String, bool>,
    /// When the user last asked what is new.
    looked: i64,
    /// The day of the last morning overview.
    brief: String,
    /// The phone has shared a notification before.
    ever: bool,
}

pub struct Inbox {
    path: PathBuf,
    kept: Kept,
    dirty: bool,
}

/// A long conversation that could be told in a sentence.
#[derive(Debug, Clone, PartialEq)]
pub struct Long {
    pub who: String,
    pub text: String,
}

fn cut(s: &str, n: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= n {
        return s;
    }
    format!("{}…", s.chars().take(n - 1).collect::<String>().trim_end())
}

fn ago(secs: i64) -> String {
    match secs {
        ..120 => "just now".into(),
        s if s < 5400 => format!("{} min ago", s / 60),
        s if s < 36 * 3600 => format!("{} h ago", (s + 1800) / 3600),
        s => format!("{} days ago", (s + DAY / 2) / DAY),
    }
}

fn many(n: usize, one: &str, more: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {more}") }
}

/// Family counts as important without being chosen.
const CLOSE: [&str; 24] = [
    "mum", "mom", "mummy", "mommy", "maa", "ma", "mother", "amma", "dad", "daddy", "papa", "father", "appa", "nanna", "baba", "wife", "husband",
    "bhai", "bro", "brother", "didi", "sister", "akka", "anna",
];

fn sums(l: &[&Paid]) -> String {
    let mut by: BTreeMap<&str, i64> = BTreeMap::new();
    for p in l {
        *by.entry(p.money.cur.as_str()).or_default() += p.money.cents;
    }
    by.into_iter().map(|(cur, cents)| Money { cents, cur: cur.into() }.to_string()).collect::<Vec<_>>().join(" and ")
}

/// From when until when, and what that is called.
fn span(s: Span, now: &Zoned) -> (i64, i64, &'static str) {
    let day = now.start_of_day().unwrap_or_else(|_| now.clone());
    let back = |d: &Zoned, n: i32| d.checked_sub(n.days()).unwrap_or_else(|_| d.clone());
    let week = back(&day, now.weekday().to_monday_zero_offset().into());
    let month = back(&day, i32::from(now.day()) - 1);
    let end = now.timestamp().as_second() + 1;
    let t = |z: &Zoned| z.timestamp().as_second();
    match s {
        Span::Today => (t(&day), end, "today"),
        Span::Yesterday => (t(&back(&day, 1)), t(&day), "yesterday"),
        Span::Week => (t(&week), end, "this week"),
        Span::LastWeek => (t(&back(&week, 7)), t(&week), "last week"),
        Span::Month => (t(&month), end, "this month"),
        Span::LastMonth => (t(&month.checked_sub(1.month()).unwrap_or_else(|_| month.clone())), t(&month), "last month"),
    }
}

impl Inbox {
    pub fn load(path: PathBuf) -> Inbox {
        let kept = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Inbox { path, kept, dirty: false }
    }

    pub fn save(&mut self) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        let r = serde_json::to_vec(&self.kept).map_err(Into::into).and_then(|b| crate::paths::replace(&self.path, &b));
        if let Err(e) = r {
            eprintln!("messages: {e}");
        }
    }

    fn tidy(&mut self, now: i64) {
        let k = &mut self.kept;
        k.talks.retain(|t| t.last() > now - WORDS);
        let more = k.talks.len().saturating_sub(MOST);
        k.talks.drain(..more);
        k.money.retain(|m| m.at > now - SUMS);
        k.packs.retain(|p| p.at > now - if p.trip == Trip::Delivered { 2 * DAY } else { 14 * DAY });
        k.bills.retain(|b| b.at > now - 20 * DAY);
        k.people.retain(|_, p| p.1 > now - 30 * DAY);
        self.dirty = true;
    }

    /// A notification of the phone. One with a one-time code never gets here.
    #[allow(clippy::too_many_arguments)]
    pub fn take(&mut self, id: &str, app: &str, name: &str, title: &str, text: &str, reply: bool, now: i64) {
        self.tidy(now);
        self.kept.ever = true;
        let facts = insight::read(title, text, reply);
        let who = if title.is_empty() { name } else { title };
        for f in &facts {
            match f {
                Fact::Spent { money, to: who } | Fact::Got { money, from: who } => {
                    let out = matches!(f, Fact::Spent { .. });
                    let same = |p: &&mut Paid| p.money == *money && p.out == out && (now - p.at).abs() < TWICE;
                    match self.kept.money.iter_mut().rev().find(same) {
                        // The second one may know the name.
                        Some(p) if p.who.is_empty() => p.who.clone_from(who),
                        Some(_) => {}
                        None => self.kept.money.push(Paid { at: now, money: money.clone(), out, who: who.clone() }),
                    }
                }
                Fact::Due { money, by } => {
                    self.kept.bills.retain(|b| b.from != name || b.money != *money);
                    self.kept.bills.push(Bill { at: now, from: if name == "Messages" { who.into() } else { name.into() }, money: money.clone(), by: by.clone() });
                }
                Fact::Parcel { trip } => {
                    // Later news of the same shop take the place of earlier ones that are not done yet.
                    let shop = if matches!(name, "Messages" | "Gmail") { who } else { name };
                    if let Some(i) = self.kept.packs.iter().rposition(|p| p.shop == shop && p.trip != Trip::Delivered) {
                        self.kept.packs.remove(i);
                    }
                    self.kept.packs.push(Pack { at: now, shop: shop.into(), what: cut(text, 80), trip: *trip });
                }
                Fact::Asks | Fact::Advert => {}
            }
        }
        // A paid bill is no news any more.
        if let Some(Fact::Spent { money, .. }) = facts.first() {
            self.kept.bills.retain(|b| b.money.as_ref() != Some(money));
        }
        if reply {
            let p = self.kept.people.entry(who.into()).or_insert((0, 0));
            if now / DAY != p.1 / DAY {
                p.0 += 1;
            }
            p.1 = now;
        }
        let i = self.kept.talks.iter().position(|t| t.id == id);
        let mut t = i.map(|i| self.kept.talks.remove(i)).unwrap_or_default();
        if t.gone {
            t.said.clear();
        }
        t.said.push((now, text.chars().take(600).collect()));
        let more = t.said.len().saturating_sub(30);
        t.said.drain(..more);
        t.asks = if facts.contains(&Fact::Asks) { Some(now) } else { t.asks.filter(|_| !t.gone) };
        (t.id, t.app, t.name, t.who) = (id.into(), app.into(), name.into(), who.into());
        (t.reply, t.gone, t.nudged, t.advert) = (reply, false, false, facts.contains(&Fact::Advert));
        self.kept.talks.push(t);
    }

    /// The same words of the same person under another number: the app on the phone has started again. Says the old number.
    pub fn same(&mut self, id: &str, app: &str, who: &str, text: &str) -> Option<String> {
        let text: String = text.chars().take(600).collect();
        let t = self.kept.talks.iter_mut().rev().find(|t| t.id != id && !t.gone && t.app == app && t.who == who && t.words() == text)?;
        self.dirty = true;
        Some(std::mem::replace(&mut t.id, id.into()))
    }

    /// It was read on the phone, or answered. Either way nobody has to be reminded of it.
    pub fn gone(&mut self, id: &str) {
        if let Some(t) = self.kept.talks.iter_mut().find(|t| t.id == id) {
            (t.gone, t.asks) = (true, None);
            self.dirty = true;
        }
    }

    fn waits(&self) -> Vec<&Talk> {
        let mut l: Vec<&Talk> = self.kept.talks.iter().filter(|t| t.asks.is_some() && !t.gone).collect();
        l.sort_by_key(|t| (!self.close(&t.who), std::cmp::Reverse(t.last())));
        l
    }

    /// Whether somebody matters: chosen, family, or somebody who writes on most days.
    fn close(&self, who: &str) -> bool {
        let low = who.to_lowercase();
        if let Some(b) = self.kept.chosen.iter().find(|(n, _)| low.split_whitespace().any(|w| w == n.as_str()) || low == **n).map(|(_, b)| *b) {
            return b;
        }
        low.split(|c: char| !c.is_alphabetic()).any(|w| CLOSE.contains(&w)) || self.kept.people.get(who).is_some_and(|p| p.0 >= 5)
    }

    fn waiting(&self, now: i64) -> String {
        let l = self.waits();
        if l.is_empty() {
            return "Nobody is waiting for an answer, as far as the notifications on your phone show.".into();
        }
        let one = |t: &&Talk| format!("• {}: {} ({}, {})", t.who, cut(t.words(), 110), t.name, ago(now - t.last()));
        let head = if l.len() == 1 { "One waits for an answer:".to_string() } else { format!("{} wait for an answer:", l.len()) };
        format!("{head}\n{}", l.iter().take(8).map(one).collect::<Vec<_>>().join("\n"))
    }

    /// What is new since the user last asked, at most a day.
    /// How many chats have something new since the user last asked, and in which apps. Nothing of what they say.
    pub fn fresh(&self, now: i64) -> (usize, Vec<String>) {
        let since = self.kept.looked.max(now - DAY);
        let new: Vec<&Talk> = self.kept.talks.iter().filter(|t| t.reply && !t.gone && !t.advert && t.last() > since).collect();
        let mut apps: Vec<String> = new.iter().map(|t| t.name.clone()).filter(|n| !n.is_empty()).collect();
        apps.sort();
        apps.dedup();
        apps.truncate(3);
        (new.len(), apps)
    }

    fn missed(&mut self, now: i64) -> (String, Vec<Long>) {
        let since = self.kept.looked.max(now - DAY);
        // Asked twice within a few minutes, it tells the same again.
        let since = if now - since < 600 { now - DAY } else { since };
        let new: Vec<&Talk> = self.kept.talks.iter().filter(|t| t.last() > since && !t.gone).collect();
        let (ads, new): (Vec<&Talk>, Vec<&Talk>) = new.into_iter().partition(|t| t.advert);
        let waits: Vec<&Talk> = self.waits().into_iter().filter(|t| t.last() > since).collect();
        let mut out = Vec::new();
        if !waits.is_empty() {
            out.push(if waits.len() == 1 { "Waits for your answer:".into() } else { "Wait for your answer:".to_string() });
            out.extend(waits.iter().take(6).map(|t| format!("• {}: {} ({})", t.who, cut(t.words(), 110), ago(now - t.last()))));
        }
        let people: Vec<&&Talk> = new.iter().filter(|t| t.reply && t.asks.is_none()).collect();
        if !people.is_empty() {
            out.push("From people:".into());
            for t in people.iter().rev().take(6) {
                let n = t.said.len();
                out.push(format!("• {}{}: {}", t.who, if n > 1 { format!(" ({n})") } else { String::new() }, cut(t.words(), 90)));
            }
        }
        let recent = |at: i64| at > since;
        let spent: Vec<&Paid> = self.kept.money.iter().filter(|m| recent(m.at) && m.out).collect();
        let got: Vec<&Paid> = self.kept.money.iter().filter(|m| recent(m.at) && !m.out).collect();
        if !spent.is_empty() {
            out.push(format!("Spent: {}{}", sums(&spent), if spent.len() == 1 && !spent[0].who.is_empty() { format!(", {}", spent[0].who) } else { String::new() }));
        }
        if !got.is_empty() {
            out.push(format!("Received: {}", sums(&got)));
        }
        out.extend(self.kept.packs.iter().filter(|p| recent(p.at)).map(|p| format!("{} parcel {}", p.shop, p.trip.say())));
        out.extend(self.kept.bills.iter().filter(|b| recent(b.at)).map(bill));
        // Mails and everything else that is none of the above.
        let told = |t: &&&Talk| !t.reply && insight::read(&t.who, t.words(), false).is_empty();
        let rest: Vec<&&Talk> = new.iter().filter(told).collect();
        if !rest.is_empty() {
            out.push("Also:".into());
            out.extend(rest.iter().rev().take(5).map(|t| format!("• {}: {}", t.name, cut(&if t.who == t.name { t.words().to_string() } else { format!("{}. {}", t.who, t.words()) }, 90))));
            if rest.len() > 5 {
                out.push(format!("and {} more", rest.len() - 5));
            }
        }
        if !ads.is_empty() {
            out.push(format!("{} left out.", many(ads.len(), "advert", "adverts")));
        }
        let long = |t: &&&Talk| t.said.len() >= 4 || t.said.iter().map(|s| s.1.len()).sum::<usize>() > 320;
        let longs = new.iter().filter(long).rev().take(3).map(|t| Long { who: t.who.clone(), text: t.said.iter().map(|s| s.1.as_str()).collect::<Vec<_>>().join("\n") }).collect();
        self.kept.looked = now;
        self.dirty = true;
        if out.is_empty() {
            return ("Nothing new. Your phone had no messages, mails or payments since you last looked.".into(), Vec::new());
        }
        (out.join("\n"), longs)
    }

    fn spent(&self, s: Span, now: &Zoned) -> String {
        let (from, to, name) = span(s, now);
        let all: Vec<&Paid> = self.kept.money.iter().filter(|m| (from..to).contains(&m.at)).collect();
        let (out, got): (Vec<&Paid>, Vec<&Paid>) = all.into_iter().partition(|m| m.out);
        if out.is_empty() && got.is_empty() {
            return format!("I saw no payments {name}. I count what your bank and payment apps announce on the phone, from the day you switched that on.");
        }
        let mut l = vec![if out.is_empty() { format!("Nothing spent {name}.") } else { format!("Spent {name}: {} in {}", sums(&out), many(out.len(), "payment", "payments")) }];
        let mut by: BTreeMap<(&str, &str), i64> = BTreeMap::new();
        for p in &out {
            *by.entry((if p.who.is_empty() { "Other" } else { &p.who }, &p.money.cur)).or_default() += p.money.cents;
        }
        let mut by: Vec<_> = by.into_iter().collect();
        by.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        l.extend(by.iter().take(6).map(|((who, cur), cents)| format!("• {who}: {}", Money { cents: *cents, cur: cur.to_string() })));
        if !got.is_empty() {
            l.push(format!("Received: {}", sums(&got)));
        }
        l.join("\n")
    }

    fn parcels(&self, now: i64) -> String {
        if self.kept.packs.is_empty() {
            return "I saw nothing about parcels on your phone.".into();
        }
        self.kept.packs.iter().rev().take(8).map(|p| format!("• {} {} ({})\n  {}", p.shop, p.trip.say(), ago(now - p.at), p.what)).collect::<Vec<_>>().join("\n")
    }

    fn bills(&self) -> String {
        if self.kept.bills.is_empty() {
            return "I saw no open bills on your phone.".into();
        }
        self.kept.bills.iter().rev().take(8).map(|b| format!("• {}", bill(b))).collect::<Vec<_>>().join("\n")
    }

    fn from(&self, who: &str, now: i64) -> String {
        let low = who.to_lowercase();
        let l: Vec<&Talk> = self.kept.talks.iter().filter(|t| t.who.to_lowercase().contains(&low) || t.name.to_lowercase() == low).collect();
        let Some(t) = l.last() else {
            // Not who, but what: "what 199".
            let flat = |s: &str| s.to_lowercase().replace(',', "");
            let said = self.kept.talks.iter().rev().flat_map(|t| t.said.iter().rev().filter(|s| flat(&s.1).contains(&flat(who))).map(move |s| format!("• {}, {}: {}", t.who, t.name, cut(&s.1, 300))));
            let l: Vec<String> = said.take(5).collect();
            return if l.is_empty() { format!("I have no messages from {who} of the last three days, and none that says so.") } else { l.join("\n") };
        };
        let said = t.said.iter().rev().take(8).rev().map(|s| format!("• {}", cut(&s.1, 200))).collect::<Vec<_>>().join("\n");
        format!("{}, {} ({}):\n{said}", t.who, t.name, ago(now - t.last()))
    }

    /// What came in one app, or in any app for mail, who from and when.
    fn app(&self, name: &str, now: i64) -> String {
        const MAIL: &[&str] = &["gmail", "outlook", "mail", "email", "yahoo mail", "proton mail", "samsung email", "spark"];
        let low = name.to_lowercase();
        let mail = low == "mail";
        let fits = |t: &&Talk| {
            let n = t.name.to_lowercase();
            if mail { MAIL.contains(&n.as_str()) } else { n.contains(&low) }
        };
        let l: Vec<&Talk> = self.kept.talks.iter().rev().filter(fits).take(8).collect();
        let what = if mail { "mail".into() } else { format!("message in {name}") };
        if l.is_empty() {
            return format!("No {what} came in the last three days, as far as your phone's notifications tell.");
        }
        let one = |t: &&Talk| format!("\u{2022} {}: {} ({})", t.who, cut(t.words(), 140), ago(now - t.last()));
        l.iter().map(one).collect::<Vec<_>>().join("\n")
    }

    pub fn look(&mut self, what: Look, now: &Zoned) -> (String, Vec<Long>) {
        let at = now.timestamp().as_second();
        self.tidy(at);
        if !self.kept.ever && what.harmless() && what != Look::Brief {
            let how = "I know your messages, mails and payments from the notifications on your phone. Switch that on in the app: tap the gear, then \"Notifications on the laptop\". They stay on this laptop.";
            return (how.into(), Vec::new());
        }
        let text = match what {
            Look::Missed => return self.missed(at),
            Look::Waiting => self.waiting(at),
            Look::Spent(s) => self.spent(s, now),
            Look::Parcels => self.parcels(at),
            Look::Bills => self.bills(),
            Look::Brief => self.brief(now, Vec::new(), true).unwrap_or_default(),
            Look::Short(who) => {
                let low = who.to_lowercase();
                let t = self.kept.talks.iter().rev().find(|t| t.who.to_lowercase().contains(&low));
                let long = t.filter(|t| t.words().len() > 160 || t.said.len() > 2);
                let long = long.map(|t| Long { who: t.who.clone(), text: t.said.iter().map(|s| s.1.as_str()).collect::<Vec<_>>().join("\n") });
                return (self.from(&who, at), long.into_iter().collect());
            }
            Look::From(who) => self.from(&who, at),
            Look::App(name) => self.app(&name, at),
            Look::Important(who, yes) => {
                self.kept.chosen.insert(who.to_lowercase(), yes);
                if yes { format!("Okay. I remind you when {who} waits for an answer.") } else { format!("Okay, no reminders about {who}.") }
            }
            Look::Clear => {
                let chosen = std::mem::take(&mut self.kept.chosen);
                self.kept = Kept { chosen, ever: true, ..Default::default() };
                "I forgot all messages, payments and parcels.".into()
            }
        };
        (text, Vec::new())
    }

    /// The overview for the morning, once a day. `more` is what belongs to it from elsewhere, such as reminders.
    pub fn brief(&mut self, now: &Zoned, more: Vec<String>, asked: bool) -> Option<String> {
        let (at, today) = (now.timestamp().as_second(), now.date().to_string());
        if !asked && self.kept.brief == today {
            return None;
        }
        self.kept.brief = today;
        self.dirty = true;
        self.tidy(at);
        let mut l = more;
        let waits = self.waits();
        if !waits.is_empty() {
            let names: Vec<&str> = waits.iter().take(4).map(|t| t.who.as_str()).collect();
            l.push(format!("Waiting for an answer: {}", names.join(", ")));
        }
        l.extend(self.kept.packs.iter().filter(|p| matches!(p.trip, Trip::Out | Trip::Late | Trip::Shipped) && p.at > at - 3 * DAY).map(|p| {
            // "Comes today" was said yesterday.
            if p.trip == Trip::Out && p.at < at - DAY / 2 { format!("{} parcel should have come yesterday", p.shop) } else { format!("{} parcel {}", p.shop, p.trip.say()) }
        }));
        l.extend(self.kept.bills.iter().map(bill));
        if now.weekday() == jiff::civil::Weekday::Monday {
            let (from, to, _) = span(Span::LastWeek, now);
            let out: Vec<&Paid> = self.kept.money.iter().filter(|m| m.out && (from..to).contains(&m.at)).collect();
            if !out.is_empty() {
                l.push(format!("Spent last week: {}", sums(&out)));
            }
        }
        if l.is_empty() {
            return asked.then(|| "Nothing is planned for today, and nobody is waiting for an answer.".into());
        }
        let hello = if now.hour() < 12 { "Good morning." } else { "Today:" };
        Some(format!("{hello}\n{}", l.iter().map(|x| format!("• {x}")).collect::<Vec<_>>().join("\n")))
    }

    /// Somebody important has waited long enough. Each message is mentioned once, and not at night.
    pub fn nudge(&mut self, now: &Zoned) -> Option<(String, String)> {
        let at = now.timestamp().as_second();
        if !(9..22).contains(&now.hour()) {
            return None;
        }
        let who = self.waits().into_iter().find(|t| !t.nudged && self.close(&t.who) && t.asks.is_some_and(|a| at - a > PATIENCE && at - a < DAY)).map(|t| t.id.clone())?;
        let t = self.kept.talks.iter_mut().find(|t| t.id == who)?;
        t.nudged = true;
        self.dirty = true;
        Some((format!("{} still waits for an answer", t.who), format!("{} ({}, {})", cut(t.words(), 140), t.name, ago(at - t.last()))))
    }

    /// Everybody who can be answered right now, the newest first, and in which app.
    pub fn people(&self) -> Vec<(String, String)> {
        self.kept.talks.iter().rev().filter(|t| t.reply && !t.gone).map(|t| (t.who.clone(), t.name.clone())).collect()
    }

    /// The newest conversation with somebody that can be answered through its notification: id, name and app.
    pub fn answerable(&self, who: &str) -> Option<(String, String, String)> {
        let low = who.to_lowercase();
        let fits = |t: &&Talk| t.reply && !t.gone && (t.who.to_lowercase() == low || t.who.to_lowercase().split_whitespace().any(|w| w == low));
        self.kept.talks.iter().rev().find(fits).map(|t| (t.id.clone(), t.who.clone(), t.name.clone()))
    }
}

fn bill(b: &Bill) -> String {
    let what = b.money.as_ref().map_or("something".into(), |m| m.to_string());
    if b.by.is_empty() { format!("{}: {what} is due", b.from) } else { format!("{}: {what} is due {}", b.from, if b.by.starts_with(|c: char| c.is_ascii_digit()) { format!("on {}", b.by) } else { b.by.clone() }) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> Zoned {
        s.parse().unwrap()
    }

    #[test]
    fn known_messages_are_not_new() {
        let mut i = Inbox::load("/nonexistent/inbox.json".into());
        i.take("w1", "com.whatsapp", "WhatsApp", "Mum", "Reached?", true, 100);
        // The phone's app started again and gives every notification a new number.
        assert_eq!(i.same("w9", "com.whatsapp", "Mum", "Reached?").as_deref(), Some("w1"));
        assert_eq!(i.same("w9", "com.whatsapp", "Mum", "Reached?"), None);
        // Other words, or somebody else, are new.
        assert_eq!(i.same("w10", "com.whatsapp", "Mum", "Hello?"), None);
        assert_eq!(i.same("w10", "com.whatsapp", "Ravi", "Reached?"), None);
        i.gone("w9");
        assert_eq!(i.same("w11", "com.whatsapp", "Mum", "Reached?"), None);
    }

    #[test]
    fn a_day_with_a_phone() {
        let mut i = Inbox::load("/nonexistent/inbox.json".into());
        // A Friday.
        let start = at("2026-12-25T09:00:00+05:30[Asia/Kolkata]");
        let t = start.timestamp().as_second();
        i.take("w1", "com.whatsapp", "WhatsApp", "Mum", "Reached?", true, t);
        i.take("w2", "com.whatsapp", "WhatsApp", "Ravi", "haha nice", true, t + 5);
        i.take("s1", "sms", "Messages", "VM-HDFCBK", "Rs.450.00 debited from a/c XX1234 on 25-12-26 to VPA swiggy@icici", false, t + 10);
        i.take("g1", "gpay", "Google Pay", "Google Pay", "You paid ₹450 to Swiggy", false, t + 20);
        i.take("a1", "amzn", "Amazon", "Out for delivery", "Your package arrives today", false, t + 30);
        i.take("b1", "sms", "Messages", "Airtel", "Your bill of Rs 589 is due on 28 Dec", false, t + 40);
        i.take("z1", "zomato", "Zomato", "Hungry?", "50% off on your next order!", false, t + 50);
        i.take("m1", "gmail", "Gmail", "HR, Brightline", "Interview moved to Tuesday 15:30", false, t + 60);
        let later = at("2026-12-25T11:30:00+05:30[Asia/Kolkata]");
        let (s, long) = i.look(Look::Missed, &later);
        for want in ["Waits for your answer:\n• Mum: Reached?", "• Ravi: haha nice", "Spent: Rs 450, Swiggy", "Amazon parcel comes today", "Airtel: Rs 589 is due on 28 Dec", "• Gmail: HR, Brightline. Interview moved", "1 advert left out."] {
            assert!(s.contains(want), "{want}\n---\n{s}");
        }
        assert!(long.is_empty());
        assert!(i.look(Look::Spent(Span::Week), &later).0.starts_with("Spent this week: Rs 450 in 1 payment\n• Swiggy: Rs 450"));
        // Mum has waited for two and a half hours. Once is enough.
        assert_eq!(i.nudge(&later).unwrap().0, "Mum still waits for an answer");
        assert!(i.nudge(&later).is_none());
        assert_eq!(i.answerable("mum").unwrap().0, "w1");
        i.gone("w1");
        assert!(i.look(Look::Waiting, &later).0.starts_with("Nobody") && i.answerable("mum").is_none());

        let monday = at("2026-12-28T10:00:00+05:30[Asia/Kolkata]");
        let b = i.brief(&monday, vec!["Dentist at 16:00".into()], false).unwrap();
        assert!(b.starts_with("Good morning.\n• Dentist at 16:00") && b.contains("Spent last week: Rs 450"), "{b}");
        assert!(i.brief(&monday, Vec::new(), false).is_none() && i.brief(&monday, Vec::new(), true).is_some());
        assert!(i.look(Look::From("ravi".into()), &monday).0.contains("no messages"), "words are gone after three days");
        assert!(i.look(Look::Spent(Span::LastWeek), &monday).0.contains("Rs 450"), "sums are not");
        // Paid: no longer open.
        i.take("s2", "sms", "Messages", "SBI", "Rs 589 debited from a/c X1 to Airtel", false, monday.timestamp().as_second());
        assert!(i.look(Look::Bills, &monday).0.contains("no open bills"));
        i.look(Look::Clear, &monday);
        assert!(i.look(Look::Spent(Span::Month), &monday).0.contains("no payments"));
    }

    #[test]
    fn long_talks_and_people() {
        let mut i = Inbox::load("/nonexistent/inbox.json".into());
        let now = at("2026-12-25T20:00:00+05:30[Asia/Kolkata]");
        let t = now.timestamp().as_second();
        for (n, s) in ["train is at 6:40", "who has the tickets?", "me", "bring id"].iter().enumerate() {
            i.take("g", "wa", "WhatsApp", "Trip", s, true, t - 100 + n as i64);
        }
        let (_, long) = i.look(Look::Missed, &now);
        assert_eq!(long, [Long { who: "Trip".into(), text: "train is at 6:40\nwho has the tickets?\nme\nbring id".into() }]);
        assert!(i.look(Look::Waiting, &now).0.contains("Trip"), "the question is still open");
        assert!(!i.close("Trip") && i.close("Papa ❤") && !i.close("Annabelle"));
        i.look(Look::Important("Trip".into(), true), &now);
        i.look(Look::Important("papa".into(), false), &now);
        assert!(i.close("Trip") && !i.close("Papa ❤"));
        let night = at("2026-12-25T23:30:00+05:30[Asia/Kolkata]");
        assert!(i.nudge(&night).is_none());
        assert!(i.look(Look::From("trip".into()), &night).0.contains("• bring id"));
    }
}
