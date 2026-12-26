//! Questions about messages, mails, money and parcels, and sending a message. "wat did i miss", "how much did i spend
//! this week", "any parcels", "who is waiting for a reply", "text mum I'm late".
use crate::intent::Action;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Span {
    Today,
    Yesterday,
    Week,
    LastWeek,
    Month,
    LastMonth,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Look {
    /// What is new since the last time.
    Missed,
    /// Who waits for an answer.
    Waiting,
    Spent(Span),
    Parcels,
    Bills,
    /// The last messages of somebody.
    From(String),
    /// What came in one app. "mail" is every app for mails.
    App(String),
    /// The same in a sentence.
    Short(String),
    /// Whether somebody matters enough for a reminder.
    Important(String, bool),
    /// Forget everything.
    Clear,
    /// The overview of the day.
    Brief,
}

impl Look {
    /// It changes nothing.
    pub fn harmless(&self) -> bool {
        !matches!(self, Look::Important(..) | Look::Clear)
    }
}

fn span(t: &[&str]) -> Span {
    let last = t.iter().any(|w| matches!(*w, "last" | "previous" | "past"));
    if t.contains(&"yesterday") {
        Span::Yesterday
    } else if t.iter().any(|w| matches!(*w, "month" | "monthly")) {
        if last { Span::LastMonth } else { Span::Month }
    } else if t.iter().any(|w| matches!(*w, "today" | "today's")) {
        Span::Today
    } else if last && t.contains(&"week") {
        Span::LastWeek
    } else {
        Span::Week
    }
}

const SMALL: [&str; 64] = [
    "what", "what's", "whats", "wat", "did", "do", "does", "i", "me", "my", "the", "a", "an", "any", "are", "is", "there", "have", "has", "got", "get", "new", "on",
    "in", "for", "of", "to", "from", "and", "show", "tell", "read", "check", "see", "give", "please", "now", "today", "all", "how", "much", "many", "when", "where",
    "will", "it", "am", "still", "phone", "phone's", "so", "far", "this", "that", "yet", "with", "about", "was", "were", "left", "list", "bro", "lol", "u",
];

fn only(t: &[&str], more: &[&str]) -> bool {
    t.iter().all(|w| SMALL.contains(w) || more.contains(w))
}

pub(crate) fn look(t: &[&str]) -> Option<Look> {
    let any = |l: &[&str]| t.iter().any(|w| l.contains(w));
    const MESSAGE: [&str; 20] = [
        "message", "messages", "msg", "msgs", "text", "texts", "mail", "mails", "email", "emails", "chat", "chats", "whatsapp", "inbox", "notification", "notifications",
        "notif", "notifs", "sms", "group",
    ];
    if any(&["brief", "briefing"]) && only(t, &["brief", "briefing", "morning", "daily", "day", "today's"]) || matches!(t, ["my", "day"] | ["good", "morning"] | ["how", "is" | "does", "my", "day", ..])
        || any(&["planned", "agenda", "schedule"]) && only(t, &["planned", "agenda", "schedule", "today's", "day"])
    {
        return Some(Look::Brief);
    }
    if any(&["spend", "spent", "spending", "expenses", "expense", "spendings"]) {
        let ok = only(t, &["spend", "spent", "spending", "expenses", "expense", "spendings", "money", "week", "month", "monthly", "weekly", "week's", "month's", "yesterday", "last", "previous", "past", "today's", "total", "whole"]);
        return ok.then(|| Look::Spent(span(t)));
    }
    if any(&["parcel", "parcels", "package", "packages", "delivery", "deliveries", "courier"]) || any(&["order", "orders"]) && any(&["where", "where's", "wheres", "track", "when", "any", "arrive", "arriving", "coming", "status"]) {
        let ok = only(t, &["parcel", "parcels", "package", "packages", "delivery", "deliveries", "courier", "order", "orders", "where's", "wheres", "track", "arrive", "arriving", "arrives", "arrived", "coming", "come", "comes", "status", "expected", "amazon", "flipkart", "way", "tomorrow", "week"]);
        return ok.then_some(Look::Parcels);
    }
    if any(&["bill", "bills", "dues"]) && only(t, &["bill", "bills", "due", "dues", "pay", "open", "unpaid", "which", "pending", "need", "should", "week", "month"]) {
        return Some(Look::Bills);
    }
    if any(&["waiting", "waits", "wait", "unanswered", "reply", "answer", "respond", "unreplied"]) && any(&["who", "who's", "whos", "whom", "anyone", "anybody", "somebody", "unanswered", "unreplied", "which"]) {
        let ok = only(t, &["waiting", "waits", "wait", "unanswered", "unreplied", "reply", "answer", "respond", "who", "who's", "whos", "whom", "anyone", "anybody", "somebody", "need", "needs", "should", "must", "haven't", "havent", "not", "replied", "answered", "back", "which", "else", "forgot", "forget", "message", "messages", "people", "be"]);
        return ok.then_some(Look::Waiting);
    }
    if any(&["forget", "delete", "clear", "erase"]) && any(&["messages", "payments", "spending", "chats"]) {
        return only(t, &["forget", "delete", "clear", "erase", "messages", "payments", "spending", "chats", "laptop", "everything", "saved"]).then_some(Look::Clear);
    }
    // "mum is important", "ravi is not important"
    if let [who @ .., "is" | "are", "important"] = t {
        return named(who).map(|w| Look::Important(w, true));
    }
    if let [who @ .., "is" | "are", "not", "important"] | [who @ .., "isn't" | "isnt" | "aren't", "important"] = t {
        return named(who).map(|w| Look::Important(w, false));
    }
    // "summarise the trip group", "messages from mum in short"
    let short = any(&["summarize", "summarise", "summary", "sum", "tldr", "short", "gist"]);
    let rest: Vec<&str> = t.iter().copied().filter(|w| !matches!(*w, "summarize" | "summarise" | "summary" | "sum" | "up" | "tldr" | "short" | "gist" | "in" | "of")).collect();
    let r = rest.as_slice();
    let of = r.iter().position(|w| *w == "from").filter(|i| {
        let kinds = ["messages", "message", "msgs", "msg", "texts", "text", "mails", "mail", "emails", "email", "last", "latest", "whatsapp", "chats", "chat", "notifications", "sms"];
        r[..*i].iter().any(|w| MESSAGE.contains(w)) && only(&r[..*i], &kinds)
    });
    let one = match r {
        _ if of.is_some() => named(&r[of.unwrap_or_default() + 1..]),
        ["what" | "wat", "did" | "does" | "has", who @ .., "say" | "said" | "write" | "wrote" | "written" | "send" | "sent" | "want" | "text" | "message"] => named(who),
        ["what", "did" | "does", who @ .., "say" | "write" | "want" | "send", "me" | "today" | "now"] => named(who),
        ["read" | "show" | "open", who @ .., w] if MESSAGE.contains(w) && !who.is_empty() => named(who),
        [who @ .., w] if short && MESSAGE.contains(w) && !who.is_empty() => named(who),
        who if short && !any(&MESSAGE) => named(who),
        _ => None,
    };
    if let Some(who) = one {
        return Some(if short { Look::Short(who) } else { Look::From(who) });
    }
    if short && only(r, &["everything", "messages", "message", "mails", "mail", "emails", "texts", "chats", "notifications", "unread"]) && any(&MESSAGE) {
        return Some(Look::Missed);
    }
    let missed = any(&["miss", "missed", "missing"]) && only(t, &["miss", "missed", "missing", "anything", "something", "while", "away", "gone", "important", "messages", "calls", "notifications", "out", "since", "morning"])
        || any(&["new", "news", "unread"]) && only(t, &["news", "unread", "anything", "messages", "message", "msgs", "msg", "mails", "mail", "emails", "email", "texts", "notifications", "notification", "notifs", "whatsapp", "important"]) && (any(&["what's", "whats", "what", "wat", "anything", "any", "phone"]) || any(&MESSAGE))
        || any(&["anyone", "anybody", "someone", "somebody", "who"]) && any(&["text", "texted", "message", "messaged", "mail", "mailed", "wrote", "write"]) && only(t, &["anyone", "anybody", "someone", "somebody", "who", "text", "texted", "message", "messaged", "mail", "mailed", "wrote", "write"])
        || matches!(t, ["catch", "me", "up"] | ["messages"] | ["inbox"] | ["mails"])
        || any(&MESSAGE) && any(&["check", "read", "show", "any", "see", "my", "what"]) && !any(&["send"]) && only(t, &["messages", "message", "msgs", "mails", "mail", "emails", "email", "texts", "notifications", "notification", "notifs", "whatsapp", "inbox", "chats"])
            // The laptop's own notifications are something else.
            && (!any(&["notifications", "notification", "notifs", "notif"]) || any(&["phone", "phone's"]));
    missed.then_some(Look::Missed)
}

/// A name out of what is left: "the trip group" is "trip", "mum's" is "mum".
fn named(w: &[&str]) -> Option<String> {
    let l: Vec<&str> = w.iter().copied().filter(|w| !matches!(*w, "the" | "my" | "all" | "group" | "chat" | "messages" | "message" | "texts" | "last" | "latest" | "new" | "from" | "me" | "please")).collect();
    let name = l.join(" ");
    let name = name.strip_suffix("'s").or(name.strip_suffix("’s")).unwrap_or(&name);
    let bad = ["i", "you", "it", "he", "she", "they", "we", "this", "that", "everyone", "phone", "laptop", "what", "who", "how", "when", "why", "where"];
    (!name.is_empty() && l.len() <= 4 && !l.iter().any(|w| bad.contains(w))).then(|| name.to_string())
}

/// "text mum I'm late", "tell ravi that the train is at 6", "reply on my way". The words of the message stay as typed.
/// The name is the first word, unless something like "that" or a colon shows where it ends.
pub(crate) fn text(raw: &[&str], t: &[&str]) -> Option<Action> {
    // "send ravi an sms that im late" is "send an sms to ravi that im late".
    let kind = |w: &str| matches!(w, "message" | "text" | "msg" | "sms" | "whatsapp" | "txt");
    if let ["send" | "drop" | "shoot" | "write", ..] = t {
        if let Some(i) = (2..t.len().min(6)).find(|i| matches!(t[*i], "a" | "an") && t.get(i + 1).is_some_and(|w| kind(w))).filter(|i| t.len() > i + 2 && t[i + 2] != "to") {
            let turn = |l: &[&str]| -> Vec<String> { ["send", "a"].iter().map(|w| w.to_string()).chain([l[i + 1].to_string(), "to".into()]).chain(l[1..i].iter().map(|w| w.to_string())).chain(["saying".into()]).chain(l[i + 2..].iter().skip(usize::from(matches!(t[i + 2], "saying" | "that"))).map(|w| w.to_string())).collect() };
            let (raw, low) = (turn(raw), turn(t));
            return text(&raw.iter().map(String::as_str).collect::<Vec<_>>(), &low.iter().map(String::as_str).collect::<Vec<_>>());
        }
    }
    let (skip, weak) = match t {
        ["send" | "write", "a" | "an", "message" | "text" | "msg" | "sms" | "whatsapp", "to", _, _, ..] => (4, false),
        ["send", "message" | "text" | "msg" | "sms" | "whatsapp", "to", _, _, ..] => (3, false),
        ["text" | "txt" | "message" | "mesage" | "msg" | "sms" | "whatsapp", "to", _, _, ..] => (2, false),
        ["reply" | "answer" | "respond", "to", _, _, ..] => (2, false),
        ["text" | "txt" | "message" | "mesage" | "msg" | "sms" | "whatsapp", _, _, ..] => (1, false),
        // To whoever wrote last.
        ["reply" | "respond", "with", _, ..] => return Some(Action::Text(String::new(), raw[2..].join(" "))),
        ["reply", x, ..] if !matches!(*x, "to" | "me") => return Some(Action::Text(String::new(), raw[1..].join(" "))),
        ["tell" | "ask", _, _, ..] => (1, true),
        _ => return None,
    };
    let asked = t[..skip].contains(&"sms");
    let (raw, t) = (&raw[skip..], &t[skip..]);
    // "tell me when it is done", "text messages from mum", "ask the laptop"
    let no = ["me", "us", "him", "her", "them", "you", "the", "a", "an", "it", "this", "laptop", "phone", "from", "messages", "message", "my", "about", "if", "when", "what", "all", "everyone", "gemini", "ai"];
    let mine = matches!(t[0], "my" | "the") && t.len() > 2 && !weak && !no.contains(&t[1]);
    if no.contains(&t[0]) && !mine {
        return None;
    }
    let from = usize::from(mine);
    let mark = |w: &str| matches!(w, "that" | "saying" | "with" | "to" | "if" | "whether");
    // A colon ends the name for sure, a comma after the first word does, and "that" does within the first words.
    let colon = raw.iter().take(5).position(|w| w.ends_with(':')).or_else(|| raw.get(from).filter(|w| w.ends_with(',')).map(|_| from));
    let (name, rest) = match colon {
        Some(i) if i >= from => (&raw[from..=i], i + 1),
        _ => match t.iter().take(5).position(|w| mark(w)).filter(|i| *i > from) {
            // "ask mum if she comes" keeps its "if"
            Some(i) => (&raw[from..i], if matches!(t[i], "if" | "whether" | "to") { i } else { i + 1 }),
            None => (&raw[from..from + 1], from + 1),
        },
    };
    // "on whatsapp" and "by sms" at the end say how it is to go.
    let mut end = raw.len();
    let mut sms = false;
    let low: Vec<&str> = t.iter().map(|w| w.trim_matches(['.', '!'])).collect();
    if end > rest + 2 && matches!(low[end - 2], "on" | "via" | "by" | "over" | "through" | "in" | "as" | "using") {
        let how = low[end - 1];
        if matches!(how, "whatsapp" | "wa" | "whatsap" | "watsapp" | "sms" | "text") {
            sms = matches!(how, "sms" | "text");
            end -= 2;
        }
    }
    let body = raw.get(rest..end)?.join(" ");
    let name = name.join(" ");
    let name = name.trim_matches(|c: char| matches!(c, ':' | ',' | '"')).to_string();
    let body = body.trim().trim_matches('"').trim().to_string();
    let good = !name.is_empty() && !body.is_empty() && body.len() <= 1000 && name.len() <= 60;
    good.then_some(if sms || asked { Action::Sms(name, body) } else { Action::Text(name, body) })
}

/// "continue this on my phone", "open this page on my phone", "send the video to my phone".
pub(crate) fn handoff(t: &[&str]) -> bool {
    let [first, mid @ .., on, last] = t else { return false };
    let [mid @ .., own] = mid else { return *first == "continue" && matches!(*on, "on") && matches!(*last, "phone" | "mobile") };
    let start = matches!(*first, "continue" | "open" | "send" | "move" | "play" | "watch" | "read" | "push" | "resume" | "finish");
    // "on my phone", "to the phone", "on phone"
    let (what, to) = if matches!(*on, "my" | "the") { (mid, *own) } else { (&t[1..t.len() - 2], *on) };
    let thing = |w: &&str| matches!(*w, "this" | "that" | "it" | "the" | "page" | "tab" | "link" | "site" | "website" | "video" | "article" | "watching" | "reading" | "movie" | "song" | "track" | "what" | "i'm" | "im" | "playing" | "current" | "my" | "here" | "from");
    // "send the video to my phone" could also mean a file, but then it has a name.
    start && matches!(*last, "phone" | "mobile") && matches!(to, "on" | "to" | "in" | "with") && what.iter().all(thing) && (*first == "continue" || !what.is_empty())
}

#[cfg(test)]
mod tests {
    use crate::intent::{parse, understand, Action, Intent};

    fn say(i: Intent) -> String {
        match i {
            Intent::Do(Action::Look(l)) => format!("{l:?}"),
            Intent::Do(Action::Text(who, text)) => format!("{who}|{text}"),
            i => format!("other: {i:?}"),
        }
    }

    #[test]
    fn questions_about_messages() {
        let now = "2026-12-25T20:00:00+05:30[Asia/Kolkata]".parse().unwrap();
        for (q, want) in [
            ("what did i miss", "Missed"),
            ("did I miss anything important?", "Missed"),
            ("what's new", "Missed"),
            ("any new messages?", "Missed"),
            ("check my mails", "App(\"mail\")"),
            ("did anyone text me", "Missed"),
            ("summarize my messages", "Missed"),
            ("show my phone notifications", "Missed"),
            ("who is waiting for a reply", "Waiting"),
            ("who do i need to reply to?", "Waiting"),
            ("unanswered messages", "Waiting"),
            ("how much did i spend this week", "Spent(Week)"),
            ("what did I spend last month", "Spent(LastMonth)"),
            ("my spending", "Spent(Week)"),
            ("expenses today", "Spent(Today)"),
            ("any parcels", "Parcels"),
            ("where is my order", "Parcels"),
            ("when will my package arrive", "Parcels"),
            ("which bills are due", "Bills"),
            ("what did mum say", "From(\"mum\")"),
            ("messages from ravi kumar", "From(\"ravi kumar\")"),
            ("read mum's messages", "From(\"mum\")"),
            ("summarize the trip group", "Short(\"trip\")"),
            ("summarise mum's messages", "Short(\"mum\")"),
            ("mum is important", "Important(\"mum\", true)"),
            ("ravi isn't important", "Important(\"ravi\", false)"),
            ("forget all my messages", "Clear"),
            ("morning brief", "Brief"),
            ("good morning", "Brief"),
            ("what is planned for today", "Brief"),
            ("text mum I'm late", "mum|I'm late"),
            ("tell Ravi that the train is at 6:40", "Ravi|the train is at 6:40"),
            ("message Ravi Kumar: see you there", "Ravi Kumar|see you there"),
            ("whatsapp asha happy birthday!", "asha|happy birthday!"),
            ("send a message to mum saying ok", "mum|ok"),
            ("ask mum if she needs milk", "mum|if she needs milk"),
            ("reply to asha yes at 5", "asha|yes at 5"),
            ("reply on my way", "|on my way"),
        ] {
            assert_eq!(say(parse(q, &now)), want, "{q}");
        }
        for q in ["tell me when ffmpeg is done", "tell me a joke", "laptop notifications", "what's playing", "how is my download going", "order the files by date", "text", "new wallpaper", "what did you do", "send the trip plan to my phone", "ask", "stop the music"] {
            assert!(say(parse(q, &now)).starts_with("other"), "{q}: {}", say(parse(q, &now)));
        }
        for (q, want) in [("wat did i mis", "Missed"), ("any parcals", "Parcels"), ("how much did i spnd this week", "Spent(Week)"), ("who is waitng for a reply", "Waiting")] {
            assert_eq!(say(understand(q, &now)), want, "{q}");
        }
        for q in ["continue this on my phone", "continue on my phone", "open this page on my phone", "send this tab to my phone", "play the video on the phone", "watch this on phone"] {
            assert!(matches!(parse(q, &now), Intent::Do(Action::Handoff)), "{q}: {:?}", parse(q, &now));
        }
        for q in ["open whatsapp on my phone", "send the trip plan to my phone", "send my clipboard to my phone", "find my phone", "show my phone"] {
            assert!(!matches!(parse(q, &now), Intent::Do(Action::Handoff)), "{q}");
        }
        // A message is never sent in words that were guessed.
        // The words stay as they were typed, and it is asked before anything is sent.
        assert_eq!(understand("txet mum im laet", &now), Intent::Do(Action::Text("mum".into(), "im laet".into())));
        assert_eq!(understand("text nikhil hi there on whatsapp", &now), Intent::Do(Action::Text("nikhil".into(), "hi there".into())));
        assert_eq!(understand("sms nikhil hi", &now), Intent::Do(Action::Sms("nikhil".into(), "hi".into())));
        assert_eq!(understand("text nikhil im here by sms", &now), Intent::Do(Action::Sms("nikhil".into(), "im here".into())));
    }
}
