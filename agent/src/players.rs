//! What plays on the laptop: every media player, and every program that makes a sound, each with a volume of its own.
use crate::exec::{turn, user_env, Exec, Res};
use crate::lan::Msg;
use linkagent_core::chat::Player;
use linkagent_core::fuzzy::name_score;
use linkagent_core::intent::{Knob, Media};
use std::collections::HashMap;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream};

const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PATH: &str = "/org/mpris/MediaPlayer2";
const BUS: &str = "org.freedesktop.DBus";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// A frozen player must not keep the others from being seen.
const QUICK: Duration = Duration::from_millis(250);
/// More than anybody has at once.
const MOST: usize = 10;

/// One program, with what is needed to act on it.
#[derive(Debug, Default, Clone)]
pub struct Program {
    pub show: Player,
    /// Its name on the bus, for one that can be told to play.
    bus: String,
    /// More names to know it by.
    also: Vec<String>,
    /// The numbers of its sounds.
    streams: Vec<u32>,
    pid: u32,
    /// What its own volume control calls full, for one that has such a control.
    full: Option<f64>,
    /// 0 plays, 1 is paused, 2 has nothing to play.
    rank: u8,
    browser: bool,
    /// The page or song on the web, for the phone to go on with.
    url: Option<String>,
}

/// One sound that a program makes, see `pactl list sink-inputs`.
#[derive(Debug, Default)]
struct Stream {
    index: u32,
    names: Vec<String>,
    volume: u8,
    muted: bool,
    on: bool,
}

