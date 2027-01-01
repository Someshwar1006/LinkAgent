/// Like the standard one, except that a log that cannot be written, because its drive is gone, is no reason to stop.
macro_rules! eprintln {
    ($($t:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($t)*);
    }};
}

mod adb;
mod agent;
mod ai;
mod alerts;
mod apps;
mod autostart;
mod blue;
mod bus;
mod care;
mod chores;
mod disks;
mod chat;
mod daemon;
mod daily;
mod desktop;
mod devices;
mod ear;
mod exec;
mod files;
mod films;
mod games;
mod hands;
mod hunt;
mod inbox;
mod jobs;
mod kernel;
mod keyboard;
mod lan;
mod beacon;
mod lights;
mod live;
mod mcp;
mod mind;
mod mirror;
mod near;
mod nobody;
mod peek;
mod notices;
mod paper;
mod paths;
mod people;
mod pieces;
mod players;
mod relay;
mod reminders;
mod seen;
mod sound;
mod spot;
mod steps;
mod torrent;
mod touched;
mod transfer;
mod catalog;
mod steam;
mod links;
mod tray;
mod triggers;
mod front;
mod vitals;
mod voices;
mod works;

use agent::{Agent, Reply, Request};
use linkagent_core::{fuzzy, intent, timeparse};
use paths::Paths;
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

const HELP: &str = "LinkAgent

  linkagent start                     run in the background
  linkagent stop | status
  linkagent run                       run in this terminal
  linkagent do \"<what you want>\"      for example: do \"remind me in an hour to call home\"
                                      do \"open firefox\"   do \"volume 40\"   do \"lock\"
  linkagent remind \"<when>\" \"<text>\"  for example: remind \"in 1h\" \"take the food out\"
  linkagent reminders                 list them
  linkagent cancel <id | words | all>
  linkagent pair                      show a code to scan with the phone app
  linkagent devices                   paired phones
  linkagent revoke <id | name>        stop trusting a phone
  linkagent tell \"<text>\"             show a message on the phone. With --from <who> it says who it is from
                                      and with --image <file> a picture comes with it and stays in the chat
  linkagent report --from <who> --task \"<work>\" --progress <0-100> [\"<what is happening>\"]
                                      show how far some work is, on the phone. --done, --failed or
                                      --waiting instead of --progress ends it and tells the phone
  linkagent ask \"<question>\" \"<answer>\" [\"<answer>\" ...]
                                      ask on the phone and wait until an answer is tapped, or for --wait <minutes>
  linkagent links [--since <time>] [--json]
                                      only the links that were shared from the phone, the newest last
  linkagent mcp                       the same for AI agents, as tools: claude mcp add linkagent -- <path>/linkagent mcp
  linkagent send <file> [phone]       offer a file to the phone, up to 25 MB, on the same network
  linkagent do \"find my phone\"        ring it at full volume. Also \"stop alarm\", \"snooze\", \"mute my phone\"
  linkagent app <package>             show an app of the phone in a window, such as: app com.whatsapp
  linkagent phone-apps wifi           once, with the cable: phone apps also open over the Wi-Fi
  linkagent webcam [back]             use the phone's camera as this laptop's webcam
  linkagent phone-apps remove         take the phone's apps out of the menu again
  linkagent undo                      put back the files that were sorted last
  linkagent ai-usage                  how often the AI was asked
  linkagent logs [count]              recent actions
  linkagent install-autostart         start at login. Shows what it writes and asks first
  linkagent remove-autostart

LINKAGENT_DRY_RUN=1 shows what would happen without doing it, while the agent is stopped.";

/// Socket paths are limited to 107 bytes, so deep folders go through /proc/self/fd.
/// Keep the returned file open while the path is in use.
pub fn short_path(p: &Path) -> io::Result<(Option<File>, PathBuf)> {
    if p.as_os_str().len() < 100 {
        return Ok((None, p.to_path_buf()));
    }
    let dir = File::open(p.parent().unwrap())?;
    let short = PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd())).join(p.file_name().unwrap());
    Ok((Some(dir), short))
}

fn block_on<T>(f: impl std::future::Future<Output = T>) -> io::Result<T> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let tasks = tokio::task::LocalSet::new();
    let r = tasks.block_on(&rt, f);
    // D-Bus connections in unfinished tasks need the runtime while they close.
    let _inside = rt.enter();
    drop(tasks);
    Ok(r)
}

