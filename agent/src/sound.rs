//! Plays live sound from a phone. The packets are decoded in a process of its own: a decoder is the most intricate
//! thing here that reads what a phone sends, and if a damaged packet makes it crash, only the sound ends.
//! PipeWire's own pw-cat then plays it. Nothing is stored.
use crate::exec::user_env;
use opus_decoder::OpusDecoder;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd};
use std::process::{ExitCode, Stdio};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc;
use tokio::time::timeout;

const RATE: u32 = 48_000;
/// Packets collected before playing starts, against uneven arrival. The phone sends one every 20 ms.
const START: usize = 3;
/// More than this waiting means the sound lags behind, so the oldest are skipped.
const MOST: usize = 10;
/// Gaps up to this many packets are filled in. After that it waits for sound again.
const FILL: u32 = 10;
/// With its length in front a packet still fits what a pipe takes completely or not at all. Real ones are far smaller.
const MAX_PACKET: usize = libc::PIPE_BUF - 2;
/// Packets in a row that the decoder does not take before it counts as stuck. About five seconds.
const STUCK: u32 = 250;

pub struct Player {
    decoder: Child,
    packets: Option<ChildStdin>,
    /// None in a dry run.
    speaker: Option<Child>,
    refused: u32,
}

/// Starts pw-cat. Also returns the end of the pipe that takes the sound.
fn pw_cat(channels: u8) -> Result<(Child, Stdio), String> {
    let n = channels.to_string();
    let mut c = std::process::Command::new("pw-cat");
    c.args(["--playback", "--raw", "--rate", "48000", "--format", "s16", "--latency", "20ms", "--channels", &n, "-"]);
    c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    user_env(&mut c);
    let no = |e: io::Error| format!("Could not start pw-cat, which belongs to PipeWire: {e}");
    let mut c = Command::from(c).kill_on_drop(true).spawn().map_err(no)?;
    let to = c.stdin.take().ok_or("pw-cat takes no sound.")?;
    // About 40 ms. The default would hold half a second.
    // SAFETY: only sets the size of a pipe that we own.
    unsafe { libc::fcntl(to.as_raw_fd(), libc::F_SETPIPE_SZ, 4096 * channels as i32) };
    Ok((c, to.try_into().map_err(no)?))
}

impl Player {
    pub fn start(channels: u8, dry: bool) -> Result<Player, String> {
        if !matches!(channels, 1 | 2) {
            return Err("That kind of sound cannot be played.".into());
        }
        let (speaker, out) = if dry { (None, Stdio::null()) } else { pw_cat(channels).map(|(c, out)| (Some(c), out))? };
        // This very program, even if its file was replaced by a newer one meanwhile.
        let mut c = Command::new("/proc/self/exe");
        c.args(["decode-sound", &channels.to_string()]).stdin(Stdio::piped()).stdout(out).kill_on_drop(true);
        let mut decoder = c.spawn().map_err(|e| format!("Could not start the decoder: {e}"))?;
        Ok(Player { packets: decoder.stdin.take(), decoder, speaker, refused: 0 })
    }

    /// Returns false when nothing can be played any more. A packet that there is no room for is dropped, because late
    /// sound is of no use.
    pub async fn play(&mut self, packet: &[u8]) -> bool {
        let Some(to) = self.packets.as_mut().filter(|_| packet.len() <= MAX_PACKET) else { return true };
        let mut b = (packet.len() as u16).to_be_bytes().to_vec();
        b.extend_from_slice(packet);
        match timeout(Duration::from_millis(20), to.write(&b)).await {
            Ok(r) => {
                self.refused = 0;
                r.is_ok()
            }
            Err(_) => {
                self.refused += 1;
                self.refused < STUCK
            }
        }
    }

    pub async fn finish(mut self) {
        // First, so that it is silent at once.
        if let Some(c) = &mut self.speaker {
            let _ = c.kill().await;
        }
        drop(self.packets.take());
        if timeout(Duration::from_secs(1), self.decoder.wait()).await.is_err() {
            let _ = self.decoder.kill().await;
        }
    }
}

/// The name of the output that stands for the phone's headphones.
const PHONE: &str = "linkagent_phone";
/// 20 ms of stereo.
const PIECE: usize = RATE as usize / 50 * 4;
const CONFIGURED: &str = "default.configured.audio.sink";

