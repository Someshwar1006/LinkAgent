//! How hot, how busy and how full the laptop is, from the kernel's own files. Nothing here needs any right, and a sleeping
//! graphics card is not woken to be asked.
use linkagent_core::asks::Vital;
use linkagent_core::chat::Vitals;
use std::cell::Cell;
use std::path::Path;
use std::time::Duration;

thread_local! {
    /// The processor's time so far: busy, and all of it.
    static BEFORE: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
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

pub async fn look(root: &Path) -> Vitals {
    let (sys, proc) = (root.join("sys"), root.join("proc"));
    let real = root == Path::new("/");
    let card = async {
        if !real || !awake(&sys) {
            return chip(&sys, &["amdgpu", "nouveau"]);
        }
        tool(&["nvidia-smi", "--query-gpu=temperature.gpu", "--format=csv,noheader"]).await?.parse().ok()
    };
    let wifi = async {
        if !real {
            return None;
        }
        // Its own name for the network, not one of a list that has to be searched for first.
        let l = tool(&["nmcli", "-t", "-f", "TYPE,NAME", "connection", "show", "--active"]).await?;
        l.lines().find_map(|l| l.strip_prefix("802-11-wireless:")).map(|n| n.replace("\\:", ":"))
    };
    let (gpu, wifi) = tokio::join!(card, wifi);
    let (memory, of) = memory(&proc).unwrap_or_default();
    Vitals {
        cpu: chip(&sys, &["coretemp", "k10temp", "zenpower", "cpu_thermal", "dell_smm", "acpitz"]),
        gpu,
        drive: chip(&sys, &["nvme", "drivetemp"]),
        fans: fans(&sys),
        load: load(&proc),
        memory,
        of,
        up: up(&proc),
        signal: read(proc.join("net/wireless")).and_then(|t| strength(&t)),
        wifi: wifi.unwrap_or_default(),
    }
}

fn gb(mb: u32) -> String {
    format!("{:.1}", mb as f64 / 1024.0)
}

/// In words, for the conversation.
pub fn say(v: &Vitals, what: Vital) -> String {
    let heat = || {
        let feels = match v.cpu {
            None => return "I cannot see how hot the laptop is.".to_string(),
            Some(..55) => "That is cool.",
            Some(55..75) => "That is normal.",
            Some(75..90) => "That is warm, as it gets under load.",
            Some(_) => "That is very hot. Give it some air.",
        };
        let mut s = format!("The processor is at {} °C. {feels}", v.cpu.unwrap_or_default());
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
        Vital::All => [heat(), load(), memory(), up()].join("\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        put("proc/meminfo", "MemTotal: 16000000 kB\nMemFree: 1 kB\nMemAvailable: 6000000 kB\n");
        put("proc/uptime", "7300.12 1.0\n");
        put("proc/net/wireless", "Inter-| sta\n face | tus\nwlan0: 0000   70.  -40.  -256        0\n");
        BEFORE.set((0, 0));
        let v = look(&d).await;
        assert_eq!((v.cpu, v.drive, v.gpu, v.load, v.signal, v.fans.as_slice(), v.up), (Some(71), Some(56), None, Some(20), Some(100), &[2450u32][..], 7300));
        let s = say(&v, Vital::Heat);
        assert!(s.starts_with("The processor is at 71 °C. That is normal.") && s.contains("Drive: 56 °C") && s.contains("Fan: 2450"), "{s}");
        assert_eq!(say(&v, Vital::Memory), "9.5 of 15.3 GB of memory are in use, 5.7 GB are free.");
        std::fs::remove_dir_all(d).unwrap();
        assert_eq!(strength("a\nb\nwlan0: 0000   40.  -70.  -256\n"), Some(60));
    }
}
