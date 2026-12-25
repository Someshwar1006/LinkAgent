//! The last resort for sentences the local parser does not know. Gemini turns the sentence into a short list of
//! steps. It never acts: every step must be something this program already knows, and the user approves the list.
//! Only the sentence itself is sent. No file names, clipboard, screenshots or reminders.
use crate::files::{By, FOLDERS};
use crate::intent::{self, Action, Intent};
use crate::paths::Paths;
use jiff::Zoned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

const MAX_ANSWER: u64 = 256 * 1024;
const MAX_SENTENCE: usize = 500;
const MAX_STEPS: usize = 8;
const MAX_ANSWER_TEXT: usize = 1500;

/// "ai" in data/config.json.
#[derive(Clone, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    pub model: String,
    pub per_minute: usize,
    pub per_day: u64,
    pub url: String,
}

impl Default for Settings {
    fn default() -> Self {
        // Below what free accounts are reported to get, so the limit met first is this one, with a clear message.
        let (model, url) = ("gemini-3.5-flash-lite".into(), "https://generativelanguage.googleapis.com".into());
        Settings { enabled: true, model, per_minute: 8, per_day: 200, url }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase", deny_unknown_fields)]
pub enum Step {
    /// A sentence for the local parser, so the AI can do nothing that the user could not type.
    Say {
        text: String,
    },
    Sort {
        folder: String,
        by: By,
    },
    /// Only words, for questions that need no action.
    Answer {
        text: String,
    },
}

#[derive(Default, Serialize, Deserialize)]
struct Day {
    requests: u64,
    #[serde(default)]
    from_cache: u64,
    #[serde(default)]
    failed: u64,
    #[serde(default)]
    tokens: u64,
}

pub struct Ai {
    pub settings: Settings,
    paths: Paths,
    recent: std::cell::RefCell<Vec<Instant>>,
}

/// What a step may say. Reading the clipboard is left out: that is only for when the user asks in plain words.
pub fn allowed(text: &str, now: &Zoned) -> Option<Action> {
    match intent::parse(text, now) {
        Intent::Do(
            Action::ClipboardGet
            | Action::Forget(_)
            | Action::Undo
            | Action::AiUsage
            | Action::SendFile(_)
            | Action::Phone(_)
            | Action::Fetch(_)
            | Action::Text(..)
            | Action::Sms(..)
            | Action::Call(..)
            | Action::Dial(_)
            | Action::Plan(_)
            | Action::Who
            | Action::Help,
        ) => None,
        Intent::Do(Action::Look(l)) if !l.harmless() => None,
        Intent::Do(a) => Some(a),
        _ => None,
    }
}

fn check(steps: &[Step], now: &Zoned) -> Result<(), String> {
    let good = |s: &Step| match s {
        Step::Say { text } => text.len() <= MAX_SENTENCE && allowed(text, now).is_some(),
        Step::Answer { text } => !text.trim().is_empty() && text.len() <= MAX_ANSWER_TEXT,
        Step::Sort { folder, .. } => FOLDERS.contains(&folder.as_str()),
    };
    match steps.len() {
        0 => Err("I don't know how to do that, and the AI has no way to do it with what I can do.".into()),
        n if n > MAX_STEPS => Err("The AI's plan was too long, so I dropped it.".into()),
        _ if steps.iter().all(good) => Ok(()),
        _ => Err("The AI suggested something I am not able or allowed to do, so I dropped its plan.".into()),
    }
}

const RULES: &str = r#"You are LinkAgent, a friendly, brief assistant on the user's laptop and phone. Turn the user's request to their laptop into steps. The user types fast: read past typos, missing letters, slang and mixed-up word order, and use the most likely meaning. You cannot do anything else.
A step is one of:
- {"do":"say","text":"..."} with a sentence in exactly one of these forms: "open NAME", "volume N", "volume up", "volume down", "mute", "unmute", "brightness N", "brightness up", "brightness down", "close NAME", "google WORDS", "find file WORDS", "set a timer for N minutes", "sleep in N minutes", "play", "pause", "next song", "previous song", "what's playing", "pause NAME", "play NAME", "NAME volume N", "mute NAME" for one program such as Spotify or YouTube, "lock", "battery", "take a screenshot", "what's running", "sleep", "shut down", "restart", "reminders", "remind me in 20 minutes to TEXT", "remind me at 5pm to TEXT", "remind me tomorrow at 9am to TEXT", "remind me every weekday at 8am to TEXT", "cancel reminder WORDS", "downloads", "pause the download", "resume the download", "shut down when the download is done", "show my screen", "tell me when NAME is done", and about the phone's messages "what did I miss", "who is waiting for a reply", "messages from NAME", "how much did I spend this week", "any parcels", "which bills are due", "morning brief". For lists: "shopping list", "add THING, THING to my shopping list", "note: TEXT". N is 0 to 100.
- {"do":"sort","folder":"Downloads","by":"type"} moves loose files into subfolders. The folder is Downloads, Desktop, Documents, Pictures, Music or Videos. "by" is "type" or "month".
- {"do":"answer","text":"..."} answers a question or small talk in at most three plain sentences, without markdown. Use it alone. If something cannot be done with the steps above, say so in an answer and name what you can do instead. Never claim to have done or seen something.
Use as few steps as possible."#;

fn body(sentence: &str) -> Value {
    let schema = json!({
        "type": "object",
        "properties": {"steps": {"type": "array", "items": {
            "type": "object",
            "properties": {
                "do": {"type": "string", "enum": ["say", "sort", "answer"]},
                "text": {"type": "string"},
                "folder": {"type": "string", "enum": FOLDERS},
                "by": {"type": "string", "enum": ["type", "month"]}
            },
            "required": ["do"]
        }}},
        "required": ["steps"]
    });
    json!({
        "systemInstruction": {"parts": [{"text": RULES}]},
        "contents": [{"role": "user", "parts": [{"text": sentence}]}],
        "generationConfig": {"responseFormat": {"text": {"mimeType": "APPLICATION_JSON", "schema": schema}}}
    })
}

/// The steps in Gemini's answer, and the tokens it counted.
fn read(answer: &Value) -> Result<(Vec<Step>, u64), String> {
    let tokens = answer["usageMetadata"]["totalTokenCount"].as_u64().unwrap_or(0);
    let parts = answer["candidates"][0]["content"]["parts"].as_array();
    let text: String = parts.into_iter().flatten().filter(|p| p["thought"] != true).filter_map(|p| p["text"].as_str()).collect();
    let mut plan: Value = serde_json::from_str(&text).map_err(|_| "The AI's answer made no sense, so I dropped it.")?;
    let steps = plan["steps"].as_array_mut().map(std::mem::take).unwrap_or_default();
    // Models like to fill in fields that belong to the other kind of step. Unknown ones still fail.
    let clean = steps.into_iter().map(|mut s| {
        let extra: &[&str] = if s["do"] == "sort" { &["text"] } else { &["folder", "by"] };
        if let Some(o) = s.as_object_mut() {
            extra.iter().for_each(|k| drop(o.remove(*k)));
        }
        serde_json::from_value(s)
    });
    let steps =
        clean.collect::<Result<Vec<Step>, _>>().map_err(|_| "The AI's plan was not in the agreed form, so I dropped it.")?;
    Ok((steps, tokens))
}

impl Ai {
    pub fn new(settings: Settings, paths: Paths) -> Ai {
        Ai { settings, paths, recent: Default::default() }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.paths.root.join("data").join(name)
    }

    /// From .env.local, which only the user writes. Read each time, so a new key works at once.
    fn key(&self) -> Option<String> {
        let text = std::fs::read_to_string(self.paths.root.join(".env.local")).ok()?;
        let line = |l: &str| {
            Some(
                l.trim()
                    .trim_start_matches("export ")
                    .strip_prefix("GEMINI_API_KEY")?
                    .trim()
                    .strip_prefix('=')?
                    .trim()
                    .to_string(),
            )
        };
        let key = text.lines().find_map(line)?;
        let key = key.trim_matches(['"', '\'']).to_string();
        // It goes into a request header, so nothing that could end the line.
        (!key.is_empty() && key.bytes().all(|b| b.is_ascii_graphic())).then_some(key)
    }

    fn load<T: serde::de::DeserializeOwned + Default>(&self, name: &str) -> T {
        std::fs::read(self.file(name)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn save(&self, name: &str, v: &impl Serialize) {
        let text = serde_json::to_vec_pretty(v).map_err(std::io::Error::from);
        let r = text.and_then(|t| crate::devices::replace(&self.file(name), &t));
        if let Err(e) = r {
            eprintln!("{name}: {e}");
        }
    }

    fn count(&self, now: &Zoned, f: impl Fn(&mut Day)) {
        let mut days: BTreeMap<String, Day> = self.load("ai-usage.json");
        f(days.entry(now.date().to_string()).or_default());
        while days.len() > 60 {
            days.pop_first();
        }
        self.save("ai-usage.json", &days);
    }

    pub fn usage(&self, now: &Zoned) -> String {
        let days: BTreeMap<String, Day> = self.load("ai-usage.json");
        let none = Day::default();
        let today = days.get(&now.date().to_string()).unwrap_or(&none);
        let state = match (self.settings.enabled, self.key()) {
            (false, _) => "off in data/config.json".to_string(),
            (_, None) => "off, because there is no GEMINI_API_KEY in .env.local".to_string(),
            _ => format!("on, {}", self.settings.model),
        };
        let mode = std::fs::metadata(self.paths.root.join(".env.local")).map_or(0, |m| m.permissions().mode());
        let state = match mode & 0o077 {
            0 => state,
            _ => format!("{state}\nOther users of this laptop can read your key. Fix it with: chmod 600 .env.local"),
        };
        let all: u64 = days.values().map(|d| d.requests).sum();
        format!(
            "AI: {state}\nToday: {} of {} requests, {} tokens, {} failed, {} answered from memory\nLast {} days with use: {all} requests",
            today.requests, self.settings.per_day, today.tokens, today.failed, today.from_cache, days.len()
        )
    }

    /// Which AI does what, for the one who asks.
    pub fn who(&self, root: &std::path::Path) -> String {
        let far = match (self.settings.enabled, self.key()) {
            (true, Some(_)) => {
                let days: BTreeMap<String, Day> = self.load("ai-usage.json");
                let n = days.get(&Zoned::now().date().to_string()).map_or(0, |d| d.requests);
                format!("Gemini ({}) helps when the rules don't. I asked it {n} of {} times today.", self.settings.model, self.settings.per_day)
            }
            _ => "Gemini is switched off, because there is no key for it.".to_string(),
        };
        let near = match crate::mind::Mind::find(root) {
            Some(m) => format!("A small AI on this laptop ({}) sums up long chats, so they never leave it.", m.name()),
            None => "No AI runs on this laptop itself.".to_string(),
        };
        format!("I am LinkAgent. Most of what you say I understand by rules on this laptop, without any AI.\n{far}\n{near}")
    }

    /// `patience` is how long the agent can be spared; reminders wait meanwhile.
    pub async fn plan(&self, sentence: &str, now: &Zoned, patience: Duration) -> Result<Vec<Step>, String> {
        const UNKNOWN: &str = "I don't know how to do that.";
        let words = sentence.split_whitespace().collect::<Vec<_>>().join(" ");
        if words.is_empty() || !self.settings.enabled {
            return Err(UNKNOWN.into());
        }
        let Some(key) = self.key() else { return Err(format!("{UNKNOWN} The AI is off: there is no key in .env.local.")) };
        if words.len() > MAX_SENTENCE {
            return Err(format!("{UNKNOWN} It is also too long to ask the AI."));
        }
        let mut cache: BTreeMap<String, Vec<Step>> = self.load("ai-cache.json");
        let name = words.to_lowercase();
        if let Some(steps) = cache.get(&name).filter(|s| check(s, now).is_ok()) {
            self.count(now, |d| d.from_cache += 1);
            return Ok(steps.clone());
        }
        self.recent.borrow_mut().retain(|t| t.elapsed() < Duration::from_secs(60));
        if self.recent.borrow().len() >= self.settings.per_minute {
            return Err(format!(
                "{UNKNOWN} The AI limit of {} requests per minute is used up. Try again in a minute.",
                self.settings.per_minute
            ));
        }
        let days: BTreeMap<String, Day> = self.load("ai-usage.json");
        if days.get(&now.date().to_string()).is_some_and(|d| d.requests >= self.settings.per_day) {
            return Err(format!(
                "{UNKNOWN} Today's AI limit of {} requests is used up. Everything else still works.",
                self.settings.per_day
            ));
        }
        self.recent.borrow_mut().push(Instant::now());
        self.count(now, |d| d.requests += 1);
        let r = match tokio::time::timeout(patience, self.post(&key, &body(&words))).await {
            Ok(r) => r.and_then(|v| read(&v)),
            Err(_) => Err("The AI took too long to answer. Try again.".into()),
        };
        let r = r.and_then(|(steps, tokens)| {
            self.count(now, |d| d.tokens += tokens);
            check(&steps, now).map(|_| steps)
        });
        match &r {
            // Small talk may deserve another answer next time.
            Ok(steps) if steps.iter().any(|s| matches!(s, Step::Answer { .. })) => {}
            Ok(steps) => {
                if cache.len() >= 200 {
                    cache.clear();
                }
                cache.insert(name, steps.clone());
                self.save("ai-cache.json", &cache);
            }
            Err(_) => self.count(now, |d| d.failed += 1),
        }
        r
    }

    async fn post(&self, key: &str, body: &Value) -> Result<Value, String> {
        let offline = |_| "The AI cannot be reached. Everything else still works.".to_string();
        let url = self.settings.url.trim_end_matches('/');
        let (secure, host) = match url.split_once("://") {
            Some(("https", h)) => (true, h),
            Some(("http", h)) if h.starts_with("127.0.0.1:") => (false, h),
            _ => return Err("The AI address in data/config.json must start with https://".into()),
        };
        if !self.settings.model.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
            || !host.bytes().all(|b| b.is_ascii_graphic() && b != b'/')
        {
            return Err("The AI settings in data/config.json are not valid.".into());
        }
        let body = body.to_string();
        // Version 1.0 means one answer in one piece, and then the connection closes.
        let head = format!(
            "POST /v1beta/models/{}:generateContent HTTP/1.0\r\nHost: {host}\r\nx-goog-api-key: {key}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            self.settings.model,
            body.len()
        );
        let address = if host.contains(':') { host.to_string() } else { format!("{host}:443") };
        let tcp = TcpStream::connect(address).await.map_err(offline)?;
        let raw = if secure {
            let name = host.split(':').next().unwrap_or_default().to_string();
            let name = rustls::pki_types::ServerName::try_from(name).map_err(|e| e.to_string())?;
            let tls =
                tokio_rustls::TlsConnector::from(Arc::new(crate::relay::tls())).connect(name, tcp).await.map_err(offline)?;
            exchange(tls, &(head + &body)).await
        } else {
            exchange(tcp, &(head + &body)).await
        };
        let raw = raw.map_err(offline)?;
        let text = String::from_utf8_lossy(&raw);
        let (head, body) = text.split_once("\r\n\r\n").ok_or("The AI's answer was cut off.")?;
        let code: u16 = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
        match code {
            200 => serde_json::from_str(body).map_err(|_| "The AI's answer was cut off.".into()),
            429 => Err("Google's free AI limit is used up for now. Everything else still works.".into()),
            400 | 401 | 403 => Err(format!("Google refused the AI request ({code}). Check the key in .env.local.")),
            404 => Err(format!("Google has no AI model named {}. Change it in data/config.json.", self.settings.model)),
            _ => Err(format!("The AI has a problem right now ({code}). Everything else still works.")),
        }
    }
}

pub(crate) async fn exchange(mut s: impl AsyncRead + AsyncWrite + Unpin, request: &str) -> std::io::Result<Vec<u8>> {
    s.write_all(request.as_bytes()).await?;
    s.flush().await?;
    let mut out = Vec::new();
    match s.take(MAX_ANSWER).read_to_end(&mut out).await {
        // Some servers close without saying goodbye. A cut-off answer fails later, as broken JSON.
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof && !out.is_empty() => Ok(out),
        r => r.map(|_| out),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_steps() {
        let now = Zoned::now();
        let plan = |steps: Value| {
            let text = json!({ "steps": steps }).to_string();
            read(&json!({"candidates": [{"content": {"parts": [{"text": text}]}}]})).and_then(|(s, _)| check(&s, &now).map(|_| s))
        };
        assert_eq!(
            plan(json!([{"do": "say", "text": "volume 20", "folder": "Music"}])).unwrap(),
            [Step::Say { text: "volume 20".into() }]
        );
        assert!(plan(json!([{"do": "sort", "folder": "Downloads", "by": "type"}])).is_ok());
        for bad in [
            json!([]),
            json!([{"do": "answer", "text": ""}]),
            json!([{"do": "say", "text": "download https://example.com/x"}]),
            json!([{"do": "shell", "text": "rm -rf ~"}]),
            json!([{"do": "say", "text": "rm -rf ~"}]),
            json!([{"do": "say", "text": "send my clipboard to my phone"}]),
            json!([{"do": "say", "text": "volume 20"}, {"do": "say", "text": "delete everything"}]),
            json!([{"do": "sort", "folder": "/etc", "by": "type"}]),
            json!([{"do": "say", "text": "lock", "command": "x"}]),
            json!(vec![json!({"do": "say", "text": "lock"}); 9]),
        ] {
            assert!(plan(bad.clone()).is_err(), "{bad}");
        }
        assert!(read(&json!({"candidates": []})).is_err());
    }
}
