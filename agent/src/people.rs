//! Who is in the phone's contacts, by name only, so that "text aakash hi" finds the right person here already.
//! Kept in data/phone/people.json. Nothing of it leaves this laptop.
use linkagent_core::messy::slip;
use linkagent_core::Person;
use std::path::PathBuf;

const MOST: usize = 5000;
/// How many somebody can choose from.
const CHOICES: usize = 6;

pub struct People {
    path: PathBuf,
    pub list: Vec<Person>,
    /// Comes in parts.
    coming: Vec<Person>,
}

/// What a family member may be saved as.
const FAMILY: &[&[&str]] = &[
    &["mom", "mum", "mummy", "mommy", "mother", "amma", "maa", "ma", "aai", "mama"],
    &["dad", "daddy", "papa", "father", "appa", "nana", "baba", "pa", "abba"],
    &["bro", "brother", "bhai", "bhaiya", "anna", "bhaiyya"],
    &["sis", "sister", "didi", "akka", "behen"],
    &["grandma", "granny", "grandmother", "nani", "dadi", "ammamma"],
    &["grandpa", "grandfather", "dada", "thatha", "tatha"],
    &["wife", "wifey"],
    &["husband", "hubby"],
];

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// How well a name fits what was typed, from 0 to 100.
fn fit(typed: &[String], name: &str) -> i32 {
    let have = words(name);
    if typed.is_empty() || have.is_empty() {
        return 0;
    }
    if *typed == have {
        return 100;
    }
    // Every word that was typed has to be somewhere in the name.
    let one = |w: &String| {
        have.iter().enumerate().map(|(i, h)| {
            let first = i32::from(i == 0) * 2;
            if h == w {
                return 92 + first;
            }
            if w.len() >= 3 && h.starts_with(w.as_str()) {
                return 80 + first;
            }
            let off = slip(w, h);
            if w.len() >= 3 && h.len() >= 3 && off <= 1.3 { 74 + first - (off * 8.0) as i32 } else { 0 }
        }).max().unwrap_or(0)
    };
    let worst = typed.iter().map(one).min().unwrap_or(0);
    if worst > 0 || typed.len() > 1 {
        return worst;
    }
    let family = FAMILY.iter().find(|f| f.contains(&typed[0].as_str()));
    if family.is_some_and(|f| have.iter().any(|h| f.contains(&h.as_str()))) { if have.len() == 1 { 90 } else { 78 } } else { 0 }
}

impl People {
    pub fn load(path: PathBuf) -> People {
        let list = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        People { path, list, coming: Vec::new() }
    }

    /// Part of the list from the phone. Says how many there are once all have come.
    pub fn take(&mut self, first: bool, last: bool, list: Vec<Person>) -> Result<Option<usize>, String> {
        if first {
            self.coming.clear();
        }
        if self.coming.len() + list.len() > MOST {
            return Err("Those are too many contacts.".into());
        }
        let good = |p: &Person| !p.name.trim().is_empty() && p.name.len() <= 200 && !p.name.chars().any(char::is_control);
        self.coming.extend(list.into_iter().filter(good));
        if !last {
            return Ok(None);
        }
        self.list = std::mem::take(&mut self.coming);
        let b = serde_json::to_vec(&self.list).map_err(|e| e.to_string())?;
        if let Some(d) = self.path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        crate::devices::replace(&self.path, &b).map_err(|e| format!("Could not save: {e}"))?;
        Ok(Some(self.list.len()))
    }

    pub fn get(&self, name: &str) -> Option<&Person> {
        self.list.iter().find(|p| p.name == name)
    }

    /// The people who may be meant, the likeliest first. Only one if there is no doubt.
    pub fn find(&self, typed: &str) -> Vec<&Person> {
        let w = words(typed);
        let mut l: Vec<(i32, &Person)> = self.list.iter().map(|p| (fit(&w, &p.name), p)).filter(|x| x.0 > 0).collect();
        // Those who are written to most come first, then those with WhatsApp.
        l.sort_by_key(|(n, p)| (-n, !p.star, !p.whats, p.name.len()));
        let Some(best) = l.first().map(|x| x.0) else { return Vec::new() };
        let mut names = std::collections::HashSet::new();
        let mut l: Vec<_> = l.into_iter().filter(|(n, p)| *n >= best - 3 && names.insert(p.name.to_lowercase())).collect();
        // One favourite among several of the same name is the one.
        if l.iter().filter(|x| x.1.star).count() == 1 {
            l.truncate(1);
        }
        l.truncate(CHOICES);
        l.into_iter().map(|x| x.1).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_meant() {
        let dir = std::env::temp_dir().join(format!("la-people-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = People::load(dir.join("p.json"));
        let one = |name: &str, whats: bool, star: bool| Person { name: name.into(), whats, star };
        let l = vec![one("Aakash Rao", true, false), one("Aakash Gym", true, false), one("Amma", true, true), one("Ravi Kumar", true, false), one("Ravi", false, false), one("Priya", true, false), one("Plumber Suresh", false, false)];
        assert_eq!(p.take(true, false, l[..3].to_vec()), Ok(None));
        assert_eq!(p.take(false, true, l[3..].to_vec()), Ok(Some(7)));
        let p = People::load(dir.join("p.json"));
        let who = |s: &str| p.find(s).iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        assert_eq!(who("aakash"), ["Aakash Rao", "Aakash Gym"]);
        assert_eq!(who("aakash rao"), ["Aakash Rao"]);
        assert_eq!(who("akash rao"), ["Aakash Rao"]);
        assert_eq!(who("mom"), ["Amma"]);
        assert_eq!(who("ravi"), ["Ravi"]);
        assert_eq!(who("ravi kumar"), ["Ravi Kumar"]);
        assert_eq!(who("pirya"), ["Priya"]);
        assert_eq!(who("suresh"), ["Plumber Suresh"]);
        assert!(who("zed").is_empty() && who("").is_empty() && who("9876543210").is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
