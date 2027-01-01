//! Commands in, results out. The daemon and the stand-alone CLI share this.
use crate::ai::{self, Ai, Step};
use crate::apps::{self, Found};
use crate::chat::Extra;
use crate::desktop::{self, MAX_CLIP};
use crate::ear::{Ear, MAYBE, SURE};
use crate::devices::Devices;
use crate::exec::Exec;
use crate::files::{self, Tidy};
use crate::intent::{self, Action, Intent};
use linkagent_core::fuzzy::name_score;
use linkagent_core::messy;
use crate::lan::Config;
use crate::paths::{append, Paths};
use crate::reminders::{pretty, Store};
use crate::hunt::{self, Thing};
use crate::people::People;
use crate::steps::Run;
use crate::transfer;
use crate::works::Works;
use jiff::Zoned;
use linkagent_core::asks::Vital;
use linkagent_core::chat::{Button, Card, JobAct};
use linkagent_core::intent::{Knob, Look, Media, Power};
use linkagent_core::plan;
use linkagent_core::remind::Reminder;
use linkagent_core::seek::Query;
use linkagent_core::{Ask, PhoneAct};
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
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
        /// A picture that stays in the conversation.
        #[serde(default)]
        image: Option<PathBuf>,
    },
    /// The phone must not go to sleep for so many seconds, because one of its apps is in a window here. No answer in words.
    Awake {
        secs: u64,
    },
    /// How far another program is with its work. Shows on the phone and in the widget, and makes no sound until it is over.
    Report {
        #[serde(default)]
        from: String,
        #[serde(default)]
        task: String,
        #[serde(default)]
        text: String,
        #[serde(default)]
        phase: linkagent_core::chat::Phase,
        #[serde(default)]
        percent: Option<u8>,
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
    /// The small one on this laptop, which is asked first.
    pub ear: Ear,
    /// Who can be answered through a notification of the phone, the newest first, and in which app.
    pub people: RefCell<Vec<(String, String)>>,
    /// The names in the phone's contacts.
    pub contacts: RefCell<People>,
    /// What other programs said about their work.
    pub works: RefCell<Works>,
    /// The file that was found last: "it" in the next request.
    pub it: RefCell<Option<Thing>>,
    /// The program that was opened last, for "close it".
    last: RefCell<String>,
    /// When messages or notifications were last asked about.
    looked: std::cell::Cell<Option<std::time::Instant>>,
    /// When the phone's own clock rings next.
    pub clock: Cell<Option<i64>>,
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
    Light(linkagent_core::glow::Light),
    Quiet(Option<i64>),
    Ring,
    Look(Look),
    /// The phone's sound over Bluetooth.
    Tune(bool),
    /// Calls somebody. With true it is spoken here.
    Call(String, bool),
    /// Whatever rings goes quiet.
    Hush,
    /// A notification on the phone.
    Ping(String, linkagent_core::intent::Goal),
    /// How the phone is connected. True connects it anew.
    Link(bool),
    /// A request with several steps, from where it is.
    Plan(Box<Run>),
    /// This file goes to somebody, with WhatsApp.
    Give(PathBuf, String),
    /// The laptop is set up as the phone's headset now, or why not. Then the call begins.
    Speak(String, Result<(), String>),
    /// Opens an app on the phone itself: package and name.
    Launch(String, String),
    PhoneBattery,
    Later(Power, Zoned),
    /// Something about what happens by itself, already understood.
    Rule(crate::triggers::Said),
    /// The page or video that is open, for the phone.
    Handoff,
    /// To whom, and what. The way is found when it is sent, unless it has to be an SMS.
    Text(String, String, bool),
    /// The laptop's notifications: read them out, or with true forget them.
    Notices(bool),
    Jobs,
    Job(JobAct, String),
    After(Option<Power>),
    Fetch(String),
    Place(String),
    /// Steam installs it, and its download is followed.
    Game(u32, String),
    /// Say when that is done, and then perhaps turn off.
    Watch(String, Option<Power>),
    Level(String, u8),
}

const COPIED: &str = "clipboard sent";

