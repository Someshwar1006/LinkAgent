//! Reminder store: an append-only event log, replayed at start.
use crate::paths::append;
use crate::timeparse::{Rule, When};
use jiff::{tz::TimeZone, Timestamp, Zoned};
use serde::{Deserialize, Serialize};
use std::io::{self, Read};
use std::path::PathBuf;

/// Fired later than this means the laptop was off or asleep at the time.
pub const MISSED_AFTER: i64 = 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reminder {
    pub id: String,
    pub text: String,
    /// Unix seconds. A one-shot reminder is a fixed instant, whatever the time zone does later.
    pub due: i64,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub rule: Option<Rule>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "ev", rename_all = "lowercase")]
enum Event {
    Add(Reminder),
    Due { id: String, due: i64 },
    Gone { id: String, why: String },
}

pub struct Store {
    path: PathBuf,
    pub list: Vec<Reminder>,
}

#[derive(Debug, PartialEq)]
pub struct Fired {
    pub id: String,
    pub text: String,
    pub due: i64,
    pub missed: bool,
}

pub fn zoned(secs: i64) -> Zoned {
    Timestamp::from_second(secs).unwrap_or_default().to_zoned(TimeZone::system())
}

pub fn pretty(secs: i64, now: &Zoned) -> String {
    let z = Timestamp::from_second(secs).unwrap_or_default().to_zoned(now.time_zone().clone());
    let day = match z.date() {
        d if d == now.date() => "today".to_string(),
        d if Some(d) == now.date().tomorrow().ok() => "tomorrow".to_string(),
        _ => z.strftime("%a %-d %b %Y").to_string(),
    };
    format!("{day} at {}", z.strftime("%H:%M"))
}

