//! LinkAgent as tools for an AI agent, such as Claude Code: `linkagent mcp` speaks the Model Context Protocol on its
//! standard input and output, one JSON message per line. Everything goes to the LinkAgent that is running.
use crate::agent::{Reply, Request};
use linkagent_core::chat::Phase;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Those whose messages look the way this file reads and writes them. The last one is offered to a client that wants another.
const VERSIONS: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];
/// The longest message that is read.
const LINE: u64 = 1 << 20;

const ABOUT: &str = "LinkAgent connects this laptop with its owner's phone. When a long job is done, has failed or cannot go on, tell the \
owner with `report` or `ping`: it shows as a notification on their phone. While a long job runs, `report` with state running updates one \
quiet card. Use `ask` when you need a decision, and only take the text of an answer as a yes. Keep messages to one or two short \
sentences without passwords, keys or private data.";

fn tools() -> Value {
    let text = |d: &str| json!({ "type": "string", "description": d });
    json!([
        {
            "name": "ping",
            "description": "Show a notification on the owner's phone and in the widget on their desktop. For something they should know now.",
            "inputSchema": { "type": "object", "required": ["message"], "properties": { "message": text("One or two short sentences. What happened comes first."), "image": text("Full path of a picture on this laptop, such as a screenshot or a render. It stays in the conversation on the phone and the desktop. Optional.") } }
        },
        {
            "name": "report",
            "description": "Say how far a job is. One card per task on the phone and the desktop, updated in place. running is quiet; done, failed and waiting also notify the phone. The owner can then ask LinkAgent how the job is going.",
            "inputSchema": { "type": "object", "required": ["task", "state"], "properties": {
                "task": text("Short name of the job. The same name updates the same card."),
                "state": { "type": "string", "enum": ["running", "waiting", "done", "failed"] },
                "message": text("What is happening, or how it ended"),
                "percent": { "type": "integer", "minimum": 0, "maximum": 100 }
            } }
        },
        {
            "name": "ask",
            "description": "Ask the owner a question on their phone and desktop and wait for the tap. Returns the chosen answer. No answer in time, or a refusal, is an error and never a yes.",
            "inputSchema": { "type": "object", "required": ["question", "answers"], "properties": {
                "question": text("One short question"),
                "answers": { "type": "array", "minItems": 1, "maxItems": 6, "items": { "type": "string", "maxLength": 60 } },
                "minutes": { "type": "integer", "minimum": 1, "maximum": 720, "description": "How long to wait, 10 if left out" }
            } }
        },
        {
            "name": "do",
            "description": "Ask LinkAgent in plain words about this laptop or the phone, such as \"battery\", \"how is my download going\", \"how hot is it\", \"find the camera logs I downloaded last Tuesday\", \"remind me in 20 minutes to stretch\". Things that cannot be undone are refused here. Change volume, media or programs only if the owner asked for it.",
            "inputSchema": { "type": "object", "required": ["request"], "properties": { "request": text("A short, plain sentence") } }
        },
        {
            "name": "send_file",
            "description": "Offer a file on this laptop to the owner's phone, up to 25 MB.",
            "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": text("Full path of the file") } }
        }
    ])
}

