//! This laptop's own key and the phones it trusts.
use linkagent_core::{device_id, generate, hex, random, unhex, Key, Pair};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub key: String,
    pub paired: String,
    /// This phone's password for the relay. Replaced when it pairs again.
    #[serde(default)]
    pub relay_token: String,
}

impl Device {
    /// How this phone appears in the log. Two phones may have the same name, so the name alone could let one answer
    /// a question that was put to the other.
    pub fn source(&self) -> String {
        format!("phone:{} ({})", self.name, self.id)
    }
}

pub struct Devices {
    file: PathBuf,
    pub own: Pair,
    pub list: Vec<Device>,
}

/// Written beside the target and renamed, so a power cut leaves the old or the new file, never half of one.
pub fn replace(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("new");
    let mut f = OpenOptions::new().create(true).truncate(true).write(true).mode(0o600).open(&tmp)?;
    f.write_all(data)?;
    f.sync_data()?;
    fs::rename(tmp, path)
}

impl Devices {
    pub fn load(dir: &Path) -> io::Result<Devices> {
        let key_file = dir.join("identity.key");
        let own = match fs::read_to_string(&key_file) {
            Ok(s) => {
                let (a, b) = s.trim().split_once(' ').ok_or_else(|| io::Error::other("data/identity.key is damaged"))?;
                Pair { private: unhex(a).map_err(io::Error::other)?, public: unhex(b).map_err(io::Error::other)? }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let p = generate().map_err(io::Error::other)?;
                replace(&key_file, format!("{} {}\n", hex(&p.private), hex(&p.public)).as_bytes())?;
                p
            }
            Err(e) => return Err(e),
        };
        let file = dir.join("devices.json");
        let list: Vec<Device> = match fs::read(&file) {
            Ok(b) => serde_json::from_slice(&b)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        let mut d = Devices { file, own, list };
        if d.list.iter().any(|x| x.relay_token.is_empty()) {
            d.list.iter_mut().filter(|x| x.relay_token.is_empty()).for_each(|x| x.relay_token = hex(&random()));
            d.save()?;
        }
        Ok(d)
    }

    fn save(&self) -> io::Result<()> {
        replace(&self.file, &serde_json::to_vec_pretty(&self.list)?)
    }

    pub fn find(&self, key: &Key) -> Option<&Device> {
        let k = hex(key);
        self.list.iter().find(|d| d.key == k)
    }

    pub fn add(&mut self, key: &Key, name: &str) -> io::Result<Device> {
        // Names end up in logs and on screen.
        let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
        let d = Device {
            id: device_id(key),
            name: if name.trim().is_empty() { "Phone".into() } else { name.trim().into() },
            key: hex(key),
            relay_token: hex(&random()),
            paired: jiff::Zoned::now().strftime("%Y-%m-%d %H:%M").to_string(),
        };
        self.list.retain(|x| x.key != d.key);
        self.list.push(d.clone());
        self.save()?;
        Ok(d)
    }

    pub fn revoke(&mut self, which: &str) -> io::Result<Result<Device, String>> {
        let w = which.to_lowercase();
        let hits: Vec<&Device> =
            self.list.iter().filter(|d| (w.len() >= 4 && d.id.starts_with(&w)) || d.name.to_lowercase() == w).collect();
        let d = match hits.as_slice() {
            [d] => (*d).clone(),
            [] => return Ok(Err("No paired device has that id or name. See: ./linkagent devices".into())),
            _ => return Ok(Err("More than one device has that name. Use the id from: ./linkagent devices".into())),
        };
        self.list.retain(|x| x.key != d.key);
        self.save()?;
        Ok(Ok(d))
    }
}
