//! How hot, how busy and how full the laptop is, from the kernel's own files. Nothing here needs any right, and a sleeping
//! graphics card is not woken to be asked.
use linkagent_core::asks::Vital;
use linkagent_core::chat::Vitals;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

thread_local! {
    /// The processor's time so far: busy, and all of it.
    static BEFORE: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
    /// What each program had used at the last look, and all of the processor's time then. Only while the laptop is busy.
    static TASKS: RefCell<Option<(HashMap<u32, Task>, u64)>> = const { RefCell::new(None) };
}

fn read(p: impl AsRef<Path>) -> Option<String> {
    std::fs::read_to_string(p).ok().map(|s| s.trim().to_string())
}

fn number(p: impl AsRef<Path>) -> Option<i64> {
    read(p)?.parse().ok()
}

/// The hottest sensor of the first chip with one of these names, in °C.
fn chip(sys: &Path, names: &[&str]) -> Option<i16> {
    let all = std::fs::read_dir(sys.join("class/hwmon")).ok()?.flatten().map(|d| d.path()).collect::<Vec<_>>();
    let of = |want: &str| all.iter().filter(|d| read(d.join("name")).is_some_and(|n| n == want)).flat_map(|d| (1..=12).filter_map(|i| number(d.join(format!("temp{i}_input"))))).filter(|n| (1000..150_000).contains(n)).max();
    names.iter().find_map(|n| of(n)).map(|n| ((n + 500) / 1000) as i16)
}

fn fans(sys: &Path) -> Vec<u32> {
    let all = std::fs::read_dir(sys.join("class/hwmon")).into_iter().flatten().flatten().map(|d| d.path());
    let mut l: Vec<(std::path::PathBuf, u32)> = all.flat_map(|d| (1..=4).map(move |i| d.join(format!("fan{i}_input")))).filter_map(|p| number(&p).map(|n| (p, n.clamp(0, 20_000) as u32))).collect();
    l.sort();
    l.into_iter().map(|x| x.1).collect()
}

fn times(stat: &str) -> Option<(u64, u64)> {
    let l: Vec<u64> = stat.lines().next()?.strip_prefix("cpu ")?.split_whitespace().filter_map(|n| n.parse().ok()).collect();
    let all: u64 = l.iter().take(8).sum();
    // Idle, and waiting for a drive.
    Some((all - l.get(3)? - l.get(4)?, all))
}

/// How busy the processor was since the last look.
fn load(proc: &Path) -> Option<u8> {
    let now = times(&read(proc.join("stat"))?)?;
    let old = BEFORE.replace(now);
    let all = now.1.checked_sub(old.1).filter(|n| *n > 0)?;
    Some((now.0.saturating_sub(old.0) * 100 / all).min(100) as u8)
}

/// Used and all memory, in MB.
fn memory(proc: &Path) -> Option<(u32, u32)> {
    let text = read(proc.join("meminfo"))?;
    let kb = |k: &str| text.lines().find_map(|l| l.strip_prefix(k))?.trim().trim_end_matches(" kB").parse::<u64>().ok();
    let (all, free) = (kb("MemTotal:")?, kb("MemAvailable:")?);
    Some(((all.saturating_sub(free) / 1024) as u32, (all / 1024) as u32))
}

/// Used and all swap, in MB.
fn swap(proc: &Path) -> Option<(u32, u32)> {
    let text = read(proc.join("meminfo"))?;
    let kb = |k: &str| text.lines().find_map(|l| l.strip_prefix(k))?.trim().trim_end_matches(" kB").parse::<u64>().ok();
    let (all, free) = (kb("SwapTotal:")?, kb("SwapFree:")?);
    Some(((all.saturating_sub(free) / 1024) as u32, (all / 1024) as u32))
}

/// The graphics card's memory, from the last time it was awake. Asking would wake it, and asleep it holds nothing.
static CARD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// "41, 512, 4096": how hot it is, and its used and all memory in MB.
fn card(s: &str) -> (Option<i16>, u32, u32) {
    let mut l = s.split(',').map(str::trim);
    let hot = l.next().and_then(|t| t.parse().ok());
    let mut mb = || l.next().and_then(|t| t.parse().ok()).unwrap_or(0);
    (hot, mb(), mb())
}

fn up(proc: &Path) -> u64 {
    read(proc.join("uptime")).and_then(|s| s.split(['.', ' ']).next()?.parse().ok()).unwrap_or(0)
}

