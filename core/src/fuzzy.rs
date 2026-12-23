//! Typo-tolerant word matching.

/// Edit distance where swapping two neighbouring letters counts as one edit.
pub fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    // First row and column: turning a word into nothing costs its length.
    let cell = |i, j| {
        if i == 0 {
            j
        } else if j == 0 {
            i
        } else {
            0
        }
    };
    let mut d: Vec<Vec<usize>> = (0..=a.len()).map(|i| (0..=b.len()).map(|j| cell(i, j)).collect()).collect();
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = best;
        }
    }
    d[a.len()][b.len()]
}

/// Is `word` a likely typo of the command word `want`? Four-letter words only allow
/// swapped letters, so "look" never becomes "lock".
pub fn command_word(word: &str, want: &str) -> bool {
    if word == want {
        return true;
    }
    if distance(word, want) != 1 {
        return false;
    }
    if want.len() >= 6 {
        return true;
    }
    let sorted = |s: &str| {
        let mut c: Vec<char> = s.chars().collect();
        c.sort_unstable();
        c
    };
    want.len() >= 4 && sorted(word) == sorted(want)
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

fn word_score(q: &str, n: &str) -> f64 {
    if q == n {
        return 1.0;
    }
    if q.len() >= 3 && n.starts_with(q) {
        return 0.9;
    }
    let (ql, nl) = (q.chars().count(), n.chars().count());
    let shared = q.chars().zip(n.chars()).take_while(|(a, b)| a == b).count();
    if shared >= 5 && shared as f64 >= 0.6 * ql.max(nl) as f64 {
        return 0.85;
    }
    if ql < 4 {
        return 0.0;
    }
    let s = 1.0 - distance(q, n) as f64 / ql.max(nl) as f64;
    if s >= 0.7 {
        s
    } else {
        0.0
    }
}

/// "V" and "five" mean 5, as in the names of game sequels.
fn number(w: &str) -> Option<&'static str> {
    const N: [(&str, &str, &str); 10] = [
        ("i", "one", "1"),
        ("ii", "two", "2"),
        ("iii", "three", "3"),
        ("iv", "four", "4"),
        ("v", "five", "5"),
        ("vi", "six", "6"),
        ("vii", "seven", "7"),
        ("viii", "eight", "8"),
        ("ix", "nine", "9"),
        ("x", "ten", "10"),
    ];
    N.iter().find(|(r, s, _)| *r == w || *s == w).map(|x| x.2)
}

/// "gta5" as "gta 5".
fn split_digits(s: &str) -> String {
    let mut out = String::new();
    let mut last = ' ';
    for c in s.chars() {
        if last.is_alphanumeric() && c.is_alphanumeric() && last.is_ascii_digit() != c.is_ascii_digit() {
            out.push(' ');
        }
        out.push(c);
        last = c;
    }
    out
}

/// Is `q` made of the first letters of neighbouring words, like "gta" in "Grand Theft Auto V"?
fn initials(q: &str, n: &[String]) -> bool {
    let len = q.chars().count();
    len >= 2 && n.windows(len).any(|w| w.iter().zip(q.chars()).all(|(w, c)| w.starts_with(c)))
}

/// 0 to 100: how well a spoken-style query matches a display name.
pub fn name_score(query: &str, name: &str) -> f64 {
    score(query, name).max(score(&split_digits(query), name))
}

fn score(query: &str, name: &str) -> f64 {
    let (q, n) = (words(query), words(name));
    if q.is_empty() || n.is_empty() {
        return 0.0;
    }
    if q == n {
        return 100.0;
    }
    if q.concat() == n.concat() {
        return 98.0;
    }
    let mut sum = 0.0;
    for w in &q {
        let same_number = |x: &String| number(w).unwrap_or(w) == number(x).unwrap_or(x);
        let mut best = n.iter().map(|x| if same_number(x) { 1.0 } else { word_score(w, x) }).fold(0.0, f64::max);
        if best < 0.92 && initials(w, &n) {
            best = 0.92;
        }
        if best == 0.0 {
            return 0.0;
        }
        sum += best;
    }
    sum / q.len() as f64 * 88.0 + 8.0 * (q.len() as f64 / n.len() as f64).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typos() {
        assert!(command_word("opne", "open"));
        assert!(command_word("remnd", "remind"));
        assert!(command_word("volum", "volume"));
        assert!(!command_word("look", "lock"));
        assert!(!command_word("clock", "lock"));
        assert!(!command_word("pen", "open"));
    }

    #[test]
    fn names() {
        assert_eq!(name_score("firefox", "Firefox"), 100.0);
        assert!(name_score("firefix", "Firefox") > 70.0);
        assert!(name_score("chrome", "Google Chrome") - name_score("chrome", "Chromium") < 15.0);
        assert_eq!(name_score("libre office", "LibreOffice"), 98.0);
        assert_eq!(name_score("banana", "Firefox"), 0.0);
    }

    #[test]
    fn games() {
        for q in ["gta v", "gta 5", "gta5", "GTAV", "gta five", "grand theft auto 5", "gta"] {
            assert!(name_score(q, "Grand Theft Auto V") >= 62.0, "{q}");
            assert!(name_score(q, "Grand Theft Auto V Legacy") >= 62.0, "{q}");
        }
        assert_eq!(name_score("gta v", "Grand Theft Auto IV"), 0.0);
        assert_eq!(name_score("gta v", "Grand Theft Auto VI"), 0.0);
        assert!(name_score("witcher 3", "The Witcher 3: Wild Hunt") >= 62.0);
        assert!(name_score("cs2", "Counter-Strike 2") >= 62.0);
        assert!(name_score("rdr2", "Red Dead Redemption 2") >= 62.0);
        assert_eq!(name_score("half life 2", "Half-Life"), 0.0);
        assert!(name_score("elden ring", "ELDEN RING") == 100.0);
    }
}
