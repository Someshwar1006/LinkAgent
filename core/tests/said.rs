//! Every sentence in said.txt has to call the right tool. Nothing is carried out here.
//! tools/try-commands.sh shows the whole list.
use linkagent_core::intent::{understand, Intent};

#[test]
fn every_sentence_calls_the_right_tool() {
    let now = "2026-12-26T00:40:00+05:30[Asia/Kolkata]".parse().unwrap();
    let show = std::env::var_os("SHOW").is_some();
    let (mut all, mut bad) = (0, Vec::new());
    for l in include_str!("said.txt").lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let (want, said) = l.split_once(": ").unwrap();
        for s in said.split(" | ") {
            let got = match understand(s, &now) {
                Intent::Do(a) => format!("{a:?}"),
                Intent::Maybe(say, a) => format!("asks \"{say}?\" {a:?}"),
                Intent::Ask(q) => format!("says {q}"),
                Intent::Unknown => "AI".into(),
            };
            let ok = want.split('|').any(|w| got.starts_with(w));
            all += 1;
            if show {
                println!("{} {s:<62} {}", if ok { "ok " } else { "BAD" }, got.chars().take(90).collect::<String>());
            }
            if !ok {
                bad.push(format!("{s}: {got}, not {want}"));
            }
        }
    }
    println!("{} of {all} sentences call the right tool", all - bad.len());
    assert!(bad.is_empty(), "{} of {all} are wrong:\n{}", bad.len(), bad.join("\n"));
}
