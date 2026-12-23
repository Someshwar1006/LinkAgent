//! Plays live sound from a phone through PipeWire's own pw-cat. Nothing is stored.
use opus_decoder::OpusDecoder;
use std::collections::VecDeque;
use std::io::Write;
use std::os::fd::AsRawFd;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender};
use std::time::Duration;

const RATE: u32 = 48_000;
/// Packets collected before playing starts, against uneven arrival. The phone sends one every 20 ms.
const START: usize = 3;
/// More than this waiting means the sound lags behind, so the oldest are skipped.
const MOST: usize = 10;
/// Gaps up to this many packets are filled in. After that it waits for sound again.
const FILL: u32 = 10;

pub struct Player {
    packets: SyncSender<Vec<u8>>,
}

fn pw_cat(channels: u8) -> Result<Child, String> {
    let n = channels.to_string();
    let args = ["--playback", "--raw", "--rate", "48000", "--format", "s16", "--latency", "20ms", "--channels", &n, "-"];
    let c = Command::new("pw-cat").args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    let c = c.map_err(|e| format!("Could not start pw-cat, which belongs to PipeWire: {e}"))?;
    if let Some(p) = &c.stdin {
        // About 40 ms. The default would hold half a second.
        // SAFETY: only sets the size of a pipe that we own.
        unsafe { libc::fcntl(p.as_raw_fd(), libc::F_SETPIPE_SZ, 4096 * channels as i32) };
    }
    Ok(c)
}

impl Player {
    pub fn start(channels: u8, dry: bool) -> Result<Player, String> {
        let decoder = OpusDecoder::new(RATE, channels.into()).map_err(|_| "That kind of sound cannot be played.")?;
        let child = if dry { None } else { Some(pw_cat(channels)?) };
        let (packets, rx) = sync_channel(50);
        // A thread of its own, because decoding and the pipe set their own pace. It ends with the Player.
        std::thread::spawn(move || {
            let mut child = child;
            let out: Box<dyn Write> = match child.as_mut().and_then(|c| c.stdin.take()) {
                Some(p) => Box::new(p),
                None => Box::new(std::io::sink()),
            };
            let (played, filled) = play(rx, decoder, channels.into(), out);
            if let Some(mut c) = child {
                let _ = c.kill();
                let _ = c.wait();
            }
            if dry {
                println!("[dry run] sound: {played} packets played, {filled} filled in");
            }
        });
        Ok(Player { packets })
    }

    /// Dropped if the player cannot keep up; late sound is of no use.
    pub fn play(&self, packet: Vec<u8>) {
        let _ = self.packets.try_send(packet);
    }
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
            // pw-cat is gone. The packets still have to be taken until the phone is told.
            while rx.recv().is_ok() {}
            return (played, filled);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
