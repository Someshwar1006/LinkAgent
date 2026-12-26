//! The small AI on this laptop, for one thing only: telling a long conversation in a sentence. It runs on the processor,
//! without any video memory, only while it is needed, and reaches nothing: no internet, no commands.
//! What it says is dropped if it holds a number that is not in the conversation.
use crate::ai::exchange;
use crate::inbox::Long;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::net::TcpStream;

/// It takes about 1.1 GB, and the laptop needs some, too.
const ROOM: u64 = 1_900_000;
const START: Duration = Duration::from_secs(40);
const EACH: Duration = Duration::from_secs(25);
/// About 1500 tokens. The newest part counts.
const MOST: usize = 4500;

/// The program and the model, if both are there.
#[derive(Debug, Clone, PartialEq)]
pub struct Mind {
    root: PathBuf,
    model: PathBuf,
}

/// The program that runs such models: beside LinkAgent, in the path, or in the folder with the user's AI tools.
fn program(root: &Path) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let near = std::fs::read_dir(root.parent()?.join("Projects/tools/llama")).into_iter().flatten().flatten().map(|e| e.path());
    std::iter::once(root.join("ai")).chain(std::env::split_paths(&path)).chain(near).map(|d| d.join("llama-server")).find(|p| p.is_file())
}

/// Starts it for one model, for this program alone. It ends when the child is dropped, and with this program.
pub fn serve(root: &Path, model: &Path, args: &[&str], gpu: bool) -> Option<(tokio::process::Child, u16, String)> {
    let program = program(root)?;
    let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|s| s.local_addr()).ok()?.port();
    let key = linkagent_core::hex(&linkagent_core::random());
    let own = program.parent().unwrap_or(Path::new("/"));
    let mut c = tokio::process::Command::new(&program);
    c.arg("-m").arg(model).args(["--host", "127.0.0.1", "--port", &port.to_string(), "-np", "1"]).args(args);
    c.env("LLAMA_API_KEY", &key);
    if gpu {
        // The card's libraries come with the user's Python tools, if they are not installed.
        let more = root.parent()?.join("Projects/env/lib");
        let python = std::fs::read_dir(more).into_iter().flatten().flatten().map(|e| e.path().join("site-packages/nvidia"));
        let dirs = python.flat_map(|d| [d.join("cuda_runtime/lib"), d.join("cublas/lib")]).filter(|d| d.is_dir());
        c.env("LD_LIBRARY_PATH", std::env::join_paths(std::iter::once(own.to_path_buf()).chain(dirs)).ok()?);
    } else {
        // Not even a look at the graphics card, whose memory belongs to others.
        c.env("CUDA_VISIBLE_DEVICES", "").env("LD_LIBRARY_PATH", own);
    }
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
    // SAFETY: both calls are allowed between fork and exec, and touch only the new process.
    unsafe {
        c.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            libc::nice(10);
            Ok(())
        });
    }
    c.spawn().map_err(|e| eprintln!("small AI: {e}")).ok().map(|child| (child, port, key))
}

impl Mind {
    /// The model is in LinkAgent's folder "models", the program in the path or in the folder with the user's AI tools.
    pub fn find(root: &Path) -> Option<Mind> {
        // The one that understands sentences is in there, too, and cannot do this.
        let model = |e: std::fs::DirEntry| Some(e.path()).filter(|p| p.extension().is_some_and(|x| x == "gguf") && !p.ends_with(crate::ear::MODEL));
        let model = std::fs::read_dir(root.join("models")).ok()?.flatten().find_map(model)?;
        program(root)?;
        Some(Mind { root: root.into(), model })
    }

