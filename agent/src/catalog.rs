//! Free programs and systems that can be downloaded by name. Which versions there are is read from their makers' own pages.
use crate::exec::user_env;
use std::process::Stdio;

/// One edition: where its versions are listed, and what its file is called.
struct Set {
    label: &'static str,
    /// The page. With versions, each of them is a folder on it that begins with `folder`.
    base: &'static str,
    folder: &'static str,
    /// How many versions are offered. None means that the file is on the page itself.
    newest: usize,
    tail: &'static str,
    start: &'static str,
    end: &'static str,
}

struct Thing {
    names: &'static [&'static str],
    title: &'static str,
    sets: &'static [Set],
}

const fn set(label: &'static str, base: &'static str, folder: &'static str, newest: usize, tail: &'static str, start: &'static str, end: &'static str) -> Set {
    Set { label, base, folder, newest, tail, start, end }
}

const ALL: &[Thing] = &[
    Thing {
        names: &["ubuntu"],
        title: "Ubuntu",
        sets: &[
            set("desktop", "https://releases.ubuntu.com/", "", 3, "", "ubuntu-", "-desktop-amd64.iso"),
            set("server", "https://releases.ubuntu.com/", "", 2, "", "ubuntu-", "-live-server-amd64.iso"),
        ],
    },
    Thing { names: &["kubuntu"], title: "Kubuntu", sets: &[set("", "https://cdimage.ubuntu.com/kubuntu/releases/", "", 3, "release/", "kubuntu-", "-desktop-amd64.iso")] },
    Thing {
        names: &["debian"],
        title: "Debian",
        sets: &[
            set("small installer", "https://cdimage.debian.org/debian-cd/current/amd64/iso-cd/", "", 0, "", "debian-1", "-amd64-netinst.iso"),
            set("live with KDE", "https://cdimage.debian.org/debian-cd/current-live/amd64/iso-hybrid/", "", 0, "", "debian-live-", "-amd64-kde.iso"),
            set("live with GNOME", "https://cdimage.debian.org/debian-cd/current-live/amd64/iso-hybrid/", "", 0, "", "debian-live-", "-amd64-gnome.iso"),
        ],
    },
    Thing {
        names: &["fedora"],
        title: "Fedora",
        sets: &[
            set("Workstation", "https://dl.fedoraproject.org/pub/fedora/linux/releases/", "", 2, "Workstation/x86_64/iso/", "Fedora-Workstation-Live-", ".iso"),
            set("KDE", "https://dl.fedoraproject.org/pub/fedora/linux/releases/", "", 2, "KDE/x86_64/iso/", "Fedora-KDE-Desktop-Live-", ".iso"),
        ],
    },
    Thing {
        names: &["linux mint", "mint", "linuxmint"],
        title: "Linux Mint",
        sets: &[
            set("Cinnamon", "https://mirrors.edge.kernel.org/linuxmint/stable/", "", 2, "", "linuxmint-", "-cinnamon-64bit.iso"),
            set("Xfce", "https://mirrors.edge.kernel.org/linuxmint/stable/", "", 1, "", "linuxmint-", "-xfce-64bit.iso"),
            set("MATE", "https://mirrors.edge.kernel.org/linuxmint/stable/", "", 1, "", "linuxmint-", "-mate-64bit.iso"),
        ],
    },
    Thing { names: &["arch", "arch linux", "archlinux"], title: "Arch Linux", sets: &[set("", "https://geo.mirror.pkgbuild.com/iso/latest/", "", 0, "", "archlinux-2", "-x86_64.iso")] },
    Thing { names: &["cachyos", "cachy os", "cachy"], title: "CachyOS", sets: &[set("desktop", "https://mirror.cachyos.org/ISO/desktop/", "", 2, "", "cachyos-desktop-linux-", ".iso")] },
    Thing {
        names: &["blender"],
        title: "Blender",
        sets: &[
            set("for Linux", "https://download.blender.org/release/", "Blender", 2, "", "blender-", "-linux-x64.tar.xz"),
            set("for Windows", "https://download.blender.org/release/", "Blender", 1, "", "blender-", "-windows-x64.msi"),
        ],
    },
    Thing { names: &["gimp"], title: "GIMP", sets: &[set("for Linux", "https://download.gimp.org/gimp/", "v", 2, "linux/", "GIMP-", "-x86_64.AppImage")] },
    Thing {
        names: &["libreoffice", "libre office"],
        title: "LibreOffice",
        sets: &[
            set("for Linux (deb)", "https://download.documentfoundation.org/libreoffice/stable/", "", 1, "deb/x86_64/", "LibreOffice_", "_Linux_x86-64_deb.tar.gz"),
            set("for Linux (rpm)", "https://download.documentfoundation.org/libreoffice/stable/", "", 1, "rpm/x86_64/", "LibreOffice_", "_Linux_x86-64_rpm.tar.gz"),
            set("for Windows", "https://download.documentfoundation.org/libreoffice/stable/", "", 1, "win/x86_64/", "LibreOffice_", "_Win_x86-64.msi"),
        ],
    },
    Thing { names: &["vlc"], title: "VLC", sets: &[set("for Windows", "https://get.videolan.org/vlc/last/win64/", "", 0, "", "vlc-", "-win64.exe")] },
];

/// The numbers in a name, to compare versions.
fn numbers(s: &str) -> Vec<u32> {
    s.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect()
}

/// The names that a page links to.
fn links(page: &str) -> Vec<&str> {
    page.split("href=\"").skip(1).filter_map(|p| p.split('"').next()).map(|l| l.trim_start_matches("./")).collect()
}

