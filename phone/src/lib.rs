//! One native function for the app: JSON in, JSON out. The network and crypto code is linkagent-core's,
//! the same code the simulated-phone tests use.
use jiff::{tz::TimeZone, Zoned};
use jni::objects::{JClass, JObject, JString};
use jni::signature::RuntimeMethodSignature;
use jni::strings::JNIString;
use jni::EnvUnowned;
use linkagent_core::client::{dial, pair};
use reach::To;
use linkagent_core::intent::{self, Action, Intent};
use linkagent_core::mail::{self, Age, Letter};
use linkagent_core::remind::Reminder;
use linkagent_core::{device_id, generate, hex, public, unhex, Error, PairCode, ToLaptop, ToPhone};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::str::FromStr;
use std::sync::Mutex;
use std::time::Duration;

mod reach;

const DIAL: Duration = Duration::from_millis(1500);

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
enum Op {
    Keygen,
    /// Reads a pairing code without connecting.
    Code {
        code: String,
    },
    Pair {
        code: String,
        key: String,
        name: String,
        #[serde(default)]
        addrs: Vec<String>,
        port: Option<u16>,
    },
    /// No text means "are you there?".
    Ask {
        key: String,
        laptop: String,
        to: Vec<To>,
        id: Option<String>,
        at: Option<i64>,
        text: Option<String>,
        /// Any other message, instead of `text`.
        msg: Option<ToLaptop>,
        /// Seconds until an answer has to be there.
        patience: Option<u64>,
    },
    /// Ends the wait for news, so that the phone can ask again in another way.
    Cut,
    /// Fetches an offered file into `path`.
    Get {
        key: String,
        laptop: String,
        to: Vec<To>,
        id: String,
        size: u64,
        path: String,
    },
    /// Sends the file at `path`.
    Put {
        key: String,
        laptop: String,
        to: Vec<To>,
        id: String,
        name: String,
        path: String,
        #[serde(default)]
        kind: String,
    },
    /// Fetches a file in one go: `m` is a `Pull`. It is written to `fd`, which now belongs to this call.
    Pull {
        key: String,
        laptop: String,
        to: Vec<To>,
        m: ToLaptop,
        fd: i32,
    },
    /// Sends a file in one go: `m` is a `Push`. It is read from `fd`, which now belongs to this call.
    Push {
        key: String,
        laptop: String,
        to: Vec<To>,
        m: ToLaptop,
        fd: i32,
    },
    /// Ends a `Pull` or `Push` with this id.
    Halt {
        id: String,
    },
    /// Plays the laptop's sound into a pipe, whose writing end now belongs to this call.
    Hear {
        key: String,
        laptop: String,
        to: Vec<To>,
        id: String,
        fd: i32,
    },
    /// Shows the laptop's screen through a socket, whose end here now belongs to this call. See `Conn::view`.
    View {
        key: String,
        laptop: String,
        to: Vec<To>,
        id: String,
        #[serde(default)]
        screen: String,
        picture: bool,
        fd: i32,
    },
    /// Sends live sound from a pipe, whose reading end now belongs to this call. Returns when either side ends it.
    Stream {
        key: String,
        laptop: String,
        to: Vec<To>,
        id: String,
        name: String,
        channels: u8,
        fd: i32,
    },
    /// Wraps a message for the relay. No text means "are you there?".
    Seal {
        key: String,
        laptop: String,
        id: String,
        at: i64,
        ttl: i64,
        text: Option<String>,
        msg: Option<ToLaptop>,
    },
    /// Understands "remind me ..." without the laptop.
    Parse {
        text: String,
    },
    /// When a repeating reminder is next, after the time at `due`.
    Next {
        r: Reminder,
        due: i64,
        tz: String,
    },
    /// One line of text for each reminder.
    Describe {
        list: Vec<Reminder>,
    },
    /// Reads what the relay had for us.
    Open {
        key: String,
        laptop: String,
        mail: String,
        now: i64,
    },
}

/// The laptop's notices are for at most this long.
const DAY: i64 = 86400;