    pub fn name(&self) -> String {
        self.model.file_stem().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// Each conversation in a sentence, as far as that worked. Takes a few seconds for each.
    pub async fn shorten(&self, l: Vec<Long>) -> Vec<(String, String)> {
        if free().is_none_or(|k| k < ROOM) {
            return Vec::new();
        }
        let args = ["--device", "none", "-ngl", "0", "-t", "4", "-c", "2560", "--jinja", "--reasoning-budget", "0"];
        let Some((mut child, port, key)) = serve(&self.root, &self.model, &args, false) else { return Vec::new() };
        let ready = async {
            loop {
                if matches!(ask(port, &key, "GET", "/health", "").await, Some((200, _))) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        };
        let mut out = Vec::new();
        tokio::select! {
            _ = child.wait() => return out,
            r = tokio::time::timeout(START, ready) => if r.is_err() { return out },
        }
        for x in l {
            let r = tokio::time::timeout(EACH, ask(port, &key, "POST", "/v1/chat/completions", &body(&x.text).to_string())).await;
            let Ok(Some((200, answer))) = r else { continue };
            let said = serde_json::from_str::<Value>(&answer).ok().and_then(|v| v["choices"][0]["message"]["content"].as_str().map(String::from));
            if let Some(s) = said.and_then(|s| sound(&s, &x.text)) {
                out.push((x.who, s));
            }
        }
        let _ = child.kill().await;
        out
    }
}

/// Free memory in kilobytes.
pub fn free() -> Option<u64> {
    let m = std::fs::read_to_string("/proc/meminfo").ok()?;
    m.lines().find_map(|l| l.strip_prefix("MemAvailable:"))?.trim().trim_end_matches(" kB").parse().ok()
}

fn body(text: &str) -> Value {
    let skip = text.char_indices().rev().nth(MOST).map_or(0, |(i, _)| i);
    let turn = |role: &str, s: &str| json!({"role": role, "content": s});
    json!({
        "messages": [
            turn("system", "Write one short sentence: what I have to do or know, with names, times and amounts exactly as written. Add nothing."),
            turn("user", "Tina: movie at 9 not 8\nSam: ok\nTina: bring cash, 300 each"),
            turn("assistant", "The movie is at 9, not 8, and Tina asks everyone to bring 300 in cash."),
            turn("user", "Papa: beta doodh le aana\nPapa: aur 7 baje tak aa jana"),
            turn("assistant", "Papa asks you to bring milk and to be home by 7."),
            turn("user", &text[skip..]),
        ],
        "max_tokens": 70, "temperature": 0, "chat_template_kwargs": {"enable_thinking": false}
    })
}

/// One line without anything that a chat would show as more than words, or None if a number in it was made up.
fn sound(s: &str, from: &str) -> Option<String> {
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !matches!(c, '*' | '#' | '`')).take(300).collect();
    let numbers = |s: &str| s.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty()).map(|n| n.trim_start_matches('0').to_string()).collect::<Vec<_>>();
    let known = numbers(from);
    (s.len() > 8 && numbers(&s).iter().all(|n| known.contains(n))).then_some(s)
}

pub async fn ask(port: u16, key: &str, how: &str, path: &str, body: &str) -> Option<(u16, String)> {
    let s = TcpStream::connect(("127.0.0.1", port)).await.ok()?;
    let head = format!("{how} {path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {key}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n", body.len());
    let raw = exchange(s, &(head + body)).await.ok()?;
    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text.split_once("\r\n\r\n")?;
    Some((head.split_whitespace().nth(1)?.parse().ok()?, body.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn made_up_numbers_are_dropped() {
        let from = "Ravi: train is at 6:40 am not 7\nAsha: pay Ravi 1200 by tonight";
        assert_eq!(sound("The train is at **6:40**,\nnot 7.", from).unwrap(), "The train is at 6:40, not 7.");
        assert_eq!(sound("Pay Ravi 1500 tonight.", from), None);
        assert_eq!(sound("ok", from), None);
        assert!(body(&"ä".repeat(9000)).to_string().len() < 11_000);
    }

    /// With the real model, if it is here: cargo test -- --ignored small_ai
    #[tokio::test]
    #[ignore = "needs the model and a gigabyte of memory"]
    async fn small_ai() {
        let m = Mind::find(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()).expect("no model");
        let l = vec![Long { who: "Trip".into(), text: "Ravi: guys train is at 6:40 am not 7\nAsha: who has the tickets\nRavi: me. bring id proof everyone\nAsha: pay Ravi 1200 by tonight pls".into() }];
        let r = m.shorten(l).await;
        println!("{r:?}");
        assert_eq!(r.len(), 1);
    }
}