/// Name and strength of the Wi-Fi. The kernel gives the strength in dBm.
fn strength(wireless: &str) -> Option<u8> {
    let l = wireless.lines().nth(2)?;
    let dbm: f32 = l.split_whitespace().nth(3)?.trim_end_matches('.').parse().ok()?;
    // As most programs count it: -50 is as good as it gets, -100 is nothing.
    Some(((dbm + 100.0) * 2.0).clamp(0.0, 100.0) as u8)
}

fn awake(sys: &Path) -> bool {
    std::fs::read_dir(sys.join("bus/pci/drivers/nvidia")).into_iter().flatten().flatten().any(|c| read(c.path().join("power/runtime_status")).is_some_and(|s| s == "active"))
}

async fn tool(args: &[&str]) -> Option<String> {
    let mut c = std::process::Command::new(args[0]);
    c.args(&args[1..]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).env("LC_ALL", "C");
    crate::exec::user_env(&mut c);
    let out = tokio::time::timeout(Duration::from_millis(1500), tokio::process::Command::from(c).kill_on_drop(true).output()).await.ok()?.ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Whether closing this would only close a program, and not the desktop or LinkAgent.
pub fn own(name: &str) -> bool {
    !name.is_empty() && !["Linux itself", "linkagent", "plasmashell", "kwin_wayland", "kwin_x11", "Xwayland", "kded6", "krunner", "systemd"].contains(&name)
}

/// The hardest worker since the last look. To know that, every program has to be looked at, so a calm laptop is left alone.
fn hardest(proc: &Path, load: Option<u8>, cpu: Option<i16>) -> (String, u8) {
    let busy = load.is_some_and(|l| l >= 35) || cpu.is_some_and(|c| c >= 80);
    let now = busy.then(|| read(proc.join("stat")).and_then(|s| times(&s))).flatten().map(|t| (tasks(proc), t.1));
    let old = TASKS.replace(now);
    TASKS.with_borrow(|now| {
        let (Some(old), Some(now)) = (&old, now) else { return Default::default() };
        let l = shares(&old.0, &now.0, now.1.saturating_sub(old.1));
        l.into_iter().next().filter(|x| x.1 >= 5).map(|x| (x.0, x.1.min(100) as u8)).unwrap_or_default()
    })
}

/// Free space in GB, if it is less than 10 GB or a twentieth.
fn room(free: u64, all: u64) -> Option<u32> {
    const GB: u64 = 1_000_000_000;
    (all > 0 && (free < 10 * GB || free < all / 20)).then_some((free / GB) as u32)
}

pub async fn look(root: &Path) -> Vitals {
    let (sys, proc) = (root.join("sys"), root.join("proc"));
    let real = root == Path::new("/");
    let card = async {
        use std::sync::atomic::Ordering::Relaxed;
        if !real || !awake(&sys) {
            return (chip(&sys, &["amdgpu", "nouveau"]), 0, CARD.load(Relaxed));
        }
        let l = tool(&["nvidia-smi", "--query-gpu=temperature.gpu,memory.used,memory.total", "--format=csv,noheader,nounits"]).await;
        let c = card(l.as_deref().unwrap_or_default());
        CARD.store(c.2, Relaxed);
        c
    };
    let wifi = async {
        if !real {
            return None;
        }
        // Its own name for the network, not one of a list that has to be searched for first.
        let l = tool(&["nmcli", "-t", "-f", "TYPE,NAME", "connection", "show", "--active"]).await?;
        l.lines().find_map(|l| l.strip_prefix("802-11-wireless:")).map(|n| n.replace("\\:", ":"))
    };
    let saver = async { real && crate::desktop::saves().await };
    let ((gpu, video, video_of), wifi, saver) = tokio::join!(card, wifi, saver);
    let (memory, of) = memory(&proc).unwrap_or_default();
    let (swap, swap_of) = swap(&proc).unwrap_or_default();
    let cpu = chip(&sys, &["coretemp", "k10temp", "zenpower", "cpu_thermal", "dell_smm", "acpitz"]);
    let load = load(&proc);
    let (top, part) = hardest(&proc, load, cpu);
    let home = std::env::var_os("HOME").filter(|_| real);
    Vitals {
        cpu,
        gpu,
        drive: chip(&sys, &["nvme", "drivetemp"]),
        fans: fans(&sys),
        load,
        memory,
        of,
        swap,
        swap_of,
        video,
        video_of,
        up: up(&proc),
        signal: read(proc.join("net/wireless")).and_then(|t| strength(&t)),
        wifi: wifi.unwrap_or_default(),
        top,
        part,
        closes: false,
        lasts: crate::desktop::lasts(&sys.join("class/power_supply")),
        room: home.and_then(|h| crate::alerts::space(Path::new(&h))).and_then(|(free, all)| room(free, all)),
        saver,
    }
}

/// Only what the dark keyboard shows, which is much less work than `look`.
pub async fn heat(root: &Path) -> crate::beacon::Heat {
    let (sys, proc) = (root.join("sys"), root.join("proc"));
    let gpu = if awake(&sys) { tool(&["nvidia-smi", "--query-gpu=temperature.gpu", "--format=csv,noheader"]).await.and_then(|s| s.parse().ok()) } else { chip(&sys, &["amdgpu", "nouveau"]) };
    crate::beacon::Heat {
        gpu,
        drive: chip(&sys, &["nvme", "drivetemp"]),
        memory: memory(&proc).map(|(used, all)| (used as u64 * 100 / all.max(1) as u64) as i16),
    }
}

fn gb(mb: u32) -> String {
    format!("{:.1}", mb as f64 / 1024.0)
}

fn feels(cpu: i16) -> &'static str {
    match cpu {
        ..55 => "That is cool.",
        55..75 => "That is normal.",
        75..90 => "That is warm, as it gets under load.",
        _ => "That is very hot. Give it some air.",
    }
}