fn bytes(hex: &str) -> Result<Vec<u8>, Error> {
    let bad = || Error::Format("Damaged data.".into());
    let pair = |p: &[u8]| std::str::from_utf8(p).ok().and_then(|p| u8::from_str_radix(p, 16).ok()).ok_or_else(bad);
    if !hex.len().is_multiple_of(2) {
        return Err(bad());
    }
    hex.as_bytes().chunks(2).map(pair).collect()
}

/// Files that somebody wants no more.
static HALTED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Whether the file of this message is still wanted.
fn going(m: &ToLaptop) -> impl Fn() -> bool {
    let id = match m {
        ToLaptop::Pull { id, .. } | ToLaptop::Push { id, .. } => id.clone(),
        _ => String::new(),
    };
    HALTED.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    move || !HALTED.lock().unwrap_or_else(|e| e.into_inner()).contains(&id)
}

/// Takes over a descriptor from the app.
fn own(fd: i32) -> Result<std::fs::File, Error> {
    use std::os::fd::FromRawFd;
    if fd < 3 {
        return Err(Error::Format("Bad file.".into()));
    }
    // SAFETY: the app detached this descriptor and gave it to us; nothing else closes it.
    Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}

fn command(id: String, at: i64, text: Option<String>, msg: Option<ToLaptop>) -> ToLaptop {
    if let Some(m) = msg {
        return m;
    }
    match text {
        Some(text) => ToLaptop::Do { id, at, text, chat: false },
        None => ToLaptop::Ping { id },
    }
}

/// "unreachable": nothing was sent, so trying again is safe. "unsure": it was sent, the answer got lost.
fn state(s: &str, msg: impl ToString) -> Value {
    json!({"state": s, "msg": msg.to_string()})
}

