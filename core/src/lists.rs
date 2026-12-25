//! Notes and lists that the laptop and the phone share. Each keeps all of it, so both work alone. When they meet, the
//! newer version of each entry wins on both sides.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: String,
    /// "shopping", "to do", "notes" or a name of the user's.
    pub list: String,
    pub text: String,
    pub done: bool,
    /// Deleted. It stays for a while so that the other side hears of it.
    pub gone: bool,
    /// When it was changed last, in milliseconds.
    pub at: i64,
}

pub const NOTES: &str = "notes";
const MOST: usize = 600;
const LONG: usize = 4000;
/// Both sides have met by then.
const FORGET: i64 = 60 * 86_400_000;

impl Item {
    fn fine(&self) -> bool {
        !self.id.is_empty() && self.id.len() <= 64 && !self.list.is_empty() && self.list.chars().count() <= 40 && self.text.len() <= LONG
    }
    /// The same order on both sides, also for two changes within the same millisecond.
    fn rank(&self) -> (i64, bool, bool, &str) {
        (self.at, self.gone, self.done, &self.text)
    }
}

/// Takes over what is newer. Returns whether something changed.
pub fn merge(mine: &mut Vec<Item>, theirs: Vec<Item>, now: i64) -> bool {
    let mut new = false;
    for mut t in theirs.into_iter().filter(Item::fine) {
        // A wrong clock must not make an entry unchangeable for years.
        t.at = t.at.min(now + 60_000);
        let room = mine.len() < MOST;
        match mine.iter_mut().find(|m| m.id == t.id) {
            Some(m) if m.rank() >= t.rank() => {}
            Some(m) => {
                *m = t;
                new = true;
            }
            None if room => {
                mine.push(t);
                new = true;
            }
            None => {}
        }
    }
    mine.retain(|m| !m.gone || now - m.at < FORGET);
    new
}

