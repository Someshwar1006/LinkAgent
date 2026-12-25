//! The live screen, with a pretended picture.
mod common;
use common::*;
use linkagent_core::client::Conn;
use linkagent_core::ToPhone;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

fn piece(s: &mut UnixStream) -> (u8, Vec<u8>) {
    let mut h = [0u8; 5];
    s.read_exact(&mut h).unwrap();
    let mut b = vec![0; u32::from_be_bytes([h[1], h[2], h[3], h[4]]) as usize];
    s.read_exact(&mut b).unwrap();
    (h[0], b)
}

fn shown(s: &mut UnixStream) -> (Vec<String>, String) {
    loop {
        if let (1, b) = piece(s) {
            let ToPhone::Live { screens, shown, asking: false, .. } = serde_json::from_slice(&b).unwrap() else { panic!() };
            return (screens, shown);
        }
    }
}

#[test]
fn shows_the_screen_and_takes_the_mouse() {
    let l = Laptop::start("live");
    let (key, code) = l.paired("Note");
    let open = || Conn::open(connect(code.port), &key.private, &code.laptop).unwrap();
    let start = |picture: bool| {
        let c = open();
        let (ours, theirs) = UnixStream::pair().unwrap();
        ours.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        (ours, std::thread::spawn(move || c.view("v", "", picture, theirs)))
    };
    let (mut s, t) = start(true);
    assert_eq!(shown(&mut s), (vec!["Laptop".into(), "Monitor".into()], "Laptop".into()));
    // Pictures come whole, also those that are larger than one frame of the connection.
    let sizes: Vec<usize> = (0..3).map(|_| piece(&mut s)).map(|(k, b)| if k == 0 { b.len() } else { 0 }).collect();
    assert_eq!(sizes, [900, 150_000, 900]);
    s.write_all(b"{\"t\":\"to\",\"x\":0.5,\"y\":0.25}\n{\"t\":\"button\",\"n\":1,\"down\":true}\nnonsense\n{\"t\":\"screen\",\"name\":\"Monitor\"}\n").unwrap();
    assert_eq!(shown(&mut s).1, "Monitor");
    s.write_all(b"{\"t\":\"end\"}\n").unwrap();
    assert!(t.join().unwrap().is_ok());

    // Only the mouse: no picture comes, and the app closing its end is enough.
    let (mut s, t) = start(false);
    assert_eq!(shown(&mut s).1, "Laptop");
    s.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
    assert!(s.read(&mut [0]).is_err());
    drop(s);
    assert!(t.join().unwrap().is_ok());

    // A phone that was removed is out at the next touch.
    let (mut s, t) = start(false);
    shown(&mut s);
    let id = l.cli(&["devices"]).split_whitespace().next().unwrap().to_string();
    l.cli(&["revoke", &id]);
    s.write_all(b"{\"t\":\"by\",\"x\":3,\"y\":3}\n").unwrap();
    assert_eq!(t.join().unwrap().unwrap().as_deref(), Some("This phone was removed."));
    assert!(l.log().contains("live screen"));
}
