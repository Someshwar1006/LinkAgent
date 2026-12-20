//! Commands in, results out. The daemon and the stand-alone CLI share this.
use crate::apps::{self, Found};
use crate::devices::Devices;
use crate::exec::Exec;
use crate::intent::{self, Action, Intent};
use crate::paths::{append, Paths};
use crate::reminders::{pretty, Store};
use jiff::Zoned;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
pub enum Request {
    Do {
        text: String,
    },
    Remind {
        when: String,
        text: String,
    },
    Devices,
    Revoke {
        which: String,
    },
    /// Shows a message on every paired phone.
    Tell {
        text: String,
    },
    /// Starts pairing and returns the code.
    Pair,
    /// Answers when that pairing has succeeded, failed or expired.
    PairWait,
    Status,
    Stop,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reply {
    pub ok: bool,
    pub msg: String,
}

pub struct Agent {
    pub paths: Paths,
    pub store: Store,
    pub exec: Exec,
    pub devices: Rc<RefCell<Devices>>,
}

/// What the app's "Paired phones" screen sends, so a lost phone can be locked out from another one.
/// Only an exact id counts, so no ordinary sentence can do this by accident.
fn devices_command(text: &str) -> Option<Request> {
    let t = text.trim();
    match t.strip_prefix("revoke ") {
        Some(id) if id.len() == 12 && id.bytes().all(|b| b.is_ascii_hexdigit()) => Some(Request::Revoke { which: id.into() }),
        _ => (t == "paired phones").then_some(Request::Devices),
    }
}

impl Agent {
    pub fn new(paths: Paths) -> std::io::Result<Agent> {
        let store = Store::load(paths.reminders())?;
        let devices = Rc::new(RefCell::new(Devices::load(&paths.root.join("data"))?));
        let dry = std::env::var_os("LINKAGENT_DRY_RUN").is_some_and(|v| v == "1");
        Ok(Agent { paths, store, exec: Exec::new(dry), devices })
    }

    fn device_list(&self) -> String {
        let d = self.devices.borrow();
        if d.list.is_empty() {
            return "No phone is paired. Pair one with: ./linkagent pair".into();
        }
        d.list.iter().map(|d| format!("{}  {}  (paired {})", d.id, d.name, d.paired)).collect::<Vec<_>>().join("\n")
    }

    /// Append-only record of every command and what came of it.
    pub fn log(&self, source: &str, input: &str, ok: bool, result: &str) {
        let line = serde_json::json!({
            "at": Zoned::now().timestamp().to_string(), "source": source, "input": input, "ok": ok, "result": result,
        });
        if let Err(e) = append(&self.paths.actions(), &line.to_string()) {
            eprintln!("action log: {e}");
        }
    }

    pub async fn handle(&mut self, req: Request, source: &str) -> Reply {
        let now = Zoned::now();
        let req = match req {
            Request::Do { text } => devices_command(&text).unwrap_or(Request::Do { text }),
            r => r,
        };
        let (input, intent) = match req {
            Request::Do { text } => {
                let i = intent::parse(&text, &now);
                (text, i)
            }
            Request::Remind { when, text } => {
                let input = format!("remind {when:?} {text:?}");
                let i = match intent::parse_when(&when, &now) {
                    _ if text.trim().is_empty() => Intent::Ask("Remind you about what?".into()),
                    Ok(when) => Intent::Do(Action::Remind { when, text }),
                    Err(e) => Intent::Ask(e),
                };
                (input, i)
            }
            Request::Devices => return Reply { ok: true, msg: self.device_list() },
            Request::Revoke { which } => {
                let (ok, msg) = match self.devices.borrow_mut().revoke(&which) {
                    Ok(Ok(d)) => (true, format!("Removed {} [{}]. It can no longer control this laptop.", d.name, d.id)),
                    Ok(Err(e)) => (false, e),
                    Err(e) => (false, format!("Could not save: {e}")),
                };
                self.log(source, &format!("revoke {which}"), ok, &msg);
                return Reply { ok, msg };
            }
            Request::Tell { .. } | Request::Pair | Request::PairWait | Request::Status | Request::Stop => {
                return Reply { ok: false, msg: "The agent is not running. Start it with: ./linkagent start".into() }
            }
        };
        let res = match intent {
            Intent::Do(a) => self.run(a, &now).await,
            Intent::Ask(q) => Err(q),
            Intent::Unknown => Err("I don't know how to do that.".into()),
        };
        let (ok, msg) = match res {
            Ok(m) => (true, m),
            Err(m) => (false, m),
        };
        self.log(source, &input, ok, &msg);
        Reply { ok, msg }
    }

    async fn run(&mut self, a: Action, now: &Zoned) -> Result<String, String> {
        let io = |e: std::io::Error| format!("Could not save: {e}");
        match a {
            Action::Remind { when, text } => {
                let r = self.store.add(when, text, now).map_err(io)?;
                let repeat = r.rule.as_ref().map(|x| format!(" ({})", x.describe())).unwrap_or_default();
                Ok(format!("Reminder set for {}{repeat}: {}  [{}]", pretty(r.due, now), r.text, &r.id[..6]))
            }
            Action::ListReminders => {
                let mut l = self.store.list.clone();
                l.sort_by_key(|r| r.due);
                if l.is_empty() {
                    return Ok("No reminders.".into());
                }
                Ok(l.iter()
                    .map(|r| {
                        let repeat = r.rule.as_ref().map(|x| format!(" ({})", x.describe())).unwrap_or_default();
                        format!("{}  {}{repeat}: {}", &r.id[..6], pretty(r.due, now), r.text)
                    })
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
            Action::CancelReminder(w) => {
                let gone = self.store.cancel(&w).map_err(io)??;
                Ok(match gone.as_slice() {
                    [r] => format!("Cancelled: {}", r.text),
                    l => format!("Cancelled {} reminders", l.len()),
                })
            }
            Action::Open(name) => match apps::find(&name, &apps::installed()) {
                Found::One(app) => self.exec.open(&app),
                Found::Many(l) => Err(format!("Which one? {}", l.join(", "))),
                Found::None => Err(format!("No installed app matches \"{name}\".")),
            },
            Action::VolumeGet => self.exec.volume(None).await,
            Action::VolumeSet(n) => self.exec.volume(Some(&format!("{:.2}", n as f64 / 100.0))).await,
            Action::VolumeStep(n) => {
                let step = format!("{}%{}", n.unsigned_abs(), if n < 0 { '-' } else { '+' });
                self.exec.volume(Some(&step)).await
            }
            Action::Mute(on) => self.exec.mute(on).await,
            Action::Lock => self.exec.lock().await,
        }
    }
}