/// The laptop's own sound, on its way to the phone. While this exists there is an output called "Phone headphones" that
/// everything plays to, so the speakers are silent and the volume keys work as always. The output belongs to the pw-cat
/// started here: if anything goes wrong it vanishes, and the sound is back where it was.
pub struct Tap {
    child: Option<Child>,
    pieces: mpsc::Receiver<Vec<u8>>,
    /// The output the user had chosen.
    before: Option<String>,
}

/// Gives the laptop its own output back.
fn back_to(before: &Option<String>) -> Vec<String> {
    match before {
        Some(name) => vec!["0".into(), CONFIGURED.into(), serde_json::json!({"name": name}).to_string(), "Spa:String:JSON".into()],
        None => vec!["-d".into(), "0".into(), CONFIGURED.into()],
    }
}

impl Drop for Tap {
    /// Also when the agent stops in the middle.
    fn drop(&mut self) {
        if self.child.take().is_none() {
            return;
        }
        let mut c = std::process::Command::new("pw-metadata");
        c.args(back_to(&self.before)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        user_env(&mut c);
        if let Ok(mut c) = c.spawn() {
            std::thread::spawn(move || c.wait());
        }
    }
}

async fn metadata(args: &[&str]) -> Option<String> {
    let mut c = std::process::Command::new("pw-metadata");
    c.args(args).stdin(Stdio::null()).stderr(Stdio::null());
    user_env(&mut c);
    let out = timeout(Duration::from_secs(2), Command::from(c).kill_on_drop(true).output()).await.ok()?.ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The name in a line like: key:'default.configured.audio.sink' value:'{"name":"alsa_output.x"}' type:'...'
fn sink_name(text: &str) -> Option<String> {
    let v = text.lines().find(|l| l.contains(CONFIGURED))?.split_once("value:'")?.1.split_once("' type:")?.0;
    serde_json::from_str::<serde_json::Value>(v).ok()?["name"].as_str().map(String::from)
}

async fn choose(name: &str) {
    metadata(&["0", CONFIGURED, &serde_json::json!({"name": name}).to_string(), "Spa:String:JSON"]).await;
}

impl Tap {
    pub async fn start(dry: bool) -> Result<Tap, String> {
        let (tx, pieces) = mpsc::channel(8);
        if dry {
            tokio::task::spawn_local(async move {
                for n in 0u8.. {
                    let _ = tx.try_send(vec![n; PIECE]);
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    if tx.is_closed() {
                        break;
                    }
                }
            });
            return Ok(Tap { child: None, pieces, before: None });
        }
        let mut c = std::process::Command::new("pw-cat");
        // Target 0: never the microphone, which is what a recording would otherwise get.
        c.args(["--record", "--raw", "--rate", "48000", "--format", "s16", "--channels", "2", "--latency", "20ms", "--target", "0"]);
        c.args(["-P", &format!("{{ media.class=Audio/Sink node.name={PHONE} node.description=\"Phone headphones\" node.virtual=true }}"), "-"]);
        c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        user_env(&mut c);
        let no = |e: io::Error| format!("Could not start pw-cat, which belongs to PipeWire: {e}");
        let mut child = Command::from(c).kill_on_drop(true).spawn().map_err(no)?;
        let mut from = child.stdout.take().ok_or("pw-cat gives no sound.")?;
        let before = metadata(&["0", CONFIGURED]).await.as_deref().and_then(sink_name).filter(|n| n != PHONE);
        choose(PHONE).await;
        tokio::task::spawn_local(async move {
            let (mut b, mut n, mut silent) = (vec![0u8; PIECE], 0, 0u32);
            loop {
                match timeout(Duration::from_secs(1), from.read(&mut b[n..])).await {
                    // Nothing plays at all. A sign of life, so that the phone knows the connection is fine.
                    Err(_) => {
                        let _ = tx.try_send(Vec::new());
                        if tx.is_closed() {
                            return;
                        }
                        continue;
                    }
                    Ok(Ok(k)) if k > 0 => n += k,
                    _ => return,
                }
                if n < PIECE {
                    continue;
                }
                n = 0;
                silent = if b.iter().all(|x| *x == 0) { silent + 1 } else { 0 };
                // Silence is not worth the phone's battery.
                let piece = match silent {
                    0..50 => b.clone(),
                    s if s % 50 == 0 => Vec::new(),
                    _ => continue,
                };
                // If the Wi-Fi cannot keep up, this piece is left out.
                if matches!(tx.try_send(piece), Err(mpsc::error::TrySendError::Closed(_))) {
                    return;
                }
            }
        });
        Ok(Tap { child: Some(child), pieces, before })
    }

    /// The next 20 ms, or nothing as a sign of life. None when there is no more.
    pub async fn next(&mut self) -> Option<Vec<u8>> {
        self.pieces.recv().await
    }

    pub async fn finish(mut self) {
        let Some(mut c) = self.child.take() else { return };
        let _ = c.kill().await;
        let args = back_to(&self.before);
        metadata(&args.iter().map(String::as_str).collect::<Vec<_>>()).await;
    }
}

/// The process that `Player` starts: packets come in, each after its length, and sound goes out.
pub fn decode(channels: &str) -> ExitCode {
    // An ordinary exit instead of a crash with a memory dump. The agent sees that the pipe is closed.
    std::panic::set_hook(Box::new(|p| {
        let at = p.location().map(|l| format!(" ({}:{})", l.file(), l.line())).unwrap_or_default();
        eprintln!("sound: the decoder gave up on a damaged packet{at}");
        std::process::exit(1)
    }));
    let Some(channels) = channels.parse().ok().filter(|n| matches!(n, 1 | 2)) else { return ExitCode::FAILURE };
    let Ok(decoder) = OpusDecoder::new(RATE, channels) else { return ExitCode::FAILURE };
    // Not through io::stdout(), which would hold sound back.
    let Ok(out) = io::stdout().as_fd().try_clone_to_owned().map(File::from) else { return ExitCode::FAILURE };
    let (tx, rx) = sync_channel(50);
    // A thread of its own, because the speaker sets the pace of the other one.
    std::thread::spawn(move || {
        let mut from = io::stdin().lock();
        let mut n = [0; 2];
        while from.read_exact(&mut n).is_ok() {
            let mut p = vec![0; u16::from_be_bytes(n) as usize];
            if from.read_exact(&mut p).is_err() {
                break;
            }
            let _ = tx.try_send(p);
        }
    });
    let (played, filled) = play(rx, decoder, channels, out);
    if std::env::var_os("LINKAGENT_DRY_RUN").is_some_and(|v| v == "1") {
        eprintln!("[dry run] sound: {played} packets played, {filled} filled in");
    }
    ExitCode::SUCCESS
}

fn play(rx: Receiver<Vec<u8>>, mut decoder: OpusDecoder, channels: usize, mut out: impl Write) -> (u32, u32) {
    // The longest packet Opus allows is 120 ms.
    let mut pcm = vec![0i16; RATE as usize * 120 / 1000 * channels];
    let mut queue: VecDeque<Vec<u8>> = VecDeque::new();
    let (mut played, mut filled, mut gap, mut waiting) = (0, 0, 0, true);
    let mut length = RATE as usize / 50;
    loop {
        while let Ok(p) = rx.try_recv() {
            queue.push_back(p);
        }
        if waiting && queue.len() < START {
            match rx.recv() {
                Ok(p) => queue.push_back(p),
                Err(_) => return (played, filled),
            }
            continue;
        }
        waiting = false;
        if queue.len() > MOST {
            queue.drain(..queue.len() - START);
        }
        if queue.is_empty() {
            match rx.recv_timeout(Duration::from_millis(20)) {
                Ok(p) => queue.push_back(p),
                Err(RecvTimeoutError::Disconnected) => return (played, filled),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
        let n = match queue.pop_front().filter(|p| !p.is_empty()) {
            Some(p) => {
                gap = 0;
                match decoder.decode(&p, &mut pcm, false) {
                    Ok(n) => {
                        played += 1;
                        length = n;
                        n
                    }
                    // Damaged. As long a silence, so that the rest stays in time.
                    Err(_) => {
                        pcm.fill(0);
                        length
                    }
                }
            }
            None => {
                gap += 1;
                if gap > FILL {
                    waiting = true;
                    continue;
                }
                filled += 1;
                let end = length * channels;
                if decoder.decode(&[], &mut pcm[..end], false).is_err() {
                    pcm.fill(0);
                }
                length
            }
        };
        let bytes: Vec<u8> = pcm[..(n * channels).min(pcm.len())].iter().flat_map(|s| s.to_le_bytes()).collect();
        if out.write_all(&bytes).is_err() {
            // The speaker is gone, and this process with it. That is how the agent notices.
            return (played, filled);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_chosen_output() {
        let t = "Found \"default\" metadata 38\nupdate: id:0 key:'default.configured.audio.sink' value:'{\"name\":\"alsa_output.pci-0000_00_1f.3.analog-stereo\"}' type:'Spa:String:JSON'\n";
        assert_eq!(sink_name(t).as_deref(), Some("alsa_output.pci-0000_00_1f.3.analog-stereo"));
        assert_eq!(sink_name("Found \"default\" metadata 38\n"), None);
    }

    #[test]
    fn strange_packets_do_no_harm() {
        let (tx, rx) = sync_channel(5000);
        // Every first byte (mode, bandwidth, length) with several contents, and then silence as Opus has it.
        for toc in 0..=255u8 {
            for len in [0usize, 1, 2, 7, 60, 400] {
                let p = (0..len).map(|i| (i as u8).wrapping_mul(31) ^ toc);
                tx.send(std::iter::once(toc).chain(p).collect::<Vec<u8>>()).unwrap();
            }
        }
        drop(tx);
        // Skipping would hide most of them, so they are decoded directly as well.
        let mut d = OpusDecoder::new(RATE, 1).unwrap();
        let mut pcm = vec![0i16; 5760];
        for p in rx.iter() {
            if let Ok(n) = d.decode(&p, &mut pcm, false) {
                assert!(n <= 5760);
            }
        }
        let (tx, rx) = sync_channel(100);
        (0..START + 2).for_each(|_| tx.send(vec![0xf8, 0xff, 0xfe]).unwrap());
        drop(tx);
        let mut out = Vec::new();
        let (played, _) = play(rx, OpusDecoder::new(RATE, 1).unwrap(), 1, &mut out);
        assert!(played as usize == START + 2 && out.len() >= played as usize * 1920);
        assert!(out.iter().all(|b| *b == 0), "silence");
    }

    /// Real packets from the reference encoder, a 440 Hz tone: as music in stereo, and as speech.
    #[test]
    fn a_tone_stays_a_tone() {
        let files: [(&[u8], usize); 2] =
            [(include_bytes!("../tests/music.packets"), 2), (include_bytes!("../tests/voice.packets"), 1)];
        for (mut from, channels) in files {
            let mut d = OpusDecoder::new(RATE, channels).unwrap();
            let (mut pcm, mut left) = (vec![0i16; 5760 * channels], Vec::<i16>::new());
            while let Some((n, rest)) = from.split_first_chunk::<2>() {
                let (p, rest) = rest.split_at(u16::from_be_bytes(*n) as usize);
                let n = d.decode(p, &mut pcm, false).unwrap();
                left.extend(pcm[..n * channels].iter().step_by(channels));
                from = rest;
            }
            // The middle half second. A tone crosses zero upwards once per period.
            let mid = &left[12_000..36_000];
            let ups = mid.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
            assert!((215..=225).contains(&ups), "{ups} periods with {channels} channels");
            assert!(mid.iter().any(|s| *s > 2000), "loud enough");
        }
    }

    /// Slow, and only worth running for a new version of the decoder:
    /// cargo test --release -p linkagent --bin linkagent damaged -- --ignored --nocapture
    /// It may give up on a damaged packet (0.1.1 does, see tests/sound.rs), but it must never hang.
    #[test]
    #[ignore]
    fn damaged_packets() {
        std::panic::set_hook(Box::new(|_| {}));
        let real: [&[u8]; 2] = [include_bytes!("../tests/music.packets"), include_bytes!("../tests/voice.packets")];
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as usize
        };
        let (mut gave_up, mut slowest) = (0, Duration::ZERO);
        for channels in [1, 2] {
            let mut d = OpusDecoder::new(RATE, channels).unwrap();
            let mut pcm = vec![0i16; 5760 * channels];
            for round in 0..100_000 {
                let mut p: Vec<u8> = if round % 2 == 0 {
                    (0..next() % 300).map(|_| next() as u8).collect()
                } else {
                    let r = real[next() % 2];
                    let at = next() % (r.len() - 400);
                    r[at..at + 1 + next() % 399].to_vec()
                };
                if round % 3 == 0 && !p.is_empty() {
                    let i = next() % p.len();
                    p[i] ^= 1 << (next() % 8);
                }
                let t = std::time::Instant::now();
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| d.decode(&p, &mut pcm, false))) {
                    Ok(r) => assert!(r.unwrap_or(0) <= 5760),
                    Err(_) => {
                        gave_up += 1;
                        d = OpusDecoder::new(RATE, channels).unwrap();
                    }
                }
                slowest = slowest.max(t.elapsed());
            }
        }
        println!("gave up {gave_up} times in 200000, slowest packet {slowest:?}");
        assert!(slowest < Duration::from_secs(1));
    }
}
