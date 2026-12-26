//! The small AI that understands a sentence when the rules do not: FunctionGemma with 270 million parameters, trained on
//! LinkAgent's own tools (tools/train). It names a tool, `linkagent_core::tools` makes a plain sentence of that, and the
//! parser has to understand the sentence. So it can do nothing that could not be typed, and nothing leaves this laptop.
//! It is loaded for the first such sentence, and leaves the memory again after ten minutes without one.
use crate::mind::{ask, free, serve};
use linkagent_core::tools;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::process::Child;

pub const MODEL: &str = "linkagent.gguf";
/// As sure as this it does not ask back, below the second one the large AI is asked instead.
pub const SURE: f64 = 0.85;
pub const MAYBE: f64 = 0.45;
/// It takes about 350 MB.
const ROOM: u64 = 900_000;
/// The first time the model has to come from a slow drive.
const PATIENCE: Duration = Duration::from_secs(12);
const REST: Duration = Duration::from_secs(600);
const LONGEST: usize = 300;

pub struct Ear {
    root: PathBuf,
    gpu: bool,
    live: tokio::sync::Mutex<Option<Live>>,
}

struct Live {
    child: Child,
    port: u16,
    key: String,
    used: Instant,
}

/// What it made of a sentence.
#[derive(Debug, PartialEq)]
pub struct Heard {
    /// Plain sentences for the parser, in their order.
    pub says: Vec<String>,
    /// From 0 to 1.
    pub sure: f64,
}

impl Ear {
    pub fn new(root: &Path, gpu: bool) -> Ear {
        Ear { root: root.into(), gpu, live: Default::default() }
    }

    pub fn here(&self) -> bool {
        self.root.join("models").join(MODEL).is_file()
    }

    /// None if there is no such AI here, or if it leaves the sentence to the large one.
    pub async fn hear(&self, sentence: &str) -> Option<Heard> {
        let text = sentence.replace(['<', '>'], " ").split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() || text.len() > LONGEST || !self.here() {
            return None;
        }
        tokio::time::timeout(PATIENCE, self.listen(&text)).await.ok()?
    }

    async fn listen(&self, text: &str) -> Option<Heard> {
        let mut live = self.live.lock().await;
        if live.as_mut().is_none_or(|l| !matches!(l.child.try_wait(), Ok(None))) {
            *live = self.start();
        }
        let l = live.as_mut()?;
        while !matches!(ask(l.port, &l.key, "GET", "/health", "").await, Some((200, _))) {
            if !matches!(l.child.try_wait(), Ok(None)) {
                *live = None;
                return None;
            }
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
        l.used = Instant::now();
        let (code, answer) = ask(l.port, &l.key, "POST", "/completion", &body(text).to_string()).await?;
        (code == 200).then(|| read(&serde_json::from_str(&answer).ok()?, text)).flatten()
    }

    fn start(&self) -> Option<Live> {
        if free().is_none_or(|k| k < ROOM) {
            return None;
        }
        let model = self.root.join("models").join(MODEL);
        let mut args: Vec<&str> = vec!["-c", "640", "--special"];
        if !self.gpu {
            args.extend(["--device", "none", "-ngl", "0", "-t", "4"]);
        }
        let (child, port, key) = serve(&self.root, &model, &args, self.gpu)?;
        Some(Live { child, port, key, used: Instant::now() })
    }

    /// Leaves the memory after a while without a question.
    pub fn rest(&self) {
        if let Ok(mut l) = self.live.try_lock() {
            if l.as_ref().is_some_and(|l| l.used.elapsed() > REST) {
                *l = None;
            }
        }
    }
}

/// The same words around the sentence as in tools/train/train.py. It learned small letters only.
fn body(text: &str) -> Value {
    json!({
        "prompt": format!("<start_of_turn>user\n{}<end_of_turn>\n<start_of_turn>model\n", text.to_lowercase()),
        "n_predict": 120, "temperature": 0, "n_probs": 1, "cache_prompt": false,
        "stop": ["<end_of_turn>", "<start_function_response>"],
    })
}

fn read(v: &Value, text: &str) -> Option<Heard> {
    let calls = tools::calls(v["content"].as_str()?);
    let sure = v["completion_probabilities"].as_array()?.iter().filter_map(|t| t["logprob"].as_f64()).sum::<f64>().exp();
    let low = text.to_lowercase();
    let says: Option<Vec<String>> = calls
        .into_iter()
        .map(|(name, mut args)| {
            // Names and messages get their capital letters back.
            for a in args.values_mut() {
                if let (true, Some(i)) = (low.len() == text.len(), low.find(a.as_str())) {
                    *a = text.get(i..i + a.len()).unwrap_or(a).to_string();
                }
            }
            tools::sentence(&name, &args)
        })
        .collect();
    says.filter(|l| !l.is_empty()).map(|says| Heard { says, sure })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_answer() {
        let v = json!({
            "content": "<start_function_call>call:message{person:<escape>ravi<escape>,text:<escape>i'm late<escape>}<end_function_call>",
            "completion_probabilities": [{"logprob": -0.05}, {"logprob": -0.0513}],
        });
        let h = read(&v, "tel Ravi I'm late").unwrap();
        assert_eq!(h.says, ["send a message to Ravi saying I'm late"]);
        assert!((h.sure - 0.9036).abs() < 0.001);
        // Left to the large one, or nothing at all.
        assert_eq!(read(&json!({"content": "<start_function_call>call:ask{}<end_function_call>", "completion_probabilities": []}), "why"), None);
        assert_eq!(read(&json!({"content": "Sorry", "completion_probabilities": []}), "why"), None);
        assert!(body("Volume <b>").to_string().contains("volume <b>"));
    }
}