/// Letters and digits alone, so that "Google Chrome" and "google-chrome" are the same.
fn plain(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// How people call the site a video comes from.
fn site(url: &str) -> Option<String> {
    let host = url.split_once("://")?.1.split(['/', '?', ':']).next()?.to_lowercase();
    let host = host.strip_prefix("www.").or(host.strip_prefix("m.")).unwrap_or(&host);
    let known = [
        ("music.youtube.com", "YouTube Music"),
        ("youtube.com", "YouTube"),
        ("youtu.be", "YouTube"),
        ("netflix.com", "Netflix"),
        ("primevideo.com", "Prime Video"),
        ("hotstar.com", "Hotstar"),
        ("open.spotify.com", "Spotify"),
        ("music.apple.com", "Apple Music"),
        ("soundcloud.com", "SoundCloud"),
        ("twitch.tv", "Twitch"),
        ("vimeo.com", "Vimeo"),
        ("instagram.com", "Instagram"),
        ("facebook.com", "Facebook"),
        ("x.com", "X"),
        ("reddit.com", "Reddit"),
    ];
    let name = known.iter().find(|(h, _)| host == *h || host.ends_with(&format!(".{h}"))).map(|k| k.1.to_string());
    name.or_else(|| (host.contains('.') && host.len() < 40).then(|| host.to_string()))
}

fn number(v: &OwnedValue) -> Option<i64> {
    match &**v {
        Value::I64(n) => Some(*n),
        Value::U64(n) => i64::try_from(*n).ok(),
        Value::I32(n) => Some((*n).into()),
        Value::U32(n) => Some((*n).into()),
        Value::F64(n) => Some(*n as i64),
        _ => None,
    }
}

type Map = HashMap<String, OwnedValue>;

fn text(m: &Map, key: &str) -> String {
    m.get(key).and_then(|v| v.downcast_ref::<String>().ok()).unwrap_or_default()
}

/// What a player says about itself, at the time `now`.
fn read(bus: &str, about: &Map, player: &Map, now: i64) -> Program {
    let song = player.get("Metadata").and_then(|v| v.try_clone().ok()).and_then(|v| Map::try_from(v).ok()).unwrap_or_default();
    let title = text(&song, "xesam:title");
    let artist = match song.get("xesam:artist").map(|v| &**v) {
        Some(Value::Array(a)) => a.iter().filter_map(|v| v.downcast_ref::<String>().ok()).filter(|a| !a.is_empty()).collect::<Vec<_>>().join(", "),
        _ => String::new(),
    };
    let (identity, entry) = (text(about, "Identity"), text(about, "DesktopEntry"));
    let tail = bus.strip_prefix("org.mpris.MediaPlayer2.").unwrap_or(bus).split(".instance").next().unwrap_or_default();
    let browser = tail == "plasma-browser-integration" || ["chrom", "firefox", "brave", "edge", "vivaldi", "opera"].iter().any(|b| tail.to_lowercase().contains(b));
    let from = if browser { site(&text(&song, "xesam:url")) } else { None };
    let rank = match text(player, "PlaybackStatus").as_str() {
        "Playing" => 0,
        "Paused" => 1,
        _ => 2,
    };
    let volume = player.get("Volume").and_then(|v| f64::try_from(v).ok());
    // Haruna counts to 100 where all others count to 1.
    let full = volume.map(|v| if v > 1.5 { 100.0 } else { 1.0 });
    let seconds = |v: Option<i64>| v.unwrap_or(0).max(0) / 1_000_000;
    let long = seconds(song.get("mpris:length").and_then(number));
    let at = seconds(player.get("Position").and_then(number)).min(long.max(0));
    let name = from.or((!identity.is_empty()).then(|| identity.clone())).unwrap_or_else(|| tail.to_string());
    Program {
        show: Player {
            name: if name == "Google Chrome" { "Chrome".into() } else { name },
            title: if artist.is_empty() { title } else { format!("{title} by {artist}") }.chars().take(200).collect(),
            playing: rank == 0,
            skips: player.get("CanGoNext").and_then(|v| bool::try_from(v).ok()).unwrap_or(false),
            volume: volume.zip(full).map(|(v, f)| (v / f * 100.0).round().clamp(0.0, 100.0) as u8),
            muted: false,
            long: long.clamp(0, 1_000_000) as u32,
            at: if long == 0 { 0 } else if rank == 0 { now - at } else { at },
        },
        bus: bus.into(),
        also: [identity, entry.rsplit('.').next().unwrap_or_default().into(), tail.into()].iter().map(|s| plain(s)).filter(|s| s.len() > 2).collect(),
        streams: Vec::new(),
        pid: song.get("kde:pid").and_then(number).and_then(|n| u32::try_from(n).ok()).unwrap_or(0),
        full,
        rank,
        browser,
        url: Some(text(&song, "xesam:url")).filter(|u| u.starts_with("https://") || u.starts_with("http://")),
    }
}

/// The sounds in pactl's list. Short ones, such as the ping of a message, have no place among them.
fn streams(list: &str) -> Vec<Stream> {
    let all: serde_json::Value = serde_json::from_str(list).unwrap_or_default();
    let one = |s: &serde_json::Value| {
        let p = |k: &str| s["properties"][k].as_str().unwrap_or_default().to_string();
        if matches!(p("media.role").to_lowercase().as_str(), "event" | "notification") {
            return None;
        }
        let first = s["volume"].as_object().and_then(|v| v.values().next());
        let volume = first.and_then(|v| v["value_percent"].as_str()).and_then(|v| v.trim_end_matches('%').trim().parse::<f64>().ok());
        let names = ["application.name", "node.name", "application.process.binary", "application.id"].map(p);
        Some(Stream {
            index: u32::try_from(s["index"].as_u64()?).ok()?,
            names: names.into_iter().filter(|n| !n.is_empty()).collect(),
            volume: volume?.clamp(0.0, 100.0) as u8,
            muted: s["mute"].as_bool().unwrap_or(false),
            on: !s["corked"].as_bool().unwrap_or(false),
        })
    };
    all.as_array().map(|a| a.iter().filter_map(one).collect()).unwrap_or_default()
}

/// One list out of both: a player with its own sounds, and then what only makes sounds.
fn merge(mut players: Vec<Program>, pids: &HashMap<String, u32>, sounds: Vec<Stream>) -> Vec<Program> {
    // A browser with KDE's add-on is there twice. The add-on knows which site it is.
    let told: Vec<u32> = players.iter().map(|p| p.pid).filter(|p| *p != 0).collect();
    players.retain(|p| p.pid != 0 || !pids.get(&p.bus).is_some_and(|pid| told.contains(pid)));
    players.retain(|p| p.rank < 2 && !(p.show.title.is_empty() && p.rank == 1));
    // Music before videos, if both play.
    players.sort_by(|a, b| (a.rank, a.browser).cmp(&(b.rank, b.browser)).then_with(|| a.show.name.cmp(&b.show.name)));
    let near = |p: &Program, s: &Stream| {
        s.names.iter().map(|n| plain(n)).any(|n| {
            let part = |a: &String| a.len() >= 4 && n.contains(a.as_str()) || n.len() >= 4 && a.contains(n.as_str());
            p.also.iter().any(part)
        })
    };
    let mut only: Vec<Program> = Vec::new();
    for s in sounds {
        if let Some(p) = players.iter_mut().find(|p| near(p, &s)) {
            // One that plays says more than one that is on hold.
            if p.streams.is_empty() || s.on {
                (p.show.volume, p.show.muted) = (Some(s.volume), s.muted);
            }
            p.streams.push(s.index);
            continue;
        }
        let Some(name) = s.names.first().cloned() else { continue };
        if let Some(p) = only.iter_mut().find(|p| p.show.name == name) {
            p.streams.push(s.index);
            p.show.playing |= s.on;
        } else {
            let show = Player { name, playing: s.on, volume: Some(s.volume), muted: s.muted, ..Default::default() };
            only.push(Program { show, also: s.names.iter().map(|n| plain(n)).collect(), streams: vec![s.index], rank: 1, ..Default::default() });
        }
    }
    only.retain(|p| p.show.playing);
    players.extend(only);
    // Commands tell them apart by name.
    for i in 1..players.len() {
        let same = players[..i].iter().filter(|p| p.show.name == players[i].show.name).count();
        if same > 0 {
            players[i].show.name = format!("{} {}", players[i].show.name, same + 1);
        }
    }
    players.truncate(MOST);
    players
}

/// The one that is meant by a name as people write it.
fn find<'a>(all: &'a [Program], name: &str) -> Option<&'a Program> {
    let want = plain(name);
    let exact = all.iter().find(|p| plain(&p.show.name) == want).or_else(|| all.iter().find(|p| p.also.contains(&want)));
    exact.or_else(|| all.iter().find(|p| want.len() >= 4 && p.also.iter().any(|a| a.contains(&want)))).or_else(|| {
        let score = |p: &Program| name_score(name, &p.show.name);
        all.iter().filter(|p| score(p) >= 75.0).max_by(|a, b| score(a).total_cmp(&score(b)))
    }).or_else(|| {
        // Without KDE's add-on nobody knows what a browser shows.
        let site = matches!(want.as_str(), "youtube" | "netflix" | "youtubemusic" | "primevideo" | "hotstar" | "twitch" | "browser");
        let known = |p: &&Program| p.browser && (want == "browser" || p.also.contains(&plain(&p.show.name)));
        let mut l = all.iter().filter(known);
        l.next().filter(|_| site && l.next().is_none())
    })
}

