# Protocol and threat model

## Pairing
1. `linkagent pair` shows `LINKAGENT:1:<laptop public key>:<secret>:<port>:<addresses>` as a QR code. The secret is 32 random
   bytes, works once, and expires after two minutes or five wrong attempts.
2. The phone connects and runs `Noise_XKpsk3_25519_ChaChaPoly_SHA256`. It knows the laptop's key from the code, sends its own
   key encrypted, and proves with the secret that it saw the code.
3. Each side stores the other's public key. The laptop shows a desktop notification.

## Commands
Every command is a new TCP connection: one mode byte, then frames with a two-byte length. The handshake is
`Noise_XK_25519_ChaChaPoly_SHA256` with the stored keys, then JSON messages inside encrypted frames.
Keys are fresh for each connection, so a recording is useless later. The laptop looks the phone up for every message, so
revoking works in the middle of a connection. If an answer is lost after sending, the app says so and does not resend.

Every command has a random id. The laptop writes it to `data/seen.jsonl` before acting and keeps it for 26 hours, which is
longer than any message stays valid. A known id never runs again: the laptop logs it as rejected and repeats the first
answer. So the app can safely try the relay with the same id when a direct answer got lost.

## Through the relay
The other device may be offline, so there is no handshake. Each message is sealed on its own with
`Noise_K_25519_ChaChaPoly_SHA256`: only the paired laptop can open it, and only the paired phone can have made it. Inside is
the sender's clock, a lifetime and the message. The laptop refuses a command that is
- older than its lifetime, or than `command_ttl` in the laptop's own settings (10 minutes),
- dated more than two minutes in the future, or
- already seen.

Each refusal is logged, and the phone is told. The relay also deletes a message when its lifetime ends.
This kind of sealing has no forward secrecy: somebody who recorded the relay's traffic and later steals a device's private
key can read those old messages. Direct connections do not have this weakness.

How it runs: one Cloudflare Worker with one small database per laptop. The laptop holds a WebSocket and says `ping` once a
minute, which the relay answers without waking up. The phone makes ordinary HTTPS requests. The laptop needs the relay key
to open its room. Each phone has its own random password, given to it over an encrypted connection; the relay stores only
its hash and gets the laptop's current list of phones on every connection, so a revoked phone is locked out there too.

Push: when no request from the phone is open, the relay sends an empty Web Push through Google. It has high priority, so it
arrives while the phone sleeps. Google learns that this phone got a push from this relay and when, nothing else.

## Reminders
The laptop's list is the reference. It goes to every phone whenever it changes, with a number that only grows, so an old
list never replaces a newer one. It also names what rang in the last day and was not dismissed: if the laptop rings first
and its new list overtakes the phone's own alarm, the phone still rings.

A phone sends changes (add, cancel, done, snooze), each with an id, and keeps applying them locally until a list that
includes them arrives. They do no harm late, so they may wait a day where a command may wait ten minutes. A repeat, a
late copy of a cancelled reminder, or one whose time has passed adds nothing. Both sides derive the same id for a
snoozed reminder, so it is never doubled. The laptop checks every field that a phone sends.

## Finding each other
The app tries the last address that worked, then looks for `LinkAgent-<id>` over mDNS. The id is the start of the laptop's
public key. Avahi adds the laptop's host name to its answers, as it does for everything it announces.

## Who can do what
| Attacker | Can | Cannot |
|---|---|---|
| On your Wi-Fi | see that the devices talk, when and how much; block it; see the laptop's id and host name over mDNS | read or change commands, replay them, pair without the code |
| Runs the relay, or broke into it | see which devices talk, when, how much and from which address; delay or drop messages; send empty pushes | read, change or invent messages; make a command run twice or late |
| Saw the pairing code within two minutes | pair their own phone, which shows on the desktop and in `devices` | use the code after you did |
| Has your unlocked phone | send every command the app can | use it after `revoke`, from the laptop or another phone; run a shell |
| Has a copy of the laptop's folder | pretend to be the laptop, read reminders and logs | control a laptop |
| Other programs running as you on the laptop | everything the agent can, because they are you | |

Ten failed attempts from one address within a minute and that address is ignored for a minute. At most eight connections at once.
The phone's private key is encrypted with a key held in Android's keystore and is excluded from backups.

## Questions, clipboard and files

- A `result` may carry `ask`: an id, options and a time limit (5 minutes). The phone answers with `pick`. Only the phone
  that was asked, or the laptop itself, can answer, and only once. One option means "really do this?".
- `clip` sets the laptop's clipboard, up to 30 000 bytes. The text is never written to the log.
- `put` sends one part of a file (45 000 bytes) at offset `at`; the first part creates it, the last one gives it its name.
  Only the last part of the name is used. `pong` lists files offered to that phone, `get` fetches a part and `drop` ends
  the offer. An offer lasts an hour. All four are refused when they come through the relay.

## Ringing

- `ringing` says that something rings on the phone, `quiet` that it ended. On the local network the laptop holds back its
  answer for up to 15 seconds until somebody presses Stop or Snooze; the phone asks again while it rings. Through the
  relay the decision comes as an `act` message, which wakes the phone. An `act` counts once per id and lasts two minutes.
- `act` can say stop, snooze, find, mute or unmute, and nothing else.
- News from the phone (`ringing`, `quiet`, `said`) is never answered through the relay, so it causes no extra pushes.
- A `ringing` has a kind: `alarm`, `call` for an incoming call, or `talking` once it was answered. For calls, `act` can
  also say answer, reject (or hang up) and hush. The laptop only sends these for a call that the phone has reported.

## Live sound

- `sound` starts it on a direct connection, and is refused through the relay. After "ok" the phone only sends sound: each
  encrypted frame is a zero byte and one Opus packet (20 ms, 48 kHz). Any other first byte means the phone ended it.
- The laptop only speaks again to say why it stops. One stream at a time. Five seconds without a frame end it, and the
  phone gives up on a connection that acknowledges nothing for five seconds.
- `act` can say listen, which only shows a question on the phone, and unlisten.
- The laptop waits for three packets (60 ms) before it plays, fills short gaps, and skips ahead when more than ten wait.
  With the buffers of both devices that should make roughly 0.2 seconds of delay. This is an estimate, not a measurement.
