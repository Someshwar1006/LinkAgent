//! Commands in, results out. The daemon and the stand-alone CLI share this.
use crate::ai::{self, Ai, Step};
use crate::apps::{self, Found};
use crate::desktop::{self, MAX_CLIP};
use crate::devices::Devices;
use crate::exec::Exec;
use crate::files::{self, Tidy};
use crate::intent::{self, Action, Intent};
use crate::lan::Config;
use crate::paths::{append, Paths};
use crate::reminders::{pretty, Store};
use crate::transfer;
use jiff::Zoned;
use linkagent_core::{Ask, PhoneAct};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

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
    /// The answer to a question the agent asked: the option's number from 0, or none for "no".
    Pick {
        ask: String,
        n: Option<usize>,
    },
    Clip {
        text: String,
    },
    /// Offers a file to the paired phones, or to one of them.
    SendFile {
        path: PathBuf,
        to: Option<String>,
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
    /// The agent needs an answer before it does anything.
    #[serde(default)]
    pub ask: Option<Ask>,
    pub ok: bool,
    pub msg: String,
}

pub struct Agent {
    pub paths: Paths,
    pub store: Store,
    pub exec: Exec,
    pub devices: Rc<RefCell<Devices>>,
    waiting: Vec<Waiting>,
    ai: Ai,
    /// A file that was just approved for sending. The daemon takes it from here.
    pub outbox: Option<PathBuf>,
    /// Something for the phones to do. Also for the daemon.
    pub for_phones: Option<PhoneAct>,
}

/// Something that happens only after an answer.
struct Waiting {
    ask: Ask,
    source: String,
    then: Then,
}

enum Then {
    /// Open the chosen one, and remember that this is what `query` means.
    Open(String),
    Do(Action),
    Plan(Vec<Job>),
    /// Send the chosen one.
    Send(Vec<PathBuf>),
}

/// One approved step of an AI plan. The files are fixed when the question is asked, so what runs is what was shown.
enum Job {
    Do(Action),
    Tidy(Tidy),
}

/// How long a question stays open.
const PATIENCE: i64 = 300;

