# Protocol

What each kind of attacker can and cannot do is in `threat-model.md`.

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
This kind of sealing is weaker than a live connection in two ways, both known properties of the Noise K pattern. Somebody
who recorded the relay's traffic and later steals the receiver's private key can read those old messages (no forward secrecy).
And whoever has the laptop's private key can also make messages to the laptop that seem to come from the phone.
Direct connections have neither weakness.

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

## Limits against abuse
Ten failed attempts from one address within a minute and that address is ignored for a minute. At most eight connections at once,
and at most 60 log lines a minute about failures. A sentence may have 2,000 characters.
The phone's private key is encrypted with a key held in Android's keystore and is excluded from backups.

## Questions, clipboard and files

- A `result` may carry `ask`: an id, options and a time limit (5 minutes). The phone answers with `pick`. Only the phone
  that was asked, or the laptop itself, can answer, and only once. One option means "really do this?".
- `clip` sets the laptop's clipboard, up to 30 000 bytes. The text is never written to the log.
- `put` sends one part of a file (45 000 bytes) at offset `at`; the first part creates it, the last one gives it its name.
  Only the last part of the name is used. `pong` lists files offered to that phone, `get` fetches a part and `drop` ends
  the offer. An offer lasts an hour. All four are refused when they come through the relay.
- `pull` asks for a file by its path. After `flow` the file runs over that connection in encrypted parts, from the byte the phone
  already has. `linkagent:app` instead of a path is the newest app. `folder` lists what is in one, nothing hidden.

## Ringing

- `ringing` says that something rings on the phone, `quiet` that it ended. On the local network the laptop holds back its
  answer for up to 15 seconds until somebody presses Stop or Snooze; the phone asks again while it rings. Through the
  relay the decision comes as an `act` message, which wakes the phone. An `act` counts once per id and lasts two minutes.
- `act` can also say find, mute, unmute, reply, dismiss, spoton, spotoff, quieton, quietoff, text (an SMS that was approved on the
  laptop), link (a page to go on with) and dial. The last two only show a notification: opening it takes a tap.
- News from the phone (`ringing`, `quiet`, `said`) is never answered through the relay, so it causes no extra pushes.
- A `ringing` has a kind: `alarm`, `call` for an incoming call, or `talking` once it was answered. For calls, `act` can
  also say answer, reject (or hang up) and hush. The laptop only sends these for a call that the phone has reported.

## The conversation

- `do` with `chat` puts the sentence into the conversation, and everything about it shows on every device. `chat` asks for what is new
  since a number that only grows, and can wait for it, so the laptop never has to call the phone. The answer also holds the running
  jobs, what other programs reported, and the laptop's volume, brightness, battery and temperatures.
- `job` pauses, resumes or cancels one. `picture` fetches a part of a screen picture that is in the conversation.

## The phone on the laptop

- `note` is a notification of the phone, `gone` says that it left. The answers `reply` and `dismiss` come with the next
  `chat`. The laptop keeps notifications in memory only.
- `apps` is the list of the phone's apps with their icons, in parts. Nothing changes until the last part is there.
- `put` with the kind "photo" is a new picture, which lands in `data/received/photos` without a question. The app no longer sends these.
- `hear` is live sound in the other direction: after "ok" the laptop sends its sound as plain samples, on the local network only.

## Lists, wallpaper and Bluetooth sound

- `lists` brings entries that changed, and is answered with the laptop's from number `from` on, in parts. Each entry has the time of its
  last change, and the newer one wins. Deleted entries stay as a mark for 60 days, so they do not come back.
- `chat` names the laptop's wallpaper as `paper-<hash>.jpg`, and `picture` fetches it like any other.
- `tune` asks the laptop to connect to the phone as a Bluetooth speaker, or to end that. The sound itself is Bluetooth's own.
- `install` asks the laptop to put its version of the app on the phone over wireless debugging. Local network only. If it cannot,
  the app asks Android itself.
- `view` opens the live screen: the laptop sends H.264 pictures, the phone sends touches and keys. Local network only.

## Live sound

- `sound` starts it on a direct connection, and is refused through the relay. After "ok" the phone only sends sound: each
  encrypted frame is a zero byte and one Opus packet (20 ms, 48 kHz). Any other first byte means the phone ended it.
- The laptop only speaks again to say why it stops. One stream at a time. Five seconds without a frame end it, and the
  phone gives up on a connection that acknowledges nothing for five seconds.
- The agent hands each packet to a second process of the same program, which decodes it. If a damaged packet crashes the
  decoder, only the sound ends.
- `act` can say listen, which only shows a question on the phone, and unlisten.
- The laptop waits for three packets (60 ms) before it plays, fills short gaps, and skips ahead when more than ten wait.
  With the buffers of both devices that should make roughly 0.2 seconds of delay. This is an estimate, not a measurement.
