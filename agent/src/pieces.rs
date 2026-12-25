//! Several commands in one message, such as "vol 40 n puase the music".
use linkagent_core::intent::{self, Action, Intent};
use jiff::Zoned;

const STEPS: usize = 12;

pub fn several(text: &str, now: &Zoned) -> Option<Vec<(String, Action)>> {
    if text.len() > 300 {
        return None;
    }
    let l = pieces(text, |t| match intent::understand(t, now) {
        Intent::Do(a) => Some(a),
        _ => None,
    });
    // What is in the clipboard stays out of the log, which only works for a command of its own.
    l.ok().filter(|l| (2..=STEPS).contains(&l.len()) && !l.iter().any(|s| s.1 == Action::ClipboardGet))
}

/// Cuts a sentence at "and" and commas so that `read` makes sense of each piece.
fn pieces(text: &str, read: impl Fn(&str) -> Option<Action>) -> Result<Vec<(String, Action)>, String> {
    let joins = |w: &str| matches!(w.to_lowercase().as_str(), "and" | "then" | "n" | "&" | "nd" | "adn" | "thn");
    let mut words: Vec<String> = Vec::new();
    let mut cuts = vec![0];
    for w in text.split_whitespace() {
        let end = w.ends_with([',', ';']);
        if joins(w) && !words.is_empty() {
            cuts.push(words.len());
        }
        words.push(w.trim_end_matches([',', ';']).to_string());
        if end {
            cuts.push(words.len());
        }
    }
    cuts.push(words.len());
    cuts.dedup();
    let part = |a: usize, b: usize| {
        let skip = words[a..b].iter().take_while(|w| joins(w)).count();
        words[a + skip..b].join(" ")
    };
    // Tries the shortest pieces first and longer ones if the rest makes no sense then. `dead` starts lead nowhere.
    let (mut out, mut dead, mut i, mut from) = (Vec::<(usize, String, Action)>::new(), vec![false; cuts.len()], 0, 1);
    while i + 1 < cuts.len() {
        let hit = (from..cuts.len()).filter(|j| !dead[*j]).find_map(|j| read(&part(cuts[i], cuts[j])).map(|a| (j, a)));
        match hit {
            Some((j, a)) => {
                out.push((i, part(cuts[i], cuts[j]), a));
                (i, from) = (j, j + 1);
            }
            None => {
                dead[i] = true;
                let Some((before, ..)) = out.pop() else {
                    let n = (0..cuts.len() - 1).rfind(|n| dead[*n]).unwrap_or(0);
                    return Err(format!("I do not understand \"{}\".", part(cuts[n], cuts[n + 1])));
                };
                (from, i) = (i + 1, before);
            }
        }
    }
    Ok(out.into_iter().map(|(_, t, a)| (t, a)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use linkagent_core::intent::Media;

    #[test]
    fn several_at_once() {
        let now = Zoned::now();
        let l = |t: &str| several(t, &now).map(|l| l.into_iter().map(|s| s.1).collect::<Vec<_>>());
        assert_eq!(l("vol 40 n puase teh musci"), Some(vec![Action::VolumeSet(40), Action::Media(Media::Pause)]));
        assert_eq!(l("opn spotfy, brigtness 30 and lcok"), Some(vec![Action::Open("spotfy".into()), Action::BrightnessSet(30), Action::Lock]));
        // The words between "and" belong together if they only mean something that way.
        let t = "volume 80, open spotify, then remind me in 1 hour to buy bread and butter";
        let words: Vec<_> = several(t, &now).unwrap().into_iter().map(|s| s.0).collect();
        assert_eq!(words, ["volume 80", "open spotify", "remind me in 1 hour to buy bread and butter"]);
        for one in ["show my clipboard and lock", "open tom and jerry", "play music and chill", "volume 40", "salt and pepper", ""] {
            assert_eq!(l(one), None, "{one}");
        }
    }
}