/// How a command ended, short of an error.
enum Outcome {
    Done(String),
    Ask(String, Vec<String>, Then),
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
        let ai = Ai::new(Config::load(&paths)?.ai, Paths { root: paths.root.clone() });
        Ok(Agent { ai, outbox: None, for_phones: None, paths, store, exec: Exec::new(dry), devices, waiting: Vec::new() })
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
            Request::Pick { ask, n } => return self.pick(&ask, n, source, &now).await,
            Request::Clip { text } => {
                let r = if text.is_empty() || text.len() > MAX_CLIP {
                    Err("That text is empty or too long.".to_string())
                } else {
                    self.exec.set_clipboard(&text).await
                };
                let (ok, msg) = r.map_or_else(|e| (false, e), |m| (true, m));
                self.log(source, "set the clipboard", ok, &msg);
                return Reply { ask: None, ok, msg };
            }
            Request::Devices => return Reply { ask: None, ok: true, msg: self.device_list() },
            Request::Revoke { which } => {
                let (ok, msg) = match self.devices.borrow_mut().revoke(&which) {
                    Ok(Ok(d)) => (true, format!("Removed {} [{}]. It can no longer control this laptop.", d.name, d.id)),
                    Ok(Err(e)) => (false, e),
                    Err(e) => (false, format!("Could not save: {e}")),
                };
                self.log(source, &format!("revoke {which}"), ok, &msg);
                return Reply { ask: None, ok, msg };
            }
            Request::Tell { .. }
            | Request::SendFile { .. }
            | Request::Pair
            | Request::PairWait
            | Request::Status
            | Request::Stop => {
                return Reply { ask: None, ok: false, msg: "The agent is not running. Start it with: ./linkagent start".into() }
            }
        };
        // The clipboard often holds passwords, so its text stays out of the log.
        let private = matches!(intent, Intent::Do(Action::ClipboardGet));
        let res = match intent {
            Intent::Do(a) => match a.confirm() {
                Some(q) => Ok(Outcome::Ask(q.into(), vec!["Yes".into()], Then::Do(a))),
                None => self.run(a, source, &now).await,
            },
            Intent::Ask(q) => Err(q),
            Intent::Unknown => self.ask_ai(&input, &now).await,
        };
        let r = self.reply(res, source, &now);
        let shown = if private && r.ok { "clipboard sent" } else { &r.msg };
        self.log(source, &input, r.ok, shown);
        r
    }

    /// Nothing the local parser knows. The AI may suggest steps, which only run after a yes.
    async fn ask_ai(&mut self, text: &str, now: &Zoned) -> Result<Outcome, String> {
        // A reminder that comes due while the AI thinks must not wait for it.
        let until_next = self.store.next_due().map_or(i64::MAX, |d| d - now.timestamp().as_second());
        let patience = Duration::from_secs(until_next.clamp(1, 12) as u64);
        let steps = self.ai.plan(text, now, patience).await?;
        let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("HOME is not set")?;
        let (mut jobs, mut lines) = (Vec::new(), Vec::new());
        for s in steps {
            match s {
                Step::Say { text } => {
                    jobs.push(Job::Do(ai::allowed(&text, now).ok_or("The AI's plan was not valid.")?));
                    lines.push(text);
                }
                Step::Sort { folder, by } => {
                    let t = Tidy::plan(&home, &folder, by)?;
                    lines.push(t.describe());
                    jobs.push(Job::Tidy(t));
                }
            }
        }
        let list: Vec<_> = lines.iter().enumerate().map(|(i, l)| format!("{}. {l}", i + 1)).collect();
        let msg = format!("The AI suggests this. Do it?\n{}", list.join("\n"));
        Ok(Outcome::Ask(msg, vec!["Yes".into()], Then::Plan(jobs)))
    }

    async fn run_plan(&mut self, jobs: Vec<Job>, source: &str, now: &Zoned) -> Result<Outcome, String> {
        let (total, mut done) = (jobs.len(), Vec::new());
        for j in jobs {
            let r = match j {
                Job::Tidy(_) if self.exec.dry => Ok("[dry run] sort files".into()),
                Job::Tidy(t) => t.run(&self.paths.root.join("data/undo.jsonl")),
                // Reaches for one thing only: a plan does not stop halfway to ask which app was meant.
                Job::Do(a) => match self.run(a, source, now).await {
                    Ok(Outcome::Done(m)) => Ok(m),
                    Ok(Outcome::Ask(q, ..)) => Err(format!("{q} Ask for that one by itself.")),
                    Err(e) => Err(e),
                },
            };
            match r {
                Ok(m) => done.push(m),
                Err(e) => {
                    done.push(format!("Stopped at step {} of {total}: {e}", done.len() + 1));
                    return Err(done.join("\n"));
                }
            }
        }
        Ok(Outcome::Done(done.join("\n")))
    }

    fn reply(&mut self, res: Result<Outcome, String>, source: &str, now: &Zoned) -> Reply {
        match res {
            Ok(Outcome::Done(msg)) => Reply { ask: None, ok: true, msg },
            Ok(Outcome::Ask(msg, options, then)) => {
                let mut id = linkagent_core::hex(&linkagent_core::random());
                id.truncate(16);
                let now = now.timestamp().as_second();
                let ask = Ask { id, options, until: now + PATIENCE };
                self.waiting.retain(|w| w.ask.until > now);
                if self.waiting.len() >= 20 {
                    self.waiting.remove(0);
                }
                self.waiting.push(Waiting { ask: ask.clone(), source: source.into(), then });
                Reply { ask: Some(ask), ok: true, msg }
            }
            Err(msg) => Reply { ask: None, ok: false, msg },
        }
    }

    /// Each question can be answered once, by whoever was asked or at the laptop itself.
    async fn pick(&mut self, ask: &str, n: Option<usize>, source: &str, now: &Zoned) -> Reply {
        let found = self.waiting.iter().position(|w| w.ask.id == ask && (w.source == source || source == "cli"));
        let w = found.map(|i| self.waiting.remove(i)).filter(|w| w.ask.until > now.timestamp().as_second());
        let short: String = ask.chars().take(40).collect();
        let input = format!("answer to question {short}: {}", n.map_or("no".into(), |n| n.saturating_add(1).to_string()));
        let res = match (w, n) {
            (None, _) => Err("That question is no longer open. Nothing was done.".to_string()),
            (Some(_), None) => Ok(Outcome::Done("OK, nothing was done.".into())),
            (Some(w), Some(n)) => match (w.ask.options.get(n), w.then) {
                (None, _) => Err("That was not one of the options. Nothing was done.".into()),
                (Some(_), Then::Do(a)) => self.run(a, source, now).await,
                (Some(_), Then::Plan(jobs)) => self.run_plan(jobs, source, now).await,
                (Some(_), Then::Send(mut l)) => {
                    let p = l.swap_remove(n);
                    let msg = format!("Sending {}", p.file_name().unwrap_or_default().to_string_lossy());
                    self.outbox = Some(p);
                    Ok(Outcome::Done(msg))
                }
                (Some(name), Then::Open(query)) => match apps::named(name).await {
                    None => Err(format!("{name} is no longer installed.")),
                    Some(app) => {
                        let r = self.exec.open(&app);
                        if r.is_ok() {
                            if let Err(e) = self.remember(&query, Some(name)) {
                                eprintln!("choices: {e}");
                            }
                        }
                        r.map(Outcome::Done)
                    }
                },
            },
        };
        let r = self.reply(res, source, now);
        self.log(source, &input, r.ok, &r.msg);
        r
    }

    /// What each ambiguous name turned out to mean: {"chrome": "Google Chrome"}.
    fn choices(&self) -> BTreeMap<String, String> {
        let text = std::fs::read_to_string(self.paths.root.join("data/choices.json")).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    /// Remembers a choice, or forgets it. Says whether there was one before.
    fn remember(&self, query: &str, name: Option<&str>) -> std::io::Result<bool> {
        let mut all = self.choices();
        let key = query.to_lowercase();
        let before = match name {
            Some(n) => all.insert(key, n.into()),
            None => all.remove(&key),
        };
        let p = self.paths.root.join("data/choices.json");
        crate::devices::replace(&p, &serde_json::to_vec_pretty(&all)?)?;
        Ok(before.is_some())
    }

    async fn open(&mut self, name: String) -> Result<Outcome, String> {
        if let Some(chosen) = self.choices().get(&name.to_lowercase()) {
            if let Some(app) = apps::named(chosen).await {
                return self.exec.open(&app).map(Outcome::Done);
            }
        }
        match apps::look_up(&name).await {
            Found::One(app) => self.exec.open(&app).map(Outcome::Done),
            Found::Many(l) => Ok(Outcome::Ask(format!("Which one do you mean by \"{name}\"?"), l, Then::Open(name))),
            Found::None => Err(format!("No installed app or game matches \"{name}\".")),
        }
    }

    async fn run(&mut self, a: Action, source: &str, now: &Zoned) -> Result<Outcome, String> {
        if let Action::Open(name) = a {
            return self.open(name).await;
        }
        if let Action::SendFile(words) = a {
            return self.find_file(&words);
        }
        self.act(a, source, now).await.map(Outcome::Done)
    }

    fn find_file(&self, words: &str) -> Result<Outcome, String> {
        let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("HOME is not set")?;
        let mut l = files::find(&home, &self.paths.root.join("data/screenshots"), words);
        let more = l.len() > 8;
        l.truncate(8);
        let label = |p: &PathBuf| {
            let n = std::fs::metadata(p).map_or(0, |m| m.len());
            let dir = p.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy();
            format!("{} ({}, in {dir})", p.file_name().unwrap_or_default().to_string_lossy(), transfer::size(n))
        };
        match l.as_slice() {
            [] => Err(format!("No file in Downloads, Desktop, Documents, Pictures, Music or Videos matches \"{words}\".")),
            [p] => {
                transfer::open(p)?;
                Ok(Outcome::Ask(format!("Send {} to the phone?", label(p)), vec!["Yes".into()], Then::Send(l)))
            }
            _ => {
                let q = if more { "Which file? These are the newest that match." } else { "Which file?" };
                Ok(Outcome::Ask(q.into(), l.iter().map(label).collect(), Then::Send(l)))
            }
        }
    }

    /// Battery, volume and what is playing, for the top of the phone's screen.
    pub async fn status_line(&mut self) -> String {
        if self.exec.dry {
            return "[dry run] status".into();
        }
        let battery = desktop::battery(Path::new("/sys/class/power_supply")).ok();
        let look = async {
            let volume = self.exec.volume(None).await.ok();
            let playing = self.exec.media(intent::Media::Now).await.ok().filter(|p| p.starts_with("Playing"));
            [volume, playing]
        };
        let rest = tokio::time::timeout(Duration::from_secs(1), look).await.unwrap_or_default();
        battery.into_iter().chain(rest.into_iter().flatten()).collect::<Vec<_>>().join(" · ").replace('\n', " · ")
    }

    async fn act(&mut self, a: Action, source: &str, now: &Zoned) -> Result<String, String> {
        let io = |e: std::io::Error| format!("Could not save: {e}");
        match a {
            Action::Remind { when, text } => {
                let r = self.store.add(when, text, now).map_err(io)?;
                let repeat = r.rule.as_ref().map(|x| format!(" ({})", x.describe())).unwrap_or_default();
                Ok(format!("Reminder set for {}{repeat}: {}  [{}]", pretty(r.due, now), r.text, r.short()))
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
                        format!("{}  {}{repeat}: {}", r.short(), pretty(r.due, now), r.text)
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
            Action::Phone(act) => {
                self.for_phones = Some(act);
                Ok(String::new())
            }
            Action::Open(_) | Action::SendFile(_) => unreachable!("handled in run"),
            Action::VolumeGet => self.exec.volume(None).await,
            Action::VolumeSet(n) => self.exec.volume(Some(&format!("{:.2}", n as f64 / 100.0))).await,
            Action::VolumeStep(n) => {
                let step = format!("{}%{}", n.unsigned_abs(), if n < 0 { '-' } else { '+' });
                self.exec.volume(Some(&step)).await
            }
            Action::Mute(on) => self.exec.mute(on).await,
            Action::Lock => self.exec.lock().await,
            Action::BrightnessGet => self.exec.brightness(None).await,
            Action::BrightnessSet(n) => self.exec.brightness(Some((n.into(), false))).await,
            Action::BrightnessStep(n) => self.exec.brightness(Some((n.into(), true))).await,
            Action::Media(m) => self.exec.media(m).await,
            Action::Battery => desktop::battery(Path::new("/sys/class/power_supply")),
            Action::Running => desktop::running(),
            Action::Screenshot => self.exec.screenshot(&self.paths.root, &now.strftime("%Y-%m-%d_%H-%M-%S").to_string()).await,
            Action::ClipboardGet => self.exec.clipboard().await,
            Action::Power(p) => self.exec.power(p, source != "cli").await,
            Action::Undo => files::undo(&self.paths.root.join("data/undo.jsonl")),
            Action::AiUsage => Ok(self.ai.usage(now)),
            Action::Forget(name) => match self.remember(&name, None).map_err(io)? {
                true => Ok(format!("Forgotten. Next time I ask what \"{name}\" means.")),
                false => Err(format!("I had no remembered choice for \"{name}\".")),
            },
        }
    }
}