async fn pactl(args: &[&str]) -> Res<String> {
    let mut c = std::process::Command::new("pactl");
    c.args(args).stdin(Stdio::null()).stderr(Stdio::null());
    user_env(&mut c);
    let run = tokio::time::timeout(Duration::from_secs(3), Command::from(c).kill_on_drop(true).output()).await;
    let out = run.map_err(|_| "The sound system does not answer.")?.map_err(|e| format!("Could not run pactl: {e}"))?;
    if !out.status.success() {
        return Err("The sound system did not accept that.".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

async fn all_of(bus: &Connection, player: &str, interface: &str) -> Option<Map> {
    let args = (interface,);
    let call = bus.call_method(Some(player), PATH, Some(PROPERTIES), "GetAll", &args);
    tokio::time::timeout(QUICK, call).await.ok()?.ok()?.body().deserialize().ok()
}

/// What the phone goes on with: the page in the browser, also when it is on hold and music plays elsewhere. Then whatever plays.
fn to_go_on(l: &[Program]) -> Option<&Program> {
    l.iter().filter(|p| p.url.is_some()).min_by_key(|p| (!p.browser, p.rank))
}

/// YouTube takes the place in a video from its address.
fn at_place(url: &str, at: i64) -> String {
    let host = url.split("://").nth(1).and_then(|r| r.split(['/', '?']).next()).unwrap_or_default();
    let tube = matches!(host.trim_start_matches("www.").trim_start_matches("m."), "youtube.com" | "youtu.be" | "music.youtube.com");
    if !tube || at < 5 {
        return url.into();
    }
    let (page, query) = url.split('#').next().unwrap_or(url).split_once('?').unwrap_or((url, ""));
    let mut q: Vec<String> = query.split('&').filter(|p| !p.is_empty() && !p.starts_with("t=") && !p.starts_with("start=")).map(String::from).collect();
    q.push(format!("t={at}s"));
    format!("{page}?{}", q.join("&"))
}

impl Exec {
    /// Everything that plays, is paused, or makes a sound.
    pub async fn programs(&self) -> Res<Vec<Program>> {
        let bus = self.bus().await?;
        let m = bus.call_method(Some(BUS), "/org/freedesktop/DBus", Some(BUS), "ListNames", &()).await.map_err(|e| e.to_string())?;
        let names: Vec<String> = m.body().deserialize().map_err(|e| e.to_string())?;
        let now = jiff::Timestamp::now().as_second();
        let (mut players, mut pids) = (Vec::new(), HashMap::new());
        let heard = async {
            for n in names.iter().filter(|n| n.starts_with("org.mpris.MediaPlayer2.")) {
                let (about, player) = tokio::join!(all_of(&bus, n, "org.mpris.MediaPlayer2"), all_of(&bus, n, PLAYER));
                let Some(player) = player else { continue };
                players.push(read(n, &about.unwrap_or_default(), &player, now));
                let pid = bus.call_method(Some(BUS), "/org/freedesktop/DBus", Some(BUS), "GetConnectionUnixProcessID", n);
                if let Some(pid) = pid.await.ok().and_then(|m| m.body().deserialize::<u32>().ok()) {
                    pids.insert(n.clone(), pid);
                }
            }
        };
        let (_, sounds) = tokio::join!(heard, pactl(&["--format=json", "list", "sink-inputs"]));
        Ok(merge(players, &pids, streams(&sounds.unwrap_or_default())))
    }

    /// The page whose video or music plays here, or did last. It is paused, and the address knows the place in it.
    pub async fn playing_page(&self) -> Option<(String, String)> {
        if self.dry {
            return None;
        }
        let l = self.programs().await.ok()?;
        let p = to_go_on(&l)?;
        let at = if p.rank == 0 { jiff::Timestamp::now().as_second() - p.show.at } else { p.show.at };
        if p.rank == 0 {
            if let Err(e) = self.tell_player(p, "Pause").await {
                eprintln!("{e}");
            }
        }
        Some((p.show.title.clone(), at_place(p.url.as_deref()?, at)))
    }

    async fn tell_player(&self, p: &Program, method: &str) -> Res<()> {
        let bus = self.bus().await?;
        bus.call_method(Some(p.bus.as_str()), PATH, Some(PLAYER), method, &()).await.map_err(|e| format!("{} did not react: {e}", p.show.name))?;
        Ok(())
    }

    /// Goes to another place in what it plays.
    async fn seek(&self, p: &Program, to: Media) -> Res<String> {
        let now = jiff::Timestamp::now().as_second();
        let at = if p.rank == 0 { now - p.show.at } else { p.show.at };
        let far = match to {
            Media::To(s) => i64::from(s) - at,
            Media::Jump(s) => i64::from(s),
            _ => 0,
        };
        let args = (far * 1_000_000,);
        self.bus().await?.call_method(Some(p.bus.as_str()), PATH, Some(PLAYER), "Seek", &args).await.map_err(|e| format!("{} cannot do that: {e}", p.show.name))?;
        let s = (at + far).clamp(0, if p.show.long > 0 { p.show.long.into() } else { i64::MAX });
        Ok(if p.show.long == 0 { "Done".into() } else { format!("{}:{:02} of {}:{:02}", s / 60, s % 60, p.show.long / 60, p.show.long % 60) })
    }

    /// What it plays once it has had a moment to change.
    async fn after(&self, name: &str, said: &str) -> String {
        tokio::time::sleep(Duration::from_millis(400)).await;
        let title = self.programs().await.ok().and_then(|l| find(&l, name).map(|p| p.show.title.clone())).unwrap_or_default();
        if title.is_empty() { said.to_string() } else { format!("{said}: {title}") }
    }

    /// For whatever plays.
    pub async fn media(&self, what: Media) -> Res<String> {
        if self.dry {
            return Ok(format!("[dry run] media {what:?}"));
        }
        let _turn = turn(&self.player, "The music player").await?;
        let all: Vec<Program> = self.programs().await?.into_iter().filter(|p| !p.bus.is_empty()).collect();
        let playing: Vec<&Program> = all.iter().filter(|p| p.rank == 0).collect();
        let names = |l: &[&Program]| l.iter().map(|p| p.show.name.clone()).collect::<Vec<_>>();
        match what {
            Media::Now if playing.is_empty() => Ok("Nothing is playing.".into()),
            Media::Now => {
                let l = playing.iter().map(|p| if playing.len() > 1 { format!("{}: {}", p.show.name, p.show.title) } else { format!("Playing: {}", p.show.title) });
                Ok(l.collect::<Vec<_>>().join("\n"))
            }
            Media::Pause | Media::Toggle if !playing.is_empty() => {
                for p in &playing {
                    self.tell_player(p, "Pause").await?;
                }
                *self.held.borrow_mut() = names(&playing);
                Ok(if playing.len() > 1 { format!("Paused {}", names(&playing).join(" and ")) } else { "Paused".into() })
            }
            Media::Pause => Ok("Nothing is playing.".into()),
            Media::Play if !playing.is_empty() => Ok(format!("Already playing: {}", playing[0].show.title)),
            Media::Play | Media::Toggle => {
                // What was playing before goes on, not just anything that is paused somewhere.
                let held = self.held.take();
                let mut l: Vec<&Program> = all.iter().filter(|p| held.contains(&p.show.name)).collect();
                if l.is_empty() {
                    l = all.iter().take(1).collect();
                }
                let Some(first) = l.first() else { return Err("There is nothing to play. Try: open Spotify".into()) };
                for p in &l {
                    self.tell_player(p, "Play").await?;
                }
                Ok(self.after(&first.show.name, "Playing").await)
            }
            Media::Jump(_) | Media::To(_) => match all.first() {
                Some(p) => self.seek(p, what).await,
                None => Err("Nothing is playing.".into()),
            },
            Media::Next | Media::Previous => {
                let Some(p) = all.first() else { return Err("Nothing is playing.".into()) };
                let method = if what == Media::Next { "Next" } else { "Previous" };
                self.tell_player(p, method).await?;
                Ok(self.after(&p.show.name, method).await)
            }
        }
    }

    /// For one program alone. None if it is not there.
    pub async fn program(&self, name: &str, knob: Knob) -> Res<Option<String>> {
        if self.dry {
            return Ok(Some(format!("[dry run] {name} {knob:?}")));
        }
        let of_sound = !matches!(knob, Knob::Media(_));
        let _turn = turn(if of_sound { &self.sound } else { &self.player }, "The sound system").await?;
        let all = self.programs().await?;
        let Some(p) = find(&all, name) else { return Ok(None) };
        let name = p.show.name.as_str();
        let now = p.show.volume;
        let new = match knob {
            Knob::Media(m) if p.bus.is_empty() => {
                let what = if m == Media::Now { "shows what it plays" } else { "can be told what to do" };
                return Err(format!("{name} makes a sound, but it is no player that {what}. I can change its volume."));
            }
            Knob::Media(m) => {
                let method = match m {
                    Media::Now if p.rank == 0 => return Ok(Some(format!("{name}: {}", p.show.title))),
                    Media::Now => return Ok(Some(format!("{name} is paused: {}", p.show.title))),
                    Media::Pause if p.rank != 0 => return Ok(Some(format!("{name} is paused already."))),
                    Media::Play if p.rank == 0 => return Ok(Some(format!("Already playing: {}", p.show.title))),
                    Media::Pause => "Pause",
                    Media::Play => "Play",
                    Media::Toggle => "PlayPause",
                    Media::Next => "Next",
                    Media::Previous => "Previous",
                    Media::Jump(_) | Media::To(_) => return self.seek(p, m).await.map(Some),
                };
                self.tell_player(p, method).await?;
                return Ok(Some(match m {
                    Media::Pause => format!("Paused {name}"),
                    Media::Next | Media::Previous => self.after(name, method).await,
                    _ => self.after(name, name).await,
                }));
            }
            Knob::Volume => {
                let muted = if p.show.muted { " (muted)" } else { "" };
                return Ok(Some(now.map_or(format!("{name} has no volume of its own."), |v| format!("{name} volume {v}%{muted}"))));
            }
            Knob::Mute(on) => {
                if p.streams.is_empty() {
                    return Err(format!("{name} makes no sound right now."));
                }
                let on = on.unwrap_or(!p.show.muted);
                for s in &p.streams {
                    pactl(&["set-sink-input-mute", &s.to_string(), if on { "1" } else { "0" }]).await?;
                }
                return Ok(Some(format!("{name} {}", if on { "muted" } else { "is no longer muted" })));
            }
            Knob::Set(n) => n.min(100),
            Knob::Step(n) => match now {
                Some(v) => (i32::from(v) + i32::from(n)).clamp(0, 100) as u8,
                None => return Err(format!("{name} makes no sound right now, so its volume cannot be changed.")),
            },
        };
        match p.full {
            _ if !p.streams.is_empty() => {
                for s in &p.streams {
                    pactl(&["set-sink-input-volume", &s.to_string(), &format!("{new}%")]).await?;
                }
            }
            Some(full) => {
                let (bus, v) = (self.bus().await?, Value::F64(f64::from(new) / 100.0 * full));
                bus.call_method(Some(p.bus.as_str()), PATH, Some(PROPERTIES), "Set", &(PLAYER, "Volume", v))
                    .await
                    .map_err(|e| format!("{name} did not change its volume: {e}"))?;
            }
            None => return Err(format!("{name} makes no sound right now, so its volume cannot be changed.")),
        }
        Ok(Some(format!("{name} volume {new}%")))
    }
}

/// Says when a player starts, stops or goes on to something else, for as long as the agent runs.
pub async fn watch(tx: mpsc::Sender<Msg>) {
    let one = |member: &'static str| MatchRule::builder().msg_type(zbus::message::Type::Signal).member(member);
    loop {
        let go = async {
            let bus = crate::exec::connect(false).await?;
            let changed = one("PropertiesChanged")?.interface(PROPERTIES)?.path(PATH)?.build();
            let owner = one("NameOwnerChanged")?.interface(BUS)?.sender(BUS)?.arg0ns("org.mpris.MediaPlayer2")?.build();
            let mut a = MessageStream::for_match_rule(changed, &bus, None).await?;
            let mut b = MessageStream::for_match_rule(owner, &bus, None).await?;
            use futures_util::StreamExt;
            loop {
                let more = tokio::select! { m = a.next() => m.is_some(), m = b.next() => m.is_some() };
                if !more || tx.send(Msg::Look).await.is_err() {
                    return Ok::<_, zbus::Error>(());
                }
            }
        };
        if let Err(e) = go.await {
            eprintln!("players: {e}");
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
}

/// Says when any volume changes. Costs a small process, so it runs only while somebody looks.
pub async fn listen(tx: mpsc::Sender<Msg>) {
    let mut c = std::process::Command::new("pactl");
    c.arg("subscribe").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).env("LC_ALL", "C");
    user_env(&mut c);
    let Ok(mut child) = Command::from(c).kill_on_drop(true).spawn() else { return };
    let Some(out) = child.stdout.take() else { return };
    let mut lines = BufReader::new(out).lines();
    while let Ok(Some(l)) = lines.next_line().await {
        // Programs that connect, such as this very pactl, change nothing that anybody sees.
        if !l.contains("client") && !l.contains("source") && tx.send(Msg::Look).await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(l: Vec<(&str, Value<'static>)>) -> Map {
        l.into_iter().map(|(k, v)| (k.to_string(), v.try_into().unwrap())).collect()
    }

    fn song(title: &str, more: Vec<(&'static str, Value<'static>)>) -> Value<'static> {
        let mut m: HashMap<String, Value<'static>> = more.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        m.insert("xesam:title".into(), title.to_string().into());
        m.into()
    }

    fn some() -> Vec<Program> {
        let me = |n: &'static str, e: &'static str| map(vec![("Identity", n.into()), ("DesktopEntry", e.into())]);
        let b = "org.mpris.MediaPlayer2.";
        let spotify = map(vec![
            ("PlaybackStatus", "Playing".into()),
            ("Volume", Value::F64(0.1956)),
            ("Position", Value::I64(4_615_000)),
            ("Metadata", song("Intro", vec![("mpris:length", Value::U64(235_547_000)), ("xesam:artist", vec!["Band"].into()), ("xesam:url", "https://open.spotify.com/track/1".into())])),
        ]);
        let tab = map(vec![
            ("PlaybackStatus", "Playing".into()),
            ("Volume", Value::F64(1.0)),
            ("Metadata", song("A video", vec![("kde:pid", Value::I32(77)), ("xesam:url", "https://www.youtube.com/watch?v=1".into())])),
        ]);
        let twice = map(vec![("PlaybackStatus", "Playing".into()), ("Metadata", song("A video", vec![]))]);
        let film = map(vec![("PlaybackStatus", "Paused".into()), ("Volume", Value::F64(80.0)), ("Metadata", song("Film", vec![]))]);
        let idle = map(vec![("PlaybackStatus", "Stopped".into())]);
        let l = vec![
            read(&format!("{b}chromium.instance12"), &me("Claude", "claude"), &idle, 1000),
            read(&format!("{b}chromium.instance77"), &me("Chrome", "google-chrome"), &twice, 1000),
            read(&format!("{b}haruna"), &me("Haruna", "org.kde.haruna"), &film, 1000),
            read(&format!("{b}plasma-browser-integration"), &me("Google Chrome", "google-chrome"), &tab, 1000),
            read(&format!("{b}spotify"), &me("Spotify", "spotify"), &spotify, 1000),
        ];
        let pids = HashMap::from([(format!("{b}chromium.instance77"), 77), (format!("{b}chromium.instance12"), 12), (format!("{b}plasma-browser-integration"), 78)]);
        let sounds = r#"[
            {"index":1,"corked":false,"mute":false,"volume":{"front-left":{"value_percent":"20%"}},"properties":{"application.name":"Spotify","node.name":"spotify"}},
            {"index":2,"corked":true,"mute":false,"volume":{"mono":{"value_percent":"90%"}},"properties":{"application.name":"Google Chrome","application.process.binary":"chrome"}},
            {"index":3,"corked":false,"mute":true,"volume":{"mono":{"value_percent":"55%"}},"properties":{"application.name":"Google Chrome","application.process.binary":"chrome"}},
            {"index":4,"corked":false,"mute":false,"volume":{"mono":{"value_percent":"100%"}},"properties":{"application.name":"SuperTuxKart"}},
            {"index":5,"corked":true,"mute":false,"volume":{"mono":{"value_percent":"100%"}},"properties":{"application.name":"Something idle"}},
            {"index":6,"corked":false,"mute":false,"volume":{"mono":{"value_percent":"100%"}},"properties":{"application.name":"Chat","media.role":"Notification"}}]"#;
        merge(l, &pids, streams(sounds))
    }

    #[test]
    fn a_video_on_hold_goes_before_music_that_plays() {
        let p = |rank, browser, url: Option<&str>| Program { rank, browser, url: url.map(Into::into), ..Default::default() };
        let l = [p(0, false, Some("music")), p(1, true, None), p(1, true, Some("video"))];
        assert_eq!(to_go_on(&l).unwrap().url.as_deref(), Some("video"));
        assert_eq!(to_go_on(&l[..2]).unwrap().url.as_deref(), Some("music"));
        assert_eq!(to_go_on(&[p(1, true, Some("old")), p(0, true, Some("new"))]).unwrap().url.as_deref(), Some("new"));
    }

    #[test]
    fn each_program_once() {
        let l = some();
        let names: Vec<&str> = l.iter().map(|p| p.show.name.as_str()).collect();
        assert_eq!(names, ["Spotify", "YouTube", "Haruna", "SuperTuxKart"]);
        assert_eq!((l[0].show.title.as_str(), l[0].show.volume, l[0].show.long, l[0].show.at), ("Intro by Band", Some(20), 235, 996));
        assert_eq!((l[1].streams.as_slice(), l[1].show.volume, l[1].show.muted), ([2, 3].as_slice(), Some(55), true));
        assert_eq!((l[2].show.playing, l[2].show.volume, l[2].full), (false, Some(80), Some(100.0)));
        assert_eq!((l[3].show.playing, l[3].bus.as_str()), (true, ""));
        assert!(merge(Vec::new(), &HashMap::new(), streams("not json")).is_empty());
    }

    #[test]
    fn the_place_in_a_video() {
        assert_eq!(at_place("https://www.youtube.com/watch?v=1&t=3s&list=a#x", 95), "https://www.youtube.com/watch?v=1&list=a&t=95s");
        assert_eq!(at_place("https://youtu.be/1", 60), "https://youtu.be/1?t=60s");
        assert_eq!(at_place("https://www.youtube.com/watch?v=1", 2), "https://www.youtube.com/watch?v=1");
        assert_eq!(at_place("https://example.com/film?a=1", 60), "https://example.com/film?a=1");
        assert_eq!(some().iter().filter_map(|p| p.url.as_deref()).collect::<Vec<_>>(), ["https://open.spotify.com/track/1", "https://www.youtube.com/watch?v=1"]);
    }

    #[test]
    fn names() {
        let l = some();
        let f = |n: &str| find(&l, n).map(|p| p.show.name.as_str());
        assert_eq!((f("spotify"), f("youtube"), f("chrome"), f("Google Chrome")), (Some("Spotify"), Some("YouTube"), Some("YouTube"), Some("YouTube")));
        assert_eq!((f("haruna"), f("super tux kart"), f("tuxkart"), f("firefox"), f("netflix")), (Some("Haruna"), Some("SuperTuxKart"), Some("SuperTuxKart"), None, None));
        let one = vec![read("org.mpris.MediaPlayer2.chromium.instance7", &map(vec![("Identity", "Chrome".into())]), &map(vec![("PlaybackStatus", "Playing".into())]), 0)];
        assert_eq!(find(&one, "youtube").map(|p| p.show.name.as_str()), Some("Chrome"));
        assert_eq!(site("https://m.youtube.com/watch?v=1").as_deref(), Some("YouTube"));
        assert_eq!(site("https://notyoutube.com/a").as_deref(), Some("notyoutube.com"));
        assert_eq!(site("file:///home/x"), None);
    }
}
