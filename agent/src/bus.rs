//! The door for the widget on the desktop: a small service on the user's own session bus.
use linkagent_core::chat::JobAct;
use tokio::sync::{mpsc, oneshot};
use zbus::message::Header;
use zbus::object_server::SignalEmitter;
use zbus::{fdo, interface, Connection};

pub const PATH: &str = "/app/linkagent";
pub const NAME: &str = "app.linkagent";

/// What the widget wants. Handled by the daemon's loop.
pub enum Wish {
    State(u64, oneshot::Sender<String>),
    /// A sentence for the conversation.
    Say(String),
    /// What it would do with this sentence, if anything, and whether that is certain.
    Guess(String, oneshot::Sender<Option<(String, bool)>>),
    /// The same as Say, from somewhere the conversation is not seen, so the answer shows as a notification.
    Quick(String),
    /// A file for the phones.
    File(std::path::PathBuf),
    /// The answer to a question in it; below zero means no.
    Pick(String, i32),
    /// A command whose answer only the widget needs, such as from a slider.
    Run(String, oneshot::Sender<(bool, String)>),
    /// KDE's jobs, from the program with this name on the bus.
    Jobs(String, String),
    Job(String, JobAct),
    /// The phone's apps, as a list in JSON.
    Apps(oneshot::Sender<String>),
    /// Show this app of the phone in a window.
    App(String),
    /// KWin says which program is in front.
    Front(String),
}

struct Service(mpsc::Sender<Wish>);

/// KDE's search bar: what is typed there can be a sentence for LinkAgent.
struct Runner(mpsc::Sender<Wish>);

type Hit = (String, String, String, i32, f64, std::collections::HashMap<String, zbus::zvariant::OwnedValue>);

#[interface(name = "org.kde.krunner1")]
impl Runner {
    fn actions(&self) -> Vec<(String, String, String)> {
        Vec::new()
    }

    #[zbus(name = "Match")]
    async fn matches(&self, query: String) -> Vec<Hit> {
        let (tx, rx) = oneshot::channel();
        if query.len() > 300 || self.0.send(Wish::Guess(query.clone(), tx)).await.is_err() {
            return Vec::new();
        }
        let Ok(Some((say, sure))) = rx.await else { return Vec::new() };
        let about = zbus::zvariant::Value::from("LinkAgent").try_into();
        let more = about.map(|v| std::collections::HashMap::from([("subtext".to_string(), v)])).unwrap_or_default();
        // 100 is KDE's number for a match that is meant exactly.
        vec![(say.clone(), say, "phone".into(), if sure { 100 } else { 30 }, if sure { 0.95 } else { 0.4 }, more)]
    }

    async fn run(&self, id: String, _action: String) {
        let _ = self.0.send(Wish::Quick(id)).await;
    }
}

fn gone<E>(_: E) -> fdo::Error {
    fdo::Error::Failed("LinkAgent is stopping.".into())
}

#[interface(name = "app.linkagent.Agent1")]
impl Service {
    async fn state(&self, since: u64) -> fdo::Result<String> {
        let (tx, rx) = oneshot::channel();
        self.0.send(Wish::State(since, tx)).await.map_err(gone)?;
        rx.await.map_err(gone)
    }

    async fn say(&self, text: String) -> fdo::Result<()> {
        self.0.send(Wish::Say(text)).await.map_err(gone)
    }

    async fn send_file(&self, path: String) -> fdo::Result<()> {
        self.0.send(Wish::File(path.into())).await.map_err(gone)
    }

    async fn pick(&self, ask: String, n: i32) -> fdo::Result<()> {
        self.0.send(Wish::Pick(ask, n)).await.map_err(gone)
    }

    async fn front(&self, id: String) -> fdo::Result<()> {
        self.0.send(Wish::Front(id)).await.map_err(gone)
    }

    async fn run(&self, text: String) -> fdo::Result<(bool, String)> {
        let (tx, rx) = oneshot::channel();
        self.0.send(Wish::Run(text, tx)).await.map_err(gone)?;
        rx.await.map_err(gone)
    }

    async fn jobs(&self, list: String, #[zbus(header)] h: Header<'_>) -> fdo::Result<()> {
        let from = h.sender().map(|s| s.to_string()).unwrap_or_default();
        self.0.send(Wish::Jobs(from, list)).await.map_err(gone)
    }

    async fn job(&self, id: String, what: String) -> fdo::Result<()> {
        let what = match what.as_str() {
            "pause" => JobAct::Pause,
            "resume" => JobAct::Resume,
            "cancel" => JobAct::Cancel,
            _ => return Err(fdo::Error::InvalidArgs("pause, resume or cancel".into())),
        };
        self.0.send(Wish::Job(id, what)).await.map_err(gone)
    }

    async fn apps(&self) -> fdo::Result<String> {
        let (tx, rx) = oneshot::channel();
        self.0.send(Wish::Apps(tx)).await.map_err(gone)?;
        rx.await.map_err(gone)
    }

    async fn open_app(&self, package: String) -> fdo::Result<()> {
        self.0.send(Wish::App(package)).await.map_err(gone)
    }

    /// The icon in the taskbar was clicked. The widget opens the conversation right beside it.
    async fn near(&self, #[zbus(signal_emitter)] e: SignalEmitter<'_>) -> fdo::Result<()> {
        Ok(Self::wanted(&e, 0, "tray").await?)
    }

    /// Something is new: ask for the state.
    #[zbus(signal)]
    async fn changed(e: &SignalEmitter<'_>, rev: u64) -> zbus::Result<()>;

    /// Only the desktop can pause or cancel its own jobs, so the widget is asked to.
    #[zbus(signal)]
    async fn wanted(e: &SignalEmitter<'_>, n: u32, what: &str) -> zbus::Result<()>;
}

/// None when there is no session bus, or another LinkAgent has the name.
pub async fn start(tx: mpsc::Sender<Wish>) -> Option<Connection> {
    // Pretending agents of the tests must not answer the real widget, unless a test says which name to use.
    let name = match std::env::var("LINKAGENT_BUS_NAME") {
        Ok(n) => n,
        Err(_) if std::env::var_os("LINKAGENT_DRY_RUN").is_some_and(|v| v == "1") => return None,
        Err(_) => NAME.into(),
    };
    let go = async {
        let c = crate::exec::connect(false).await?;
        c.object_server().at(PATH, Service(tx.clone())).await?;
        c.object_server().at("/runner", Runner(tx)).await?;
        c.request_name(name).await?;
        Ok::<_, zbus::Error>(c)
    };
    go.await.map_err(|e| eprintln!("widget: {e}")).ok()
}

pub async fn changed(c: &Connection, rev: u64) {
    if let Ok(e) = SignalEmitter::new(c, PATH) {
        let _ = Service::changed(&e, rev).await;
    }
}

pub async fn wanted(c: &Connection, n: u32, what: JobAct) {
    let what = match what {
        JobAct::Pause => "pause",
        JobAct::Resume => "resume",
        JobAct::Cancel => "cancel",
    };
    if let Ok(e) = SignalEmitter::new(c, PATH) {
        let _ = Service::wanted(&e, n, what).await;
    }
}

/// Whether the program with this name on the bus still runs.
pub async fn alive(c: &Connection, name: &str) -> bool {
    let m = c
        .call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "NameHasOwner", &name)
        .await;
    m.ok().and_then(|m| m.body().deserialize::<bool>().ok()).unwrap_or(true)
}
