# Design notes

## Agent
One thread sleeps until the local socket, the reminder timer or D-Bus wakes it. Nothing polls.

- `intent.rs`, `timeparse.rs`: text to action. Phrases such as "lock" must match as a whole, so extra words never trigger an action by accident.
- `exec.rs`: the only code that acts on the laptop. No shell.
- `reminders.rs`: an append-only event log in `data/`, replayed at start. A reminder stays stored until its notification was accepted by the desktop.
- `daemon.rs`: a wall-clock `timerfd` that also wakes on clock changes and after resume.
- `paths.rs`: every written path derives from the folder the binary is in.

- `lan.rs`, `devices.rs`: the encrypted local-network listener and the list of trusted phones. See `protocol.md`.

The socket is readable by the owner only. Apps are started with the user's own environment, not the one from `env.sh`.

## Dependencies
| Crate | Why |
|---|---|
| tokio | event loop: socket, timer, signals, child processes on one thread |
| zbus | D-Bus for notifications with buttons and the screen lock; pure Rust, so the binary stays static |
| futures-lite | reads zbus's signal stream (zbus already includes it) |
| serde, serde_json | stored data, action log and socket protocol |
| jiff | time zones and daylight saving |
| libc | timerfd, flock, setsid, network addresses |
| snow (in `core/`) | the Noise protocol; the same code runs on the phone |
| qrcodegen | draws the pairing code; no dependencies |
| jni (in `phone/`) | lets the Android app call `core/` |
| zxing core (app) | reads the pairing QR code. One library without dependencies. Google's ready-made scanner was tried first and dropped: it brings a usage-reporting component into the app |

## The app
Kotlin with the platform's own widgets. All network and crypto code is the Rust library in `phone/`, reached through one
JSON-in, JSON-out function, so the simulated-phone tests in `agent/tests/` exercise what the app really runs.
It opens one short connection per command and keeps nothing running in the background.

## Portability check
Comparing `$HOME` before and after cannot say who changed a file while a browser is open. `verify-portable.sh`
runs the agent in a bubblewrap sandbox whose writes to `$HOME`, `/tmp`, `/var/tmp` and `/dev/shm` land in a private
layer, with the rest of the system read-only. Anything in that layer fails the check. It first plants a file to prove
that a stray write is caught. Actions run in dry-run mode, because a started app writes its own files to `$HOME`.
