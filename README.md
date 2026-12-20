# LinkAgent

A small laptop agent that obeys plain commands, and (from milestone 2) an Android companion.
Everything lives in this folder.

## Status

Milestone 3: the laptop agent, and an Android app that pairs with it and sends commands on the same Wi-Fi,
or from anywhere through a small relay that you host for free. Synced reminders, games, calls and audio come in later milestones. There is no AI yet.

## Build and run

```bash
tools/build.sh
```

The first build downloads Rust (about 0.9 GB) into `.toolchain/`. Then:

```bash
./linkagent start
```

```bash
./linkagent do "remind me in 10 minutes to stretch"
```

| Say this after `./linkagent do` | What happens |
|---|---|
| `"remind me in an hour to take the food out"` | one reminder |
| `"remind me every weekday 8am to stand up"` | a repeating one |
| `"reminders"`, `"cancel the food reminder"` | list, cancel |
| `"open firefox"` | starts the app; if two match it asks which |
| `"volume up"`, `"volume 40"`, `"mute"` | sound |
| `"lock"` | locks the screen |

Also: `./linkagent remind "in 1h" "text"`, `status`, `logs`, `stop`, `help`.
`LINKAGENT_DRY_RUN=1 ./linkagent do "lock"` shows what would happen without doing it.

## The phone app

Build it (the first line needs about 5 GB in `.toolchain/` and accepts Google's Android SDK licence):

```bash
tools/android-setup.sh
```

```bash
tools/build-app.sh
```

Turn on USB debugging on the phone, connect it, and install:

```bash
tools/adb.sh install -r bin/linkagent.apk
```

If the laptop has a firewall, it must let your home network in. For ufw, with your own network's address range:

```bash
sudo ufw allow from 192.168.1.0/24 to any port 47615 proto tcp comment LinkAgent
```

This is a system setting outside the folder, so the agent never does it for you. Undo it with
`sudo ufw delete allow from 192.168.1.0/24 to any port 47615 proto tcp`.

Then pair: run the next command and scan the code with the app.

```bash
./linkagent pair
```

`./linkagent devices` lists paired phones and `./linkagent revoke <name or id>` removes one at once.
To use another port, put `{"lan_port": 12345}` in `data/config.json` and restart the agent.

## Away from home

The laptop opens no port to the internet. Both devices call a small relay instead, which passes on sealed messages it
cannot read. It runs on your own free Cloudflare account (no card needed). Create one at
https://dash.cloudflare.com/sign-up, then:

```bash
tools/relay-deploy.sh
```

A browser opens once to sign in. The script makes the keys, uploads the relay and writes `data/relay.json`. Then restart
the agent, and open the app once on your home Wi-Fi so that it learns about the relay.

- `./linkagent status` shows whether the relay is connected.
- A command sent while the laptop is off waits up to 10 minutes. After that it is void, even if the laptop starts later.
  Change this with `{"command_ttl": 300}` (seconds, at most 3600) in `data/config.json`.
- `./linkagent tell "dinner is ready"` shows a message on the phone. If the app is closed, a push wakes it. The push is
  empty; the text comes sealed through the relay.
- Push goes through Google Play Services. Without it, messages show when you open the app.
- To remove the relay: `. ./env.sh; cd relay; node_modules/.bin/wrangler delete`, then delete `data/relay.json`.

## Is it safe?

- Phone and laptop only talk after pairing, and everything between them is encrypted end to end. Somebody on your
  Wi-Fi can see that the two talk, but not what they say, and cannot replay a recorded command.
- The pairing code works once and for two minutes. Anyone who photographs it in that time could pair instead of you;
  the laptop shows a notification for every pairing.
- With no phone paired, the laptop does not listen on the network at all. It ignores addresses outside the local network.
- The relay sees which devices talk, when, and how much. It cannot read, change or invent a message, and a message it
  sends twice runs once.
- There is no way to run shell commands.
- **Lost phone:** run `./linkagent revoke` on the laptop, or use "Remove a lost phone" in the app on another paired phone.
  The lost phone could do the same to your other phones, so be quick. Until then, whoever can unlock the phone can use the app.

Details are in `docs/protocol.md`.

## How times are read

- `at 5` means the next 5 o'clock, morning or evening. `tomorrow at 5` means 17:00, `tomorrow at 9` means 09:00.
- A day without a time means 09:00, `tonight` means 20:00. The reply always shows the exact time chosen.
- A one-time reminder is a fixed moment. A repeating one follows the clock on the wall.
- If the laptop was off or asleep, the reminder shows as "Missed" once it is back.

## Remove everything

```bash
./linkagent stop
```

Then delete this folder. Nothing else was written.
To only free the space used for building, delete `.toolchain/` and `target/`; the agent keeps running.

## Checks

- `tools/build.sh test` runs the unit tests and builds.
- `tools/test-relay.sh` runs the relay on this machine and tests the whole way through it (needs `tools/relay-setup.sh` once).
- `tools/verify-portable.sh` proves the agent writes nothing outside this folder.
- `tools/measure.sh` reports size, start time, memory and idle CPU.

## Known limits

- Reminders ring only while the agent runs. It does not start at login yet.
- Steam games, brightness, media keys and the choose-one prompt come in milestone 5.
- A change of time zone moves repeating reminders only after their next ring or a restart (milestone 4).
- The laptop cannot receive commands while it sleeps. They run if it wakes within 10 minutes, otherwise they expire.
- `./linkagent tell` needs the relay, and a message still waiting for it is lost if the agent stops first.
- Reminders made from the phone ring on the laptop only, until milestone 4.
