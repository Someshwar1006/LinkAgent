//! The outgoing connection to the relay. Nothing on the laptop is reachable from the internet: it calls out.
use crate::devices::Devices;
use crate::lan::Msg;
use crate::paths::Paths;
use futures_util::{SinkExt, StreamExt};
use linkagent_core::{device_id, hex};
use serde::Deserialize;
use std::cell::{Cell, RefCell};
use std::io;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::sync::{mpsc, Notify};
use tokio::time::{sleep, sleep_until, timeout, Instant};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};
use zbus::{message::Type, Connection, MatchRule, MessageStream};

/// Often enough that home routers keep the connection, rare enough to cost nothing. The relay answers without waking.
const PING: Duration = Duration::from_secs(60);
const PONG: Duration = Duration::from_secs(10);
const MAX_DELAY: u64 = 300;

#[derive(Clone, Deserialize)]
pub struct Setup {
    pub url: String,
    key: String,
}

impl Setup {
    /// data/relay.json, written by tools/relay-deploy.sh.
    pub fn load(p: &Paths) -> io::Result<Option<Setup>> {
        let bad = |e: String| io::Error::other(format!("data/relay.json: {e}"));
        let mut s: Setup = match std::fs::read(p.root.join("data/relay.json")) {
            Ok(b) => serde_json::from_slice(&b).map_err(|e| bad(e.to_string()))?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        s.url = s.url.trim_end_matches('/').to_string();
        let local = ["http://127.0.0.1:", "http://localhost:"].iter().any(|l| s.url.starts_with(l));
        if !s.url.starts_with("https://") && !local {
            return Err(bad("the address must start with https://".into()));
        }
        Ok(Some(s))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Connecting,
    Connected,
    Waiting,
    Refused,
}

pub struct Relay {
    out: mpsc::Sender<Message>,
    phones: Rc<RefCell<String>>,
    state: Rc<Cell<State>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// What the relay needs to know about the phones: ids and hashed passwords.
fn phone_list(d: &Devices) -> String {
    let l: Vec<_> = d.list.iter().map(|d| serde_json::json!({"id": d.id, "token": sha256(&d.relay_token)})).collect();
    serde_json::json!({ "devices": l }).to_string()
}

fn sha256(s: &str) -> String {
    use rustls::crypto::{hash::HashAlgorithm, ring::cipher_suite::TLS13_CHACHA20_POLY1305_SHA256 as SUITE};
    let hash = SUITE.tls13().expect("a TLS 1.3 suite").common.hash_provider;
    debug_assert!(hash.algorithm() == HashAlgorithm::SHA256);
    hex(hash.hash(s.as_bytes()).as_ref())
}

impl Relay {
    pub fn start(setup: Setup, d: &Devices, to_agent: mpsc::Sender<Msg>) -> Relay {
        let (out, rx) = mpsc::channel(100);
        let phones = Rc::new(RefCell::new(phone_list(d)));
        let state = Rc::new(Cell::new(State::Connecting));
        let room = device_id(&d.own.public);
        let link = Link { setup, room, phones: phones.clone(), state: state.clone(), to_agent, poke: Rc::new(Notify::new()) };
        Relay { out, phones, state, task: tokio::task::spawn_local(link.run(rx)) }
    }

    /// Passes on pairings and revocations.
    pub fn sync(&self, d: &Devices) {
        let new = phone_list(d);
        if *self.phones.borrow() != new {
            let _ = self.out.try_send(Message::text(new.clone()));
            *self.phones.borrow_mut() = new;
        }
    }

    pub fn mail(&self, phone: &str, ttl: u32, sealed: &[u8]) {
        let mut b = vec![1u8];
        b.extend((0..6).filter_map(|i| u8::from_str_radix(phone.get(2 * i..2 * i + 2)?, 16).ok()));
        b.extend(ttl.to_be_bytes());
        b.extend(sealed);
        if self.out.try_send(Message::binary(b)).is_err() {
            eprintln!("relay: too many messages waiting, one was dropped");
        }
    }

    /// Tells the relay to forget a message. Without this it sends it again on the next connection.
    pub fn done(&self, seq: u64) {
        let mut b = vec![2u8];
        b.extend(seq.to_be_bytes());
        let _ = self.out.try_send(Message::binary(b));
    }

    pub fn state(&self) -> &'static str {
        match self.state.get() {
            State::Connecting => "connecting",
            State::Connected => "connected",
            State::Waiting => "not reachable, trying again",
            State::Refused => "refused the key in data/relay.json",
        }
    }
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Link {
    setup: Setup,
    room: String,
    phones: Rc<RefCell<String>>,
    state: Rc<Cell<State>>,
    to_agent: mpsc::Sender<Msg>,
    poke: Rc<Notify>,
}

impl Link {
    async fn run(self, mut rx: mpsc::Receiver<Message>) {
        struct Stop(tokio::task::JoinHandle<()>);
        impl Drop for Stop {
            fn drop(&mut self) {
                self.0.abort();
            }
        }
        let poke = self.poke.clone();
        let _watch = Stop(tokio::task::spawn_local(async move {
            if let Err(e) = watch_network(&poke).await {
                eprintln!("relay: not told about network changes: {e}");
            }
        }));
        let tls = Connector::Rustls(Arc::new(tls()));
        let mut delay = 1;
        let mut last = String::new();
        loop {
            self.state.set(State::Connecting);
            let why = match timeout(Duration::from_secs(20), self.connect(tls.clone())).await {
                Ok(Ok(ws)) => {
                    let (worked, why) = self.session(ws, &mut rx).await;
                    if worked {
                        delay = 1;
                    }
                    why
                }
                Ok(Err(e)) => e,
                Err(_) => "no answer".into(),
            };
            // Another copy of this folder took over: do not fight over the room.
            if why.contains("replaced") {
                delay = MAX_DELAY;
            }
            if why != last {
                eprintln!("relay: {why}");
                last = why;
            }
            if self.state.get() != State::Refused {
                self.state.set(State::Waiting);
            }
            // A random part, so that clients do not all come back in the same second.
            let part = linkagent_core::random()[0] as u64 * 1000 / 255;
            tokio::select! {
                _ = sleep(Duration::from_millis(delay * 1000 + part * delay / 4)) => delay = (delay * 2).min(MAX_DELAY),
                _ = self.poke.notified() => delay = 1,
            }
        }
    }

    async fn connect(&self, tls: Connector) -> Result<Socket, String> {
        use tokio_tungstenite::tungstenite::Error;
        // https -> wss, http -> ws
        let url = format!("ws{}/v1/room/{}/laptop", &self.setup.url[4..], self.room);
        let mut req = url.into_client_request().map_err(|e| e.to_string())?;
        let auth = format!("Bearer {}", self.setup.key).parse().map_err(|_| "the key in data/relay.json is not valid")?;
        req.headers_mut().insert("Authorization", auth);
        match tokio_tungstenite::connect_async_tls_with_config(req, None, true, Some(tls)).await {
            Ok((ws, _)) => Ok(ws),
            Err(Error::Http(r)) if r.status() == 401 => {
                self.state.set(State::Refused);
                Err("refused the key in data/relay.json".into())
            }
            Err(e) => Err(e.to_string()),
        }
    }

    /// Returns whether the relay accepted us, and why the connection ended.
    async fn session(&self, mut ws: Socket, rx: &mut mpsc::Receiver<Message>) -> (bool, String) {
        let mut worked = false;
        let list = self.phones.borrow().clone();
        if let Err(e) = ws.send(Message::text(list)).await {
            return (false, e.to_string());
        }
        let mut waiting = true; // for "synced" first, then for each "pong"
        let mut due = Instant::now() + PONG;
        loop {
            tokio::select! {
                m = ws.next() => match m {
                    Some(Ok(Message::Text(t))) => {
                        if let Some(n) = t.as_str().strip_prefix("synced ") {
                            worked = true;
                            self.state.set(State::Connected);
                            if n == "0" {
                                let _ = self.to_agent.send(Msg::RelayEmpty).await;
                            }
                        }
                        waiting = false;
                        due = Instant::now() + PING;
                    }
                    Some(Ok(Message::Binary(b))) if b.len() > 14 => {
                        let seq = u64::from_be_bytes(b[..8].try_into().unwrap());
                        let _ = self.to_agent.send(Msg::Mail(seq, hex(&b[8..14]), b[14..].to_vec())).await;
                    }
                    Some(Ok(Message::Close(f))) => return (worked, format!("closed: {}", f.map(|f| f.reason.to_string()).unwrap_or_default())),
                    Some(Ok(_)) => {}
                    Some(Err(e)) => return (worked, e.to_string()),
                    None => return (worked, "connection lost".into()),
                },
                // Only after the relay knows our phones; until then messages wait in the channel.
                Some(m) = rx.recv(), if worked => {
                    if let Err(e) = ws.send(m).await {
                        return (worked, e.to_string());
                    }
                }
                _ = sleep_until(due) => {
                    if waiting {
                        return (worked, "connection lost".into());
                    }
                    waiting = true;
                    due = Instant::now() + PONG;
                    if let Err(e) = ws.send(Message::text("ping")).await {
                        return (worked, e.to_string());
                    }
                }
                // The network changed or the laptop woke up: find out now whether the connection survived.
                _ = self.poke.notified() => {
                    if !waiting {
                        due = Instant::now();
                    }
                }
            }
        }
    }
}

pub fn tls() -> rustls::ClientConfig {
    // Marked deprecated for lacking post-quantum key exchange. The relay's messages are sealed separately inside.
    // For the AI request this is what most programs use today. The alternative, aws-lc, is far larger.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let roots = rustls::RootCertStore { roots: webpki_roots() };
    rustls::ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .expect("ring supports the default TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth()
}

fn webpki_roots() -> Vec<rustls::pki_types::TrustAnchor<'static>> {
    webpki_roots::TLS_SERVER_ROOTS.to_vec()
}

async fn watch_network(poke: &Notify) -> zbus::Result<()> {
    let c = Connection::system().await?;
    let rule = |i: &'static str, m: &'static str| -> zbus::Result<MatchRule<'static>> {
        Ok(MatchRule::builder().msg_type(Type::Signal).interface(i)?.member(m)?.build())
    };
    let sleep = MessageStream::for_match_rule(rule("org.freedesktop.login1.Manager", "PrepareForSleep")?, &c, None).await?;
    let net = MessageStream::for_match_rule(rule("org.freedesktop.NetworkManager", "StateChanged")?, &c, None).await?;
    let mut all = futures_util::stream::select(sleep, net);
    while all.next().await.is_some() {
        poke.notify_one();
    }
    Ok(())
}