fn new_id() -> io::Result<String> {
    let mut b = [0u8; 8];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

impl Store {
    pub fn load(path: PathBuf) -> io::Result<Store> {
        let mut list: Vec<Reminder> = Vec::new();
        let text = match std::fs::read_to_string(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            r => r?,
        };
        // A power cut can leave half a line at the end; it must not swallow the next event.
        if !text.is_empty() && !text.ends_with('\n') {
            append(&path, "")?;
        }
        let mut lines = 0;
        for line in text.lines() {
            lines += 1;
            match serde_json::from_str(line) {
                Ok(Event::Add(r)) => list.push(r),
                Ok(Event::Due { id, due }) => {
                    if let Some(r) = list.iter_mut().find(|r| r.id == id) {
                        r.due = due;
                    }
                }
                Ok(Event::Gone { id, .. }) => list.retain(|r| r.id != id),
                Err(_) if line.trim().is_empty() => {}
                Err(e) => eprintln!("reminders: skipped a damaged line: {e}"),
            }
        }
        let s = Store { path, list };
        if lines > 1000 + s.list.len() {
            s.compact()?;
        }
        Ok(s)
    }

    fn compact(&self) -> io::Result<()> {
        let tmp = self.path.with_extension("tmp");
        let _ = std::fs::remove_file(&tmp);
        for r in &self.list {
            append(&tmp, &serde_json::to_string(&Event::Add(r.clone()))?)?;
        }
        if self.list.is_empty() {
            append(&tmp, "")?;
        }
        std::fs::rename(tmp, &self.path)
    }

    fn write(&self, e: &Event) -> io::Result<()> {
        append(&self.path, &serde_json::to_string(e)?)
    }

    pub fn add(&mut self, when: When, text: String, now: &Zoned) -> io::Result<Reminder> {
        let (due, rule) = match when {
            When::At(z) => (z.timestamp().as_second(), None),
            When::Every(r) => (r.next(now).timestamp().as_second(), Some(r)),
        };
        let r = Reminder { id: new_id()?, text, due, rule };
        self.write(&Event::Add(r.clone()))?;
        self.list.push(r.clone());
        Ok(r)
    }

    fn remove(&mut self, id: &str, why: &str) -> io::Result<()> {
        self.write(&Event::Gone { id: id.into(), why: why.into() })?;
        self.list.retain(|r| r.id != id);
        Ok(())
    }

    /// `which` is "all", the start of an id, or words from the text.
    pub fn cancel(&mut self, which: &str) -> io::Result<Result<Vec<Reminder>, String>> {
        let which = which.to_lowercase();
        let found: Vec<Reminder> = if which == "all" {
            self.list.clone()
        } else {
            let by_id: Vec<_> = self.list.iter().filter(|r| which.len() >= 4 && r.id.starts_with(&which)).cloned().collect();
            if by_id.is_empty() {
                let has = |r: &&Reminder| {
                    let text = r.text.to_lowercase();
                    let words = |s: &str| {
                        s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect::<Vec<_>>()
                    };
                    let (want, have) = (words(&which), words(&text));
                    !want.is_empty() && want.iter().all(|w| have.contains(w))
                };
                self.list.iter().filter(has).cloned().collect()
            } else {
                by_id
            }
        };
        match found.len() {
            0 => return Ok(Err("No reminder matches that.".into())),
            1 => {}
            _ if which == "all" => {}
            _ => {
                let l: Vec<String> = found.iter().map(|r| format!("  {}  {}", &r.id[..6], r.text)).collect();
                return Ok(Err(format!("More than one matches. Cancel by id:\n{}", l.join("\n"))));
            }
        }
        for r in &found {
            self.remove(&r.id, "cancelled")?;
        }
        Ok(Ok(found))
    }

    pub fn next_due(&self) -> Option<i64> {
        self.list.iter().map(|r| r.due).min()
    }

    /// Reminders whose time has come. They stay stored until `done` is called.
    pub fn due(&self, now: i64) -> Vec<Fired> {
        let mut v: Vec<Fired> = self
            .list
            .iter()
            .filter(|r| r.due <= now)
            .map(|r| Fired { id: r.id.clone(), text: r.text.clone(), due: r.due, missed: now - r.due > MISSED_AFTER })
            .collect();
        v.sort_by_key(|f| f.due);
        v
    }

    /// One-shot reminders go away; recurring ones jump to the next future time,
    /// so a week of sleep gives one "missed" notice and not seven.
    pub fn done(&mut self, id: &str, now: &Zoned) -> io::Result<()> {
        let Some(r) = self.list.iter_mut().find(|r| r.id == id) else { return Ok(()) };
        let Some(rule) = &r.rule else { return self.remove(id, "fired") };
        let next = match *rule {
            // Keep the original rhythm: 10:00, 10:45, 11:30 even if one fired late.
            Rule::Interval { secs } => {
                let n = now.timestamp().as_second();
                r.due + ((n - r.due).div_euclid(secs) + 1) * secs
            }
            _ => rule.next(now).timestamp().as_second(),
        };
        r.due = next;
        self.write(&Event::Due { id: id.into(), due: next })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Zoned {
        "2026-12-20T15:30:00[Asia/Kolkata]".parse().unwrap()
    }
    fn plus(secs: i64) -> Zoned {
        now().checked_add(jiff::ToSpan::seconds(secs)).unwrap()
    }
    fn store(name: &str) -> Store {
        let p = std::env::temp_dir().join(format!("linkagent-test-{}-{name}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Store::load(p).unwrap()
    }
    fn reload(s: &Store) -> Store {
        Store::load(s.path.clone()).unwrap()
    }

    #[test]
    fn survives_restart_and_fires_once() {
        let mut s = store("once");
        s.add(When::At(plus(60)), "food".into(), &now()).unwrap();
        let mut s = reload(&s);
        let t = now().timestamp().as_second();
        assert!(s.due(t + 59).is_empty());
        let f = s.due(t + 60);
        assert_eq!((f.len(), f[0].text.as_str(), f[0].missed), (1, "food", false));
        s.done(&f[0].id, &plus(60)).unwrap();
        assert!(s.list.is_empty() && reload(&s).list.is_empty());
    }

    #[test]
    fn same_time_recurring_and_deleted() {
        let mut s = store("three");
        let rule = Rule::Days { mask: 0x7f, hour: 16, minute: 0 };
        s.add(When::At(plus(1800)), "one".into(), &now()).unwrap();
        s.add(When::Every(rule), "two".into(), &now()).unwrap();
        s.add(When::At(plus(1800)), "three".into(), &now()).unwrap();
        s.cancel("three").unwrap().unwrap();
        let at = plus(1800);
        let fired = s.due(at.timestamp().as_second());
        assert_eq!(fired.iter().map(|f| f.text.as_str()).collect::<Vec<_>>(), ["one", "two"]);
        for f in &fired {
            s.done(&f.id, &at).unwrap();
        }
        assert!(s.due(at.timestamp().as_second()).is_empty(), "no duplicates");
        let s = reload(&s);
        assert_eq!(s.list.len(), 1);
        assert_eq!(s.list[0].due, plus(1800 + 86400).timestamp().as_second());
    }

    #[test]
    fn missed_recurring_is_reported_once() {
        let mut s = store("missed");
        s.add(When::Every(Rule::Interval { secs: 3600 }), "water".into(), &now()).unwrap();
        let later = plus(10 * 3600 + 120);
        let f = s.due(later.timestamp().as_second());
        assert_eq!((f.len(), f[0].missed), (1, true));
        s.done(&f[0].id, &later).unwrap();
        assert_eq!(s.next_due(), Some(plus(11 * 3600).timestamp().as_second()));
    }

    #[test]
    fn half_written_line_is_ignored() {
        let mut s = store("torn");
        s.add(When::At(plus(60)), "keep".into(), &now()).unwrap();
        let mut text = std::fs::read_to_string(&s.path).unwrap();
        text.push_str("{\"ev\":\"add\",\"id\":\"12");
        std::fs::write(&s.path, text).unwrap();
        let mut s = reload(&s);
        assert_eq!(s.list.len(), 1);
        s.add(When::At(plus(60)), "after".into(), &now()).unwrap();
        assert_eq!(reload(&s).list.len(), 2);
    }

    #[test]
    fn cancel_is_careful() {
        let mut s = store("cancel");
        s.add(When::At(plus(60)), "call mum".into(), &now()).unwrap();
        s.add(When::At(plus(60)), "call bank".into(), &now()).unwrap();
        assert!(s.cancel("call").unwrap().is_err());
        assert!(s.cancel("dentist").unwrap().is_err());
        assert!(s.cancel("-").unwrap().is_err());
        s.add(When::At(plus(60)), "follow-up mail".into(), &now()).unwrap();
        assert_eq!(s.cancel("follow-up").unwrap().unwrap().len(), 1);
        assert_eq!(s.cancel("bank").unwrap().unwrap().len(), 1);
        assert_eq!(s.cancel("all").unwrap().unwrap().len(), 1);
    }
}
