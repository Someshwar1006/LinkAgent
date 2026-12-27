# Design notes

## Agent
One thread sleeps until the local socket, a timer or D-Bus wakes it. Only the look at battery, disk and heat repeats.

- `intent.rs`, `timeparse.rs`: text to action. Phrases such as "lock" must match as a whole, so extra words never trigger an action by accident.
- `ways.rs` and `ways.txt`: about 500 other ways to say what `intent.rs` knows, one pattern each: "let neha know that ...",
  "i cant see anything on the screen", "turn it off and on again". A sentence has to fit a pattern as a whole. Those that
  `intent.rs` would take for something else ("start my hotspot") are asked first, the others only if it does not know the
  sentence. Its test spells out every pattern, about 1,700 sentences, and checks that each leads where it says.
- `messy.rs`: only for sentences that `intent.rs` does not know. Each word is put right towards the words that commands are made
  of; a swapped letter or a slip to the next key counts less than a wrong letter. About 700 ordinary words are never changed,
  so "clock" does not become "lock". The result must again be a whole command. If it cannot be put right again, the agent asks.
- `daily.rs`, `asks.rs`, `looks.rs`, `programs.rs`, `plan.rs`, `seek.rs` (all in `core/`): more sentences, about questions and calls,
  messages, single programs, requests with several steps, and files by what one remembers of them.
- `pieces.rs`, `steps.rs`: several commands in one message, and running steps one after the other with a report of each.
- `tools.rs` (in `core/`): the 41 tools of the small AI, each turned into a sentence for the parser. `ear.rs` runs that AI.
- `hands.rs`: the reading programs that the large AI may use. `hunt.rs` finds files on both devices.
- `works.rs`, `mcp.rs`: what other programs report about their work, builds and scripts that are at work, where Claude Code is
  (from its logs), and LinkAgent as tools for AI agents.
- `vitals.rs`: temperatures, fans, memory, and which programs keep the laptop busy.
- `alerts.rs`: looks at battery, disk and heat every two minutes, and says each trouble once.
- `chat.rs`: the conversation in `data/chat.jsonl`. `bus.rs` is the widget's way to it, on the user's own session bus.
- `jobs.rs`: downloads and copies. KDE's list of them comes from the widget; own downloads are run by curl. Also what
  somebody waits for: a program by its pidfd, a session of Claude Code by the end of its log.
- `mirror.rs`: the phone's notifications, its apps in the menu, and scrcpy windows.
- `nobody.rs`: when nobody has been at the laptop for so long that the lights go out by themselves.
- `touched.rs`: whether somebody pressed or moved something, so that only this ends "lights out".
- `lights.rs`, `keyboard.rs`: the lights of keyboard and mouse. `beacon.rs` decides what the dark keyboard shows in "lights out": progress,
  heat on the number pad, signals. Nothing blinks or moves often, because the keyboard stores every change in memory that wears out.
- `exec.rs`: the only code that acts on the laptop. No shell.
- `reminders.rs`: an append-only event log in `data/`, replayed at start. A reminder stays stored until its notification was accepted by the desktop.
- `desktop.rs`: brightness, media, battery, clipboard, screenshots and power, through the desktop's D-Bus services.
- `games.rs`: reads the lists that Steam, Heroic and Lutris keep, and starts games through them. Never writes there.
- `ai.rs`: Gemini, for a sentence nobody else understood. It may look something up first, a few times at most. A step of its answer is
  either a sentence that goes back through `intent.rs`, or a folder sort. Anything else throws the whole plan away.
- `files.rs`: the folder sort. Which files move where is fixed before the question is asked, so what runs is what was shown.
- `transfer.rs`: files to and from phones, in parts, local network only.
- `daemon.rs`: a wall-clock `timerfd` that also wakes on clock changes and after resume.
- `paths.rs`: every written path derives from the folder the binary is in.

- `lan.rs`, `devices.rs`: the encrypted local-network listener and the list of trusted phones. See `protocol.md`.
- `relay.rs`: the one connection to the relay, only while a phone is paired.
- `sound.rs`: live sound. The decoder is a second process of the same program, so a crash there ends only the sound.

A crash anywhere else would stop the agent, because the binary is built without unwinding to stay small. So everything
that reads what others send is tested with random and damaged input, and refuses numbers that a sum could not hold.

The socket is readable by the owner only. Apps are started with the user's own environment, not the one from `env.sh`.

## Dependencies
| Crate | Why |
|---|---|
| tokio | event loop: socket, timer, signals, child processes on one thread |
| zbus | D-Bus for notifications with buttons and the screen lock; pure Rust, so the binary stays static. No call waits longer than five seconds |
| futures-lite | reads zbus's signal stream (zbus already includes it) |
| serde, serde_json | stored data, action log and socket protocol |
| jiff | time zones and daylight saving |
| libc | timerfd, flock, setsid, network addresses |
| tokio-rustls | HTTPS for the AI request; the WebSocket library already includes it |
| snow (in `core/`) | the Noise protocol; the same code runs on the phone |
| opus-decoder | decodes the phone's sound; pure Rust without unsafe code, so the binary needs no C library. Small and young: tested here with sound from the reference encoder and with 200,000 damaged packets. Version 0.1.1 crashes on one kind of damaged packet, so it runs in a process of its own (`sound.rs`) |
| qrcodegen | draws the pairing code; no dependencies |
| jni (in `phone/`) | lets the Android app call `core/` |
| zxing core (app) | reads the pairing QR code. One library without dependencies. Google's ready-made scanner was tried first and dropped: it brings a usage-reporting component into the app |

## The app
Kotlin with Jetpack Compose. `Look.kt` has the colours, the dots and the landscape, `Screens.kt` the pages. `ScreensTest.kt` draws
every page on the computer, into `android/app/build/screens`. `Motion.kt` has the animations, `Talk.kt` the conversation, `Link.kt` the
connection page and `Sound.kt` the Soundbridge. `Drive.kt` speaks up in the car, and `CarPage.kt` is its page. `Kernel.kt` shows the kernel log that `kernel.rs` reads. All network and crypto code is the Rust library in `phone/`, reached through one
JSON-in, JSON-out function, so the simulated-phone tests in `agent/tests/` exercise what the app really runs.
While it is open it keeps one connection for news. In the background it only runs while something is going on, such as a
download you watch or shared sound.

## Portability check
Comparing `$HOME` before and after cannot say who changed a file while a browser is open. `verify-portable.sh`
runs the agent in a bubblewrap sandbox whose writes to `$HOME`, `/tmp`, `/var/tmp` and `/dev/shm` land in a private
layer, with the rest of the system read-only. Anything in that layer fails the check. It first plants a file to prove
that a stray write is caught. Actions run in dry-run mode, because a started app writes its own files to `$HOME`.
