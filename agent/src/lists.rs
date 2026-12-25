//! Notes and lists on this side, see `linkagent_core::lists`. Kept in data/lists.json.
use linkagent_core::lists::{act, merge, Item, ListAct};
use std::path::PathBuf;

pub struct Lists {
    path: PathBuf,
    pub items: Vec<Item>,
}

impl Lists {
    pub fn load(path: PathBuf) -> Lists {
        let items = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Lists { path, items }
    }

    fn save(&self) -> Result<(), String> {
        let r = serde_json::to_vec(&self.items).map_err(std::io::Error::from).and_then(|b| crate::paths::replace(&self.path, &b));
        r.map_err(|e| format!("Could not save that: {e}"))
    }

    /// From the phone. Returns whether something changed.
    pub fn take(&mut self, theirs: Vec<Item>, now: i64) -> Result<bool, String> {
        let new = merge(&mut self.items, theirs, now);
        if new {
            self.save()?;
        }
        Ok(new)
    }

    /// Does it and says what came of it, and whether something changed.
    pub fn act(&mut self, a: ListAct, now: i64) -> (Result<String, String>, bool) {
        let (r, new) = act(&mut self.items, a, now);
        if new {
            if let Err(e) = self.save() {
                return (Err(e), true);
            }
        }
        (r, new)
    }

    /// The part of it from `from` on that fits into one message, and whether there is more.
    pub fn part(&self, from: usize) -> (Vec<Item>, bool) {
        let mut size = 0;
        let rest = self.items.get(from..).unwrap_or_default();
        let l: Vec<Item> = rest.iter().take_while(|i| {
            size += serde_json::to_vec(i).map_or(0, |v| v.len()) + 1;
            size < 50_000
        }).cloned().collect();
        let more = l.len() < rest.len();
        (l, more)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shopping_list() {
        let dir = std::env::temp_dir().join(format!("linkagent-lists-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut l = Lists::load(dir.join("l.json"));
        let s = || "shopping".to_string();
        let mut go = |a, now| l.act(a, now).0.unwrap_or_else(|e| format!("no: {e}"));
        assert_eq!(go(ListAct::Add(s(), vec!["Milk".into(), "Oat milk".into(), "Eggs".into()]), 1000), "Added Milk, Oat milk, Eggs to shopping list.");
        assert_eq!(go(ListAct::Drop(s(), "milk".into()), 2000), "Took Milk off shopping list.");
        assert_eq!(go(ListAct::Drop(s(), "bread".into()), 2000), "no: There is no \"bread\" in shopping list.");
        assert_eq!(go(ListAct::Show(s()), 0), "Shopping list:\n• Oat milk\n• Eggs");
        assert_eq!(go(ListAct::All, 0), "• Shopping list: 2 open");
        let mut again = Lists::load(dir.join("l.json"));
        assert_eq!(again.items.len(), 3);
        // Ticked on the phone, then needed again.
        let mut eggs = again.items.iter().find(|i| i.text == "Eggs").unwrap().clone();
        (eggs.done, eggs.at) = (true, 3000);
        assert!(again.take(vec![eggs], 3000).unwrap());
        assert!(again.act(ListAct::Show(s()), 0).0.unwrap().ends_with("✓ Eggs"));
        assert!(again.part(0).0.len() == 3 && !again.part(0).1 && again.part(9).0.is_empty());
        again.act(ListAct::Add(s(), vec!["eggs".into()]), 4000).0.unwrap();
        assert!(again.act(ListAct::Show(s()), 0).0.unwrap().ends_with("• eggs"));
        assert!(again.act(ListAct::Clear(s()), 5000).0.unwrap().contains("2 gone"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
