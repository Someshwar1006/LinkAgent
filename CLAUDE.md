# Working on LinkAgent

LinkAgent joins a Linux laptop (KDE Plasma 6, Wayland) and an Android phone in one conversation. This file is for whoever continues
it, a person or an AI. Read it whole before the first change. What the program can do is in [README.md](README.md).

## The first hour

You need Linux on x86-64 with `bash`, `curl`, `unzip`, `git` and a C compiler (`cc`). For the widget Plasma 6, for phone apps in windows
`scrcpy` and `adb`. All other tools are downloaded into `.toolchain/`, inside this folder. Nothing is installed on the system.

```bash
git config core.hooksPath .githooks   # refuses commits with keys in them
tools/build.sh                        # the laptop program, bin/linkagent. The first time also gets Rust, about 0.9 GB
tools/dev/tests.sh                    # all laptop tests
LINKAGENT_DRY_RUN=1 ./linkagent do "volume 40"   # shows what it would do, and does nothing
```

For the phone app (about 5 GB of Android tools; the script accepts Google's SDK licence for you, so ask the owner first):

```bash
tools/android-setup.sh
tools/build-app.sh                    # bin/linkagent.apk
tools/adb.sh install -r bin/linkagent.apk
./linkagent start
./linkagent pair                      # scan the code with the app
```

The first app build makes a signing key in `keys/`. **Back `keys/` up somewhere else.** Without it no later version can replace the
installed app, and it can never be committed. A copy built with another key has to be uninstalled first.

## What is where

| Folder | What |
|---|---|
| `core/` | What both devices share: understanding sentences, encryption, messages. No access to the system |
| `agent/` | The laptop program. `daemon.rs` is its loop, `agent.rs` turns a sentence into an answer, `exec.rs` and `desktop.rs` act |
| `phone/` | The same `core/` as a library for the app (JSON in, JSON out) |
| `android/` | The app: Kotlin and Jetpack Compose |
| `widget/` | The Plasma widget in QML, and the entry for KDE's search bar |
| `relay/` | A small Cloudflare Worker for use away from home. It only sees sealed messages |
| `tools/` | Building, setup, and in `tools/dev/` everything for testing |
| `docs/` | `design.md` (each file's job), `protocol.md`, `threat-model.md`, `scenarios.md`, `phone-checks.md` (still to be tried by hand) |

Every source file says in its first lines what it is for: `head -3 agent/src/*.rs`.

Not in git, because it is private or can be made again: `data/` (chats, keys, paired phones), `keys/`, `.env.local` (AI keys), `models/`,
`logs/`, `run/`, `bin/`, `target/`, `.toolchain/`.

The car dashboard is an app of its own, CarDash, in the folder beside this one. LinkAgent tells it two things, both protected by the
shared signing key: that it is speaking in the car (`Drive.kt`), and that a chosen car connected (`Share.kt`).

## Rules that must hold

These come from the owner, some after bad experiences. Do not trade them for a feature.

1. **Payment apps always work.** The app never has an accessibility service, never draws over other apps, and is no device admin, VPN or
   keyboard. Google Pay blocks payments otherwise. `PayTest` fails if the manifest asks for one. Check the built app too:
   `aapt2 dump xmltree --file AndroidManifest.xml bin/linkagent.apk`.
2. **Rules before AI.** Sentences are understood by code, typos included. AI is only for what is left over: first the tiny local model, then
   Gemini if there is a key. A new sentence starts as a line in `core/tests/said.txt`, not as a prompt.
3. **Messages and mails stay on the two devices.** They are never sent to an AI service. `told()` in
   `agent.rs` lists what Gemini may hear about later in the conversation; everything else is only "something private".
4. **Ask before anything that costs something:** sending, closing, deleting, shutting down. A guess from a misspelt sentence asks too.
5. **Nothing by itself that annoys.** Keyboard and mouse lights only change on request. The exceptions are the progress bar and the heat colours in "lights out".
   They never blink: the keyboard stores every change in memory that wears out.
   Everything that happens by itself has a switch in `care.rs`.
6. **The widget stays small.** It never covers other widgets, and shows no renders, agents or commands. Downloads are fine.
7. **No shell.** `exec.rs` starts programs directly. What an AI says passes through the same parser as typed text, or through `hands.rs`:
   commands, texts and the trash. The user reads each of those word for word and says yes, and they run in a sandbox without root, hidden
   files, keys or LinkAgent itself. Once the AI has read the user's files it can open no web page in that turn.
8. **Light on resources.** The agent sleeps until something happens, and the app's animations rest when nobody looks.
9. **Plain words** in everything the user reads. Short sentences, no jargon.

## How to work

- **Understanding a sentence:** `intent.rs` (exact) → `ways.txt` (other ways to say it) → `daily.rs`, `asks.rs`, `looks.rs`, `programs.rs`,
  `plan.rs` → `messy.rs` (typos) → `ear.rs` (local AI) → `ai.rs` (Gemini). Put new ones as early as they fit.
  `tools/try-commands.sh` checks all known sentences without doing anything.
- **A new action on the laptop:** an `Action` or `Next` in the parser, the deed in `exec.rs` or `desktop.rs`, its answer in `agent.rs` or
  `daemon.rs`, a test in `agent/tests/`.
- **Something new for the app to show:** a field in `core/src/chat.rs` with `#[serde(default)]`, so that an older app or laptop still
  understands the rest. Then read it in `Talk.kt`.
- **A new version of the app:** raise `versionCode` and `versionName` in `android/app/build.gradle.kts` and add the news to `RELEASES` in
  `Guide.kt`. `CHANGELOG.md` is made from that. Paired phones are offered the new version.
- **A release for others:** commit, then `tools/release.sh` (about 10 minutes). It builds a fresh copy into `dist/`. The pictures in the README come from
  `tools/dev/pictures.sh`, with made-up data.
- **Style:** `rustfmt.toml` for Rust. Few comments, and those say why. Look at a neighbouring file first.
- **Commits:** small, one idea each, a sentence that says what changes for the user. Never with personal data: no real names, numbers,
  chats, addresses or device ids, also not in tests.

## Testing

| What | How |
|---|---|
| All laptop tests, side by side | `tools/dev/tests.sh`, or some of them: `tools/dev/tests.sh chat phone` |
| App tests | `tools/dev/gradle.sh :app:testDebugUnitTest --tests '*PayTest*' --tests '*SlideTest*' --tests '*FilmTest*'` |
| Pictures of the app's pages, without a phone | `SCREENS=now,controls tools/dev/screens.sh`, then look in `android/app/build/screens/` |
| The widget on an invisible desktop | `cargo build -p linkagent --target x86_64-unknown-linux-musl`, then `tools/dev/desktop.sh` |
| Sentences | `tools/try-commands.sh` |
| The relay on this laptop | `tools/test-relay.sh` |
| That nothing is written outside the folder | `tools/verify-portable.sh` |

Always look at the pictures after changing something visible. Things worth knowing:

- Test on the invisible desktop, never on the owner's: do not restart their `plasmashell`, change their volume, clipboard or windows, or make
  noise. A nested desktop needs its own XDG folders, or it changes the real one. `desktop.sh` takes care of that.
- Use `tools/adb.sh`, not plain `adb`: it has the key the phone knows. Never grant the app permissions over adb behind the owner's back.
- One `cargo` and one `gradle` can run at once, two of the same block each other. A few tests measure time and may fail on a busy computer;
  repeat those alone before believing them.
- The release build removes resources it thinks are unused. What is only found by name belongs in `res/raw/keep.xml`.
- Android never changes the sound of a notification channel that exists. Every sound therefore has a channel of its own.
- Instagram's messages, banking apps and paid video are black in phone windows. The apps do that, and it cannot be changed.
- The names for the car and headphones are recorded by `tools/names.py`, started through `data/voice.sh` (sets `SPEECH`, not in git). They are private and stay in `data/voices/`.
- Samsung phones freeze the app until battery use is set to "Unrestricted".
- `ai-chat.sh`, `tools/train/` and the summaries in `mind.rs` look for llama.cpp and a Python environment in `../Projects/`. That is how the
  first laptop is set up. Everything else works without them.

## What comes next

- Several phones and several laptops at once. Today many places take the first phone (`list.first()`).
- What only a real phone can show: `docs/phone-checks.md`.
- A voice assistant that runs on the laptop alone was discussed, not decided.

## Starting a session with an AI

Open this folder with Claude Code, which reads this file by itself. For another tool, point it here. A good first message:

> Read CLAUDE.md and docs/design.md. Build it and run the tests, and tell me in plain words whether everything works. Then I want: …

Good habits: one wish at a time, ask for a plan first when it is big, ask for a picture when it is visible, and commit after every step.
