//! The folder is on a drive that loses its power while the laptop goes on, and comes back later.
mod common;
use common::*;
use std::process::Command;

/// Runs itself again in a place of its own, where it may put drives in and take them out.
#[test]
fn goes_on_without_its_drive() {
    if std::env::var_os("INSIDE").is_none() {
        let me = std::env::current_exe().unwrap();
        let r = Command::new("unshare").args(["-Urm", "--propagation", "private"]).arg(me).args(["--exact", "goes_on_without_its_drive", "--nocapture"]).env("INSIDE", "1").output();
        let r = match r {
            Ok(r) if String::from_utf8_lossy(&r.stderr).starts_with("unshare:") => return eprintln!("skipped: no private mounts here"),
            Err(e) => return eprintln!("skipped: {e}"),
            Ok(r) => r,
        };
        let said = String::from_utf8_lossy(&r.stdout).into_owned() + &String::from_utf8_lossy(&r.stderr);
        assert!(r.status.success() && said.contains("1 passed"), "{said}");
        return;
    }
    let sh = |c: &str, a: &[&std::path::Path]| {
        let r = Command::new(c.split(' ').next().unwrap()).args(c.split(' ').skip(1)).args(a).output().unwrap();
        assert!(r.status.success(), "{c}: {}", String::from_utf8_lossy(&r.stderr));
    };
    // The folder is what is on the "drive", seen at another place. While that is away, the place is not there either.
    let l = Laptop::folder("drive");
    let place = l.home.with_file_name("drive-place");
    let _ = std::fs::remove_dir_all(&place);
    std::fs::create_dir_all(&place).unwrap();
    let on = place.join("stick");
    std::fs::create_dir(&on).unwrap();
    sh("mount --bind", &[&l.home, &on]);
    let cli = |args: &[&str]| {
        let r = Command::new(on.join("linkagent")).args(args).env_remove("LINKAGENT_HOME").env("LINKAGENT_DRY_RUN", "1").output().unwrap();
        String::from_utf8_lossy(&r.stdout).into_owned() + &String::from_utf8_lossy(&r.stderr)
    };
    let said = cli(&["start"]);
    let pid: u32 = said.trim().rsplit(' ').next().and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("{said}"));
    // Nothing of it is on the drive: not the program, not where it stands.
    let of = |f: &str| std::fs::read_link(format!("/proc/{pid}/{f}")).unwrap().to_string_lossy().into_owned();
    assert!(of("exe").starts_with("/memfd:"), "{}", of("exe"));
    assert_eq!(of("cwd"), "/");
    assert_eq!(std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap(), "linkagent\n");
    assert!(cli(&["remind", "in 3s", "before"]).contains("Reminder set"));

    sh("umount -l", &[&on]);
    std::fs::remove_dir(&on).unwrap();
    // The reminder rings meanwhile, and what comes of it cannot be saved.
    std::thread::sleep(std::time::Duration::from_secs(5));
    assert!(std::path::Path::new(&format!("/proc/{pid}")).exists(), "it goes on");
    let read = |f: &str| std::fs::read_to_string(l.home.join(f)).unwrap_or_default();
    assert!(!read("logs/actions.jsonl").contains("fired"));

    std::fs::create_dir(&on).unwrap();
    sh("mount --bind", &[&l.home, &on]);
    // The same agent answers again, with everything written down.
    until("reached again", || cli(&["status"]).contains(&format!("pid {pid}")));
    until("saved", || read("logs/actions.jsonl").contains("fired"));
    until("noticed", || read("logs/actions.jsonl").contains("the drive is back"));
    assert!(read("data/chat.jsonl").contains("The drive that LinkAgent lives on is gone"));
    assert!(cli(&["reminders"]).contains("No reminders"), "{}", cli(&["reminders"]));
    // And there is still only one.
    assert!(cli(&["start"]).contains("Already running"));
    assert!(cli(&["stop"]).contains("Stopped"));
    until("ended", || !std::path::Path::new(&format!("/proc/{pid}")).exists());
    sh("umount", &[&on]);
    std::fs::remove_dir_all(place).unwrap();
}
