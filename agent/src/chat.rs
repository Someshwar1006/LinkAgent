//! The conversation, kept in data/chat.jsonl. A line that changes is written again; the last one counts.
use crate::paths::append;
use linkagent_core::chat::{Button, Card, Line, State};
use linkagent_core::Ask;
use std::collections::HashMap;
use std::io;
use std::path::PathBuf;

/// How many lines are kept.
const KEEP: usize = 400;

pub struct Chat {
    path: PathBuf,
    pub lines: Vec<Line>,
    /// Grows with everything a device might want to know, lines or not.
    pub rev: u64,
    written: usize,
}

impl Chat {
    pub fn load(path: PathBuf) -> io::Result<Chat> {
        let text = match std::fs::read_to_string(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            r => r?,
        };
        let (mut lines, mut at): (Vec<Line>, HashMap<String, usize>) = Default::default();
        for l in text.lines().filter_map(|l| serde_json::from_str::<Line>(l).ok()) {
            match at.get(&l.id) {
                Some(i) => lines[*i] = l,
                None => {
                    at.insert(l.id.clone(), lines.len());
                    lines.push(l);
                }
            }
        }
        for l in &mut lines {
            // The agent ended before the answer came, and forgets its open questions.
            if l.state == State::Working {
                l.state = State::Failed;
                l.text = "I was stopped before this was finished.".into();
            }
            if l.ask.take().is_some() {
                l.picked = Some(String::new());
            }
        }
        let first = lines.len().saturating_sub(KEEP);
        lines.drain(..first);
        // A clock reading, so it is higher than what a phone may still have from an earlier file.
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let rev = lines.iter().map(|l| l.rev).max().unwrap_or(0).max(now);
        let mut c = Chat { path, lines, rev, written: 0 };
        c.compact()?;
        Ok(c)
    }

    fn compact(&mut self) -> io::Result<()> {
        let all: String = self.lines.iter().filter_map(|l| serde_json::to_string(l).ok()).map(|l| l + "\n").collect();
        self.written = self.lines.len();
        crate::devices::replace(&self.path, all.as_bytes())
    }

    pub fn touch(&mut self) -> u64 {
        self.rev += 1;
        self.rev
    }

    pub fn put(&mut self, mut l: Line) {
        l.rev = self.touch();
        let r = match serde_json::to_string(&l) {
            Ok(text) => append(&self.path, &text),
            Err(e) => Err(e.into()),
        };
        self.written += 1;
        match self.lines.iter_mut().find(|x| x.id == l.id) {
            Some(x) => *x = l,
            None => self.lines.push(l),
        }
        if self.lines.len() > KEEP {
            self.lines.remove(0);
        }
        let r = if self.written > 4 * KEEP { self.compact() } else { r };
        if let Err(e) = r {
            eprintln!("chat: {e}");
        }
    }

    pub fn change(&mut self, id: &str, f: impl FnOnce(&mut Line)) {
        if let Some(mut l) = self.lines.iter().find(|l| l.id == id).cloned() {
            f(&mut l);
            self.put(l);
        }
    }

    /// The newest lines that changed after `rev`.
    pub fn since(&self, rev: u64, most: usize) -> Vec<Line> {
        let l: Vec<&Line> = self.lines.iter().filter(|l| rev > self.rev || l.rev > rev).collect();
        l[l.len().saturating_sub(most)..].iter().map(|l| (*l).clone()).collect()
    }
}

/// What an answer consists of besides whether it worked.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Extra {
    pub ask: Option<Ask>,
    pub card: Option<Card>,
    pub buttons: Vec<Button>,
}

pub fn button(label: &str, say: &str) -> Button {
    Button { label: label.into(), say: say.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_the_last_state_of_each_line() {
        let p = std::env::temp_dir().join(format!("linkagent-test-chat-{}", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let line = |id: &str, text: &str, state| Line {
            id: id.into(),
            rev: 0,
            at: 1,
            me: false,
            from: String::new(),
            text: text.into(),
            state,
            ask: None,
            picked: None,
            card: None,
            buttons: Vec::new(),
            ping: false,
        };
        let mut c = Chat::load(p.clone()).unwrap();
        c.put(line("a", "one", State::Working));
        let rev = c.rev;
        c.put(line("b", "two", State::Working));
        c.change("a", |l| (l.text, l.state) = ("done".into(), State::Done));
        assert_eq!(c.since(rev, 9).iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(c.since(u64::MAX, 9).len(), 2, "a device from another time gets everything");
        assert_eq!(c.since(0, 1)[0].id, "b", "the newest, if not all fit");
        let c2 = Chat::load(p.clone()).unwrap();
        assert_eq!((c2.lines[0].text.as_str(), c2.lines[1].state), ("done", State::Failed));
        assert!(c2.rev >= c.rev);
        std::fs::remove_file(p).unwrap();
    }
}