fn run(op: Op) -> Result<Value, Error> {
    Ok(match op {
        Op::Keygen => {
            let k = generate()?;
            json!({"state": "done", "key": hex(&k.private)})
        }
        Op::Code { code } => {
            let c = PairCode::decode(&code)?;
            json!({"state": "done", "laptop": hex(&c.laptop), "id": device_id(&c.laptop), "addrs": c.addrs, "port": c.port})
        }
        Op::Pair { code, key, name, addrs, port } => {
            let c = PairCode::decode(&code)?;
            let key = unhex(&key)?;
            let me = device_id(&public(&key)?);
            let addrs = if addrs.is_empty() { c.addrs.clone() } else { addrs };
            let s = match dial(&addrs, port.unwrap_or(c.port), DIAL) {
                Ok(s) => s,
                Err(e) => return Ok(state("unreachable", e)),
            };
            let at = s.peer_addr()?;
            match pair(s, &c, &key, &name) {
                Ok((laptop, relay)) => {
                    json!({"state": "done", "me": me, "name": laptop, "relay": relay, "addr": at.ip().to_string(), "port": at.port()})
                }
                Err(Error::Refused(why)) => state("refused", why),
                Err(_) => state("refused", "The laptop did not accept this code. Show a new one and scan again."),
            }
        }
        Op::Cut => {
            reach::cut();
            state("done", "")
        }
        Op::Ask { key, laptop, to, id, at, text, msg, patience } => {
            let (key, laptop) = (unhex(&key)?, unhex(&laptop)?);
            let m = command(id.unwrap_or_default(), at.unwrap_or_default(), text, msg);
            let (r, addr) = match reach::ask(&key, &laptop, &to, &m, Duration::from_secs(patience.unwrap_or(20))) {
                reach::Got::Answer(r, at) => (r, at),
                reach::Got::Nobody(e) => return Ok(state("unreachable", e)),
                reach::Got::Cut => return Ok(state("cut", "")),
            };
            match r.map(|r| *r) {
                Ok(ToPhone::Result { ok, msg, ask, .. }) => {
                    json!({"state": "done", "ok": ok, "msg": msg, "ask": ask, "addr": addr})
                }
                Ok(ToPhone::Pong { name, relay, status, offers, .. }) => {
                    json!({"state": "done", "ok": true, "name": name, "relay": relay, "addr": addr, "status": status, "offers": offers})
                }
                Ok(m @ ToPhone::Act { .. }) => json!({"state": "done", "ok": true, "act": m, "addr": addr}),
                Ok(ToPhone::Chat { news, .. }) => json!({"state": "done", "ok": true, "chat": news, "addr": addr}),
                Ok(ToPhone::Part { data, .. }) => json!({"state": "done", "ok": true, "data": data, "addr": addr}),
                Ok(m @ ToPhone::Folder { .. }) => json!({"state": "done", "ok": true, "folder": m, "addr": addr}),
                Ok(m @ ToPhone::Kernel { .. }) => json!({"state": "done", "ok": true, "kernel": m, "addr": addr}),
                Ok(m @ ToPhone::Look { .. }) => json!({"state": "done", "ok": true, "look": m, "addr": addr}),
                Ok(m @ ToPhone::Reminders { .. }) => json!({"state": "done", "ok": true, "reminders": m, "addr": addr}),
                Ok(_) => state("unsure", "Unexpected answer from the laptop."),
                Err(Error::Refused(why)) => state("refused", why),
                Err(_) => state("unsure", "Sent, but the connection dropped before the laptop answered. It may have run."),
            }
        }
        Op::Get { key, laptop, to, id, size, path } => {
            let (mut c, _) = reach::open(&unhex(&key)?, &unhex(&laptop)?, &to)?;
            c.fetch(&id, size, &mut std::io::BufWriter::new(std::fs::File::create(path)?))?;
            state("done", "")
        }
        Op::Put { key, laptop, to, id, name, path, kind } => {
            let mut f = std::fs::File::open(path)?;
            let size = f.metadata()?.len();
            let (mut c, _) = reach::open(&unhex(&key)?, &unhex(&laptop)?, &to)?;
            state("done", c.upload(&id, &name, size, &mut f, &kind)?)
        }
        Op::Pull { key, laptop, to, m, fd } => {
            let mut f = own(fd)?;
            let go = going(&m);
            let (mut c, _) = match reach::open(&unhex(&key)?, &unhex(&laptop)?, &to) {
                Ok(c) => c,
                Err(e) => return Ok(state("unreachable", e)),
            };
            reach::give_up_after(c.stream_ref(), 15_000);
            match c.pull(&m, &mut f, &go) {
                Ok(true) => state("done", ""),
                Ok(false) => state("cut", ""),
                Err(Error::Refused(why)) => state("refused", why),
                Err(e) => state("lost", e),
            }
        }
        Op::Push { key, laptop, to, m, fd } => {
            let mut f = own(fd)?;
            let go = going(&m);
            let (mut c, _) = match reach::open(&unhex(&key)?, &unhex(&laptop)?, &to) {
                Ok(c) => c,
                Err(e) => return Ok(state("unreachable", e)),
            };
            reach::give_up_after(c.stream_ref(), 15_000);
            match c.push(&m, &mut f, &go) {
                Ok(Some(msg)) => state("done", msg),
                Ok(None) => state("cut", ""),
                Err(Error::Refused(why)) => state("refused", why),
                Err(e) => state("lost", e),
            }
        }
        Op::Halt { id } => {
            HALTED.lock().unwrap_or_else(|e| e.into_inner()).insert(id);
            state("done", "")
        }
        Op::Hear { key, laptop, to: ways, id, fd } => {
            use std::os::fd::FromRawFd;
            if fd < 3 {
                return Err(Error::Format("Bad pipe.".into()));
            }
            // SAFETY: the app detached this descriptor and gave it to us; nothing else closes it.
            let mut to = unsafe { std::fs::File::from_raw_fd(fd) };
            let (c, _) = reach::open(&unhex(&key)?, &unhex(&laptop)?, &ways)?;
            state("done", c.hear(&id, &mut to)?.unwrap_or_default())
        }
        Op::View { key, laptop, to, id, screen, picture, fd } => {
            use std::os::fd::FromRawFd;
            if fd < 3 {
                return Err(Error::Format("Bad pipe.".into()));
            }
            // SAFETY: the app detached this descriptor and gave it to us; nothing else closes it.
            let app = unsafe { std::os::unix::net::UnixStream::from_raw_fd(fd) };
            let (c, _) = reach::open(&unhex(&key)?, &unhex(&laptop)?, &to)?;
            reach::give_up_after(c.stream_ref(), 8000);
            state("done", c.view(&id, &screen, picture, app)?.unwrap_or_default())
        }
        Op::Stream { key, laptop, to, id, name, channels, fd } => {
            use std::os::fd::FromRawFd;
            if fd < 3 {
                return Err(Error::Format("Bad pipe.".into()));
            }
            // SAFETY: the app detached this descriptor and gave it to us; nothing else closes it.
            let mut from = unsafe { std::fs::File::from_raw_fd(fd) };
            let (c, _) = reach::open(&unhex(&key)?, &unhex(&laptop)?, &to)?;
            // Without this a lost network goes unnoticed for minutes, because sound is small and fits into the buffer.
            reach::give_up_after(c.stream_ref(), 5000);
            state("done", c.stream(&id, &name, channels, &mut from)?.unwrap_or_default())
        }
        Op::Seal { key, laptop, id, at, ttl, text, msg } => {
            let sealed = mail::seal(&unhex(&key)?, &unhex(&laptop)?, &Letter { at, ttl, msg: command(id, at, text, msg) })?;
            json!({"state": "done", "sealed": hex(&sealed)})
        }
        Op::Parse { text } => {
            let now = Zoned::now();
            match intent::understand(&text, &now) {
                Intent::Do(Action::Remind { when, text }) => {
                    let mut id = hex(&linkagent_core::random());
                    id.truncate(32);
                    let r = Reminder::new(id, text, when, &now);
                    if !r.valid() {
                        return Ok(state("ask", "That reminder is too long or too far away."));
                    }
                    json!({"state": "remind", "msg": format!("Reminder set for {}", r.describe(&now)), "r": r})
                }
                Intent::Do(Action::Alarm { when, text }) => {
                    let mut id = hex(&linkagent_core::random());
                    id.truncate(32);
                    let r = Reminder { ring: true, ..Reminder::new(id, text, when, &now) };
                    if !r.valid() {
                        return Ok(state("ask", "That alarm is too far away."));
                    }
                    json!({"state": "remind", "msg": format!("Alarm set for {}", r.describe(&now)), "r": r})
                }
                Intent::Do(Action::ListReminders) => state("list", ""),
                // Its answer goes to this phone's clipboard and not into the history.
                Intent::Do(Action::ClipboardGet) => state("clipboard", ""),
                // These two work without the laptop when it is away.
                Intent::Do(Action::Spot(Some(on))) => json!({"state": "spot", "msg": "", "on": on}),
                Intent::Do(Action::Phone(a)) => json!({"state": "act", "msg": "", "act": a}),
                // Only reminders are the phone's business; the laptop answers for the rest.
                Intent::Ask(q) if text.to_lowercase().contains("remind") => state("ask", q),
                _ => state("other", ""),
            }
        }
        Op::Next { r, due, tz } => {
            let tz = TimeZone::get(&tz).unwrap_or_else(|_| TimeZone::system());
            json!({"state": "done", "next": r.after(due, &Zoned::now().with_time_zone(tz))})
        }
        Op::Describe { list } => {
            let now = Zoned::now();
            json!({"state": "done", "lines": list.iter().map(|r| r.describe(&now)).collect::<Vec<_>>()})
        }
        Op::Open { key, laptop, mail: all, now } => {
            let (key, laptop, all) = (unhex(&key)?, unhex(&laptop)?, bytes(&all)?);
            let all = mail::unpack(&all)?;
            let last = all.iter().map(|m| m.0).max().unwrap_or(0);
            // What cannot be opened was not sent by the laptop, and is dropped.
            let letters = all.iter().filter_map(|m| mail::open::<ToPhone>(&key, &laptop, m.1).ok());
            let msgs: Vec<_> = letters.filter(|l| l.age(now, DAY) != Age::Expired).map(|l| l.msg).collect();
            json!({"state": "done", "last": last, "msgs": msgs})
        }
    })
}

