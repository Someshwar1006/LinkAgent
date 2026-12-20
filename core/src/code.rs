//! The text inside the pairing QR code.
use crate::{hex, unhex, Error, Key};

#[derive(Debug, Clone, PartialEq)]
pub struct PairCode {
    pub laptop: Key,
    /// Works once and only for two minutes.
    pub secret: Key,
    pub port: u16,
    /// Where to try first. Discovery takes over when these change.
    pub addrs: Vec<String>,
}

impl PairCode {
    pub fn encode(&self) -> String {
        // Upper case keeps the QR code small: it fits the compact "alphanumeric" mode.
        format!("LINKAGENT:1:{}:{}:{}:{}", hex(&self.laptop), hex(&self.secret), self.port, self.addrs.join("/")).to_uppercase()
    }

    pub fn decode(s: &str) -> Result<PairCode, Error> {
        let bad = || Error::Format("That is not a LinkAgent pairing code.".into());
        let s = s.trim().to_lowercase();
        let f: Vec<&str> = s.split(':').collect();
        match f.as_slice() {
            ["linkagent", "1", key, secret, port, addrs] => Ok(PairCode {
                laptop: unhex(key).map_err(|_| bad())?,
                secret: unhex(secret).map_err(|_| bad())?,
                port: port.parse().map_err(|_| bad())?,
                addrs: addrs.split('/').filter(|a| a.parse::<std::net::Ipv4Addr>().is_ok()).map(String::from).collect(),
            }),
            ["linkagent", v, ..] if *v != "1" => Err(Error::Format("This pairing code needs a newer version of the app.".into())),
            _ => Err(bad()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let c = PairCode { laptop: [7; 32], secret: [9; 32], port: 47615, addrs: vec!["192.168.1.9".into(), "10.0.0.2".into()] };
        assert_eq!(PairCode::decode(&format!(" {}\n", c.encode())).unwrap(), c);
        for s in ["", "hello", "LINKAGENT:1:00:00:1:", "https://example.com"] {
            assert!(PairCode::decode(s).is_err(), "{s}");
        }
        assert!(PairCode::decode("LINKAGENT:2:x").unwrap_err().to_string().contains("newer"));
    }
}
