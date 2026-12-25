//! Commands in, results out. The daemon and the stand-alone CLI share this.
use crate::ai::{self, Ai, Step};
use crate::apps::{self, Found};
use crate::chat::Extra;
use crate::desktop::{self, MAX_CLIP};
use crate::devices::Devices;
use crate::exec::Exec;
use crate::files::{self, Tidy};
use crate::intent::{self, Action, Intent};
use linkagent_core::fuzzy::name_score;
use linkagent_core::messy;
use crate::lan::Config;
use crate::paths::{append, Paths};
use crate::reminders::{pretty, Store};
use crate::routines::{Routines, Said};
use crate::transfer;
use jiff::Zoned;
use linkagent_core::chat::{Button, Card, JobAct};
use linkagent_core::intent::{Knob, ListAct, Look, Media, Power};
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
    /// Shows a message on every paired phone. `from` says who has something to say, if it is another program.
    Tell {
        text: String,
        #[serde(default)]
        from: String,
    },
    /// A question of another program. Answered when somebody has tapped one of the options, at the latest after `wait` seconds.
    Ask {
        text: String,
        options: Vec<String>,
        #[serde(default)]
        from: String,
        wait: u64,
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

/// Shared by all commands that run at the same time, on one thread. So nothing here is borrowed across an await.
pub struct Agent {
    pub paths: Paths,
    pub store: RefCell<Store>,
    pub exec: Exec,
    pub devices: Rc<RefCell<Devices>>,
    waiting: RefCell<Vec<Waiting>>,
    ai: Ai,
    pub routines: Routines,
    /// Who can be answered through a notification of the phone, the newest first, and in which app.
    pub people: RefCell<Vec<(String, String)>>,
}

/// What only the daemon can finish.
#[derive(Debug, Clone)]
pub enum Next {
    /// A file that was just approved for sending.
    Send(PathBuf),
    /// Something for the phones to do.
    Phones(PhoneAct),
    /// The phone's hotspot: on, off, or how it is.
    Spot(Option<bool>),
    SpotAuto(bool),
    Auto(Option<(String, bool)>),
    Quiet(Option<i64>),
    Ring,
    Look(Look),
    List(ListAct),
    /// The phone's sound over Bluetooth.
    Tune(bool),
    /// To call somebody, on the phone.
    Dial(String),
    PhoneBattery,
    Later(Power, Zoned),
    /// Something about what happens by itself, already understood.
    Rule(crate::triggers::Said),
    /// The page or video that is open, for the phone.
    Handoff,
    /// To whom, and what. The way is found when it is sent.
    Text(String, String),
    /// The laptop's notifications: read them out, or with true forget them.
    Notices(bool),
    Jobs,
    Job(JobAct, String),
    After(Option<Power>),
    Fetch(String),
    Watch(String),
    /// One after the other.
    Many(Vec<Next>),
}

const COPIED: &str = "clipboard sent";

/// What came of a command.
pub struct Answer {
    pub reply: Reply,
    pub next: Option<Next>,
    pub card: Option<Card>,
    pub buttons: Vec<Button>,
    input: String,
    /// What the log says instead of the answer.
    instead: Option<&'static str>,
    /// Lists and the like are not worth a line in the log.
    silent: bool,
}

impl Answer {
    pub fn new(ok: bool, msg: impl Into<String>, input: impl Into<String>) -> Answer {
        let reply = Reply { ask: None, ok, msg: msg.into() };
        Answer { reply, next: None, card: None, buttons: Vec::new(), input: input.into(), instead: None, silent: false }
    }

    pub fn extra(&self) -> Extra {
        Extra { ask: self.reply.ask.clone(), card: self.card.clone(), buttons: self.buttons.clone() }
    }

    /// The log and the conversation's file only get to know that it was about `what`.
    pub fn hide(&mut self, what: &'static str) {
        self.instead = Some(what);
    }

    /// Not for the conversation either.
    pub fn private(&self) -> bool {
        self.instead == Some(COPIED)
    }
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
    /// One of these files, that is to be opened or sent.
    Found(Vec<PathBuf>),
    /// This file: open it here, or send it.
    File(PathBuf),
}

/// One approved step of an AI plan. The files are fixed when the question is asked, so what runs is what was shown.
enum Job {
    Do(Action),
    Tidy(Tidy),
}

const HELP: &str = "You can ask me things like these:
how is my download going
shut down when it is done
show my screen
remind me in 20 minutes to stretch
open Firefox
volume 40
Spotify volume 30
pause YouTube
send the trip plan to my phone
find my phone
movie mode
volume 40 and pause the music
what is using memory
what did I miss
how much did I spend this week
text mum I'm late
do not disturb for an hour
what do you do by yourself";

/// How the source of a command from the conversation begins.
pub const CHAT: &str = "chat, ";

/// How long a question stays open.
const PATIENCE: i64 = 300;

/// How a command ended, short of an error.
enum Outcome {
    Done(String),
    Ask(String, Vec<String>, Then),
    /// The daemon goes on from here.
    Next(Next, String),
    Show(String, Card),
}

/// A friendly word back, also without the AI.
fn found(p: PathBuf) -> Outcome {
    let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let dir = p.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned();
    Outcome::Ask(format!("Found {name}, in {dir}."), vec!["Open it here".into(), "Send it to my phone".into()], Then::File(p))
}

/// What to offer somebody who goes.
fn leaving(text: &str) -> Option<(&'static str, Action)> {
    let low = text.to_lowercase().replace(['\'', '\u{2019}'], "");
    let w: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !matches!(*w, "" | "bro" | "linkagent" | "ok" | "okay" | "now" | "man" | "all" | "so")).collect();
    match w.as_slice() {
        ["good", "night" | "nite"] | ["goodnight" | "gn" | "gnight"] | ["im" | "am", "going" | "off", "to", "bed" | "sleep"] | ["going", "to", "bed" | "sleep"] | ["im", "sleepy"] | ["time", "to", "sleep"] => {
            Some(("Good night! Shall I put the laptop to sleep?", Action::Power(Power::Sleep)))
        }
        ["bye" | "goodbye" | "cya" | "brb"] | ["im", "leaving" | "out" | "off"] | ["im", "heading" | "going", "out"] | ["heading" | "going", "out"] | ["see", "you" | "ya", "later"] | ["be", "right", "back"] => {
            Some(("See you! Shall I lock the laptop?", Action::Lock))
        }
        _ => None,
    }
}

