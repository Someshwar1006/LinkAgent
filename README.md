# LinkAgent

A small laptop agent that obeys plain commands, and (from milestone 2) an Android companion.
Everything lives in this folder.

## Status

Milestone 1: the laptop agent on its own, driven from the command line. No phone, no network, no AI yet.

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
To only free the space used for building, delete `.toolchain/` and `agent/target/`; the agent keeps running.

## Checks

- `tools/build.sh test` runs the unit tests and builds.
- `tools/verify-portable.sh` proves the agent writes nothing outside this folder.
- `tools/measure.sh` reports size, start time, memory and idle CPU.

## Known limits

- Reminders ring only while the agent runs. It does not start at login yet.
- Steam games, brightness, media keys and the choose-one prompt come in milestone 5.
- A change of time zone moves repeating reminders only after their next ring or a restart (milestone 4).
- There is no shell access and no network code in the agent.