/// One process: its program, the processor's time it has used, and its own memory in kB.
type Task = (String, u64, u64);

/// "chrome", or the script where a program only runs scripts.
fn title(short: &str, exe: Option<String>, line: &str) -> String {
    if line.is_empty() {
        return "Linux itself".into();
    }
    let file = |p: &str| p.trim_end_matches(" (deleted)").rsplit('/').next().unwrap_or(p).to_string();
    let name = exe.map_or_else(|| short.to_string(), |e| file(&e));
    let runs = ["python", "node", "bash", "zsh", "sh", "perl", "ruby", "bun", "deno"].iter().any(|x| name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.') == *x);
    let args: Vec<String> = line.split('\0').filter(|a| !a.is_empty()).map(String::from).collect();
    match crate::works::script_at(&args) {
        Some(i) if runs => file(&args[i]).chars().take(40).collect(),
        _ => name,
    }
}

fn tasks(proc: &Path) -> HashMap<u32, Task> {
    let mut all = HashMap::new();
    for d in std::fs::read_dir(proc).into_iter().flatten().flatten() {
        let (p, Some(id)) = (d.path(), d.file_name().to_str().and_then(|n| n.parse().ok())) else { continue };
        let Some(stat) = read(p.join("stat")) else { continue };
        // The name stands in brackets and may have brackets itself.
        let Some((head, rest)) = stat.rsplit_once(") ") else { continue };
        let time = rest.split(' ').skip(11).take(2).filter_map(|n| n.parse::<u64>().ok()).sum();
        let own = read(p.join("status")).and_then(|s| s.lines().find_map(|l| l.strip_prefix("RssAnon:"))?.trim().trim_end_matches(" kB").parse().ok()).unwrap_or(0);
        let exe = std::fs::read_link(p.join("exe")).ok().map(|e| e.to_string_lossy().into_owned());
        let name = title(head.split_once('(').map_or("", |x| x.1), exe, &read(p.join("cmdline")).unwrap_or_default());
        all.insert(id, (name, time, own));
    }
    all
}

/// Per program: its part of the whole processor in percent, and its memory in MB.
fn shares(old: &HashMap<u32, Task>, new: &HashMap<u32, Task>, all: u64) -> Vec<(String, u64, u64)> {
    let mut by: HashMap<&str, (u64, u64)> = HashMap::new();
    for (id, (name, time, own)) in new {
        let e = by.entry(name).or_default();
        e.0 += time.saturating_sub(old.get(id).map_or(0, |o| o.1));
        e.1 += own;
    }
    let mut l: Vec<_> = by.into_iter().map(|(n, (time, own))| (n.to_string(), time * 100 / all.max(1), own / 1024)).collect();
    l.sort_by(|a, b| (b.1, b.2, &a.0).cmp(&(a.1, a.2, &b.0)));
    l
}

/// What the laptop is busy with: "why is my laptop so hot".
pub async fn busy(root: &Path) -> String {
    let proc = root.join("proc");
    let time = || read(proc.join("stat")).and_then(|s| times(&s)).unwrap_or_default();
    let (was, old) = (time(), tasks(&proc));
    tokio::time::sleep(Duration::from_millis(800)).await;
    let (is, new) = (time(), tasks(&proc));
    let all = is.1.saturating_sub(was.1).max(1);
    let load = is.0.saturating_sub(was.0) * 100 / all;
    let v = look(root).await;
    let mut l = shares(&old, &new, all);
    let mut out = vec![match v.cpu {
        Some(c) => format!("The processor is {load}% busy and at {c} °C. {}", feels(c)),
        None => format!("The processor is {load}% busy."),
    }];
    out.extend(l.iter().filter(|x| x.1 >= 3).take(4).map(|(n, part, _)| format!("\u{2022} {n}: {part}%")));
    if out.len() == 1 {
        out.push("No program is working hard right now.".into());
    }
    if let Some(g) = v.gpu {
        let part = tool(&["nvidia-smi", "--query-gpu=utilization.gpu", "--format=csv,noheader,nounits"]).await;
        out.push(part.map_or(format!("The graphics card is at {g} °C."), |p| format!("The graphics card is {p}% busy and at {g} °C.")));
    }
    l.sort_by_key(|x| std::cmp::Reverse(x.2));
    let big: Vec<String> = l.iter().filter(|x| x.2 >= 300).take(3).map(|(n, _, mb)| format!("{n} ({} GB)", gb(*mb as u32))).collect();
    let most = if big.is_empty() { String::new() } else { format!(" The largest: {}.", big.join(", ")) };
    out.push(format!("Memory: {} of {} GB in use.{most}", gb(v.memory), gb(v.of)));
    out.join("\n")
}

/// Which versions run here. Read, never guessed: an AI makes these up.
fn versions(root: &Path) -> String {
    let kernel = read(root.join("proc/sys/kernel/osrelease")).map_or("I cannot see the kernel's version.".into(), |k| format!("Kernel: {}", k.trim()));
    let os = read(root.join("etc/os-release")).and_then(|s| s.lines().find_map(|l| Some(l.strip_prefix("PRETTY_NAME=")?.trim_matches('"').to_string())));
    // The phone's app and this program are released together.
    let own = include_str!("../../android/app/build.gradle.kts").lines().find_map(|l| l.trim().strip_prefix("versionName = ")).map(|v| v.trim_matches('"'));
    [Some(kernel), os.map(|o| format!("System: {o}")), own.map(|v| format!("LinkAgent: {v}"))].into_iter().flatten().collect::<Vec<_>>().join("\n")
}

/// In words, for the conversation.
pub fn say(v: &Vitals, what: Vital) -> String {
    let heat = || {
        let Some(cpu) = v.cpu else {
            return "I cannot see how hot the laptop is.".to_string();
        };
        let mut s = format!("The processor is at {cpu} °C. {}", feels(cpu));
        s.push_str(&match v.gpu {
            Some(g) => format!("\nGraphics card: {g} °C"),
            None => "\nThe graphics card is asleep.".into(),
        });
        if let Some(d) = v.drive {
            s.push_str(&format!("\nDrive: {d} °C"));
        }
        let spin: Vec<String> = v.fans.iter().map(|n| if *n == 0 { "off".into() } else { format!("{n} turns a minute") }).collect();
        if !spin.is_empty() {
            s.push_str(&format!("\nFan: {}", spin.join(", ")));
        }
        s
    };
    let memory = || format!("{} of {} GB of memory are in use, {} GB are free.", gb(v.memory), gb(v.of), gb(v.of.saturating_sub(v.memory)));
    let load = || v.load.map_or("The processor's load takes a moment to measure. Ask again.".into(), |n| format!("The processor is {n}% busy."));
    let up = || format!("The laptop has been on for {}.", crate::care::long(v.up as i64));
    match what {
        Vital::Heat => heat(),
        Vital::Memory => memory(),
        Vital::Load => load(),
        Vital::Uptime => up(),
        Vital::Version => versions(Path::new("/")),
        Vital::All | Vital::Busy => [heat(), load(), memory(), up()].join("\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_busy() {
        assert_eq!(title("chrome", Some("/opt/google/chrome/chrome".into()), "/opt/google/chrome/chrome --type=renderer"), "chrome");
        assert_eq!(title("python", Some("/usr/bin/python3.12".into()), "python\0-u\0/home/a/voice/pick.py\0--all"), "pick.py");
        assert_eq!(title("kworker/3:1", None, ""), "Linux itself");
        let t = |n: &str, time, own| (n.to_string(), time, own);
        let old = HashMap::from([(1, t("chrome", 100, 1024)), (2, t("chrome", 50, 2048)), (3, t("pick.py", 10, 0))]);
        let new = HashMap::from([(1, t("chrome", 110, 1024)), (2, t("chrome", 60, 2048)), (4, t("pick.py", 60, 409_600))]);
        assert_eq!(shares(&old, &new, 200), [t("pick.py", 30, 400), t("chrome", 10, 3)]);
    }

    #[tokio::test]
    async fn from_the_kernels_files() {
        let d = std::env::temp_dir().join(format!("la-vitals-{}", std::process::id()));
        let put = |p: &str, s: &str| {
            let p = d.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, s).unwrap();
        };
        put("sys/class/hwmon/hwmon0/name", "nvme\n");
        put("sys/class/hwmon/hwmon0/temp1_input", "55850\n");
        put("sys/class/hwmon/hwmon1/name", "coretemp\n");
        put("sys/class/hwmon/hwmon1/temp1_input", "67000\n");
        put("sys/class/hwmon/hwmon1/temp2_input", "71000\n");
        put("sys/class/hwmon/hwmon2/name", "dell_smm\n");
        put("sys/class/hwmon/hwmon2/fan1_input", "2450\n");
        put("proc/stat", "cpu  100 0 100 700 100 0 0 0 0 0\n");
        put("proc/meminfo", "MemTotal: 16000000 kB\nMemFree: 1 kB\nMemAvailable: 6000000 kB\nSwapTotal: 8192000 kB\nSwapFree: 6144000 kB\n");
        put("proc/uptime", "7300.12 1.0\n");
        put("proc/sys/kernel/osrelease", "7.4.0-2-test\n");
        put("etc/os-release", "NAME=\"Test\"\nPRETTY_NAME=\"Test Linux\"\n");
        assert!(versions(&d).starts_with("Kernel: 7.4.0-2-test\nSystem: Test Linux\nLinkAgent: 1."));
        put("proc/net/wireless", "Inter-| sta\n face | tus\nwlan0: 0000   70.  -40.  -256        0\n");
        BEFORE.set((0, 0));
        let v = look(&d).await;
        assert_eq!((v.cpu, v.drive, v.gpu, v.load, v.signal, v.fans.as_slice(), v.up), (Some(71), Some(56), None, Some(20), Some(100), &[2450u32][..], 7300));
        assert_eq!((v.top.as_str(), v.lasts), ("", None));
        assert_eq!((v.swap, v.swap_of, v.video_of), (2000, 8000, 0));
        assert_eq!(card("41, 512, 4096"), (Some(41), 512, 4096));
        assert_eq!(card("[N/A], [N/A], 4096"), (None, 0, 4096));
        // Busy now: the second look knows who it is.
        put("proc/77/stat", "77 (x) S 1 1 1 0 0 0 0 0 0 0 100 0 0 0\n");
        put("proc/77/cmdline", "blender\0");
        put("proc/stat", "cpu  900 0 100 800 100 0 0 0 0 0\n");
        put("sys/class/power_supply/BAT0/type", "Battery\n");
        put("sys/class/power_supply/BAT0/status", "Discharging\n");
        put("sys/class/power_supply/BAT0/charge_now", "2000000\n");
        put("sys/class/power_supply/BAT0/current_now", "1000000\n");
        assert_eq!(look(&d).await.lasts, Some(120));
        put("proc/77/stat", "77 (x) S 1 1 1 0 0 0 0 0 0 0 700 0 0 0\n");
        put("proc/stat", "cpu  1700 0 100 1000 100 0 0 0 0 0\n");
        let busy = look(&d).await;
        assert_eq!((busy.load, busy.top.as_str(), busy.part), (Some(80), "x", 60));
        assert_eq!((room(8_000_000_000, 100_000_000_000), room(60_000_000_000, 500_000_000_000), room(20_000_000_000, 500_000_000_000)), (Some(8), None, Some(20)));
        assert!(own("blender") && !own("plasmashell") && !own(""));
        let s = say(&v, Vital::Heat);
        assert!(s.starts_with("The processor is at 71 °C. That is normal.") && s.contains("Drive: 56 °C") && s.contains("Fan: 2450"), "{s}");
        assert_eq!(say(&v, Vital::Memory), "9.5 of 15.3 GB of memory are in use, 5.7 GB are free.");
        std::fs::remove_dir_all(d).unwrap();
        assert_eq!(strength("a\nb\nwlan0: 0000   40.  -70.  -256\n"), Some(60));
    }
}
