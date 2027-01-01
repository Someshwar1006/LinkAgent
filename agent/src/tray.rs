//! The icon at the right end of the taskbar. A click opens the chat, as its key does. A right click shows a small menu.
//! It draws itself from the app's dots, so nothing has to be installed for it.
use std::collections::HashMap;
use std::process::Stdio;
use std::time::Duration;

use tokio::time::sleep;
use futures_util::StreamExt;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};
use zbus::{interface, message::Type, MatchRule, MessageStream};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ITEM: &str = "/StatusNotifierItem";
const MENU: &str = "/Menu";

/// What the menu offers, and the sentence each one stands for. The first opens the chat, an empty one is a line between two.
const ROWS: &[(&str, &str)] = &[("Open the chat", ""), ("", ""), ("Lights out", "lights out"), ("Ping my phone", "ping my phone")];

/// The middles of the dots of the app's icon, on a 24 by 24 grid.
const DOTS: &[(f32, f32)] = &[
    (6.67, 3.12), (10.22, 3.12), (13.77, 3.12), (17.32, 3.12), (3.12, 6.67), (6.67, 6.67), (10.22, 6.67), (13.77, 6.67), (17.32, 6.67), (20.88, 6.67),
    (3.12, 10.22), (6.67, 10.22), (10.22, 10.22), (13.77, 10.22), (17.32, 10.22), (20.88, 10.22), (6.67, 13.77), (10.22, 13.77), (13.77, 13.77), (17.32, 13.77),
    (6.67, 17.32), (10.22, 17.32), (6.67, 20.88),
];

/// The icon in one size: width, height, and four bytes for each point, alpha first.
fn picture(n: i32) -> (i32, i32, Vec<u8>) {
    let s = n as f32 / 24.0;
    let mut all = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let on = DOTS.iter().map(|(a, b)| (1.6 * s + 0.5 - (px - a * s).hypot(py - b * s)).clamp(0.0, 1.0)).fold(0.0, f32::max);
            // From violet to rose, which shows on a light and on a dark taskbar.
            let t = x as f32 / n as f32;
            let mix = |a: f32, b: f32| (a + (b - a) * t) as u8;
            all.extend([(on * 255.0) as u8, mix(143.0, 233.0), mix(134.0, 150.0), mix(230.0, 214.0)]);
        }
    }
    (n, n, all)
}

/// The chat opens through the widget's own key, whichever one that is.
fn key(shortcuts: &str) -> Option<String> {
    let l = shortcuts.lines().find(|l| l.starts_with("activate widget ") && l.ends_with("Activate LinkAgent Widget"))?;
    l.split_once('=').map(|(name, _)| name.to_string())
}

async fn chat() {
    let Some(home) = std::env::var_os("HOME") else { return };
    let text = tokio::fs::read_to_string(std::path::Path::new(&home).join(".config/kglobalshortcutsrc")).await.unwrap_or_default();
    let Some(name) = key(&text) else { return };
    let Ok(c) = crate::exec::connect(false).await else { return };
    let (to, face) = ("org.kde.kglobalaccel", "org.kde.kglobalaccel.Component");
    let _ = c.call_method(Some(to), "/component/plasmashell", Some(face), "invokeShortcut", &(name,)).await;
}

/// Says it to LinkAgent like anybody else would.
async fn say(sentence: &str) {
    let Ok(me) = std::env::current_exe() else { return };
    let c = tokio::process::Command::new(me).args(["do", sentence]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    if let Ok(mut c) = c {
        let _ = c.wait().await;
    }
}

struct Item;

#[interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    async fn activate(&self, _x: i32, _y: i32) {
        chat().await;
    }
    async fn secondary_activate(&self, _x: i32, _y: i32) {
        chat().await;
    }
    fn context_menu(&self, _x: i32, _y: i32) {}
    fn scroll(&self, _delta: i32, _way: &str) {}
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }
    #[zbus(property)]
    fn id(&self) -> &str {
        "linkagent"
    }
    #[zbus(property)]
    fn title(&self) -> &str {
        "LinkAgent"
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }
    #[zbus(property)]
    fn icon_name(&self) -> &str {
        ""
    }
    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
        [22, 32, 48, 64].map(picture).to_vec()
    }
    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'_> {
        ObjectPath::from_static_str_unchecked(MENU)
    }
}

type Look = HashMap<String, OwnedValue>;
type Branch = (i32, Look, Vec<OwnedValue>);

