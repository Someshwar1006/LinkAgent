//! The one thing LinkAgent can put outside its folder, and only after a yes: a file that starts it at login.
use crate::agent::Reply;
use crate::paths::Paths;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

fn file() -> io::Result<PathBuf> {
    let set = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let dir = set("XDG_CONFIG_HOME").or_else(|| set("HOME").map(|h| h.join(".config")));
    Ok(dir.ok_or(io::Error::other("HOME is not set"))?.join("autostart/linkagent.desktop"))
}

/// The folder may be on a drive that appears a moment after login, so this waits for it for up to two minutes.
fn entry(root: &Path) -> Result<String, String> {
    let bin = root.join("linkagent").to_str().map(String::from).ok_or("The folder's path is not valid text.")?;
    if bin.contains(['"', '\'', '`', '$', '\\', '\n', '%']) {
        return Err(format!("Cannot do this for a folder with quotes, $, %, ` or \\ in its path: {bin}"));
    }
    // No shell variables: desktops and systemd each have their own idea of how to escape a $ here.
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName=LinkAgent\nComment=Reminders and phone link\nExec=timeout 120 /bin/sh -c \"until [ -x '{bin}' ]; do sleep 1; done; exec '{bin}' start\"\nTerminal=false\nNoDisplay=true\n"
    ))
}

pub fn yes(question: &str) -> io::Result<bool> {
    print!("{question} [y/N] ");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    Ok(matches!(line.trim().to_lowercase().as_str(), "y" | "yes"))
}

pub fn install(paths: Paths) -> io::Result<Reply> {
    let f = file()?;
    let text = match entry(&paths.root) {
        Ok(t) => t,
        Err(msg) => return Ok(Reply { ask: None, ok: false, msg }),
    };
    if std::fs::read_to_string(&f).is_ok_and(|old| old == text) {
        return Ok(Reply { ask: None, ok: true, msg: format!("Already installed: {}", f.display()) });
    }
    println!("This writes one file outside the LinkAgent folder:\n\n  {}\n", f.display());
    for l in text.lines() {
        println!("    {l}");
    }
    println!("\nIt starts LinkAgent when you log in. Undo it with: ./linkagent remove-autostart\n");
    if !yes("Write it?")? {
        return Ok(Reply { ask: None, ok: false, msg: "Nothing was written.".into() });
    }
    std::fs::create_dir_all(f.parent().unwrap())?;
    std::fs::write(&f, text)?;
    Ok(Reply { ask: None, ok: true, msg: format!("Written: {}", f.display()) })
}

/// Deletes only that one file, so it needs no question.
pub fn remove() -> io::Result<Reply> {
    let f = file()?;
    match std::fs::remove_file(&f) {
        Ok(()) => Ok(Reply { ask: None, ok: true, msg: format!("Deleted: {}", f.display()) }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            Ok(Reply { ask: None, ok: true, msg: "Autostart is not installed.".into() })
        }
        Err(e) => Err(e),
    }
}
