//! Remembers command ids, so a command runs at most once: not when an attacker sends a recording again,
//! and not when the phone tries a second route because the first answer got lost.
use crate::agent::Reply;
use crate::paths::append;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io;
use std::path::PathBuf;

/// Longer than anything can stay valid (a day for reminder changes, plus clock differences).
const KEEP: i64 = 26 * 3600;

#[derive(Serialize, Deserialize)]
struct Line {
    id: String,
    until: i64,
}

pub struct Seen {
    path: PathBuf,
    ids: HashMap<String, (i64, Option<Reply>)>,
}

impl Seen {
    pub fn load(path: PathBuf, now: i64) -> io::Result<Seen> {
        let text = match std::fs::read_to_string(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            r => r?,
        };
        let lines = text.lines().filter_map(|l| serde_json::from_str::<Line>(l).ok());
        let ids: HashMap<_, _> = lines.filter(|l| l.until > now).map(|l| (l.id, (l.until, None))).collect();
        let tmp = path.with_extension("tmp");
        let all: String = ids
            .iter()
            .map(|(id, (until, _))| serde_json::to_string(&Line { id: id.clone(), until: *until }).unwrap_or_default() + "\n")
            .collect();
        std::fs::write(&tmp, all)?;
        std::fs::rename(tmp, &path)?;
        Ok(Seen { path, ids })
    }

    /// The earlier answer, if this id was used before. Otherwise the id is written down first, so that even a
    /// crash in the middle of a command cannot make it run twice.
    pub fn check(&mut self, id: &str, now: i64) -> io::Result<Option<Reply>> {
        if let Some((_, r)) = self.ids.get(id) {
            let lost = Reply { ask: None, ok: false, msg: "This command was already handled.".into() };
            return Ok(Some(r.clone().unwrap_or(lost)));
        }
        if self.ids.len() >= 2000 {
            self.ids.retain(|_, (until, _)| *until > now);
        }
        let l = Line { id: id.into(), until: now + KEEP };
        append(&self.path, &serde_json::to_string(&l)?)?;
        self.ids.insert(l.id, (l.until, None));
        Ok(None)
    }

    pub fn answered(&mut self, id: &str, r: &Reply) {
        if let Some(e) = self.ids.get_mut(id) {
            e.1 = Some(r.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn once_even_after_a_restart() {
        let p = std::env::temp_dir().join(format!("linkagent-test-seen-{}", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let mut s = Seen::load(p.clone(), 0).unwrap();
        assert!(s.check("a", 0).unwrap().is_none());
        s.answered("a", &Reply { ask: None, ok: true, msg: "done".into() });
        assert_eq!(s.check("a", 5).unwrap().unwrap().msg, "done");
        let mut s = Seen::load(p.clone(), 10).unwrap();
        assert!(s.check("a", 10).unwrap().is_some());
        assert!(s.check("b", 10).unwrap().is_none());
        let mut s = Seen::load(p.clone(), KEEP + 5).unwrap();
        assert!(s.check("a", KEEP + 5).unwrap().is_none(), "forgotten once it could not be valid any more");
        assert!(s.check("b", KEEP + 5).unwrap().is_some());
        std::fs::remove_file(p).unwrap();
    }
}
