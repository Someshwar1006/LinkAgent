//! "Message from Asha." in a recorded voice, for the car and the headphones. A program of the owner's records the names of
//! the phone's contacts on this laptop, and the phone fetches them. The names go nowhere else.
use std::path::{Path, PathBuf};
use std::process::Stdio;

const DIR: &str = "data/voices";
/// What records them, if there is something. It gets a file with more names, and knows itself what is there already.
const MAKER: &str = "data/voice.sh";

/// The file with all of them: its name changes with what is in it.
pub fn look(root: &Path) -> Option<(String, u64)> {
    let l = std::fs::read_dir(root.join(DIR)).ok()?.flatten();
    l.filter_map(|f| Some((f.file_name().into_string().ok()?, f.metadata().ok()?.len()))).find(|(n, _)| known(root, n).is_some())
}

/// Only names that the maker gives.
pub fn known(root: &Path, name: &str) -> Option<PathBuf> {
    let id = name.strip_prefix("voices-")?.strip_suffix(".zip")?;
    (id.len() == 12 && id.bytes().all(|b| b.is_ascii_hexdigit())).then(|| root.join(DIR).join(name))
}

/// Records whoever is new. Ends at once if nobody is, or if the graphics card has something else to do.
pub async fn record(root: PathBuf, heard: Vec<String>) {
    let maker = root.join(MAKER);
    let list = root.join(DIR).join("heard.json");
    let ready = maker.exists() && std::fs::create_dir_all(root.join(DIR)).is_ok() && serde_json::to_vec(&heard).is_ok_and(|b| std::fs::write(&list, b).is_ok());
    if ready {
        let _ = tokio::process::Command::new("nice").arg(maker).arg(list).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_its_own_file_is_given_out() {
        let root = Path::new("/x");
        assert!(known(root, "voices-0123456789ab.zip").is_some());
        for bad in ["voices-0123.zip", "voices-../../../../a.zip", "heard.json", "voices-0123456789ab.zip/..", "voices-0123456789aZ.zip"] {
            assert!(known(root, bad).is_none(), "{bad}");
        }
        assert!(look(root).is_none());
    }
}
