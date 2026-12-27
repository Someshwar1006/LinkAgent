//! What the kernel says since the laptop started, as `dmesg` shows it. Read from the journal, which needs no password for its owner.
use linkagent_core::chat::KernelLine;
use std::time::Duration;

/// What is left out: the firewall writes a line for every stranger in the Wi-Fi, and nobody finds anything else among them.
const NOISE: &str = "[UFW ";
/// Together they have to fit into one message.
const ROOM: usize = 44_000;
const LONG: usize = 400;

/// The newest lines, the oldest of them first, and how many of the firewall's were left out. Without `all` only warnings and worse.
pub async fn read(all: bool) -> Result<(Vec<KernelLine>, u32), String> {
    let mut c = tokio::process::Command::new("journalctl");
    c.args(["--dmesg", "--boot", "--quiet", "--no-pager", "--output=json", "--output-fields=MESSAGE,PRIORITY", "--lines=6000"]);
    if !all {
        c.arg("--priority=warning");
    }
    c.stdin(std::process::Stdio::null()).kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(15), c.output()).await.map_err(|_| "The kernel log takes too long to read.")?;
    let out = out.map_err(|e| format!("The kernel log cannot be read: {e}"))?;
    if !out.status.success() || (out.stdout.is_empty() && all) {
        return Err("This laptop does not let LinkAgent read the kernel log.".into());
    }
    Ok(sort(&String::from_utf8_lossy(&out.stdout)))
}

fn sort(json: &str) -> (Vec<KernelLine>, u32) {
    let (mut l, mut noise): (Vec<KernelLine>, u32) = (Vec::new(), 0);
    for line in json.lines() {
        let Ok(o) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        // Words that are not UTF-8 come as a list of bytes.
        let text = match &o["MESSAGE"] {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Array(b) => String::from_utf8_lossy(&b.iter().filter_map(|b| b.as_u64().map(|b| b as u8)).collect::<Vec<_>>()).into_owned(),
            _ => continue,
        };
        if text.starts_with(NOISE) {
            noise += 1;
            continue;
        }
        let num = |k: &str| o[k].as_str().and_then(|s| s.parse::<i64>().ok());
        let text: String = text.trim_end().chars().filter(|c| !c.is_control() || *c == '\t').take(LONG).collect();
        let at = num("__REALTIME_TIMESTAMP").unwrap_or(0) / 1_000_000;
        match l.last_mut() {
            Some(k) if k.text == text => (k.n, k.at) = (k.n + 1, at),
            _ => l.push(KernelLine { level: num("PRIORITY").unwrap_or(6) as u8, at, text, n: 1 }),
        }
    }
    let mut room = ROOM;
    let keep = l.iter().rev().take_while(|k| { let n = serde_json::to_string(k).map_or(0, |s| s.len() + 1); room = room.saturating_sub(n); room > 0 }).count();
    (l.split_off(l.len() - keep), noise)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_lines_without_the_firewall() {
        let one = |p: u8, at: u64, m: &str| format!("{{\"PRIORITY\":\"{p}\",\"__REALTIME_TIMESTAMP\":\"{at}000000\",\"MESSAGE\":{m}}}\n");
        let s = one(3, 5, "\"usb 1-2: broken\"") + &one(4, 6, "\"[UFW BLOCK] IN=wlan0\"") + &one(3, 7, "\"usb 1-2: broken\"") + &one(6, 8, "[104,105,255]") + "rubbish\n";
        let (l, noise) = sort(&s);
        assert_eq!((l.len(), noise), (2, 1));
        assert_eq!((l[0].level, l[0].at, l[0].n, l[0].text.as_str()), (3, 7, 2, "usb 1-2: broken"));
        assert!(l[1].text.starts_with("hi"));
        let many: String = (0..5000).map(|i| one(6, i, &format!("\"line {i} {}\"", "\\\"é".repeat(60)))).collect();
        let (l, _) = sort(&many);
        assert!(l.last().unwrap().text.starts_with("line 4999") && l.len() > 50);
        assert!(serde_json::to_string(&l).unwrap().len() < linkagent_core::MAX_PLAIN - 1000);
    }
}