/// What came of a command.
pub struct Answer {
    pub reply: Reply,
    pub next: Option<Next>,
    pub card: Option<Card>,
    pub buttons: Vec<Button>,
    pub input: String,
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

pub enum Then {
    /// Open the chosen one, and remember that this is what `query` means.
    Open(String),
    Do(Action),
    Plan(Vec<Job>),
    /// Send the chosen one.
    Send(Vec<PathBuf>),
    /// One of these files, that is to be opened or sent.
    Found(Vec<Thing>),
    /// This file: open it here, or send it.
    File(Thing),
    /// This text goes to the chosen one, with true as an SMS.
    Whom(Vec<String>, String, bool),
    /// The chosen one is called.
    Who(Vec<String>),
    /// Where to speak with them: on the phone, or here.
    Place(String),
    /// The games one of which is installed.
    Game(Vec<(u32, String)>),
    /// The addresses of what can be downloaded.
    Get(Vec<String>),
    /// These alarms, one of which is cancelled.
    Alarms(Vec<String>),
    /// The request goes on with the chosen file, or with what it is about to do.
    Steps(Box<Run>, Vec<Thing>),
}

/// One approved step of an AI plan. The files are fixed when the question is asked, so what runs is what was shown.
pub enum Job {
    Do(Action),
    Tidy(Tidy),
    Deed(crate::hands::Deed),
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
find the camera logs I downloaded last Tuesday
find the latest PDF on my phone, send it to the laptop and open it
volume 40 and pause the music
how hot is my laptop
what is claude doing
what did I miss
how much did I spend this week
text mum I'm late
call dad
wake me up at 7
do not disturb for an hour
what do you do by yourself";

/// How the source of a command from the conversation begins.
pub const CHAT: &str = "chat, ";

const TUBE: &str = "https://www.youtube.com/results?search_query=";

/// The first video in YouTube's list of results: its id and title. Advertisements are another kind of entry.
fn first_video(page: &str) -> Option<(String, String)> {
    let at = page.find("\"videoRenderer\":{\"videoId\":\"")?;
    let rest = &page[at..];
    let id: String = rest.split('"').nth(5)?.to_string();
    let good = id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    let title = rest.split_once("\"title\":{\"runs\":[{\"text\":")?.1;
    let title: String = serde_json::Deserializer::from_str(title).into_iter::<String>().next()?.ok()?;
    good.then(|| (id, title.chars().take(120).collect()))
}

/// How long a question stays open.
const PATIENCE: i64 = 300;

/// How a command ended, short of an error.
pub enum Outcome {
    Done(String),
    /// With something to press.
    Offer(String, Vec<Button>),
    Ask(String, Vec<String>, Then),
    /// The daemon goes on from here.
    Next(Next, String),
    Show(String, Card),
}

/// A friendly word back, also without the AI.
fn found(t: Thing, now: &Zoned) -> Outcome {
    let options = if t.on_phone() { vec!["Open it on the laptop".into(), "Only copy it here".into()] } else { vec!["Open it here".into(), "Send it to my phone".into()] };
    let whose = if t.on_phone() { "On your phone: " } else { "Found " };
    Outcome::Ask(format!("{whose}{}", t.label(now)), options, Then::File(t))
}

/// The name of the site if [text] is only a link, and to a page instead of a file. A reel or a video that somebody shares is
/// to be seen, not downloaded.
fn page(text: &str) -> Option<String> {
    let t = text.trim();
    let rest = t.strip_prefix("https://").or_else(|| t.strip_prefix("http://"))?;
    if t.contains(char::is_whitespace) || t.len() > 2000 {
        return None;
    }
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let last = path.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("");
    let kind = last.rsplit_once('.').map_or("", |(_, e)| e).to_lowercase();
    let file = (1..=8).contains(&kind.len()) && kind.chars().all(|c| c.is_ascii_alphanumeric()) && !matches!(kind.as_str(), "html" | "htm" | "php" | "aspx" | "jsp");
    if file || host.is_empty() {
        return None;
    }
    let host = host.split(['@', ':']).next().unwrap_or("").to_lowercase();
    Some(match host.trim_start_matches("www.").trim_start_matches("m.").trim_start_matches("vm.") {
        "instagram.com" if path.starts_with("reel") => "Instagram reel".into(),
        "instagram.com" => "Instagram".into(),
        "youtube.com" | "youtu.be" => "YouTube".into(),
        "tiktok.com" | "vt.tiktok.com" => "TikTok".into(),
        "x.com" | "twitter.com" => "X".into(),
        "reddit.com" | "redd.it" => "Reddit".into(),
        "open.spotify.com" | "spotify.link" => "Spotify".into(),
        h => h.into(),
    })
}

pub fn button(label: &str, say: &str) -> Button {
    Button { label: label.into(), say: say.into() }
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
        [w] if !w.starts_with("whatsa") && is(w, &["hi", "hey", "heyy", "hello", "helo", "yo", "sup", "wassup", "whatsup", "hii", "hiya"]) => "Hey! What should I do?",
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
        let contacts = RefCell::new(People::load(paths.root.join("data/phone/people.json")));
        let ear = Ear::new(&paths.root, ai.settings.near_on_card);
        Ok(Agent {
            ai,
            ear,
            paths,
            store,
            exec: Exec::new(dry),
            devices,
            waiting: RefCell::new(Vec::new()),
            people: Default::default(),
            contacts,
            works: Default::default(),
            it: Default::default(),
            last: Default::default(),
            looked: Default::default(),
            clock: Default::default(),
        })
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
                // "open it", "send it to nikhil": what was found just now.
                let it = self.it.borrow().as_ref().map(Thing::on_phone);
                if let Some(steps) = it.and_then(|p| plan::after(&text, &now, Some(p))) {
                    let run = Run::new(steps, self.it.borrow().clone());
                    return self.answer(Ok(Outcome::Next(Next::Plan(Box::new(run)), String::new())), text, source, &now);
                }
                // A whole reminder may contain an "and"; the name of an app or a file is cut if both sides are commands.
                if let Some(site) = page(&text) {
                    if source != "cli" {
                        let _ = self.exec.notify(&format!("{site} link"), &text, &[], false).await;
                    }
                    let l = vec![button("Open on the laptop", &format!("open {}", text.trim()))];
                    return self.answer(Ok(Outcome::Offer(format!("Got your {site} link.").replace("your  ", "your "), l)), text, source, &now);
                }
                let whole = intent::parse(&text, &now);
                if !matches!(whole, Intent::Do(ref a) if !matches!(a, Action::Open(_) | Action::SendFile(_))) {
                    if let Some(steps) = crate::pieces::several(&text, &now) {
                        return self.answer(Ok(self.several(steps)), text, source, &now);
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
            | Request::Awake { .. }
            | Request::Report { .. }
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
        let intent = match intent {
            Intent::Do(Action::CloseLast) if !self.last.borrow().is_empty() => Intent::Do(Action::Close(self.last.borrow().clone())),
            Intent::Do(Action::CloseLast) => Intent::Ask("Close what? For example: close Chrome.".into()),
            i => i,
        };
        // What it may be told later about this one, if anything.
        let open = match &intent {
            Intent::Do(a) | Intent::Maybe(_, a) => told(a),
            Intent::Ask(_) => Told::All,
            // The large AI remembers what it did itself. What the small one did may be private.
            Intent::Unknown => Told::Nothing,
        };
        let look = matches!(intent, Intent::Do(Action::Look(_)));
        let on = if back(&input) && self.ai.ready() && self.ai.talking() {
            self.ask_ai(&input, source, &now).await.inspect_err(|e| self.log("ai", &input, false, e)).ok()
        } else {
            None
        };
        let res = match intent {
            // "Which of these" only makes sense to somebody who was listening.
            _ if on.is_some() => on.ok_or_else(String::new),
            // An AI says how it is called, without one there is a page for it.
            Intent::Do(Action::Web(page)) if page.contains("q=translate+") && self.ai.ready() => match self.ask_ai(&input, source, &now).await {
                Err(_) => self.typed(Action::Web(page), &input, source, &now).await,
                r => r,
            },
            Intent::Do(_) | Intent::Maybe(..) | Intent::Unknown if downloaded(&input) => {
                let l = finished(&self.paths.root, &now);
                let mut say = match l.len() {
                    0 => "Nothing has finished downloading today.".to_string(),
                    1 => "One thing finished today:".into(),
                    n => format!("{n} things finished today. The newest:"),
                };
                l.iter().take(8).for_each(|n| say.push_str(&format!("\n\u{2022} {}", n.chars().take(70).collect::<String>())));
                Ok(Outcome::Done(say))
            }
            // The rules know a part of it, but what is asked is more than that.
            Intent::Do(a) if self.ai.ready() && deeper(&input, &a) => match self.ask_ai(&input, source, &now).await {
                Err(_) => self.typed(a, &input, source, &now).await,
                r => r,
            },
            // The rules took it for something that is not there. Maybe the AI sees what was meant.
            Intent::Do(a @ (Action::Open(_) | Action::SendFile(_) | Action::Find(_) | Action::Folder(_) | Action::Play(_))) if self.ai.ready() => match self.typed(a, &input, source, &now).await {
                Err(e) => self.ask_ai(&input, source, &now).await.map_err(|_| e),
                r => r,
            },
            Intent::Do(a) => self.typed(a, &input, source, &now).await,
            // A long sentence is seldom only a typo.
            Intent::Maybe(say, a) if self.ai.ready() && matches!(told(&a), Told::All) && input.split_whitespace().count() >= 7 => match self.ask_ai(&input, source, &now).await {
                Err(_) => Ok(Outcome::Ask(format!("Did you mean \"{say}\"?"), vec!["Yes".into()], Then::Do(a))),
                r => r,
            },
            Intent::Maybe(say, a) => Ok(Outcome::Ask(format!("Did you mean \"{say}\"?"), vec!["Yes".into()], Then::Do(a))),
            Intent::Ask(q) => Err(q),
            Intent::Unknown if leaving(&input).is_some() => {
                let (q, a) = leaving(&input).unwrap_or(("", Action::Lock));
                Ok(Outcome::Ask(q.into(), vec!["Yes".into()], Then::Do(a)))
            }
            Intent::Unknown if small_talk(&input).is_some() => Ok(Outcome::Done(small_talk(&input).unwrap_or_default().into())),
            // "What 199" after the news is about what came in, and that is looked up here.
            Intent::Unknown if self.looked.get().is_some_and(|t| t.elapsed().as_secs() < 300) && about(&input).is_some() => {
                Ok(Outcome::Next(Next::Look(linkagent_core::looks::Look::From(about(&input).unwrap_or_default())), String::new()))
            }
            Intent::Unknown => match self.app_called(&input).await {
                Some(app) => self.start(&app, false),
                None => self.think(&input, source, &now).await,
            },
        };
        if look {
            self.looked.set(Some(std::time::Instant::now()));
        }
        let mut a = self.answer(res, input.clone(), source, &now);
        match open {
            _ if private => {}
            Told::Nothing => {}
            Told::All if a.next.is_none() => self.ai.heard(&input, &a.reply.msg),
            Told::All => self.ai.heard(&input, "(done)"),
            Told::That => self.ai.heard("(something private)", "(It was shown or done on the laptop. It is private.)"),
        }
        a.instead = private.then_some(COPIED);
        a
    }

    /// Something the user asked for in words. Messages, calls and what cannot be taken back are asked about first.
    async fn typed(&self, a: Action, input: &str, source: &str, now: &Zoned) -> Result<Outcome, String> {
        match a {
            Action::Text(who, text) => self.letter(who, text, false),
            Action::Sms(who, text) => self.letter(who, text, true),
            Action::Dial(who) => self.whom(&who).map(|l| self.dial(l)),
            Action::Call(who, here) => self.whom(&who).map(|l| match l.as_slice() {
                [one] => Outcome::Next(Next::Call(one.clone(), here), String::new()),
                _ => Outcome::Ask(format!("Which {who}?"), l.clone(), Then::Who(l)),
            }),
            Action::Close(name) => match self.exec.windows(&name).await {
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
            a => match a.confirm() {
                Some(q) => Ok(Outcome::Ask(q.into(), vec!["Yes".into()], Then::Do(a))),
                None => match self.run(a.clone(), source, now).await {
                    // "start the musci" is no app.
                    Err(e) if matches!(a, Action::Open(_)) => match messy::guess(input, now) {
                        Some((_, b, _)) if b.harmless() && !matches!(b, Action::Open(_)) => self.run(b, source, now).await,
                        _ => Err(e),
                    },
                    r => r,
                },
            },
        }
    }

    /// Nothing the rules know. The small AI on this laptop is asked first: it is quick, costs nothing and tells nobody. What it
    /// is not sure about goes to the large one, and is only a question if that cannot be reached.
    async fn think(&self, text: &str, source: &str, now: &Zoned) -> Result<Outcome, String> {
        // A few words after something else are about that, which the small one knows nothing of.
        if text.split_whitespace().count() <= 3 && self.ai.talking() {
            if let Ok(o) = self.ask_ai(text, source, now).await {
                return Ok(o);
            }
        }
        let known = |h: crate::ear::Heard| {
            let one = |s: String| match intent::understand(&s, now) {
                Intent::Do(a) | Intent::Maybe(_, a) => Some((s, a)),
                _ => None,
            };
            h.says.into_iter().map(one).collect::<Option<Vec<_>>>().map(|l| (l, h.sure))
        };
        let Some((mut l, sure)) = self.ear.hear(text).await.and_then(known) else { return self.ask_ai(text, source, now).await };
        self.log("small ai", text, true, &format!("{} ({:.0} % sure)", l.iter().map(|s| s.0.as_str()).collect::<Vec<_>>().join(", then "), sure * 100.0));
        // The large one understands long requests better. What is private stays with the small one.
        let open = l.iter().all(|s| matches!(told(&s.1), Told::All));
        if sure < MAYBE || open && (sure < SURE || l.len() > 1 || text.split_whitespace().count() >= 7) {
            let r = self.ask_ai(text, source, now).await;
            if r.is_ok() {
                return r;
            }
        }
        // These ask by themselves.
        let asks = |a: &Action| a.confirm().is_some() || matches!(a, Action::Text(..) | Action::Sms(..) | Action::Dial(_) | Action::Close(_));
        if sure >= SURE && l.len() > 1 && l.iter().all(|s| s.1.harmless()) {
            return Ok(self.several(l));
        }
        if l.len() > 1 {
            if l.iter().any(|s| asks(&s.1) && s.1.confirm().is_none()) {
                return Err("Tell me these one at a time, please.".into());
            }
            let list: Vec<_> = l.iter().enumerate().map(|(i, s)| format!("{}. {}", i + 1, s.0)).collect();
            let run = Box::new(Run::list(l.into_iter().map(|s| s.1).collect(), true, true));
            return Ok(Outcome::Ask(format!("Did you mean this?\n{}", list.join("\n")), vec!["Yes".into()], Then::Steps(run, Vec::new())));
        }
        let (say, a) = l.remove(0);
        if asks(&a) || sure >= SURE && a.harmless() {
            return self.typed(a, &say, source, now).await;
        }
        Ok(Outcome::Ask(format!("Did you mean \"{say}\"?"), vec!["Yes".into()], Then::Do(a)))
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
        let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("HOME is not set")?;
        let ai::Plan { steps, saw } = self.ai.plan(text, now, Duration::from_secs(120), async |w| self.tell_ai(w, &home, now).await).await?;
        let (mut jobs, mut lines, mut said) = (Vec::new(), Vec::new(), Vec::new());
        // Something it read may have put words into its mouth.
        let mut harmless = !saw;
        for s in steps {
            match s {
                Step::Say { text } => {
                    let a = ai::allowed(&text, now).ok_or("The AI's plan was not valid.")?;
                    harmless &= a.harmless() && !ai::bold(&a);
                    jobs.push(Job::Do(a));
                    lines.push(text);
                }
                Step::Answer { text } => said.push(text),
                s @ (Step::Command { .. } | Step::Write { .. } | Step::Trash { .. }) => {
                    let d = self.deed(s, &home)?;
                    lines.push(d.describe(&home));
                    jobs.push(Job::Deed(d));
                    harmless = false;
                }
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
            let l = jobs.into_iter().filter_map(|j| if let Job::Do(a) = j { Some(a) } else { None }).collect();
            return Ok(Outcome::Next(Next::Plan(Box::new(Run::list(l, false, false))), String::new()));
        }
        let list: Vec<_> = lines.iter().enumerate().map(|(i, l)| format!("{}. {l}", i + 1)).collect();
        let msg = format!("The AI suggests this. Do it?\n{}", list.join("\n"));
        if jobs.iter().any(|j| matches!(j, Job::Tidy(_) | Job::Deed(_))) {
            return Ok(Outcome::Ask(msg, vec!["Yes".into()], Then::Plan(jobs)));
        }
        let l = jobs.into_iter().filter_map(|j| if let Job::Do(a) = j { Some(a) } else { None }).collect();
        Ok(Outcome::Ask(msg, vec!["Yes".into()], Then::Steps(Box::new(Run::list(l, true, false)), Vec::new())))
    }

    fn deed(&self, s: Step, home: &Path) -> Result<crate::hands::Deed, String> {
        use crate::hands::Deed;
        let root = &self.paths.root;
        match s {
            Step::Command { program, args, folder } => Deed::command(&program, args, &folder, home, root),
            Step::Write { path, text } => Deed::write(&path, &text, home, root),
            Step::Trash { paths } => Deed::trash(&paths, home, root),
            _ => Err("That is no such step.".into()),
        }
    }

    /// What the AI wants to know before it answers. It only gets to look.
    async fn tell_ai(&self, w: ai::Wants, home: &Path, now: &Zoned) -> Result<String, String> {
        match w {
            // Not what Claude wrote: that stays here.
            ai::Wants::Look("") => Ok(crate::works::say(&self.works.borrow(), "build", Path::new("/nowhere"), now.timestamp().as_second())),
            ai::Wants::Look(sentence) => {
                let a = ai::allowed(sentence, now).filter(Action::harmless).ok_or("I cannot look at that.")?;
                let more = if sentence == "downloads" { format!("\nFinished today: {}.", finished(&self.paths.root, now).len()) } else { String::new() };
                match self.run(a, "ai", now).await? {
                    Outcome::Done(s) | Outcome::Offer(s, _) | Outcome::Show(s, _) => Ok(s + &more),
                    _ => Err("I cannot tell right now.".into()),
                }
            }
            ai::Wants::May(s) => self.deed(s, home).map(|_| String::new()),
            ai::Wants::Page(url) => {
                self.log("ai", &format!("read {url}"), true, "looked at a page for an answer");
                crate::hands::page(&url).await
            }
            ai::Wants::Places => Ok(crate::hands::places(home)),
            ai::Wants::Files(sentence) => {
                let raw: Vec<&str> = sentence.split_whitespace().collect();
                let low: Vec<String> = raw.iter().map(|w| w.to_lowercase()).collect();
                let (q, _) = linkagent_core::seek::read(&raw, &low.iter().map(String::as_str).collect::<Vec<_>>(), now);
                let l = self.hunt(&q).await?;
                if l.is_empty() {
                    return Err(format!("There is no {}.", q.describe()));
                }
                Ok(l.iter().take(20).map(|t| match &t.place {
                    hunt::Place::Laptop(p) => format!("{} [{}]", t.label(now), p.display()),
                    hunt::Place::Phone(_) => format!("{} [on the phone]", t.label(now)),
                }).collect::<Vec<_>>().join("\n"))
            }
            ai::Wants::Run(program, args) => {
                self.log("ai", &format!("{program} {}", args.join(" ")), true, "looked at something for an answer");
                crate::hands::run(home, &self.paths.root, &program, &args).await
            }
        }
    }

    /// Several commands in one message. They run one after the other, and each says how it went.
    fn several(&self, steps: Vec<(String, Action)>) -> Outcome {
        let risky = steps.iter().any(|s| s.1.confirm().is_some());
        let list: Vec<_> = steps.iter().enumerate().map(|(i, s)| format!("{}. {}", i + 1, s.0)).collect();
        let run = Box::new(Run::list(steps.into_iter().map(|s| s.1).collect(), risky, true));
        if risky {
            return Outcome::Ask(format!("Do all of this?\n{}", list.join("\n")), vec!["Yes".into()], Then::Steps(run, Vec::new()));
        }
        Outcome::Next(Next::Plan(run), String::new())
    }

    /// A plan in which files are sorted, after a yes. It stops where something goes wrong.
    async fn run_plan(&self, jobs: Vec<Job>, source: &str, now: &Zoned) -> Result<Outcome, String> {
        let (total, mut done) = (jobs.len(), Vec::new());
        for j in jobs {
            let r = match j {
                Job::Tidy(_) if self.exec.dry => Ok("[dry run] sort files".into()),
                Job::Deed(d) => {
                    let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("HOME is not set")?;
                    let what = d.describe(&home);
                    if self.exec.dry {
                        Ok(format!("[dry run] {what}"))
                    } else {
                        let r = d.go(&home, &self.paths.root).await;
                        self.log(source, &what, r.is_ok(), r.as_ref().map_or_else(|e| e.as_str(), |_| "done"));
                        r
                    }
                }
                Job::Tidy(t) => t.run(&self.paths.root.join("data/undo.jsonl")),
                Job::Do(a) => match self.run(a, source, now).await {
                    Ok(Outcome::Done(m) | Outcome::Show(m, _) | Outcome::Offer(m, _)) => Ok(m),
                    Ok(Outcome::Ask(..) | Outcome::Next(..)) => Err("Ask for that one by itself.".into()),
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

    pub fn answer(&self, res: Result<Outcome, String>, input: String, source: &str, now: &Zoned) -> Answer {
        match res {
            Ok(Outcome::Done(msg)) => Answer::new(true, msg, input),
            Ok(Outcome::Offer(msg, buttons)) => Answer { buttons, ..Answer::new(true, msg, input) },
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
                (Some(_), Then::Plan(jobs)) => {
                    let r = self.run_plan(jobs, source, now).await;
                    // So that "now make it smaller" and "try again" mean something.
                    self.ai.heard("Yes", match &r {
                        Ok(Outcome::Done(m)) | Err(m) => m,
                        _ => "(done)",
                    });
                    r
                }
                (Some(_), Then::Send(mut l)) => {
                    let p = l.swap_remove(n);
                    let msg = format!("Sending {}", p.file_name().unwrap_or_default().to_string_lossy());
                    self.ai.heard("Yes", &msg);
                    Ok(Outcome::Next(Next::Send(p), msg))
                }
                (Some(_), Then::Found(mut l)) => {
                    let t = l.swap_remove(n);
                    *self.it.borrow_mut() = Some(t.clone());
                    Ok(found(t, now))
                }
                (Some(_), Then::File(t)) => {
                    use plan::Step::{Bring, Open, Phone};
                    let steps = match (t.on_phone(), n) {
                        (true, 0) => vec![Bring, Open],
                        (true, _) => vec![Bring],
                        (false, 0) => vec![Open],
                        (false, _) => vec![Phone],
                    };
                    Ok(Outcome::Next(Next::Plan(Box::new(Run::new(steps, Some(t)))), String::new()))
                }
                (Some(_), Then::Whom(mut l, text, sms)) => Ok(Outcome::Next(Next::Text(l.swap_remove(n), text, sms), String::new())),
                (Some(_), Then::Who(mut l)) => Ok(self.dial(vec![l.swap_remove(n)])),
                (Some(_), Then::Place(who)) => Ok(Outcome::Next(Next::Call(who, n == 1), String::new())),
                (Some(_), Then::Game(mut l)) => {
                    let (id, name) = l.swap_remove(n);
                    Ok(Outcome::Next(Next::Game(id, name), String::new()))
                }
                (Some(_), Then::Get(mut l)) => Ok(Outcome::Next(Next::Fetch(l.swap_remove(n)), String::new())),
                (Some(_), Then::Alarms(mut l)) => self.act(Action::CancelReminder(l.swap_remove(n)), source, now).await.map(Outcome::Done),
                (Some(_), Then::Steps(mut run, mut l)) => {
                    run.go_on((!l.is_empty()).then(|| l.swap_remove(n)));
                    Ok(Outcome::Next(Next::Plan(run), String::new()))
                }
                (Some(name), Then::Open(query)) => match apps::named(name).await {
                    None => Err(format!("{name} is no longer installed.")),
                    Some(app) => {
                        let r = self.start(&app, false);
                        if r.is_ok() {
                            if let Err(e) = self.remember(&query, Some(name)) {
                                eprintln!("choices: {e}");
                            }
                        }
                        r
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

    /// What is asked for happens on the laptop, wherever it was written. Only "on my phone" opens an app there.
    fn start(&self, app: &apps::App, there: bool) -> Result<Outcome, String> {
        match app.argv.last() {
            Some(package) if app.phone && there => Ok(Outcome::Next(Next::Launch(package.clone(), app.name.clone()), String::new())),
            _ => {
                *self.last.borrow_mut() = app.name.clone();
                self.exec.open(app).map(Outcome::Done)
            }
        }
    }

    async fn open(&self, name: String) -> Result<Outcome, String> {
        let low = name.to_lowercase();
        let short = [" on my phone", " on the phone", " on phone"].iter().find_map(|e| low.ends_with(e).then(|| name[..name.len() - e.len()].to_string()));
        let there = short.is_some();
        let name = short.unwrap_or(name);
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
                return self.start(&app, there);
            }
        }
        match apps::look_up(&name).await {
            // Pages made for a large screen are better here than an app made for a small one.
            Found::One(app) if app.phone && !there && linkagent_core::daily::known(&name).is_some() => {
                self.exec.visit(&name, linkagent_core::daily::known(&name).unwrap_or_default()).map(Outcome::Done)
            }
            Found::One(app) => self.start(&app, there),
            Found::Many(l) => Ok(Outcome::Ask(format!("Which one do you mean by \"{name}\"?"), l, Then::Open(name))),
            Found::None => match linkagent_core::daily::site(&name) {
                Some(url) => self.exec.visit(&name, &url).map(Outcome::Done),
                None => Err(format!("No installed app or game matches \"{name}\".")),
            },
        }
    }

    /// Whether a sentence is a command as it stands, without guessing.
    pub fn knows(&self, text: &str, now: &Zoned) -> bool {
        matches!(intent::parse(text, now), Intent::Do(_)) || crate::pieces::several(text, now).is_some()
    }

    /// The names somebody may mean. One if there is no doubt, and what was typed if the phone has not told its contacts.
    pub fn whom(&self, who: &str) -> Result<Vec<String>, String> {
        let low = who.to_lowercase();
        let digits = who.chars().filter(char::is_ascii_digit).count();
        if digits >= 3 && who.chars().all(|c| c.is_ascii_digit() || " +-()".contains(c)) {
            return Ok(vec![who.into()]);
        }
        // Somebody who wrote just now is meant before others of that name.
        let wrote: Vec<String> = self.people.borrow().iter().map(|p| p.0.clone()).filter(|n| n.to_lowercase() == low).collect();
        if let [one, ..] = wrote.as_slice() {
            return Ok(vec![one.clone()]);
        }
        let c = self.contacts.borrow();
        let mut l: Vec<String> = c.find(who).into_iter().map(|p| p.name.clone()).collect();
        for (n, _) in self.people.borrow().iter() {
            if !l.contains(n) && n.to_lowercase().split_whitespace().any(|w| w == low) {
                l.push(n.clone());
            }
        }
        match l.is_empty() {
            true if c.list.is_empty() => Ok(vec![who.into()]),
            true => Err(format!("I find nobody called \"{who}\" in your phone's contacts.")),
            false => Ok(l),
        }
    }

    /// Asks where to speak, once it is clear with whom.
    fn dial(&self, l: Vec<String>) -> Outcome {
        match l.as_slice() {
            [one] => Outcome::Ask(format!("Call {one}. Where do you want to speak?"), vec!["On the phone".into(), "On the laptop".into()], Then::Place(one.clone())),
            _ => Outcome::Ask("Which one?".into(), l.clone(), Then::Who(l)),
        }
    }

    /// Asks before a message goes out, with the name and the way it takes.
    fn letter(&self, who: String, text: String, sms: bool) -> Result<Outcome, String> {
        if who.is_empty() {
            let people = self.people.borrow();
            let Some((who, app)) = people.first() else { return Err("Nobody wrote to you just now. Say to whom, for example \"text mum I'm late\".".into()) };
            return Ok(Outcome::Ask(format!("Send this to {who} in {app}?\n\u{201c}{text}\u{201d}"), vec!["Yes".into()], Then::Whom(vec![who.clone()], text, false)));
        }
        // "text ravi kumar see you": the name may be longer than one word.
        let whole = format!("{who} {text}").to_lowercase();
        let known: Vec<String> = self.people.borrow().iter().map(|p| p.0.clone()).chain(self.contacts.borrow().list.iter().map(|p| p.name.clone())).collect();
        let longer = known.iter().filter(|n| n.contains(' ') && whole.strip_prefix(&n.to_lowercase()).is_some_and(|r| r.starts_with(' ') && r.len() > 1)).max_by_key(|n| n.len());
        let (names, text) = match longer {
            Some(n) => {
                let words = n.split_whitespace().count().saturating_sub(who.split_whitespace().count());
                (vec![n.clone()], text.split_whitespace().skip(words).collect::<Vec<_>>().join(" "))
            }
            None => (self.whom(&who)?, text),
        };
        let [one] = names.as_slice() else {
            return Ok(Outcome::Ask(format!("Send \u{201c}{text}\u{201d} to which {who}?"), names.clone(), Then::Whom(names, text, sms)));
        };
        let way = self.way(one, sms);
        Ok(Outcome::Ask(format!("Send this to {one} {way}?\n\u{201c}{text}\u{201d}"), vec!["Yes".into()], Then::Whom(names, text, sms)))
    }

    /// How a message gets there: in the app they wrote with last, or with WhatsApp unless they have none.
    fn way(&self, who: &str, sms: bool) -> String {
        let app = self.people.borrow().iter().find(|p| p.0 == who).map(|p| p.1.clone());
        let without = self.contacts.borrow().get(who).is_some_and(|p| !p.whats);
        match app {
            _ if sms => "as an SMS".into(),
            Some(app) => format!("in {app}"),
            None if without => "as an SMS, because they have no WhatsApp".into(),
            None => "in WhatsApp".into(),
        }
    }

    pub async fn run(&self, a: Action, source: &str, now: &Zoned) -> Result<Outcome, String> {
        if let Action::Open(name) = a {
            return self.open(name).await;
        }
        if let Action::SendFile(words) = a {
            return match self.find_file(&words) {
                // "the pdf from my desktop" is no name, but says what it is and where.
                Err(e) => {
                    let raw: Vec<&str> = words.split_whitespace().collect();
                    let low: Vec<String> = raw.iter().map(|w| w.to_lowercase()).collect();
                    let (q, strong) = linkagent_core::seek::read(&raw, &low.iter().map(String::as_str).collect::<Vec<_>>(), now);
                    if !strong || q.kind.is_none() { Err(e) } else { self.look_for(&q, now).await.map_err(|_| e) }
                }
                r => r,
            };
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
            Action::Tune(on) => Next::Tune(on),
            Action::Dial(who) => return self.whom(&who).map(|l| self.dial(l)),
            Action::Call(who, here) => Next::Call(who, here),
            Action::Hush => Next::Hush,
            Action::Ping(text, to) => Next::Ping(text, to),
            Action::Link(on) => Next::Link(on),
            Action::Plan(steps) => Next::Plan(Box::new(Run::new(steps, None))),
            Action::PhoneBattery => Next::PhoneBattery,
            Action::Later(p, at) => Next::Later(p, at),
            Action::Install(what) => return Self::game(&what).await,
            Action::Grab(what) => return Self::grab(&what).await,
            Action::Find(q) => return self.look_for(&q, now).await,
            Action::Folder(name) => {
                let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("HOME is not set")?;
                let (said, _) = hunt::folder(&home, &name, now)?;
                return Ok(Outcome::Offer(said, vec![button("Open the folder", &format!("open {name}"))]));
            }
            Action::Games => {
                let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
                let mut l: Vec<String> = crate::games::installed(&home).into_iter().map(|a| a.name).collect();
                l.sort_by_key(|n| n.to_lowercase());
                l.dedup();
                if l.is_empty() {
                    return Err("I find no games in Steam, Heroic or Lutris.".into());
                }
                let b = l.iter().take(4).map(|n| button(n, &format!("open {n}"))).collect();
                return Ok(Outcome::Offer(l.iter().map(|n| format!("\u{2022} {n}")).collect::<Vec<_>>().join("\n"), b));
            }
            Action::CancelAlarm(what) => return self.cancel_alarm(&what, source, now).await,
            Action::Play(name) => return self.play(name).await,
            Action::Text(who, text) => Next::Text(who, text, false),
            Action::Sms(who, text) => Next::Text(who, text, true),
            Action::Auto(what) => Next::Auto(what),
            Action::Quiet(secs) => Next::Quiet(secs),
            Action::Light(l) => Next::Light(l),
            Action::Ring => Next::Ring,
            Action::Jobs => Next::Jobs,
            Action::Job(what, words) => Next::Job(what, words),
            Action::After(p) => Next::After(p),
            Action::Fetch(url) => Next::Fetch(url),
            Action::Place(d) => Next::Place(d),
            Action::Watch(name) => Next::Watch(name, None),
            Action::Once(name, p) => Next::Watch(name, Some(p)),
            Action::Level(who, n) => Next::Level(who, n),
            Action::Screen => {
                let name = now.strftime("%Y-%m-%d_%H-%M-%S").to_string();
                let (name, size, screens) = self.exec.picture(&self.paths.root, &name).await?;
                return Ok(Outcome::Show("Here is your screen, a moment ago.".into(), Card::Picture { name, size, screens, secs: 0.0, wave: Vec::new() }));
            }
            a => return self.act(a, source, now).await.map(Outcome::Done),
        };
        Ok(Outcome::Next(next, String::new()))
    }

    /// Asks which game of Steam is meant, also if there is only one: an install is large, and names are alike.
    async fn game(what: &str) -> Result<Outcome, String> {
        let l = crate::steam::search(what).await.ok_or("Steam's store cannot be reached right now.")?;
        let Some(first) = l.first() else { return Err(format!("Steam has nothing called \"{what}\".")) };
        let q = if l.len() == 1 { format!("Install {} from Steam?", first.name) } else { "Which one should Steam install?".into() };
        let names = l.iter().map(|o| o.label()).collect();
        Ok(Outcome::Ask(q, names, Then::Game(l.into_iter().map(|o| (o.id, o.name)).collect())))
    }

    /// Asks which version, unless there is only one that fits.
    async fn grab(what: &str) -> Result<Outcome, String> {
        match crate::catalog::find(what).await {
            None => {
                let l = vec![button("Look in Steam", &format!("install {what} from steam")), button("Search the web", &format!("search {what} download"))];
                Ok(Outcome::Offer(format!("I don't know where to get \"{what}\". Paste a direct link or a magnet link and I download it. By name I can get {}.", crate::catalog::titles()), l))
            }
            Some((name, l)) if l.is_empty() => Err(format!("The download page of {name} cannot be reached right now.")),
            Some((_, mut l)) if l.len() == 1 => Ok(Outcome::Next(Next::Fetch(l.remove(0).1), String::new())),
            Some((name, l)) => {
                let (names, urls) = l.into_iter().unzip();
                Ok(Outcome::Ask(format!("Which {name} do you want?"), names, Then::Get(urls)))
            }
        }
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
        let app = match apps::look_up(name).await {
            Found::One(app) if !app.phone => app,
            // YouTube and the like are pages here.
            _ => match linkagent_core::daily::site(name) {
                Some(url) => return self.exec.visit(name, &url).map(|_| format!("Nothing of {name} was open, so I opened it.")),
                None => return gone(),
            },
        };
        *self.last.borrow_mut() = app.name.clone();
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
        if let Some(what) = (name == "liked songs").then_some("").or(name.strip_suffix(" on spotify")) {
            return self.exec.spotify(what).await.map(Outcome::Done);
        }
        if let Some((place, url)) = linkagent_core::daily::stage(&name) {
            if let (Some(what), true) = (url.strip_prefix(TUBE), place == "YouTube") {
                return self.film(what, name.rsplit_once(" on ").map_or(name.as_str(), |n| n.0)).await;
            }
            self.exec.visit(place, &url)?;
            return Ok(Outcome::Done(format!("Here is what {place} has for it.")));
        }
        match apps::look_up(&name).await {
            Found::One(app) if name_score(&name, &app.name) >= 85.0 => return self.exec.open(&app).map(Outcome::Done),
            Found::Many(l) if l.iter().any(|n| name_score(&name, n) >= 85.0) => {
                return Ok(Outcome::Ask(format!("Which one do you mean by \"{name}\"?"), l, Then::Open(name)));
            }
            _ => {}
        }
        self.film(&linkagent_core::daily::escape(&name), &name).await
    }

    /// Plays the first video YouTube finds. If that cannot be told, its list of results is shown.
    async fn film(&self, what: &str, name: &str) -> Result<Outcome, String> {
        let list = format!("{TUBE}{what}");
        if !self.exec.dry {
            let page = tokio::process::Command::new("curl").args(["-fsSL", "-m", "6", "--proto", "=https", "-H", "Accept-Language: en", &list]).kill_on_drop(true).output().await;
            if let Some((id, title)) = page.ok().and_then(|o| first_video(&String::from_utf8_lossy(&o.stdout))) {
                self.exec.visit("YouTube", &format!("https://www.youtube.com/watch?v={id}"))?;
                return Ok(Outcome::Done(format!("Playing \"{title}\" on YouTube.")));
            }
        }
        self.exec.visit("YouTube", &list)?;
        Ok(Outcome::Done(format!("Here is \"{name}\" on YouTube.")))
    }

    /// Files that fit, here or on the phone.
    pub async fn hunt(&self, q: &Query) -> Result<Vec<Thing>, String> {
        let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("HOME is not set")?;
        let (root, q) = (self.paths.root.clone(), q.clone());
        let dry = self.exec.dry;
        let go = move || {
            if !q.phone {
                return Ok(hunt::laptop(&home, &root.join("data"), &q));
            }
            if dry { Err("[dry run] look on the phone".into()) } else { hunt::phone(&root, &q) }
        };
        tokio::task::spawn_blocking(go).await.map_err(|e| e.to_string())?
    }

    /// A file that is wanted here or on the phone.
    async fn look_for(&self, q: &Query, now: &Zoned) -> Result<Outcome, String> {
        let mut l = self.hunt(q).await?;
        // "I find no PDF", not "no latest PDF".
        let nothing = format!("I find no {} on the {}.", Query { newest: false, biggest: false, phone: false, ..q.clone() }.describe(), if q.phone { "phone" } else { "laptop" });
        // It may be on the other device.
        if l.is_empty() && !q.phone && !self.exec.dry && !self.devices.borrow().list.is_empty() {
            l = self.hunt(&Query { phone: true, ..q.clone() }).await.map_err(|_| nothing.clone())?;
        }
        if q.newest {
            l.truncate(1);
        }
        let more = l.len() > 6;
        l.truncate(6);
        match l.as_slice() {
            [] => Err(nothing),
            [one] => {
                *self.it.borrow_mut() = Some(one.clone());
                Ok(found(l.remove(0), now))
            }
            _ => {
                let q = if more { "Which one? These fit best." } else { "Which one?" };
                Ok(Outcome::Ask(q.into(), l.iter().map(|t| t.label(now)).collect(), Then::Found(l)))
            }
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

    /// Writes something down in a file of the owner's, or says what is there. It is a plain file, so any program can open it.
    fn jot(&self, text: &str, now: &Zoned) -> Result<String, String> {
        let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("HOME is not set")?;
        let file = crate::files::locate(&home, "Documents").join("LinkAgent notes.md");
        if text.is_empty() {
            let all = std::fs::read_to_string(&file).unwrap_or_default();
            let l: Vec<&str> = all.lines().filter(|l| l.starts_with("- ")).collect();
            if l.is_empty() {
                return Ok("There are no notes yet. Say \"note\" and what to write down.".into());
            }
            return Ok(l.iter().rev().take(10).map(|l| format!("\u{2022} {}", &l[2..])).collect::<Vec<_>>().join("\n"));
        }
        if self.exec.dry {
            return Ok(format!("[dry run] note: {text}"));
        }
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&file).map_err(|e| format!("I could not write the note: {e}"))?;
        writeln!(f, "- {}: {}", now.strftime("%-d %b %Y, %H:%M"), text.replace('\n', " ")).map_err(|e| format!("I could not write the note: {e}"))?;
        Ok("Noted. Say \"my notes\" to see them.".into())
    }

    /// The alarms that wait here, the next one first.
    fn alarms(&self) -> Vec<Reminder> {
        let mut l: Vec<Reminder> = self.store.borrow().list.iter().filter(|r| r.ring).cloned().collect();
        l.sort_by_key(|r| r.due);
        l
    }

    async fn cancel_alarm(&self, what: &str, source: &str, now: &Zoned) -> Result<Outcome, String> {
        let all = self.alarms();
        let time = |r: &Reminder| linkagent_core::remind::zoned(r.due, now.time_zone());
        let hits: Vec<Reminder> = match what {
            "" | "all" => all.clone(),
            w => {
                // By its time, "7am" or "6:30", or else by its name.
                let words: Vec<&str> = std::iter::once("at").chain(w.split_whitespace()).collect();
                let at = match linkagent_core::timeparse::parse(&words, now, true) {
                    Some(Ok((crate::timeparse::When::At(z), _))) => Some((z.hour(), z.minute())),
                    _ => None,
                };
                all.iter().filter(|r| at.is_some_and(|(h, m)| (time(r).hour() % 12, time(r).minute()) == (h % 12, m)) || r.text.to_lowercase().contains(w)).cloned().collect()
            }
        };
        match hits.as_slice() {
            [] if all.is_empty() => Err("No alarm is set here. Alarms of the phone's own clock are changed there.".into()),
            [] => Err(format!("No alarm matches \"{what}\". Say \"alarms\" to see them.")),
            [one] => self.act(Action::CancelReminder(one.id.clone()), source, now).await.map(Outcome::Done),
            l if what == "all" => {
                for r in l {
                    self.act(Action::CancelReminder(r.id.clone()), source, now).await?;
                }
                Ok(Outcome::Done(format!("Cancelled {} alarms.", l.len())))
            }
            l => Ok(Outcome::Ask("Which alarm?".into(), l.iter().take(6).map(|r| r.describe(now)).collect(), Then::Alarms(l.iter().take(6).map(|r| r.id.clone()).collect()))),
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
            Action::Alarm { when, text } => {
                let r = self.store.borrow_mut().add_alarm(when, text, now).map_err(io)?;
                let repeat = r.rule.as_ref().map(|x| format!(" ({})", x.describe())).unwrap_or_default();
                let left = r.due - now.timestamp().as_second();
                let soon = if r.rule.is_none() && left < 12 * 3600 { format!(", in {}", crate::care::long(left)) } else { String::new() };
                let what = if r.text.starts_with("Timer") { "Timer" } else { "Alarm" };
                let name = r.text.split_once(": ").map(|x| format!(" for \u{201c}{}\u{201d}", x.1)).unwrap_or_default();
                Ok(format!("{what}{name} set for {}{repeat}{soon}. It rings here and on your phone until you stop it on one of them.", pretty(r.due, now)))
            }
            Action::ListAlarms => {
                let mut l: Vec<String> = self.alarms().iter().map(|r| format!("\u{2022} {}", r.describe(now))).collect();
                if let Some(at) = self.clock.get().filter(|t| *t > now.timestamp().as_second()) {
                    l.push(format!("\u{2022} {}: the phone's own clock", pretty(at, now)));
                }
                Ok(if l.is_empty() { "No alarm is set.".into() } else { l.join("\n") })
            }
            Action::Saver(on) => self.exec.saver(on, &self.paths.root).await,
            Action::Vital(Vital::Busy) => Ok(crate::vitals::busy(Path::new("/")).await),
            Action::Vital(v) => {
                let l = crate::vitals::look(Path::new("/")).await;
                Ok(crate::vitals::say(&l, v))
            }
            Action::Glow(which, n, step) => self.exec.glow(which, n, step).await,
            Action::PhoneWindows => {
                if self.exec.dry {
                    return Ok("[dry run] close the phone's windows".into());
                }
                match crate::mirror::close_all() {
                    0 => Ok("No window here shows your phone.".into()),
                    _ => Ok("Closed. Your phone is only yours again.".into()),
                }
            }
            Action::Work(what) => {
                let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
                Ok(crate::works::say(&self.works.borrow(), &what, &home, now.timestamp().as_second()))
            }
            Action::Note(text) => self.jot(&text, now),
            Action::Who => Ok(self.ai.who(&self.paths.root, self.ear.here())),
            Action::CloseLast => Err("Close what? For example: close Chrome.".into()),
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
            | Action::Sms(..)
            | Action::Tune(_)
            | Action::Dial(_)
            | Action::Call(..)
            | Action::Hush
            | Action::Ping(..)
            | Action::Link(_)
            | Action::Plan(_)
            | Action::Folder(_)
            | Action::Games
            | Action::CancelAlarm(_)
            | Action::PhoneBattery
            | Action::Later(..)
            | Action::Find(_)
            | Action::Play(_)
            | Action::Auto(_)
            | Action::Quiet(_)
            | Action::Light(_)
            | Action::Ring
            | Action::Jobs
            | Action::Job(..)
            | Action::After(_)
            | Action::Fetch(_)
            | Action::Place(_)
            | Action::Grab(_)
            | Action::Install(_)
            | Action::Watch(_)
            | Action::Once(..)
            | Action::Level(..)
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

/// What the AI in the cloud may hear about later, as part of the conversation.
enum Told {
    All,
    /// Only that there was something.
    That,
    Nothing,
}

/// Messages, calls, notes, what came in and what Claude wrote stay here. Only what is listed is told.
fn told(a: &Action) -> Told {
    use Action::*;
    match a {
        Remind { .. } | ListReminders | Alarm { .. } | ListAlarms | CancelAlarm(_) | CancelReminder(_) | Open(_) | VolumeGet | VolumeSet(_) | VolumeStep(_) | Mute(_) | BrightnessGet
        | BrightnessSet(_) | BrightnessStep(_) | Media(_) | Program(..) | Battery | Disk | Running | Screenshot | Power(_) | SendFile(_) | Find(_) | Folder(_) | Quiet(_) | Ring | Handoff | Jobs
        | Job(..) | After(_) | Install(_) | Games | Vital(_) | Play(_) | Net(_) | Screen | Web(_) | PhoneBattery | Light(_) => Told::All,
        _ => Told::That,
    }
}

/// What was finished today, the newest first. The folder cannot tell, once the files were moved.
fn finished(root: &Path, now: &Zoned) -> Vec<String> {
    let Ok(start) = now.start_of_day() else { return Vec::new() };
    let text = std::fs::read_to_string(root.join("logs/actions.jsonl")).unwrap_or_default();
    let today = |l: &str| {
        let v = serde_json::from_str::<serde_json::Value>(l).ok()?;
        let at: jiff::Timestamp = v["at"].as_str()?.parse().ok()?;
        (v["source"] == "jobs" && v["ok"] == true && at >= start.timestamp()).then(|| v["input"].as_str().unwrap_or_default().split('?').next().unwrap_or_default().to_string())
    };
    let mut seen = std::collections::HashSet::new();
    text.lines().rev().take(5000).filter_map(today).filter(|n| seen.insert(n.clone())).collect()
}

/// "How many files did I download today": counted here, exactly.
fn downloaded(s: &str) -> bool {
    let low = s.to_lowercase();
    let l: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).collect();
    let has = |w: &[&str]| l.iter().any(|x| w.contains(x));
    has(&["download", "downloads", "downloaded"]) && has(&["today"]) && has(&["how", "what", "which", "list", "show"]) && !has(&["phone", "size", "big", "biggest", "gb", "where"])
}

/// Whether a rule only caught some of the words: "which folder is the biggest" is not about a file called so, and "the pdf in my
/// trash" is no message. What is about messages stays here.
fn deeper(s: &str, a: &Action) -> bool {
    let low = s.to_lowercase();
    let l: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let any = |w: &[&str]| l.iter().any(|x| w.contains(x));
    let mail = any(&["message", "messages", "msg", "msgs", "mail", "mails", "email", "emails", "chat", "chats", "whatsapp", "gmail", "sms", "inbox", "said", "reply", "replies", "sent"]);
    let thinks = any(&["biggest", "largest", "smallest", "oldest", "total", "count", "many", "much", "big", "summarise", "summarize", "summary", "explain", "compare", "why", "translate", "trash", "bin"]);
    match a {
        Action::Find(_) | Action::Folder(_) => !mail && (thinks || matches!(l.first(), Some(&"what" | &"whats")) && any(&["download", "downloaded", "get", "got", "today", "yesterday", "in", "inside"])),
        Action::Look(_) => !mail && any(&["pdf", "pdfs", "file", "files", "folder", "folders", "document", "documents", "trash", "zip", "video", "videos"]) && l.len() > 2,
        Action::Web(page) => page.contains("q=weather") && l.len() > 1,
        _ => false,
    }
}

/// Whether it points back at what was said before.
fn back(s: &str) -> bool {
    let low = s.to_lowercase();
    let l: Vec<&str> = low.split_whitespace().map(|w| w.trim_matches(['?', '.', ',', '!'])).collect();
    // "Open Spotify, then play" is one after the other.
    l.len() > 1 && (l.iter().any(|w| matches!(*w, "these" | "those" | "them")) || l.last() == Some(&"then") || l.windows(2).any(|w| matches!(w, ["that" | "other", "one"])))
}

/// "What 199?", "which 199": what is asked about, if it is no more than that.
fn about(s: &str) -> Option<String> {
    let l: Vec<&str> = s.split_whitespace().map(|w| w.trim_matches(['?', '.', ',', '!'])).filter(|w| !w.is_empty()).collect();
    let (first, rest) = l.split_first()?;
    let asks = matches!(first.to_lowercase().as_str(), "what" | "whats" | "what's" | "which" | "who" | "whos" | "who's");
    let l: Vec<&str> = rest.iter().copied().filter(|w| !matches!(w.to_lowercase().as_str(), "is" | "was" | "the" | "that" | "about" | "rs" | "for" | "are")).collect();
    (asks && l.len() == 1 && l[0].len() >= 3).then(|| l[0].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_what_came_today() {
        let d = std::env::temp_dir().join(format!("la-came-{}", std::process::id()));
        std::fs::create_dir_all(d.join("logs")).unwrap();
        let now = Zoned::now();
        let line = |at: jiff::Timestamp, name: &str, ok: bool| format!("{}\n", serde_json::json!({"at": at.to_string(), "source": "jobs", "input": name, "ok": ok, "result": ""}));
        let t = now.timestamp();
        let old = now.yesterday().unwrap().timestamp();
        std::fs::write(d.join("logs/actions.jsonl"), [line(old, "old.iso", true), line(t, "a.png?x=1", true), line(t, "a.png?x=2", true), line(t, "bad.zip", false), line(t, "b.pdf", true)].concat()).unwrap();
        assert_eq!(finished(&d, &now), ["b.pdf", "a.png"]);
        std::fs::remove_dir_all(d).unwrap();
        assert!(downloaded("how many files did i download today") && downloaded("what did i download today?"));
        assert!(!downloaded("download ubuntu") && !downloaded("what is downloading") && !downloaded("what did my phone download today"));
    }

    #[test]
    fn rules_know_their_limits() {
        let now = Zoned::now();
        let goes = |t: &str| matches!(intent::understand(t, &now), Intent::Do(a) if deeper(t, &a));
        for t in ["summarise the pdf in my trash", "what did i download today", "which folder is the biggest in my home", "what is the weather tomorrow"] {
            assert!(goes(t), "{t}");
        }
        for t in ["find resume", "latest pdf", "messages from Ravi", "open my documents folder", "summarise my mails", "what did Ravi say about the pdf", "find the pdf i downloaded yesterday"] {
            assert!(!goes(t), "{t}");
        }
    }

    #[test]
    fn short_questions_about_what_came() {
        assert_eq!(about("What 199").as_deref(), Some("199"));
        assert_eq!(about("what is the 199 for?").as_deref(), Some("199"));
        assert_eq!(about("which bank").as_deref(), Some("bank"));
        for no in ["what", "what can you do", "199", "what is up with my wifi"] {
            assert_eq!(about(no), None, "{no}");
        }
        assert!(matches!(told(&Action::Text("a".into(), "b".into())), Told::That));
        assert!(matches!(told(&Action::Note("b".into())), Told::That));
        assert!(matches!(told(&Action::Battery), Told::All));
        assert!(back("which of these is the hard disk") && back("how long until then?") && back("and the other one"));
        assert!(!back("open spotify then play") && !back("then") && !back("play that song"));
    }

    #[test]
    fn the_first_video() {
        let page = r#"x"adSlotRenderer":{"videoId":"advert"},{"videoRenderer":{"videoId":"a-B_c1D2e3F","thumbnail":{},"title":{"runs":[{"text":"Lofi \"rain\" mix"}]}}}"#;
        assert_eq!(first_video(page), Some(("a-B_c1D2e3F".into(), "Lofi \"rain\" mix".into())));
        assert_eq!(first_video(r#"{"videoRenderer":{"videoId":"x&y","title":{"runs":[{"text":"a"}]}}"#), None);
        assert_eq!(first_video("nothing"), None);
    }
}