/// How one row looks. Rows count from one, zero is the menu itself.
fn look(id: i32) -> Look {
    let mut m = Look::new();
    let mut put = |k: &str, v: Value| {
        if let Ok(v) = v.try_to_owned() {
            m.insert(k.into(), v);
        }
    };
    match usize::try_from(id - 1).ok().and_then(|i| ROWS.get(i)) {
        None => put("children-display", "submenu".into()),
        Some(("", _)) => put("type", "separator".into()),
        Some((name, _)) => put("label", (*name).into()),
    }
    m
}

struct Menu;

impl Menu {
    fn chosen(id: i32, what: &str) {
        let Some((name, sentence)) = usize::try_from(id - 1).ok().and_then(|i| ROWS.get(i)).filter(|_| what == "clicked") else { return };
        if !name.is_empty() {
            tokio::spawn(async move { if sentence.is_empty() { chat().await } else { say(sentence).await } });
        }
    }
}

#[interface(name = "com.canonical.dbusmenu")]
impl Menu {
    fn get_layout(&self, parent: i32, _depth: i32, _names: Vec<String>) -> (u32, Branch) {
        let rows = if parent == 0 { 1..=ROWS.len() as i32 } else { 1..=0 };
        let below = rows.filter_map(|id| Value::from((id, look(id), Vec::<OwnedValue>::new())).try_to_owned().ok()).collect();
        (1, (parent, look(parent), below))
    }
    fn get_group_properties(&self, ids: Vec<i32>, _names: Vec<String>) -> Vec<(i32, Look)> {
        ids.into_iter().map(|id| (id, look(id))).collect()
    }
    fn get_property(&self, id: i32, name: &str) -> zbus::fdo::Result<OwnedValue> {
        look(id).remove(name).ok_or_else(|| zbus::fdo::Error::InvalidArgs("unknown".into()))
    }
    fn event(&self, id: i32, what: &str, _data: Value<'_>, _at: u32) {
        Self::chosen(id, what);
    }
    fn event_group(&self, all: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        all.iter().for_each(|(id, what, _, _)| Self::chosen(*id, what));
        Vec::new()
    }
    fn about_to_show(&self, _id: i32) -> bool {
        false
    }
    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }
    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }
    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Keeps the icon there for as long as the agent runs, also when the taskbar is started again.
pub async fn serve() {
    loop {
        let _ = show().await;
        sleep(Duration::from_secs(60)).await;
    }
}

async fn show() -> zbus::Result<()> {
    let c = crate::exec::connect(false).await?;
    c.object_server().at(ITEM, Item).await?;
    c.object_server().at(MENU, Menu).await?;
    let rule = MatchRule::builder().msg_type(Type::Signal).interface("org.freedesktop.DBus")?.member("NameOwnerChanged")?;
    let mut owners = MessageStream::for_match_rule(rule.arg(0, WATCHER)?.build(), &c, None).await?;
    loop {
        // Without a taskbar there is nobody to ask. Whoever starts one later is noticed below.
        let _ = c.call_method(Some(WATCHER), "/StatusNotifierWatcher", Some(WATCHER), "RegisterStatusNotifierItem", &(c.unique_name().map_or("", |n| n.as_str()),)).await;
        loop {
            let m = owners.next().await.ok_or_else(|| std::io::Error::other("the desktop is gone"))??;
            if m.body().deserialize::<(String, String, String)>().is_ok_and(|(_, _, new)| !new.is_empty()) {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_itself() {
        for n in [22, 64] {
            let (w, h, p) = picture(n);
            assert_eq!((w, h, p.len()), (n, n, (n * n * 4) as usize));
            assert!(p.chunks(4).any(|x| x[0] == 255) && p[0] == 0);
        }
    }

    #[test]
    fn finds_the_key_of_the_widget() {
        let t = "[plasmashell]\nactivate widget 3=Alt+F1,Alt+F1,Activate Application Launcher\nactivate widget 122=Meta+Space,none,Activate LinkAgent Widget\n";
        assert_eq!(key(t).as_deref(), Some("activate widget 122"));
        assert_eq!(key("[plasmashell]\n"), None);
    }

    #[test]
    fn every_row_is_understood() {
        let (_, (_, _, below)) = Menu.get_layout(0, -1, Vec::new());
        assert_eq!(below.len(), ROWS.len());
        assert!(look(1).contains_key("label") && look(2).contains_key("type") && look(0).contains_key("children-display"));
    }
}