fn title(list: &str) -> String {
    match list {
        "shopping" => "Shopping list".into(),
        "to do" => "To do".into(),
        NOTES => "Notes".into(),
        l => {
            let mut c = l.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

/// What is on a list, what is open first. The newest note is on top.
fn of<'a>(items: &'a [Item], list: &str) -> Vec<&'a Item> {
    let mut l: Vec<&Item> = items.iter().filter(|i| i.list == list && !i.gone).collect();
    l.sort_by_key(|i| (i.done, if list == NOTES { -i.at } else { i.at }));
    l
}

/// Does it and says what came of it, and whether something changed.
pub fn act(items: &mut Vec<Item>, a: ListAct, now: i64) -> (Result<String, String>, bool) {
    let r = match a {
        ListAct::All => {
            let mut n: BTreeMap<&str, usize> = BTreeMap::new();
            for i in items.iter().filter(|i| !i.gone) {
                *n.entry(&i.list).or_default() += usize::from(!i.done);
            }
            if n.is_empty() {
                return (Ok("There are no lists yet. Say \"add milk to my shopping list\" or \"note: the wifi code is ...\".".into()), false);
            }
            return (Ok(n.iter().map(|(l, n)| format!("• {}: {n} open", title(l))).collect::<Vec<_>>().join("\n")), false);
        }
        ListAct::Show(l) => {
            let items = of(items, &l);
            if items.is_empty() {
                return (Ok(format!("{} is empty.", title(&l))), false);
            }
            let one = |i: &&Item| format!("{} {}", if i.done { "✓" } else { "•" }, i.text);
            return (Ok(format!("{}:\n{}", title(&l), items.iter().take(40).map(one).collect::<Vec<_>>().join("\n"))), false);
        }
        ListAct::Add(list, texts) => {
            let mut new = Vec::new();
            for (n, text) in texts.into_iter().take(40).enumerate() {
                let old = items.iter().find(|i| i.list == list && !i.gone && i.text.eq_ignore_ascii_case(&text)).cloned();
                // Bought last week, and needed again.
                let (id, last) = old.map_or_else(|| (crate::hex(&crate::random())[..16].to_string(), 0), |o| (o.id, o.at));
                new.push(Item { id, list: list.clone(), text, done: false, gone: false, at: (now + n as i64).max(last + 1) });
            }
            let said = if list == NOTES { "Noted.".into() } else { format!("Added {} to {}.", new.iter().map(|i| i.text.as_str()).collect::<Vec<_>>().join(", "), title(&list).to_lowercase()) };
            let n = new.len();
            let fits = new.iter().all(|i| i.text.len() <= 4000);
            if !fits || n > 0 && !merge(items, new, now) {
                return (Err("That is too long, or the lists are full.".into()), false);
            }
            said
        }
        ListAct::Drop(list, words) => {
            let low = words.to_lowercase();
            // "the milk" and "milk" are the same.
            let core = |s: &str| s.to_lowercase().split_whitespace().filter(|w| !matches!(*w, "the" | "a" | "an" | "my")).collect::<Vec<_>>().join(" ");
            let low = core(&low);
            if low.is_empty() {
                return (Err(format!("What should go off {}?", title(&list).to_lowercase())), false);
            }
            let hit: Vec<String> = of(items, &list).iter().filter(|i| core(&i.text) == low).map(|i| i.id.clone()).collect();
            let hit = if hit.is_empty() { of(items, &list).iter().filter(|i| core(&i.text).contains(&low)).map(|i| i.id.clone()).collect() } else { hit };
            match hit.len() {
                0 => return (Err(format!("There is no \"{words}\" in {}.", title(&list).to_lowercase())), false),
                1 => {}
                n => return (Err(format!("{n} entries have \"{words}\" in them. Use more of the words.")), false),
            }
            let i = items.iter_mut().find(|i| i.id == hit[0]).expect("it was just found");
            (i.gone, i.at) = (true, now.max(i.at + 1));
            format!("Took {} off {}.", i.text, title(&list).to_lowercase())
        }
        ListAct::Clear(list) => {
            let mut n = 0;
            for i in items.iter_mut().filter(|i| i.list == list && !i.gone) {
                (i.gone, i.at) = (true, now.max(i.at + 1));
                n += 1;
            }
            if n == 0 {
                return (Ok(format!("{} is empty.", title(&list))), false);
            }
            format!("{} is empty now. {n} gone.", title(&list))
        }
    };
    (Ok(r), true)
}

#[derive(Debug, Clone, PartialEq)]
pub enum ListAct {
    Add(String, Vec<String>),
    /// All of one list.
    Show(String),
    /// Which lists there are.
    All,
    /// Take off what has these words in it.
    Drop(String, String),
    Clear(String),
}

/// "shopping list" by any of its names.
fn name(w: &[&str]) -> Option<String> {
    let l: Vec<&str> = w.iter().copied().filter(|w| !matches!(*w, "my" | "the" | "a" | "our" | "list" | "list:" | "please" | "of")).collect();
    if l.iter().any(|w| matches!(*w, "reminder" | "reminders" | "download" | "downloads" | "app" | "apps" | "play" | "block" | "contact")) {
        return None;
    }
    Some(match l.as_slice() {
        ["shopping" | "grocery" | "groceries" | "shoping"] => "shopping".into(),
        ["todo" | "to-do" | "todos" | "task" | "tasks"] | ["to", "do"] => "to do".into(),
        ["note" | "notes"] => NOTES.into(),
        [_] | [_, _] if l.iter().all(|w| w.chars().all(|c| c.is_alphanumeric() || c == '-')) => l.join(" "),
        _ => return None,
    })
}

/// "milk, eggs and bread" is three things.
fn things(raw: &[&str]) -> Vec<String> {
    let mut l = vec![String::new()];
    for w in raw {
        if matches!(w.to_lowercase().as_str(), "and" | "n" | "&") {
            l.push(String::new());
            continue;
        }
        let last = l.last_mut().expect("never empty");
        if !last.is_empty() {
            last.push(' ');
        }
        last.push_str(w.trim_end_matches([',', '.', '"']).trim_start_matches('"'));
        if w.ends_with(',') {
            l.push(String::new());
        }
    }
    l.retain(|s| !s.is_empty());
    l
}

/// Understands sentences about lists. `raw` as typed, `t` the same words in lower case.
pub(crate) fn read(raw: &[&str], t: &[&str]) -> Option<ListAct> {
    // "note: the wifi code is 1234", "take a note that ..."
    let skip = match t {
        ["note" | "note:", "to", "self" | "self:", _, ..] => 3,
        ["note" | "note:", "down" | "that", _, ..] => 2,
        ["note" | "note:", _, ..] if t.len() > 2 || raw[0].ends_with(':') => 1,
        ["take" | "make" | "write" | "add" | "save", "a", "note", "that" | "saying", _, ..] => 4,
        ["take" | "make" | "write" | "add" | "save", "a", "note", _, ..] => 3,
        ["write" | "jot", "down" | "this", _, ..] => 2,
        _ => 0,
    };
    if skip > 0 {
        return Some(ListAct::Add(NOTES.into(), vec![raw[skip..].join(" ")]));
    }
    // "shopping list: milk, eggs"
    if let Some(i) = raw.iter().take(4).position(|w| w.to_lowercase() == "list:") {
        if i + 1 < raw.len() {
            return Some(ListAct::Add(name(&t[..=i])?, things(&raw[i + 1..])));
        }
    }
    let ends = |w: &str| matches!(w, "list" | "notes" | "todos" | "todo");
    if !t.last().is_some_and(|w| ends(w)) {
        return match t {
            ["show" | "list" | "what", "my" | "all" | "are", "lists"] | ["my", "lists"] | ["lists"] | ["show", "lists"] | ["show", "all", "my", "lists"] => Some(ListAct::All),
            _ => None,
        };
    }
    let split = |words: &[&str]| t.iter().rposition(|w| words.contains(w));
    match t[0] {
        "add" | "put" | "write" => {
            let i = split(&["to", "on", "in", "onto"]).filter(|i| *i > 1)?;
            let l = things(&raw[1..i]);
            (!l.is_empty()).then_some(ListAct::Add(name(&t[i + 1..])?, l))
        }
        "remove" | "delete" | "cross" | "tick" | "take" | "check" | "drop" if split(&["from", "off", "on"]).is_some() => {
            let i = split(&["from", "off", "on"]).filter(|i| *i > 1)?;
            // "take milk off from the list"
            let end = if matches!(t[i - 1], "off" | "out") { i - 1 } else { i };
            Some(ListAct::Drop(name(&t[i + 1..])?, t[1..end].iter().filter(|w| **w != "the").copied().collect::<Vec<_>>().join(" ")))
        }
        "clear" | "empty" | "delete" | "erase" => Some(ListAct::Clear(name(&t[1..])?)),
        // "open notes" is a program.
        "open" if t.last() != Some(&"list") && t[1] != "my" => None,
        "show" | "read" | "open" | "see" | "check" => {
            let at = 1 + usize::from(t.get(1) == Some(&"me"));
            Some(ListAct::Show(name(t.get(at..)?)?))
        }
        "what's" | "whats" => Some(ListAct::Show(name(t.get(1 + usize::from(matches!(t.get(1), Some(&"on" | &"in")))..)?)?)),
        "what" if matches!(t.get(1), Some(&"is")) => Some(ListAct::Show(name(t.get(2 + usize::from(matches!(t.get(2), Some(&"on" | &"in")))..)?)?)),
        // "shopping list", "my notes"
        _ if t.len() <= 4 => {
            let n = name(t)?;
            let known = matches!(n.as_str(), "shopping" | "to do" | NOTES);
            (known || t.last() == Some(&"list")).then_some(ListAct::Show(n))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intent::{parse, Action, Intent};

    #[test]
    fn sentences() {
        let now = "2026-12-25T21:00:00+05:30[Asia/Kolkata]".parse().unwrap();
        for (s, want) in [
            ("add milk to my shopping list", r#"Add("shopping", ["milk"])"#),
            ("Add Amul milk, eggs and brown bread to the grocery list", r#"Add("shopping", ["Amul milk", "eggs", "brown bread"])"#),
            ("put call the bank on my todo list", r#"Add("to do", ["call the bank"])"#),
            ("add Dune to the movies list", r#"Add("movies", ["Dune"])"#),
            ("shopping list: rice, dal", r#"Add("shopping", ["rice", "dal"])"#),
            ("shopping list", r#"Show("shopping")"#),
            ("what's on my shopping list?", r#"Show("shopping")"#),
            ("show my notes", r#"Show("notes")"#),
            ("my movies list", r#"Show("movies")"#),
            ("remove milk from my shopping list", r#"Drop("shopping", "milk")"#),
            ("cross brown bread off the shopping list", r#"Drop("shopping", "brown bread")"#),
            ("clear the shopping list", r#"Clear("shopping")"#),
            ("note: Router code is AB 12", r#"Add("notes", ["Router code is AB 12"])"#),
            ("take a note that the plumber comes Monday", r#"Add("notes", ["the plumber comes Monday"])"#),
            ("my lists", "All"),
        ] {
            match parse(s, &now) {
                Intent::Do(Action::List(a)) => assert_eq!(format!("{a:?}"), want, "{s}"),
                i => panic!("{s}: {i:?}"),
            }
        }
        for s in ["add a reminder at 5pm to call", "reminders", "note", "check my mails", "open Notes", "play my workout playlist", "what's playing"] {
            assert!(!matches!(parse(s, &now), Intent::Do(Action::List(_))), "{s}");
        }
    }

    #[test]
    fn small_words_do_not_matter() {
        let mut l = vec![Item { id: "1".into(), list: "shopping".into(), text: "Fish from the market".into(), at: 1, ..Default::default() }];
        let now = "2026-12-25T21:00:00+05:30[Asia/Kolkata]".parse().unwrap();
        let Intent::Do(Action::List(a)) = parse("take fish from the market off the shopping list", &now) else { panic!() };
        assert!(act(&mut l, a, 5).0.is_ok() && l[0].gone);
        // Nothing but small words is not every entry.
        l[0].gone = false;
        assert!(act(&mut l, ListAct::Drop("shopping".into(), "the".into()), 6).0.is_err() && !l[0].gone);
    }

    #[test]
    fn both_sides_end_up_the_same() {
        let i = |id: &str, text: &str, done, gone, at| Item { id: id.into(), list: "shopping".into(), text: text.into(), done, gone, at };
        let mut a = vec![i("1", "milk", false, false, 10), i("2", "eggs", false, false, 10)];
        let mut b = vec![i("1", "milk", true, false, 20), i("3", "rice", false, false, 15), i("2", "eggs", false, true, 12)];
        a.push(i("4", "soap", false, false, 5));
        let (x, y) = (a.clone(), b.clone());
        assert!(merge(&mut a, y, 100) && merge(&mut b, x, 100));
        a.sort_by(|p, q| p.id.cmp(&q.id));
        b.sort_by(|p, q| p.id.cmp(&q.id));
        assert_eq!(a, b);
        assert!(a[0].done && a[1].gone && !merge(&mut a, b, 100));
        assert!(!merge(&mut a, vec![Item::default(), i("9", &"x".repeat(5000), false, false, 1)], 100));
        // Deleted ones are forgotten after two months, and a clock from the future is not believed.
        merge(&mut a, vec![i("5", "tea", false, false, i64::MAX)], FORGET + 1000);
        assert!(a.iter().all(|x| x.id != "2") && a.iter().any(|x| x.id == "5" && x.at == FORGET + 61_000));
    }
}