/// What a tool wants done.
fn request(name: &str, a: &Value, from: &str) -> Result<Request, String> {
    let text = |k: &str| a[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let need = |k: &str| text(k).ok_or(format!("{k} is missing."));
    let from = from.to_string();
    Ok(match name {
        "ping" => {
            let image = text("image").map(|p| std::fs::canonicalize(&p).map_err(|e| format!("{p}: {e}"))).transpose()?;
            Request::Tell { text: need("message")?, from, image }
        }
        "report" => {
            let phase = match need("state")?.as_str() {
                "running" => Phase::Running,
                "waiting" => Phase::Paused,
                "done" => Phase::Done,
                "failed" => Phase::Failed,
                s => return Err(format!("{s} is not a state. Use running, waiting, done or failed.")),
            };
            let percent = a["percent"].as_u64().map(|n| n.min(100) as u8);
            Request::Report { from, task: need("task")?, text: text("message").unwrap_or_default(), phase, percent }
        }
        "ask" => {
            let options: Vec<String> = a["answers"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).map(String::from).collect();
            if options.is_empty() {
                return Err("answers is missing.".into());
            }
            Request::Ask { text: need("question")?, options, from, wait: a["minutes"].as_u64().unwrap_or(10).clamp(1, 720) * 60 }
        }
        "do" => Request::Do { text: need("request")? },
        "send_file" => {
            let p = PathBuf::from(need("path")?);
            Request::SendFile { path: std::fs::canonicalize(&p).map_err(|e| format!("{}: {e}", p.display()))?, to: None }
        }
        _ => return Err(format!("There is no tool called {name}.")),
    })
}

/// "claude-code" is "Claude Code" for people.
fn pretty(name: &str) -> String {
    let word = |w: &str| w[..1].to_uppercase() + &w[1..];
    let s: Vec<String> = name.split(['-', '_', ' ']).filter(|w| w.starts_with(|c: char| c.is_ascii())).map(word).collect();
    if s.is_empty() { "An agent".into() } else { s.join(" ").chars().filter(|c| !c.is_control()).take(40).collect() }
}

/// What is said back at once. None for a tool, whose answer may take a while, and for what needs no answer.
fn reply(m: &Value, from: &mut String) -> Option<Result<Value, (i64, String)>> {
    Some(match m["method"].as_str().unwrap_or("") {
        "initialize" => {
            if let Some(n) = m["params"]["clientInfo"]["name"].as_str() {
                *from = pretty(n);
            }
            let want = m["params"]["protocolVersion"].as_str().unwrap_or("");
            let version = VERSIONS.iter().find(|v| **v == want).unwrap_or(&VERSIONS[VERSIONS.len() - 1]);
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "linkagent", "title": "LinkAgent", "version": env!("CARGO_PKG_VERSION") },
                "instructions": ABOUT
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        other => Err((-32601, format!("There is no method called {other}."))),
    })
}

/// Reads until the client goes. `send` passes a request on to the running LinkAgent.
pub fn serve(input: impl BufRead, out: impl Write + Send + 'static, send: impl Fn(Request) -> io::Result<Reply> + Send + Sync + 'static) -> io::Result<()> {
    let (out, send) = (Arc::new(Mutex::new(out)), Arc::new(send));
    fn say(out: &Mutex<impl Write>, id: Value, r: Result<Value, (i64, String)>) -> io::Result<()> {
        let v = match r {
            Ok(v) => json!({ "jsonrpc": "2.0", "id": id, "result": v }),
            Err((code, message)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }),
        };
        let mut o = out.lock().unwrap();
        writeln!(o, "{v}")?;
        o.flush()
    }
    let (mut input, mut line, mut from) = (input, String::new(), "An agent".to_string());
    loop {
        line.clear();
        if io::Read::take(&mut input, LINE).read_line(&mut line)? == 0 {
            return Ok(());
        }
        if line.trim().is_empty() {
            continue;
        }
        let Ok(m) = serde_json::from_str::<Value>(&line) else {
            say(&out, Value::Null, Err((-32700, "That is not JSON.".into())))?;
            continue;
        };
        // Without an id it is only told.
        let Some(id) = m.get("id").filter(|v| !v.is_null()).cloned() else { continue };
        if m["method"] != "tools/call" {
            if let Some(r) = reply(&m, &mut from) {
                say(&out, id, r)?;
            }
            continue;
        }
        let name = m["params"]["name"].as_str().unwrap_or("").to_string();
        let req = request(&name, &m["params"]["arguments"], &from);
        let (out, send) = (out.clone(), send.clone());
        // A question may wait for minutes, and the others go on meanwhile.
        std::thread::spawn(move || {
            let (ok, text) = match req.map(|r| send(r)) {
                Err(e) => (false, e),
                Ok(Ok(r)) => (r.ok, r.msg),
                Ok(Err(_)) => (false, "LinkAgent is not running on this laptop. It starts with: linkagent start".into()),
            };
            let _ = say(&out, id, Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": !ok })));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Default)]
    struct Paper(Arc<Mutex<Vec<u8>>>);

    impl Write for Paper {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn speaks_the_protocol() {
        let input = [
            json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "clientInfo": { "name": "claude-code", "version": "1" } } }),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            json!({ "jsonrpc": "2.0", "id": "a", "method": "tools/call", "params": { "name": "ping", "arguments": { "message": "Done." } } }),
            json!({ "jsonrpc": "2.0", "id": "b", "method": "tools/call", "params": { "name": "report", "arguments": { "task": "Build", "state": "done", "percent": 100 } } }),
            json!({ "jsonrpc": "2.0", "id": "c", "method": "tools/call", "params": { "name": "ask", "arguments": { "question": "Go?" } } }),
            json!({ "jsonrpc": "2.0", "id": "d", "method": "tools/call", "params": { "name": "nope" } }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "resources/list" }),
        ];
        let text = input.map(|v| v.to_string()).join("\n") + "\nrubbish\n";
        let (paper, seen) = (Paper::default(), Arc::new(Mutex::new(Vec::new())));
        let s = seen.clone();
        serve(text.as_bytes(), paper.clone(), move |r| {
            s.lock().unwrap().push(serde_json::to_string(&r)?);
            Ok(Reply { ask: None, ok: true, msg: "Sent".into() })
        })
        .unwrap();
        // The tools answer from threads of their own.
        let all = || String::from_utf8(paper.0.lock().unwrap().clone()).unwrap();
        for _ in 0..200 {
            if all().lines().count() == 8 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let l: Vec<Value> = all().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        let of = |id: Value| l.iter().find(|v| v["id"] == id).unwrap();
        assert_eq!(l.len(), 8);
        assert_eq!(of(json!(0))["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(of(json!(1))["result"]["tools"].as_array().unwrap().len(), 5);
        assert_eq!(of(json!("a"))["result"], json!({ "content": [{ "type": "text", "text": "Sent" }], "isError": false }));
        assert_eq!(of(json!("c"))["result"]["isError"], true);
        assert_eq!(of(json!("d"))["result"]["isError"], true);
        assert_eq!(of(json!(2))["error"]["code"], -32601);
        assert_eq!(of(Value::Null)["error"]["code"], -32700);
        let seen = seen.lock().unwrap().join("\n");
        assert!(seen.contains("Claude Code") && seen.contains("Done.") && seen.contains("Build"), "{seen}");
        assert_eq!(pretty("--"), "An agent");
    }
}
