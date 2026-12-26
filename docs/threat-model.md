# Who can do what

What LinkAgent protects: control of the laptop, your reminders, clipboard and files, and the few things the laptop can ask
of the phone. How it works in detail is in `protocol.md`.

## Somebody on your Wi-Fi

**Can**
- see that the two devices talk, when, how much, and the laptop's id and host name, which it announces so that the app
  finds it
- block or slow down the direct connection. The app then uses the relay, if you have one
- connect to the laptop's port, and be refused

**Cannot**
- read or change anything, or play a recorded command back
- pretend to be the laptop or the phone, because each knows the other's key from pairing
- pair, without seeing the code on the laptop's screen
- guess: ten failed attempts and an address is ignored for a minute, five wrong pairing attempts cancel the code

With no phone paired there is no open port at all. Failed attempts are logged, at most 60 a minute, so nobody can fill the
disk that way.

## The relay: Cloudflare, or somebody who broke into your account there

**Can**
- see which device sends when, how much, and from which internet address
- hold messages back or drop them, and send the phone empty wake-ups

**Cannot**
- read, change or invent a message
- make a command run twice, or later than 10 minutes after it was sent. Changes to reminders may arrive up to a day late
- stop a reminder: both devices ring from their own copy
- reach the laptop or the phone in any other way

Somebody who only knows the relay's address, which anyone who watches your network connection can see, is refused. They can
use up its free requests for the day, though, and then commands from outside stop working until the next day. It cannot
cost you money: the free plan has no card.

## Google

Learns when the relay wakes your phone, and nothing about why. If you turn on the AI, Gemini gets the sentences that
the laptop did not understand itself: never file names, contents, screenshots or the clipboard.

## Somebody with your phone

**Locked:** they can see reminders and messages on the lock screen, if your phone shows notifications there, and press
their buttons. Commands need the unlocked phone.

**Unlocked,** they can do what you can do in the app:
- run every command on the laptop, also those that ask first, because the question comes to the phone
- read the laptop's clipboard and, on the same network, browse and fetch your own files and drives. Hidden files, such as keys and
  the browser's data, and LinkAgent's own folder are out of reach
- control the laptop's screen, mouse and keyboard on the same network, after you allowed that once at the laptop. **With that they can
  do anything you can,** so keep "Lock with fingerprint" on in the app
- read what the laptop made of your messages: who wrote, sums of money, parcels
- remove your other phones
- see pictures of the laptop's screen, unless "Lock with fingerprint" is on in the app

Without the live screen they cannot run a shell or any other program that is not an installed app: that does not exist in
LinkAgent, and there is no setting that turns it on.

**What to do:** `./linkagent revoke <name>` on the laptop, or "Remove a lost phone" in the app on another phone. It works at
once, in the middle of a connection as well, and the relay locks the phone out too. Its copy of your reminders disappears when
it next connects.

## Other apps on the phone

They can open LinkAgent, or offer it a file through "Share". Nothing is sent before you agree on the screen. They cannot
read its key, which is encrypted with a key that Android keeps, and is left out of backups.

## Somebody who sees the pairing code

Within two minutes, and before you scan it, they could pair their own phone. The laptop shows a notification for every
pairing, and `./linkagent devices` lists all phones.

## Somebody with a copy of this folder

This is the one to take seriously: an old backup, a synchronised folder, or the laptop itself if its disk is not encrypted.
The folder holds the laptop's private key and its passwords for the relay. With those, they

- can read your reminders, the log, received files and the Gemini key
- can pretend to be the laptop: receive what the phone sends, show reminders and messages on it, make it ring, stop its alarms
- **can send the laptop commands through the relay as if they were your phone.** Messages that wait in the relay prove their
  sender with a method that also works backwards for whoever has the receiver's key. They still get no shell, no files and no
  answers, and direct connections do not have this weakness
- can read relay messages to the laptop that they recorded earlier

They cannot use the phone's microphone or read anything on it: the phone asks its owner first.

**So treat a copy like a password.** If one got away, replace every key. Stop the agent and delete the old keys:

```bash
./linkagent stop
```

```bash
rm -f data/identity.key data/devices.json keys/relay.env
```

If you use the relay, make new keys for it:

```bash
tools/relay-deploy.sh
```

Then start the agent, pair every phone again, and replace the Gemini key at https://aistudio.google.com/api-keys.

## Somebody who controls the laptop

Any program that runs as you on the laptop can do everything the agent can, because to the system it is you. Other
accounts on the laptop cannot open the agent's files or its local socket.

On the phone such an attacker can do what the laptop can: ring it, set it to vibrate, stop alarms, answer or end a call
that rings, show text, and offer files. The phone asks before it takes a file or sends any sound. If you allowed "Text from the laptop", it can also send SMS, which cost money.
The laptop has no command for reading the phone's location, and a call only starts with a tap on the phone. It does get what you switch on in the app: notifications with their text, and new
photos. With USB debugging allowed for this laptop, which phone apps in windows need, such an attacker can do anything on the phone.
Switch it off in Android's developer options if you do not use it.

"Phone apps without the cable" also keeps Android's wireless debugging on while the phone is on the laptop's Wi-Fi. Android
then accepts only computers whose key was allowed on the phone before.

**Your messages:** `data/inbox.json` holds the words of the last three days, readable for programs that run as you. "forget all my
messages" empties it, and switching off "Notifications on the laptop" ends it.

## The AI

Your messages, mails and notifications are never given to Gemini. The small models, for long chats and for sentences the rules do not
know, run on this laptop alone.

To answer a question Gemini may look something up: the state of the laptop, files by name, and what a few reading programs say (`ls`,
`find`, `df`, `cat`, `grep`, `git log` and the like). They run without a shell and without internet, cannot change anything, see no hidden
files and nothing of LinkAgent's keys, and lines that look like a password are left out. What they say goes to Google. After it has read
something, no step runs without your yes, because a file could hold words meant for the AI.

Its answer is treated like text from a stranger. It can only pick from what the agent can already do, plus sorting loose files into
subfolders. What is easy to put right again, such as the volume, happens at once. For the rest you see the list first and
nothing happens before you say yes. If one step is not allowed, the whole answer is
thrown away.

## What was checked

- Wrong keys, repeated, late and altered messages, wrong pairing secrets, removed phones, and strangers: tests in `core/` and
  `agent/tests/`.
- Random and damaged input for everything that reads what others send. This found three crashes in December 2026: a reminder
  "in 99999999999 days", now refused; a damaged sound packet, which now ends only the sound; and a damaged repeating
  reminder, which the phone and the laptop now ignore.
- Known security problems in the libraries: none on 24 December 2026, in 320 packages of `Cargo.lock` and
  `relay/package-lock.json` and the app's two libraries, looked up at https://osv.dev. `zvariant`, a part of the D-Bus
  library, is marked as moved: its code now lives in zbus 6.

Nobody else has reviewed this. It is a careful hobby project, not an audited product.