fn ask_daemon(paths: &Paths, req: &Request) -> io::Result<Reply> {
    let (_dir, path) = short_path(&paths.socket())?;
    let mut s = UnixStream::connect(path)?;
    let mut m = serde_json::to_value(req)?;
    if std::env::var_os("LINKAGENT_DRY_RUN").is_some_and(|v| v == "1") {
        m["dry"] = true.into();
    }
    s.write_all(format!("{m}\n").as_bytes())?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

/// Puts the agent's question to whoever sits at the terminal. In a script it stays unanswered, so nothing happens.
fn settle(mut r: Reply, mut send: impl FnMut(Request) -> io::Result<Reply>) -> io::Result<Reply> {
    use std::io::IsTerminal;
    while let Some(ask) = r.ask.take() {
        if !io::stdin().is_terminal() {
            let options = if ask.options.len() > 1 { format!("\n  {}", ask.options.join("\n  ")) } else { String::new() };
            return Ok(Reply {
                ask: None,
                ok: false,
                msg: format!("{}{options}\nNothing was done. Run this in a terminal to answer.", r.msg),
            });
        }
        println!("{}", r.msg);
        let one = ask.options.len() == 1;
        if !one {
            ask.options.iter().enumerate().for_each(|(i, o)| println!("  {}  {o}", i + 1));
        }
        print!("{} ", if one { "[y/N]" } else { "Number, or nothing to cancel:" });
        io::stdout().flush()?;
        let mut line = String::new();
        io::stdin().read_line(&mut line)?;
        let line = line.trim().to_lowercase();
        let n = if one {
            matches!(line.as_str(), "y" | "yes").then_some(0)
        } else {
            line.parse::<usize>().ok().and_then(|n| n.checked_sub(1))
        };
        r = send(Request::Pick { ask: ask.id, n })?;
    }
    Ok(r)
}

/// Uses the running agent, or does the job here when none is running.
fn command(paths: Paths, req: Request) -> io::Result<Reply> {
    let Some(_lock) = paths.lock()? else { return settle(ask_daemon(&paths, &req)?, |r| ask_daemon(&paths, &r)) };
    let reminder = matches!(req, Request::Remind { .. });
    let a = Agent::new(paths)?;
    let before = a.store.borrow().list.len();
    let daemon = std::cell::Cell::new(false);
    let go = |req| -> io::Result<Reply> {
        let r = block_on(a.handle(req, "cli"))?;
        a.note("cli", &r);
        daemon.set(r.next.is_some());
        Ok(r.reply)
    };
    let mut r = settle(go(req)?, go)?;
    if r.ok && daemon.get() {
        return Ok(Reply {
            ask: None,
            ok: false,
            msg: "The agent is not running, so nothing was done. Start it with: ./linkagent start".into(),
        });
    }
    if r.ok && (reminder || a.store.borrow().list.len() > before) {
        r.msg.push_str("\nThe agent is not running, so nothing will ring. Start it with: ./linkagent start");
    }
    Ok(r)
}

fn start(paths: Paths) -> io::Result<Reply> {
    if paths.lock()?.is_none() {
        return Ok(Reply { ask: None, ok: true, msg: "Already running".into() });
    }
    let log = OpenOptions::new().create(true).append(true).mode(0o600).open(paths.agent_log())?;
    let copy = in_memory();
    let mut c = match &copy {
        Ok(f) => Command::new(format!("/proc/self/fd/{}", f.as_raw_fd())),
        Err(_) => Command::new(std::env::current_exe()?),
    };
    c.arg0("linkagent");
    // Not in the folder itself, or its drive could never be taken out while the agent runs.
    c.arg("run").arg("--ready").current_dir("/").env("LINKAGENT_HOME", &paths.root);
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(log);
    // SAFETY: setsid is async-signal-safe; it detaches the agent from this terminal.
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = c.spawn()?;
    let mut b = [0u8; 1];
    // One byte when the agent accepts commands, end of file if it died first.
    if child.stdout.take().unwrap().read(&mut b)? == 1 {
        return Ok(Reply { ask: None, ok: true, msg: format!("Started, pid {}", child.id()) });
    }
    Ok(Reply { ask: None, ok: false, msg: format!("The agent did not start. See {}", paths.agent_log().display()) })
}

/// This program, copied into memory. The folder may be on a drive with a plug of its own: when the power goes out the
/// laptop still runs, and that is just when the agent is needed.
fn in_memory() -> io::Result<std::fs::File> {
    use std::os::fd::FromRawFd;
    // SAFETY: a valid name, and a fresh descriptor that is owned from here on.
    let mut to = unsafe {
        let fd = libc::memfd_create(c"linkagent".as_ptr(), libc::MFD_CLOEXEC);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        std::fs::File::from_raw_fd(fd)
    };
    io::copy(&mut std::fs::File::open("/proc/self/exe")?, &mut to)?;
    Ok(to)
}

fn run(paths: Paths, detached: bool) -> io::Result<Reply> {
    // SAFETY: a valid name. From memory the program would be listed under the number of a file.
    unsafe { libc::prctl(libc::PR_SET_NAME, c"linkagent".as_ptr()) };
    let Some(lock) = paths.lock()? else {
        return Ok(Reply { ask: None, ok: false, msg: "Already running".into() });
    };
    let log = paths.agent_log();
    block_on(daemon::run(paths, lock, move || {
        if detached {
            let mut out = io::stdout();
            let _ = out.write_all(b"1").and_then(|_| out.flush());
            if let Ok(f) = OpenOptions::new().append(true).open(log) {
                // SAFETY: points stdout at the log so a later print cannot hit a closed pipe.
                unsafe { libc::dup2(f.as_raw_fd(), 1) };
            }
        } else {
            println!("Running. Press Ctrl+C to stop.");
        }
    }))??;
    Ok(Reply { ask: None, ok: true, msg: String::new() })
}

/// Black on white whatever the terminal theme, two rows of the code per line of text.
fn draw_qr(text: &str) -> String {
    use qrcodegen::{QrCode, QrCodeEcc};
    let Ok(q) = QrCode::encode_text(text, QrCodeEcc::Low) else { return text.into() };
    let mut out = String::new();
    for y in (-3..q.size() + 3).step_by(2) {
        out.push_str("\x1b[30;107m");
        for x in -3..q.size() + 3 {
            out.push(match (q.get_module(x, y), q.get_module(x, y + 1)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                _ => ' ',
            });
        }
        out.push_str("\x1b[0m\n");
    }
    out
}

fn pair(paths: Paths, text: bool) -> io::Result<Reply> {
    if paths.lock()?.is_some() {
        let r = start(Paths { root: paths.root.clone() })?;
        if !r.ok {
            return Ok(r);
        }
    }
    let code = ask_daemon(&paths, &Request::Pair)?;
    if !code.ok {
        return Ok(code);
    }
    if text {
        println!("{}", code.msg);
    } else {
        println!("{}Scan this with the LinkAgent app. It works once, for two minutes.", draw_qr(&code.msg));
    }
    io::stdout().flush()?;
    ask_daemon(&paths, &Request::PairWait)
}

fn logs(paths: &Paths, count: usize) -> io::Result<Reply> {
    let text = std::fs::read_to_string(paths.actions()).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    Ok(Reply { ask: None, ok: true, msg: lines[lines.len().saturating_sub(count)..].join("\n") })
}

/// How it went, also as a notification: started from the menu there is no terminal to read it in.
fn shown(r: Result<(), String>) -> Reply {
    let Err(e) = r else { return Reply { ask: None, ok: true, msg: String::new() } };
    let dry = std::env::var_os("LINKAGENT_DRY_RUN").is_some_and(|v| v == "1");
    let _ = block_on(async { exec::Exec::new(dry).notify("Phone on the laptop", &e, &[], false).await });
    Reply { ask: None, ok: false, msg: e }
}

/// What is left without `--from <who>` and `--wait <minutes>`, and these two.
fn named<'a>(a: &[&'a str]) -> (Vec<&'a str>, String, u64) {
    let (mut rest, mut from, mut wait, mut i) = (Vec::new(), String::new(), 10, 0);
    while i < a.len() {
        match (a[i], a.get(i + 1)) {
            ("--from", Some(w)) => {
                from = w.chars().filter(|c| !c.is_control()).take(40).collect();
                i += 1;
            }
            ("--wait", Some(w)) if w.parse::<u64>().is_ok() => {
                wait = w.parse().unwrap();
                i += 1;
            }
            (w, _) => rest.push(w),
        }
        i += 1;
    }
    (rest, from, wait)
}