fn small_talk(text: &str) -> Option<&'static str> {
    let low = text.to_lowercase();
    let mut w: Vec<&str> = low.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).collect();
    w.retain(|w| !matches!(*w, "there" | "linkagent" | "bro" | "man" | "dude" | "so" | "very" | "much" | "lol" | "haha"));
    let is = |w: &str, all: &[&str]| all.iter().any(|x| messy::close(w, x) || messy::squash(x) == messy::squash(w));
    Some(match w.as_slice() {
        [w] if is(w, &["hi", "hey", "heyy", "hello", "helo", "yo", "sup", "wassup", "whatsup", "hii", "hiya"]) => "Hey! What should I do?",
        [] if !low.trim().is_empty() => "Ha! What should I do next?",
        ["what's" | "whats" | "wats", "up"] => "Hey! What should I do?",
        ["good", w] if is(w, &["morning", "afternoon", "evening"]) => "Hello! What should I do?",
        [w, ..] if w.len() < 8 && is(w, &["thanks", "thank", "thx", "ty", "thnx", "tysm"]) => "Any time.",
        ["how", "are", "you" | "u"] | ["how", "r", "u"] => "All good here. What should I do?",
        ["who", "are", "you"] | ["who", "r", "u"] | ["what", "are", "you"] => {
            "I'm LinkAgent. I look after this laptop and your phone. Ask \"what can you do\" for examples."
        }
        ["gm" | "morning"] => "Good morning! Say \"morning brief\" to hear what is on today.",
        ["im" | "i'm", "home" | "back"] | ["back"] | ["home"] => "Welcome back! Say \"what did I miss\" to catch up.",
        ["sorry" | "nvm" | "nevermind"] | ["never", "mind"] | ["nothing"] => "No problem.",
        ["love", "you"] | ["i", "love", "you"] | ["good", "job"] | ["well", "done"] | ["you", "are", "the", "best"] => "That is nice to hear. What is next?",
        ["nice" | "cool" | "great" | "perfect" | "awesome" | "ok" | "okay" | "good"] => "Glad to help.",
        _ => return None,
    })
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
        let store = RefCell::new(store);
        let routines = Routines::new(paths.root.join("data/routines.json"));
        Ok(Agent { ai, routines, paths, store, exec: Exec::new(dry), devices, waiting: RefCell::new(Vec::new()), people: Default::default() })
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

    /// What to say at once, while the command runs.
    pub fn doing(&self, req: &Request) -> &'static str {
        match req {
            Request::Do { text } if self.routines.understand_only(text) => "On it",
            Request::Do { text } => match intent::understand(text, &Zoned::now()) {
                Intent::Do(a) => a.doing(),
                Intent::Unknown if !text.trim().is_empty() => "Thinking about it",
                _ => "Reading your message",
            },
            _ => "On it",
        }
    }

    pub fn note(&self, source: &str, a: &Answer) {
        if !a.silent {
            let shown = a.instead.filter(|_| a.reply.ok).unwrap_or(&a.reply.msg);
            self.log(source, &a.input, a.reply.ok, shown);
        }
    }

    pub async fn handle(&self, req: Request, source: &str) -> Answer {
        let now = Zoned::now();
        let req = match req {
            Request::Do { text } => devices_command(&text).unwrap_or(Request::Do { text }),
            r => r,
        };
        let (input, intent) = match req {
            Request::Do { text } => {
                if let Some(s) = crate::triggers::read(&text, &now) {
                    let bad = match &s {
                        crate::triggers::Said::Add(_, say) if !self.knows(say, &now) => Some(format!("I do not understand \"{say}\", so I would not know what to do then.")),
                        _ => None,
                    };
                    let res = bad.map_or(Ok(Outcome::Next(Next::Rule(s), String::new())), Err);
                    return self.answer(res, text, source, &now);
                }
                if let Some(said) = self.routines.understand(&text, &now) {
                    let res = self.routine(said, source, &now).await;
                    return self.answer(res, text, source, &now);
                }
                // A whole reminder may contain an "and"; the name of an app or a file is cut if both sides are commands.
                let whole = intent::parse(&text, &now);
                if !matches!(whole, Intent::Do(ref a) if !matches!(a, Action::Open(_) | Action::SendFile(_))) {
                    if let Some(steps) = crate::routines::several(&text, &now) {
                        let res = self.routine(Said::Run(String::new(), steps), source, &now).await;
                        return self.answer(res, text, source, &now);
                    }
                }
                let i = intent::understand(&text, &now);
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
                return Answer::new(ok, msg, "set the clipboard");
            }
            Request::Devices => return Answer { silent: true, ..Answer::new(true, self.device_list(), "") },
            Request::Revoke { which } => {
                let (ok, msg) = match self.devices.borrow_mut().revoke(&which) {
                    Ok(Ok(d)) => (true, format!("Removed {} [{}]. It can no longer control this laptop.", d.name, d.id)),
                    Ok(Err(e)) => (false, e),
                    Err(e) => (false, format!("Could not save: {e}")),
                };
                return Answer::new(ok, msg, format!("revoke {which}"));
            }
            Request::Tell { .. }
            | Request::Ask { .. }
            | Request::SendFile { .. }
            | Request::Pair
            | Request::PairWait
            | Request::Status
            | Request::Stop => {
                let msg = "The agent is not running. Start it with: ./linkagent start";
                return Answer { silent: true, ..Answer::new(false, msg, "") };
            }
        };
        // The clipboard often holds passwords, so its text stays out of the log.
        let private = matches!(intent, Intent::Do(Action::ClipboardGet));
        let res = match intent {
            Intent::Do(Action::Text(who, text)) => self.letter(who, text),
            Intent::Do(Action::Close(name)) => match self.exec.windows(&name).await {
                l if l.is_empty() => Err(format!("I see no window of \"{name}\".")),
                l => {
                    // By name, because a page in the browser can have the name of a program in its title.
                    let mut names: Vec<String> = l.iter().take(5).map(|w| format!("\u{2022} {}", w.1.chars().take(70).collect::<String>())).collect();
                    if l.len() > 5 {
                        names.push(format!("and {} more", l.len() - 5));
                    }
                    let q = if l.len() == 1 { "Close this window?" } else { "Close these windows?" };
                    Ok(Outcome::Ask(format!("{q}\n{}", names.join("\n")), vec!["Yes".into()], Then::Do(Action::Close(name))))
                }
            },
            Intent::Do(a) => match a.confirm() {
                Some(q) => Ok(Outcome::Ask(q.into(), vec!["Yes".into()], Then::Do(a))),
                None => match self.run(a.clone(), source, &now).await {
                    // "start the musci" is no app.
                    Err(e) if matches!(a, Action::Open(_)) => match messy::guess(&input, &now) {
                        Some((_, b, _)) if b.harmless() && !matches!(b, Action::Open(_)) => self.run(b, source, &now).await,
                        _ => Err(e),
                    },
                    r => r,
                },
            },
            Intent::Maybe(say, a) => Ok(Outcome::Ask(format!("Did you mean \"{say}\"?"), vec!["Yes".into()], Then::Do(a))),
            Intent::Ask(q) => Err(q),
            Intent::Unknown if leaving(&input).is_some() => {
                let (q, a) = leaving(&input).unwrap_or(("", Action::Lock));
                Ok(Outcome::Ask(q.into(), vec!["Yes".into()], Then::Do(a)))
            }
            Intent::Unknown if small_talk(&input).is_some() => Ok(Outcome::Done(small_talk(&input).unwrap_or_default().into())),
            Intent::Unknown => match self.app_called(&input).await {
                Some(app) => self.exec.open(&app).map(Outcome::Done),
                None => self.ask_ai(&input, source, &now).await,
            },
        };
        let mut a = self.answer(res, input, source, &now);
        a.instead = private.then_some(COPIED);
        a
    }

    /// Only its name was written, such as "spotify".
    async fn app_called(&self, text: &str) -> Option<apps::App> {
        let name = text.trim();
        if name.len() < 3 || name.len() > 40 || name.split_whitespace().count() > 4 {
            return None;
        }
        match apps::look_up(name).await {
            Found::One(app) if name_score(name, &app.name) >= 98.0 => Some(app),
            _ => None,
        }
    }

    /// Nothing the local parser knows. The AI may suggest steps. Harmless ones run at once, the rest after a yes.
    async fn ask_ai(&self, text: &str, source: &str, now: &Zoned) -> Result<Outcome, String> {
        let steps = self.ai.plan(text, now, Duration::from_secs(15)).await?;
        let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("HOME is not set")?;
        let (mut jobs, mut lines, mut said) = (Vec::new(), Vec::new(), Vec::new());
        let mut harmless = true;
        for s in steps {
            match s {
                Step::Say { text } => {
                    let a = ai::allowed(&text, now).ok_or("The AI's plan was not valid.")?;
                    harmless &= a.harmless();
                    jobs.push(Job::Do(a));
                    lines.push(text);
                }
                Step::Answer { text } => said.push(text),
                Step::Sort { folder, by } => {
                    let t = Tidy::plan(&home, &folder, by)?;
                    lines.push(t.describe());
                    jobs.push(Job::Tidy(t));
                    harmless = false;
                }
            }
        }
        if jobs.is_empty() {
            return Ok(Outcome::Done(said.join("\n")));
        }
        if let (true, [Job::Do(_)]) = (harmless, jobs.as_slice()) {
            // Alone it may ask back, for example which app is meant.
            let Some(Job::Do(a)) = jobs.pop() else { unreachable!() };
            return self.run(a, source, now).await;
        }
        if harmless {
            return self.run_plan(jobs, source, now, false).await;
        }
        let list: Vec<_> = lines.iter().enumerate().map(|(i, l)| format!("{}. {l}", i + 1)).collect();
        let msg = format!("The AI suggests this. Do it?\n{}", list.join("\n"));
        Ok(Outcome::Ask(msg, vec!["Yes".into()], Then::Plan(jobs)))
    }

    async fn routine(&self, said: Said, source: &str, now: &Zoned) -> Result<Outcome, String> {
        let (name, steps) = match said {
            Said::Say(r) => return r.map(Outcome::Done),
            Said::Run(name, steps) => (name, steps),
        };
        let risky = steps.iter().any(|s| s.1.confirm().is_some());
        let list: Vec<_> = steps.iter().enumerate().map(|(i, s)| format!("{}. {}", i + 1, s.0)).collect();
        let jobs = steps.into_iter().map(|s| Job::Do(s.1)).collect();
        if risky {
            let title = if name.is_empty() { "Do all of this?".into() } else { format!("{name}? It does this:") };
            return Ok(Outcome::Ask(format!("{title}\n{}", list.join("\n")), vec!["Yes".into()], Then::Plan(jobs)));
        }
        self.run_plan(jobs, source, now, true).await
    }

    /// With `all`, a step that fails does not keep the others from running.
    async fn run_plan(&self, jobs: Vec<Job>, source: &str, now: &Zoned, all: bool) -> Result<Outcome, String> {
        let (total, mut done, mut later, mut failed) = (jobs.len(), Vec::new(), Vec::new(), 0);
        for j in jobs {
            let r = match j {
                Job::Tidy(_) if self.exec.dry => Ok("[dry run] sort files".into()),
                Job::Tidy(t) => t.run(&self.paths.root.join("data/undo.jsonl")),
                // Reaches for one thing only: a plan does not stop halfway to ask which app was meant.
                Job::Do(a) => match self.run(a, source, now).await {
                    Ok(Outcome::Done(m)) => Ok(m),
                    Ok(Outcome::Ask(q, ..)) => Err(format!("{q} Ask for that one by itself.")),
                    Ok(Outcome::Show(m, _)) => Ok(m),
                    Ok(Outcome::Next(n @ (Next::Phones(_) | Next::Spot(_) | Next::SpotAuto(_) | Next::Notices(_) | Next::Look(_) | Next::List(_) | Next::Tune(_) | Next::Dial(_) | Next::PhoneBattery | Next::Later(..) | Next::Quiet(_) | Next::Job(..) | Next::Jobs | Next::After(_)), _)) => {
                        later.push(n);
                        continue;
                    }
                    Ok(Outcome::Next(..)) => Err("Ask for that one by itself.".into()),
                    Err(e) => Err(e),
                },
            };
            match r {
                Ok(m) => done.push(m),
                Err(e) if all => {
                    failed += 1;
                    done.push(e);
                }
                Err(e) => {
                    done.push(format!("Stopped at step {} of {total}: {e}", done.len() + 1));
                    return Err(done.join("\n"));
                }
            }
        }
        let said = done.join("\n");
        match later.is_empty() {
            false => Ok(Outcome::Next(Next::Many(later), said)),
            true if failed == total => Err(said),
            true => Ok(Outcome::Done(said)),
        }
    }

    fn answer(&self, res: Result<Outcome, String>, input: String, source: &str, now: &Zoned) -> Answer {
        match res {
            Ok(Outcome::Done(msg)) => Answer::new(true, msg, input),
            Ok(Outcome::Next(n, msg)) => Answer { next: Some(n), ..Answer::new(true, msg, input) },
            Ok(Outcome::Show(msg, card)) => Answer { card: Some(card), ..Answer::new(true, msg, input) },
            Ok(Outcome::Ask(msg, options, then)) => {
                let mut id = linkagent_core::hex(&linkagent_core::random());
                id.truncate(16);
                let now = now.timestamp().as_second();
                let ask = Ask { id, options, until: now + PATIENCE };
                let mut waiting = self.waiting.borrow_mut();
                waiting.retain(|w| w.ask.until > now);
                if waiting.len() >= 20 {
                    waiting.remove(0);
                }
                waiting.push(Waiting { ask: ask.clone(), source: source.into(), then });
                let mut a = Answer::new(true, msg, input);
                a.reply.ask = Some(ask);
                a
            }
            Err(msg) => Answer::new(false, msg, input),
        }
    }

    /// Each question can be answered once, by whoever was asked or at the laptop itself.
    async fn pick(&self, ask: &str, n: Option<usize>, source: &str, now: &Zoned) -> Answer {
        let w = {
            let mut waiting = self.waiting.borrow_mut();
            // A question in the conversation can be answered on any device that shows it.
            let both = |w: &Waiting| w.source.starts_with(CHAT) && source.starts_with(CHAT);
            let mine = |w: &Waiting| w.source == source || source == "cli" || both(w);
            let found = waiting.iter().position(|w| w.ask.id == ask && mine(w));
            found.map(|i| waiting.remove(i)).filter(|w| w.ask.until > now.timestamp().as_second())
        };
        let short: String = ask.chars().take(40).collect();
        let input = format!("answer to question {short}: {}", n.map_or("no".into(), |n| n.saturating_add(1).to_string()));
        let res = match (w, n) {
            (None, _) => Err("That question is no longer open. Nothing was done.".to_string()),
            (Some(_), None) => Ok(Outcome::Done("OK, nothing was done.".into())),
            (Some(w), Some(n)) => match (w.ask.options.get(n), w.then) {
                (None, _) => Err("That was not one of the options. Nothing was done.".into()),
                (Some(_), Then::Do(a)) => self.run(a, source, now).await,
                (Some(_), Then::Plan(jobs)) => self.run_plan(jobs, source, now, false).await,
                (Some(_), Then::Send(mut l)) => {
                    let p = l.swap_remove(n);
                    let msg = format!("Sending {}", p.file_name().unwrap_or_default().to_string_lossy());
                    Ok(Outcome::Next(Next::Send(p), msg))
                }
                (Some(_), Then::Found(mut l)) => Ok(found(l.swap_remove(n))),
                (Some(_), Then::File(p)) if n == 0 => {
                    let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    self.exec.visit(&name, &p.display().to_string()).map(Outcome::Done)
                }
                (Some(_), Then::File(p)) => {
                    let msg = format!("Sending {}", p.file_name().unwrap_or_default().to_string_lossy());
                    Ok(Outcome::Next(Next::Send(p), msg))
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
        self.answer(res, input, source, now)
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

    async fn open(&self, name: String) -> Result<Outcome, String> {
        // Works before the phone's apps are in the menu, where it has an entry too.
        if ["phone camera", "webcam"].contains(&name.to_lowercase().as_str()) {
            let bin = self.paths.root.join("linkagent").display().to_string();
            return self.exec.open(&apps::App::new("Phone camera".into(), vec![bin, "webcam".into()])).map(Outcome::Done);
        }
        if let Some(id) = crate::mirror::whole_id(&name) {
            let bin = self.paths.root.join("linkagent").display().to_string();
            return self.exec.open(&apps::App::new(name, vec![bin, "app".into(), id.into()])).map(Outcome::Done);
        }
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        if let Some(dir) = crate::daily::folder(&home, &name) {
            return self.exec.visit(&name, &dir.display().to_string()).map(Outcome::Done);
        }
        if let Some(chosen) = self.choices().get(&name.to_lowercase()) {
            if let Some(app) = apps::named(chosen).await {
                return self.exec.open(&app).map(Outcome::Done);
            }
        }
        match apps::look_up(&name).await {
            Found::One(app) => self.exec.open(&app).map(Outcome::Done),
            Found::Many(l) => Ok(Outcome::Ask(format!("Which one do you mean by \"{name}\"?"), l, Then::Open(name))),
            Found::None => match linkagent_core::daily::site(&name) {
                Some(url) => self.exec.visit(&name, &url).map(Outcome::Done),
                None => Err(format!("No installed app or game matches \"{name}\".")),
            },
        }
    }

    /// Whether a sentence is a command as it stands, without guessing.
    pub fn knows(&self, text: &str, now: &Zoned) -> bool {
        matches!(self.routines.understand(text, now), Some(Said::Run(..))) || matches!(intent::parse(text, now), Intent::Do(_)) || crate::routines::several(text, now).is_some()
    }

    /// Asks before a message goes out, with the name and the way it takes.
    fn letter(&self, who: String, text: String) -> Result<Outcome, String> {
        let people = self.people.borrow();
        if who.is_empty() {
            let Some((who, app)) = people.first() else { return Err("Nobody wrote to you just now. Say to whom, for example \"text mum I'm late\".".into()) };
            return Ok(Outcome::Ask(format!("Send this to {who} in {app}?\n\u{201c}{text}\u{201d}"), vec!["Yes".into()], Then::Do(Action::Text(who.clone(), text))));
        }
        // "text ravi kumar see you": the name may be longer than one word.
        let whole = format!("{who} {text}").to_lowercase();
        let longer = people.iter().find(|(n, _)| n.contains(' ') && whole.strip_prefix(&n.to_lowercase()).is_some_and(|r| r.starts_with(' ') && r.len() > 1));
        if let Some((n, app)) = longer {
            let words = n.split_whitespace().count() - who.split_whitespace().count();
            let rest = text.split_whitespace().skip(words).collect::<Vec<_>>().join(" ");
            return Ok(Outcome::Ask(format!("Send this to {n} in {app}?\n\u{201c}{rest}\u{201d}"), vec!["Yes".into()], Then::Do(Action::Text(n.clone(), rest))));
        }
        let low = who.to_lowercase();
        let fits = |n: &str| n.to_lowercase() == low || n.to_lowercase().split_whitespace().any(|w| w == low);
        let (who, way) = match people.iter().find(|(n, _)| fits(n)) {
            Some((n, app)) => (n.clone(), format!("in {app}")),
            None => (who, "as an SMS from your phone".into()),
        };
        Ok(Outcome::Ask(format!("Send this to {who} {way}?\n\u{201c}{text}\u{201d}"), vec!["Yes".into()], Then::Do(Action::Text(who, text))))
    }

    async fn run(&self, a: Action, source: &str, now: &Zoned) -> Result<Outcome, String> {
        if let Action::Open(name) = a {
            return self.open(name).await;
        }
        if let Action::SendFile(words) = a {
            return self.find_file(&words);
        }
        if let Action::Program(name, knob) = a {
            return self.program(&name, knob).await.map(Outcome::Done);
        }
        let next = match a {
            Action::Phone(act) => Next::Phones(act),
            Action::Spot(on) => Next::Spot(on),
            Action::SpotAuto(on) => Next::SpotAuto(on),
            Action::Notices(clear) => Next::Notices(clear),
            Action::Look(l) => Next::Look(l),
            Action::Handoff => Next::Handoff,
            Action::List(l) => Next::List(l),
            Action::Tune(on) => Next::Tune(on),
            Action::Dial(who) => Next::Dial(who),
            Action::PhoneBattery => Next::PhoneBattery,
            Action::Later(p, at) => Next::Later(p, at),
            Action::Find(words) => return self.look_for(&words),
            Action::Play(name) => return self.play(name).await,
            Action::Text(who, text) => Next::Text(who, text),
            Action::Auto(what) => Next::Auto(what),
            Action::Quiet(secs) => Next::Quiet(secs),
            Action::Ring => Next::Ring,
            Action::Jobs => Next::Jobs,
            Action::Job(what, words) => Next::Job(what, words),
            Action::After(p) => Next::After(p),
            Action::Fetch(url) => Next::Fetch(url),
            Action::Watch(name) => Next::Watch(name),
            Action::Screen => {
                let name = now.strftime("%Y-%m-%d_%H-%M-%S").to_string();
                let (name, size, screens) = self.exec.picture(&self.paths.root, &name).await?;
                return Ok(Outcome::Show("Here is your screen, a moment ago.".into(), Card::Picture { name, size, screens }));
            }
            a => return self.act(a, source, now).await.map(Outcome::Done),
        };
        Ok(Outcome::Next(next, String::new()))
    }

    /// Something for one program alone. One that is to play is opened first if it is not there.
    async fn program(&self, name: &str, knob: Knob) -> Result<String, String> {
        if let Some(said) = self.exec.program(name, knob).await? {
            return Ok(said);
        }
        let gone = || Err(format!("{name} is not playing anything on the laptop right now."));
        if knob != Knob::Media(Media::Play) {
            return gone();
        }
        let Found::One(app) = apps::look_up(name).await else { return gone() };
        if app.phone {
            return gone();
        }
        self.exec.open(&app)?;
        for _ in 0..40 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            if let Ok(Some(said)) = self.exec.program(name, knob).await {
                return Ok(said);
            }
        }
        Ok(format!("Opened {}, but it has nothing to play yet.", app.name))
    }

    /// A game or program if one is really called that, or else a search for the song.
    async fn play(&self, name: String) -> Result<Outcome, String> {
        match apps::look_up(&name).await {
            Found::One(app) if name_score(&name, &app.name) >= 85.0 => return self.exec.open(&app).map(Outcome::Done),
            Found::Many(l) if l.iter().any(|n| name_score(&name, n) >= 85.0) => {
                return Ok(Outcome::Ask(format!("Which one do you mean by \"{name}\"?"), l, Then::Open(name)));
            }
            _ => {}
        }
        let url = format!("https://www.youtube.com/results?search_query={}", linkagent_core::daily::escape(&name));
        self.exec.visit("YouTube", &url)?;
        Ok(Outcome::Done(format!("Here is \"{name}\" on YouTube.")))
    }

    /// A file that is wanted here or on the phone.
    fn look_for(&self, words: &str) -> Result<Outcome, String> {
        match self.find_file(words)? {
            Outcome::Ask(_, options, Then::Send(mut l)) if l.len() == 1 => {
                let p = l.remove(0);
                let _ = options;
                Ok(found(p))
            }
            Outcome::Ask(q, options, Then::Send(l)) => Ok(Outcome::Ask(q, options, Then::Found(l))),
            o => Ok(o),
        }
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
    pub async fn status_line(&self) -> String {
        if self.exec.dry {
            return "[dry run] status".into();
        }
        let battery = desktop::battery(Path::new("/sys/class/power_supply")).ok();
        let look = async {
            let volume = self.exec.volume(None).await.ok();
            let playing = self.exec.media(Media::Now).await.ok().filter(|p| p.starts_with("Playing"));
            [volume, playing]
        };
        let rest = tokio::time::timeout(Duration::from_secs(1), look).await.unwrap_or_default();
        battery.into_iter().chain(rest.into_iter().flatten()).collect::<Vec<_>>().join(" · ").replace('\n', " · ")
    }

    async fn act(&self, a: Action, source: &str, now: &Zoned) -> Result<String, String> {
        let io = |e: std::io::Error| format!("Could not save: {e}");
        match a {
            Action::Remind { when, text } => {
                let r = self.store.borrow_mut().add(when, text, now).map_err(io)?;
                let repeat = r.rule.as_ref().map(|x| format!(" ({})", x.describe())).unwrap_or_default();
                Ok(format!("Reminder set for {}{repeat}: {}  [{}]", pretty(r.due, now), r.text, r.short()))
            }
            Action::ListReminders => {
                let mut l = self.store.borrow().list.clone();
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
                let gone = self.store.borrow_mut().cancel(&w).map_err(io)??;
                Ok(match gone.as_slice() {
                    [r] => format!("Cancelled: {}", r.text),
                    l => format!("Cancelled {} reminders", l.len()),
                })
            }
            Action::Open(_)
            | Action::Program(..)
            | Action::SendFile(_)
            | Action::Phone(_)
            | Action::Spot(_)
            | Action::SpotAuto(_)
            | Action::Notices(_)
            | Action::Look(_)
            | Action::Text(..)
            | Action::Handoff
            | Action::List(_)
            | Action::Tune(_)
            | Action::Dial(_)
            | Action::PhoneBattery
            | Action::Later(..)
            | Action::Find(_)
            | Action::Play(_)
            | Action::Auto(_)
            | Action::Quiet(_)
            | Action::Ring
            | Action::Jobs
            | Action::Job(..)
            | Action::After(_)
            | Action::Fetch(_)
            | Action::Watch(_)
            | Action::Screen => unreachable!("handled in run"),
            Action::Help => Ok(HELP.into()),
            Action::Say(s) => Ok(s),
            Action::Web(url) => {
                let host = url.split('/').nth(2).unwrap_or(&url).trim_start_matches("www.").to_string();
                self.exec.visit(&host, &url)
            }
            Action::Net(n) => self.exec.net(n).await,
            Action::Close(name) => self.exec.shut(&name).await,
            Action::Desk => self.exec.desk().await,
            Action::Heat => self.exec.hot().await,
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
            Action::Disk => {
                let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or("/".into());
                let (free, all) = crate::alerts::space(&home).ok_or("I cannot see how full the disk is.")?;
                Ok(format!("{:.0} GB of {:.0} GB are free.", free as f64 / 1e9, all as f64 / 1e9))
            }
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