/// The folders for the newest versions, one for each release: 24.04.5 stands for 24.04 too.
fn versions(page: &str, folder: &str, n: usize) -> Vec<String> {
    let version = |l: &str| {
        let v = l.strip_suffix('/')?.strip_prefix(folder)?;
        (v.starts_with(|c: char| c.is_ascii_digit()) && v.chars().all(|c| c.is_ascii_digit() || c == '.')).then(|| v.to_string())
    };
    let mut l: Vec<String> = links(page).into_iter().filter_map(version).collect();
    l.sort_by_key(|v| std::cmp::Reverse(numbers(v)));
    l.dedup_by_key(|v| numbers(v).into_iter().take(2).collect::<Vec<_>>());
    // The newest may be only prepared yet, so there is one more to look at.
    l.truncate(n + 1);
    l
}

fn file<'a>(page: &'a str, s: &Set) -> Option<&'a str> {
    links(page).into_iter().filter(|l| l.starts_with(s.start) && l.ends_with(s.end) && !l.contains(['/', '%'])).max_by_key(|l| numbers(l))
}

async fn page(url: &str) -> Option<String> {
    let mut c = std::process::Command::new("curl");
    c.args(["--fail", "--location", "--silent", "--proto", "=https", "--proto-redir", "=https,http", "--max-time", "15", "--max-filesize", "4000000", "--"]);
    c.arg(url).stdin(Stdio::null());
    user_env(&mut c);
    let out = tokio::process::Command::from(c).kill_on_drop(true).output().await.ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

async fn offers(title: &str, s: &'static Set) -> Vec<(String, String)> {
    let name = |v: &str| [title, v, s.label].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(" ");
    let Some(top) = page(s.base).await else { return Vec::new() };
    if s.newest == 0 {
        let v = |f: &str| f.trim_start_matches(|c: char| !c.is_ascii_digit()).split(['-', '_']).next().unwrap_or_default().to_string();
        return file(&top, s).map(|f| (name(&v(f)), format!("{}{f}", s.base))).into_iter().collect();
    }
    let l = versions(&top, s.folder, s.newest);
    let pages = futures_util::future::join_all(l.into_iter().map(|v| async move {
        let at = format!("{}{}{v}/{}", s.base, s.folder, s.tail);
        page(&at).await.map(|p| (v, at, p))
    }));
    let long = |v: &str| title.ends_with("buntu") && matches!(numbers(v).as_slice(), [y, 4, ..] if y % 2 == 0);
    let all = pages.await.into_iter().flatten().filter_map(|(v, at, p)| {
        let f = file(&p, s)?;
        Some((name(&if long(&v) { format!("{v} LTS") } else { v }), format!("{at}{f}")))
    });
    all.take(s.newest).collect()
}

pub fn titles() -> String {
    ALL.iter().map(|t| t.title).collect::<Vec<_>>().join(", ")
}

/// What there is of what was asked for: names and addresses. None if it is not known here, empty if its page is not reachable.
pub async fn find(asked: &str) -> Option<(&'static str, Vec<(String, String)>)> {
    let low = asked.to_lowercase();
    let words: Vec<&str> = low.split_whitespace().filter(|w| !matches!(*w, "the" | "latest" | "newest" | "new" | "a" | "an" | "me" | "iso" | "version" | "please" | "for" | "my" | "on" | "to" | "laptop" | "pc" | "os" | "file")).collect();
    let has = |n: &str| n.split_whitespace().filter(|w| *w != "os").all(|w| words.contains(&w));
    let t = ALL.iter().filter(|t| t.names.iter().any(|n| has(n))).max_by_key(|t| t.names.iter().filter(|n| has(n)).map(|n| n.len()).max())?;
    let l: Vec<_> = futures_util::future::join_all(t.sets.iter().map(|s| offers(t.title, s))).await.into_iter().flatten().collect();
    // "ubuntu 24.04 server"
    let more: Vec<&&str> = words.iter().filter(|w| !t.names.iter().any(|n| n.split_whitespace().any(|x| x == **w))).collect();
    let fits = |n: &str| more.iter().all(|w| n.to_lowercase().contains(**w));
    let some: Vec<_> = l.iter().filter(|(n, _)| fits(n)).cloned().collect();
    Some((t.title, if some.is_empty() { l } else { some }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages() {
        let p = r#"<a href="24.04.4/"><a href="24.04.5.1/"><a href="24.04/"><a href="25.10/"><a href="26.04.1/"><a href="26.10/"><a href="noble/"><a href="?C=N">"#;
        assert_eq!(versions(p, "", 2), ["26.10", "26.04.1", "25.10"]);
        assert_eq!(versions(r#"href="Blender5.2/" href="Blender5.10/" href="BlenderBenchmark1.0/""#, "Blender", 1), ["5.10", "5.2"]);
        let s = set("", "", "", 0, "", "a-", ".iso");
        assert_eq!(file(r#"href="a-1.9.iso" href="a-1.10.iso" href="a-2.iso.sig" href="b-3.iso""#, &s), Some("a-1.10.iso"));
    }

    /// Asks the real pages: cargo test -p linkagent catalog -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn real_pages() {
        let l = futures_util::future::join_all(ALL.iter().map(|t| find(t.names[0]))).await;
        for (title, l) in l.into_iter().flatten() {
            println!("{title}: {l:#?}");
            assert!(!l.is_empty(), "{title}");
        }
    }
}