/// How far some work is: `--task`, `--progress <percent>`, `--done`, `--failed`, `--waiting`, and a sentence.
fn report(a: &[&str]) -> (linkagent_core::chat::Report, String) {
    use linkagent_core::chat::Phase;
    let (a, from, _) = named(a);
    let (mut r, mut text, mut i) = (linkagent_core::chat::Report::default(), Vec::new(), 0);
    while i < a.len() {
        match (a[i], a.get(i + 1)) {
            ("--task", Some(w)) => {
                r.task = w.to_string();
                i += 1;
            }
            ("--progress", Some(w)) if w.trim_end_matches('%').parse::<u8>().is_ok() => {
                r.percent = w.trim_end_matches('%').parse().ok();
                i += 1;
            }
            ("--done", _) => r.phase = Phase::Done,
            ("--failed", _) => r.phase = Phase::Failed,
            ("--waiting", _) => r.phase = Phase::Paused,
            (w, _) => text.push(w),
        }
        i += 1;
    }
    r.text = text.join(" ");
    (r, from)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let go = |f: &dyn Fn(Paths) -> io::Result<Reply>| Paths::find().and_then(f);
    let say = |text: String| go(&|p| command(p, Request::Do { text: text.clone() }));
    let res = match a.as_slice() {
        // Not for people: the part of the agent that decodes live sound.
        ["decode-sound", channels] => return sound::decode(channels),
        ["start"] => go(&start),
        ["run"] => go(&|p| run(p, false)),
        ["run", "--ready"] => go(&|p| run(p, true)),
        [c @ ("stop" | "status")] => go(&|p| {
            if p.lock()?.is_some() {
                return Ok(Reply { ask: None, ok: *c == "stop", msg: "Not running".into() });
            }
            if *c == "status" {
                return ask_daemon(&p, &Request::Status);
            }
            let r = ask_daemon(&p, &Request::Stop)?;
            // Only report it once it is really gone, so that "stop" followed by "start" works.
            for _ in 0..500 {
                if p.lock()?.is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Ok(r)
        }),
        ["do", rest @ ..] if !rest.is_empty() => say(rest.join(" ")),
        ["remind", when, text @ ..] if !text.is_empty() => {
            go(&|p| command(p, Request::Remind { when: when.to_string(), text: text.join(" ") }))
        }
        ["reminders"] => say("reminders".into()),
        ["cancel", rest @ ..] if !rest.is_empty() => say(format!("cancel reminder {}", rest.join(" "))),
        ["pair"] => go(&|p| pair(p, false)),
        ["pair", "--text"] => go(&|p| pair(p, true)),
        ["devices" | "list-devices"] => go(&|p| command(p, Request::Devices)),
        ["revoke", rest @ ..] if !rest.is_empty() => go(&|p| command(p, Request::Revoke { which: rest.join(" ") })),
        ["tell" | "ping", rest @ ..] if !rest.is_empty() => {
            let (mut rest, from, _) = named(rest);
            let image = rest.iter().position(|w| *w == "--image").filter(|i| i + 1 < rest.len()).map(|i| rest.drain(i..i + 2).nth(1).unwrap());
            go(&|p| {
                let image = image.map(|i| std::fs::canonicalize(i).map_err(|e| io::Error::new(e.kind(), format!("{i}: {e}")))).transpose()?;
                command(p, Request::Tell { text: rest.join(" "), from: from.clone(), image })
            })
        }
        ["report", rest @ ..] if !rest.is_empty() => {
            let (r, from) = report(rest);
            go(&|p| command(p, Request::Report { from: from.clone(), task: r.task.clone(), text: r.text.clone(), phase: r.phase, percent: r.percent }))
        }
        ["ask", rest @ ..] if rest.len() > 1 => {
            let (rest, from, wait) = named(rest);
            go(&|p| {
                let (text, options) = rest.split_first().map_or((String::new(), Vec::new()), |(q, o)| (q.to_string(), o.iter().map(|o| o.to_string()).collect()));
                command(p, Request::Ask { text, options, from: from.clone(), wait: wait * 60 })
            })
        }
        // Reads the saved conversation, so it also works while the agent is stopped.
        ["links", rest @ ..] => go(&|p| {
            let bad = |m: String| io::Error::new(io::ErrorKind::InvalidInput, m);
            let (json, rest): (Vec<&str>, Vec<&str>) = rest.iter().partition(|w| **w == "--json");
            let since = match rest.as_slice() {
                [] => 0,
                ["--since", t] => links::since(t, jiff::Timestamp::now().as_second()).map_err(bad)?,
                _ => return Err(bad("Use: linkagent links [--since <time>] [--json]".into())),
            };
            let text = match std::fs::read_to_string(p.root.join("data/chat.jsonl")) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
                r => r?,
            };
            let l = links::list(&text, since);
            let msg = match json.is_empty() {
                false => serde_json::to_string(&l)?,
                true if l.is_empty() => "No links were shared from the phone in that time.".into(),
                true => l.iter().map(|l| format!("{}  {}  {}", l.time, l.from, l.url)).collect::<Vec<_>>().join("\n"),
            };
            Ok(Reply { ask: None, ok: true, msg })
        }),
        ["send", file, to @ ..] => go(&|p| {
            let to = (!to.is_empty()).then(|| to.join(" "));
            command(p, Request::SendFile { path: std::fs::canonicalize(file)?, to })
        }),
        ["app", package] => go(&|p| Ok(shown(mirror::open_app(&p.root, package)))),
        // For AI agents. Questions go to the phone, never to whoever sits here, because this input is not a person.
        ["mcp"] => go(&|p| {
            let send = move |req: Request| {
                let r = ask_daemon(&p, &req)?;
                Ok(match r.ask {
                    Some(_) => Reply { ask: None, ok: false, msg: format!("{}\nThat needs the owner's yes, so nothing was done.", r.msg) },
                    None => r,
                })
            };
            mcp::serve(io::stdin().lock(), io::stdout(), send)?;
            Ok(Reply { ask: None, ok: true, msg: String::new() })
        }),
        ["webcam"] => Ok(shown(mirror::webcam(true))),
        ["webcam", "back"] => Ok(shown(mirror::webcam(false))),
        ["phone-apps", "wifi"] => go(&|p| {
            println!("This allows the LinkAgent app on the connected phone to switch on Android's wireless debugging,");
            println!("so that phone apps open on this laptop without the cable. Only this laptop's key gets in.");
            println!("Undo it with: adb shell pm revoke app.linkagent android.permission.WRITE_SECURE_SETTINGS\n");
            if !autostart::yes("Allow it?")? {
                return Ok(Reply { ask: None, ok: false, msg: "Nothing was changed.".into() });
            }
            let (ok, msg) = mirror::without_cable(&p.root).map_or_else(|e| (false, e), |m| (true, m));
            Ok(Reply { ask: None, ok, msg })
        }),
        ["phone-apps", "remove"] => go(&|_| {
            let n = mirror::remove_menu()?;
            Ok(Reply { ask: None, ok: true, msg: format!("Removed {n} phone apps from the menu.") })
        }),
        ["install-autostart"] => go(&autostart::install),
        ["remove-autostart"] => autostart::remove(),
        ["ai-usage"] => say("ai usage".into()),
        ["undo"] => say("undo".into()),
        ["logs"] => go(&|p| logs(&p, 20)),
        ["logs", n] if n.parse::<usize>().is_ok() => go(&|p| logs(&p, n.parse().unwrap())),
        [] | ["help" | "--help" | "-h"] => Ok(Reply { ask: None, ok: true, msg: HELP.into() }),
        _ => Ok(Reply { ask: None, ok: false, msg: HELP.into() }),
    };
    match res {
        Ok(r) => {
            if !r.msg.is_empty() {
                // A closed pipe (linkagent logs | head) is not an error worth a panic.
                let _ = writeln!(io::stdout(), "{}", r.msg);
            }
            if r.ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(e) => {
            eprintln!("linkagent: {e}");
            ExitCode::FAILURE
        }
    }
}