pub fn call(request: &str) -> String {
    serde_json::from_str(request).map_err(Error::from).and_then(run).unwrap_or_else(|e| state("error", e)).to_string()
}

#[no_mangle]
pub extern "system" fn Java_app_linkagent_Native_call<'a>(
    mut env: EnvUnowned<'a>,
    _: JClass<'a>,
    request: JString<'a>,
) -> JString<'a> {
    env.with_env(|env| -> Result<_, jni::errors::Error> {
        let answer = call(&request.to_string());
        JString::from_str(env, answer)
    })
    .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

/// Finds a method of Android's own classes that apps are not shown, such as the hotspot's switch. Android looks at who asks:
/// a thread that no Java code started is none of its business. Whether the app may use it is still decided by its permissions.
#[no_mangle]
pub extern "system" fn Java_app_linkagent_Native_method<'a>(
    mut env: EnvUnowned<'a>,
    _: JClass<'a>,
    class: JString<'a>,
    name: JString<'a>,
    sig: JString<'a>,
) -> JObject<'a> {
    env.with_env(|env| -> Result<_, jni::errors::Error> {
        let (vm, class, name, sig) = (env.get_java_vm()?, class.to_string(), name.to_string(), sig.to_string());
        let found = std::thread::spawn(move || {
            vm.attach_current_thread(|env| -> Result<_, jni::errors::Error> {
                let sig = RuntimeMethodSignature::from_str(&sig)?;
                let class = env.find_class(JNIString::from(class))?;
                let id = env.get_method_id(&class, JNIString::from(name), sig.method_signature());
                // Android's "no such method" would otherwise hang on to the thread.
                if id.is_err() { env.exception_clear(); }
                let method = env.to_reflected_method(&class, id?)?;
                env.new_global_ref(method)
            })
        })
        .join();
        match found {
            Ok(Ok(m)) => env.new_local_ref(&m),
            _ => Ok(JObject::null()),
        }
    })
    .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_in_json() {
        let v = |s: &str| serde_json::from_str::<Value>(&call(s)).unwrap();
        assert_eq!(v(r#"{"op":"keygen"}"#)["key"].as_str().unwrap().len(), 64);
        assert_eq!(v("nonsense")["state"], "error");
        assert_eq!(v(r#"{"op":"code","code":"https://example.com"}"#)["msg"], "That is not a LinkAgent pairing code.");
        let k = hex(&linkagent_core::random());
        let ask = json!({"op": "ask", "key": k, "laptop": k, "to": [{"at": "127.0.0.1:1"}], "text": "lock"});
        assert_eq!(v(&ask.to_string())["state"], "unreachable");
    }

    #[test]
    fn reminders_without_the_laptop() {
        let v = |q: Value| serde_json::from_str::<Value>(&call(&q.to_string())).unwrap();
        let a = v(json!({"op": "parse", "text": "remind me in an hour to take the food out"}));
        assert_eq!((&a["state"], &a["r"]["text"]), (&json!("remind"), &json!("take the food out")));
        let in_an_hour = Zoned::now().timestamp().as_second() + 3600;
        assert!((a["r"]["due"].as_i64().unwrap() - in_an_hour).abs() < 5);
        assert!(v(json!({"op": "describe", "list": [a["r"]]}))["lines"][0].as_str().unwrap().ends_with("take the food out"));
        assert_eq!(v(json!({"op": "next", "r": a["r"], "due": a["r"]["due"], "tz": ""}))["next"], Value::Null);
        assert_eq!(v(json!({"op": "parse", "text": "remind me to"}))["state"], "ask");
        assert_eq!(v(json!({"op": "parse", "text": "reminders"}))["state"], "list");
        assert_eq!(v(json!({"op": "parse", "text": "open firefox"}))["state"], "other");
        assert_eq!(v(json!({"op": "parse", "text": "send my clipboard to my phone"}))["state"], "clipboard");
        assert_eq!(v(json!({"op": "parse", "text": "find my phone"}))["act"], "find");
        let msg = json!({"t": "ringing", "id": "x", "name": "Wake up", "snooze": true});
        assert!(matches!(serde_json::from_value(msg).unwrap(), ToLaptop::Ringing { .. }));
        let msg = json!({"t": "pick", "id": "x", "ask": "a", "n": 1});
        assert!(matches!(serde_json::from_value(msg).unwrap(), ToLaptop::Pick { n: Some(1), .. }));
        assert!(matches!(
            serde_json::from_value(json!({"t": "pick", "id": "x", "ask": "a"})).unwrap(),
            ToLaptop::Pick { n: None, .. }
        ));

        assert_eq!(v(json!({"op": "parse", "text": "hotspot on"}))["on"], true);
        // An alarm rings aloud, also without the laptop.
        let a = v(json!({"op": "parse", "text": "wake me up at 7am"}));
        assert!(a["state"] == "remind" && a["r"]["ring"] == true && a["msg"].as_str().unwrap().starts_with("Alarm set for"), "{a}");

        let daily = v(json!({"op": "parse", "text": "remind me every day at 8am to walk"}));
        let due = daily["r"]["due"].as_i64().unwrap();
        let next = v(json!({"op": "next", "r": daily["r"], "due": due, "tz": "Asia/Kolkata"}))["next"].as_i64().unwrap();
        assert!(next > due && next <= due + 2 * 86400);
        let broken = json!({"id": "a", "text": "x", "due": due, "rule": {"Interval": {"secs": 0}}});
        assert_eq!(v(json!({"op": "next", "r": broken, "due": due, "tz": ""}))["next"], Value::Null);
        // What the app sends and what the laptop reads are the same thing.
        let msg = json!({"t": "do", "id": "x", "at": 1, "text": "volume 5", "chat": true});
        assert!(matches!(serde_json::from_value(msg).unwrap(), ToLaptop::Do { chat: true, .. }));
        let msg = json!({"t": "chat", "id": "x", "since": 5, "wait": true, "phone": {"battery": 64, "charging": false}});
        assert!(matches!(serde_json::from_value(msg).unwrap(), ToLaptop::Chat { since: 5, wait: true, .. }));
        let msg = json!({"t": "picture", "id": "x", "name": "a.jpg", "at": 0});
        assert!(matches!(serde_json::from_value(msg).unwrap(), ToLaptop::Picture { .. }));
        assert!(matches!(serde_json::from_value(json!({"t": "look", "id": "x"})).unwrap(), ToLaptop::Look { .. }));
        let msg = json!({"t": "rem", "id": "x", "change": {"op": "add", "r": daily["r"]}});
        assert!(matches!(serde_json::from_value(msg).unwrap(), ToLaptop::Rem { .. }));
        let msg = json!({"t": "rem", "id": "x", "change": {"op": "snooze", "rid": "a", "due": 1, "until": 2}});
        assert!(matches!(serde_json::from_value(msg).unwrap(), ToLaptop::Rem { .. }));
    }

    #[test]
    fn mail_both_ways() {
        let v = |q: Value| serde_json::from_str::<Value>(&call(&q.to_string())).unwrap();
        let (phone, laptop) = (generate().unwrap(), generate().unwrap());
        let (key, to) = (hex(&phone.private), hex(&laptop.public));
        let s = v(json!({"op": "seal", "key": key, "laptop": to, "id": "a", "at": 100, "ttl": 600, "text": "lock"}));
        let l = mail::open::<ToLaptop>(&laptop.private, &phone.public, &bytes(s["sealed"].as_str().unwrap()).unwrap()).unwrap();
        assert_eq!(
            l,
            Letter { at: 100, ttl: 600, msg: ToLaptop::Do { id: "a".into(), at: 100, text: "lock".into(), chat: false } }
        );

        let note =
            |at, id: &str| Letter { at, ttl: 600, msg: ToPhone::Notice { id: id.into(), title: "t".into(), text: "x".into() } };
        let mut all = Vec::new();
        for (n, from, l) in [(4u64, &laptop, note(1000, "new")), (5, &laptop, note(10, "old")), (6, &phone, note(1000, "fake"))] {
            let sealed = mail::seal(&from.private, &phone.public, &l).unwrap();
            all.extend(n.to_be_bytes());
            all.extend((sealed.len() as u32).to_be_bytes());
            all.extend(sealed);
        }
        let r = v(json!({"op": "open", "key": key, "laptop": to, "mail": hex(&all), "now": 1005}));
        assert_eq!(r["last"], 6);
        assert_eq!(r["msgs"].as_array().unwrap().len(), 1);
        assert_eq!(r["msgs"][0]["id"], "new");
        assert_eq!(v(json!({"op": "open", "key": key, "laptop": to, "mail": "zz", "now": 0}))["state"], "error");
    }
}
