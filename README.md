<div align="center">

# LinkAgent

**Your Linux laptop and your Android phone in one chat. Typos and all.**

[**Download**](https://github.com/Someshwar1006/LinkAgent/releases/latest) · [What you can say](#what-you-can-say) · [Is it safe?](#is-it-safe) · [News](CHANGELOG.md)

<img src="docs/pictures/demo.gif" width="300" alt="The app: messages with typos, a download that fills up, and the laptop's page">

</div>

Write "plss tunr teh volme up" or "shut it down when thats done", on the phone or in a widget on the KDE desktop. LinkAgent
understands it, does it, and answers. Ordinary sentences are understood by plain code on your laptop, without any AI.

![Four pages of the app: the chat, the laptop, what is running, and the keyboard's lights](docs/pictures/app.png)

## What it does

| | |
|---|---|
| **Control the laptop from the phone** | downloads, music, volume, brightness, apps, games, files, its live screen, shutting down when a download is done |
| **Use the phone from the laptop** | its apps in windows of their own, messages and calls, one-time codes ready to paste, its camera as a webcam |
| **Share between both** | clipboard, files of any size, one pair of headphones, a video that goes on where you left it |
| **See from bed how far it is** | in "lights out" everything goes dark, and the keyboard itself becomes the progress bar |
| **In the car** | your laptop's news and your messages are read out when you press the next button |
| **For Claude and other AI agents** | they can show how far they are, ping your phone, and ask you something |

![The widget on the desktop, small and opened](docs/pictures/widget.png)

It works on the same Wi-Fi, or from anywhere through a small relay that you host yourself for free. No account, no ads, and what
the devices say to each other is encrypted. Messages and mails are never given to an AI service.

## Try it

You need Linux on x86-64 (the widget and some features need KDE Plasma 6 on Wayland) and a phone with Android 11 or newer.

1. Get `LinkAgent-…-linux-x86_64.tar.gz` from the [latest release](https://github.com/Someshwar1006/LinkAgent/releases/latest) and unpack it
   where it may stay. Everything lives in that folder.
2. In the folder, start it, and add the widget if you use KDE:

   ```bash
   ./linkagent start
   ```

   ```bash
   tools/widget.sh
   ```

3. On the phone, open `LinkAgent-….apk` from the same page. Android asks whether you want to install an app from outside the store.
4. Show the code on the laptop and scan it with the app. Both have to be on the same Wi-Fi:

   ```bash
   ./linkagent pair
   ```

If the phone does not find the laptop, a firewall is probably in the way: see [the phone app](#the-phone-app). To try it without
anything happening, put `LINKAGENT_DRY_RUN=1` in front of a command.

## How is it different from KDE Connect?

KDE Connect is older, better tested and runs on far more devices. If you want a dependable link between many of them, take that one. LinkAgent
is a conversation: you say what you want in your own words, it plans several steps, tells you when things are done, opens phone
apps as windows and lets AI agents reach you. Both can be installed side by side.

## Status

A young project by one person and an AI. It runs every day on one laptop (KDE Plasma 6, Wayland) and one Galaxy Note10 (Android 12), so
expect rough edges elsewhere, and please [tell me](https://github.com/Someshwar1006/LinkAgent/issues) about them. About 260 tests cover the
laptop side with a simulated phone; what still has to be seen on a real one is in `docs/phone-checks.md`.

**Want to change something, alone or with an AI?** Start with [CLAUDE.md](CLAUDE.md): setup, a map of the code, the rules, and testing.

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
| `"open firefox"`, `"open gta v"` | starts the app, or a game installed with Steam, Heroic or Lutris |
| `"volume up"`, `"volume 40"`, `"mute"` | sound |
| `"brightness 60"`, `"dimmer"` | screen brightness |
| `"pause"`, `"next song"`, `"what's playing"` | the music or video player |
| `"battery"`, `"disk space"`, `"what's running"` | tells you |
| `"take a screenshot"` | saves it in `data/screenshots/` |
| `"send my clipboard to my phone"` | copies the laptop's clipboard to the phone |
| `"send trip plan to my phone"` | finds the file in your folders and asks before sending |
| `"how's my download"`, `"pause the download"` | shows and controls downloads and file copies |
| `"shut down when the download is done"`, `"keep it on"` | plans it, or forgets it |
| `"download https://..."` | downloads a file |
| `"ping me when the render is done"`, `"tell me when claude is done"` | waits for a render, a build, a script, a program or Claude, then pings you |
| `"sleep when the render is done"` | the same, and then sleeps, restarts or shuts down, with a minute to stop it |
| `"ping me when my phone is charged"`, `"tell me when the laptop is at 80%"` | waits for the battery |
| `"show my screen"` | a picture of the screen in the conversation |
| `"find the camera logs I downloaded last Tuesday"` | finds a file by what you remember of it |
| `"find the latest pdf on my phone, send it to the laptop and open it"` | does one step after the other and reports each |
| `"text ravi I'm late"`, `"call mum"` | WhatsApp or SMS after a yes; asks where you want to speak |
| `"ping \"dinner is ready\""` | a notification on the other device |
| `"how hot is my laptop"`, `"why is my laptop slow"` | temperatures and fans, or what keeps it busy |
| `"is the build done"`, `"what is claude doing"` | work that runs, and what other agents reported |
| `"volume 40 and pause the music"` | several commands in one message |
| `"lock"` | locks the screen |
| `"sleep"`, `"shut down"`, `"restart"` | asks first |

**Typos are fine.** "plss tunr teh volme up", "hows my dowmalods" and "spotfy opn" all work, without any AI. If the guess
could cost you something, such as cancelling a download, it asks "Did you mean ...?" first.

If two apps match, it asks which one and remembers the answer. `"forget chrome"` makes it ask again.

Also: `./linkagent remind "in 1h" "text"`, `status`, `logs`, `stop`, `help`.
`LINKAGENT_DRY_RUN=1 ./linkagent do "lock"` shows what would happen without doing it. It refuses while the agent is running,
because the agent does everything for real.

## The widget on the desktop

```bash
tools/widget.sh
```

Then right-click the desktop, choose "Add or Manage Widgets", and add "LinkAgent". The card shows the last messages, how phone
and laptop are, running downloads, what your AI agents report, and the phone apps you use most. It opens to the whole
conversation and a page of controls where there is room, and never over other widgets. It also tells the agent about
downloads and copies, so **without the widget the agent only sees downloads that it started itself**. Chrome, Chromium and
Firefox report theirs once their "Plasma Integration" add-on is installed. `tools/widget.sh remove` takes it away again.

It brings an entry for KDE's search bar, too: type a command there as you would in the chat. It is found after the next login.

## What you can say

Everything here is understood by rules on the laptop, without AI, also with typos. `core/tests/said.txt` has more than 400
sentences with what each has to do, and `tools/try-commands.sh` checks all of them without touching anything. Some examples:

| About | For example |
|---|---|
| Sound and screen | "volume 130" (up to 150), "spotify volume 20", "its too bright", "next song", "skip 30 seconds" |
| Laptop | "lock it", "sleep in 30 min", "turn off the pc at 11pm", "close chrome", "how hot is my laptop", "is the internet working" |
| Finding | "find file resume", "google cheap flights", "play lofi beats", "open github.com", "translate good night to hindi" |
| Time | "set a timer for 5 minutes", "wake me up at 7", "remind me every monday to take out trash", "how many days until new year" |
| Sums | "15% of 2300", "20% off 1500", "5 miles in km" |
| Phone | "find my phone", "stop ringing", "how is my phone battery", "call mom", "text mom I'm late", "hotspot on", "laptop to phone" |
| Messages | "what did I miss", "did mom text", "who is waiting for a reply", "how much did I spend this week", "any parcels" |
| Files | "find my resume", "biggest download", "what files are in my downloads", "send the budget sheet to ravi" |
| Rules | "when I leave home, lock the laptop", "every day at 10pm volume 20", "my automations" |

Closing a window, sending a message, switching the laptop or its Wi-Fi off: those ask first.

## Your own rules

A command can start by itself: at a time, when the phone starts or stops charging or runs low, when headphones connect, when
the phone comes home or leaves, in a power cut, or when a game starts. Say it as a sentence: `when my headphones connect, play
music`. "my automations" lists them, "auto rule 2 off" pauses one and "delete automation 2" removes it. A time that passed while the laptop was off is skipped.

## What happens by itself

"what happens by itself" shows this list with a switch for each:

- **Power cut:** the screen gets darker, you hear how long the battery lasts, and the laptop sleeps before it is empty.
- **Hotspot:** when the laptop loses its Wi-Fi and the phone is near, the phone's hotspot steps in, and ends once the Wi-Fi is
  back. Big downloads wait meanwhile. The laptop must have been in that hotspot once, with its password, and the phone needs
  "Modify system settings" for LinkAgent. By hand: "hotspot on", "hotspot off", "hotspot auto off".
- **Codes:** a one-time code from the phone is copied on the laptop, ready to paste.
- **Phone battery:** almost empty or full is told on the laptop.
- **Games:** notifications stay quiet while one runs.
- **Lights out:** five minutes after the screensaver came, or would have come, the screens and lights go off if nobody has touched
  the laptop. The keyboard still shows how far things are. Films, calls and games keep it lit. "auto saver off" ends it.
- **Morning brief and nudges:** see the next section.

The conversation also tells you when the laptop's battery is low, its disk is almost full, or it has been very hot for some
minutes. To turn that off, put `{"alerts": false}` into `data/config.json` and restart the agent.

## What your messages are about

With "Notifications on the laptop" switched on, the laptop reads the phone's messages and mails as they arrive and answers
"what did I miss", "who is waiting for a reply", "how much did I spend this week" or "any parcels". A notification of a mail only
has its sender, subject and first lines.

- All of it is worked out on the laptop by rules. Nothing goes to an AI service or anywhere else.
- The words are kept for three days, sums of money for forty, in `data/inbox.json`. "forget all my messages" deletes them.
  One-time codes never get there.
- A small language model can shorten long chats, if there is one in `models/` and llama.cpp next to this folder. It runs on the
  processor for some seconds, uses no video memory and about 1 GB of ordinary memory, and leaves again.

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

A phone that is already paired needs no cable: when `tools/build-app.sh` made a newer app, the one on the phone offers to
update itself. Android asks once whether LinkAgent may install apps.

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

Your browser opens once to sign in and allow it. A new account also has to pick a name for its free `workers.dev`
address, which the script asks for. The script makes the keys, uploads the relay and writes `data/relay.json`. Then restart
the agent, and open the app once on your home Wi-Fi so that it learns about the relay.

- `./linkagent status` shows whether the relay is connected.
- A command sent while the laptop is off waits up to 10 minutes. After that it is void, even if the laptop starts later.
  Change this with `{"command_ttl": 300}` (seconds, at most 3600) in `data/config.json`.
- `./linkagent tell "dinner is ready"` shows a message on the phone. If the app is closed, a push wakes it. The push is
  empty; the text comes sealed through the relay.
- Push goes through Google Play Services. Without it, messages show when you open the app.
- To remove the relay: `. ./env.sh; cd relay; node_modules/.bin/wrangler delete`, then delete `data/relay.json`.

## Reminders on both devices

Make a reminder on either device. Both keep their own copy and ring from their own clock, so one that is off, asleep or
offline does not stop the other. "Done" or "Snooze" on one clears the other as soon as they can reach each other.

- The app understands "remind me ..." itself, so it works with no connection. "Reminders" in the app lists them; tap one
  to cancel it. "Not on the laptop yet" means it is still waiting for a connection.
- Without the relay, the two only exchange reminders while the app is open or a change is waiting, on the same Wi-Fi.
- If a device was off when a reminder was due, it shows it as "Missed" afterwards, unless you dismissed it elsewhere.
- Repeating reminders follow the laptop's time zone on both devices. One-time reminders are a fixed moment.
- After a restart, the phone must be unlocked once before reminders ring.

**Samsung phones** put apps to sleep to save battery, which can hold back pushes. In Settings, open Battery (or Battery and
device care, then Battery), Background usage limits, and add LinkAgent to "Never sleeping apps". Then, under Apps,
LinkAgent, Battery, choose "Unrestricted". Names differ a little between Android versions. Do not use "Force stop":
Android then cancels the app's alarms until you open it again.

## Files

- To the phone: `./linkagent send photo.jpg`, or say "send ... to my phone" on the phone. They land in its Download folder.
- To the laptop: "Send a file to the laptop" in the app's menu, or "Share" in any app. They land in `data/received/`.
- Files and folders of any size. A transfer that breaks off goes on where it stopped.
- "Files" in the app shows your folders and drives, and fetches or opens what you tap. Hidden files stay hidden.
- What the other side sends asks first. Nothing is overwritten, and both devices must be on the same network: the free relay
  is made for short messages, so files never go through it.

## On the other device

- **Go on there:** "continue on my phone" sends the video that plays in the laptop's browser, at the same second, or the address you
  copied. In the app, sharing a link offers "Go on there".
- **Ping:** `ping "back in 5"` shows the words as a real notification on the other device, also from the terminal with
  `./linkagent ping "back in 5"`. "ping me when the render is done" waits for the end of whatever is at work, also for Claude ("tell me when claude is done").
- **Copy and paste:** what you copy on the laptop is ready on the phone. The other way takes one tap, because Android lets no app
  read the clipboard in the background.
- **Texting:** "text mum I'm late" asks, then answers her last message in the same app, or opens WhatsApp on the phone with the
  words ready to send, or sends an SMS if she has no WhatsApp or you say "sms". In WhatsApp you tap Send yourself:
  an app that could do it for you needs Android's accessibility, and Google Pay and others then block payments.
- **Live screen:** the laptop's screen on the phone, with touch, keyboard, touchpad, slide remote and pen. KDE asks once at the
  laptop whether that is allowed. Same network only.

## AI, for what the rules do not know (optional)

Everything above works without AI. Other sentences go through two steps.

**1. A tiny AI on this laptop.** FunctionGemma, with 270 million weights, trained on LinkAgent's own 41 tools. It names a tool, that
becomes a plain sentence, and the rules have to understand it. So it can do nothing that you could not type, and nothing leaves
the laptop. It runs on the processor with about 350 MB of memory, only while it is needed. If it is not sure it asks "Did you mean
...?", or leaves the sentence to the second step. It is used as soon as `models/linkagent.gguf` is there:

```bash
tools/train/run.sh 50
```

That trains it for 50 minutes on a graphics card with 4 GB, from the base model in `models/functiongemma/base`, and then says how good
it is. `tools/train/sentences.txt` has the tools and the ways to ask for them; all names in it are invented. `{"ai":
{"near_on_card": true}}` in `data/config.json` runs it on the graphics card instead, where it takes 330 MB.

**2. Google's Gemini**, for questions and for what needs a plan, such as "organise my downloads folder by file type". Make a free key
at https://aistudio.google.com/api-keys, then run this and paste it:

```bash
tools/ai-key.sh
```

It checks the key with Google and keeps it in `.env.local`, readable only by you.

- It can only suggest steps the agent already knows, plus sorting the loose files of Downloads, Desktop, Documents, Pictures, Music
  or Videos into subfolders. Volume, music, opening an app and reminders happen at once. For anything else you see the list first,
  and nothing happens until you say yes. `./linkagent undo` puts sorted files back.
- Before it answers it may look: at the state of the laptop, for files, and with reading programs such as `ls`, `df`, `grep` or `git
  log`. They get no shell and no internet, and no hidden files or anything that looks like a password.
- **Your sentence and what it looked up go to Google**, so file names and the text of a file you ask about can be among it. On the free
  tier Google may use that to improve its products. Your messages, mails and notifications never go there.
- `./linkagent ai-usage` shows how often it was asked. Repeated sentences are answered from memory. If one model is overloaded, two
  others are tried.
- Settings go in `data/config.json`, for example `{"ai": {"model": "gemini-3.5-flash-lite", "per_minute": 8, "per_day": 200}}`.
  `{"ai": {"enabled": false}}` turns it off. Google shows your real limits at https://aistudio.google.com/rate-limit.

"Which AI are you" tells what is in use. To only chat with the local models in the terminal: `tools/ai-chat.sh`, or `tools/ai-chat.sh
gemma` for the tiny one.

## For Claude and other agents

Any program on this laptop can use LinkAgent. `docs/for-agents.md` is written for them; these are the usual ones:

```bash
./linkagent ping "The render is done"
```

```bash
./linkagent report --from "Claude" --task "Website" --progress 60 "Tests pass, now building"
```

```bash
./linkagent ask "Deploy now?" "Yes" "No"
```

The first pops up on the phone, the second keeps a line with a bar in the app and the widget, and the third waits for your answer. Claude
Code gets them as tools with one line:

```bash
claude mcp add --scope user linkagent -- "$PWD/linkagent" mcp
```

## The phone's alarms, and finding the phone

- **An alarm rings on the phone:** the laptop shows it with "Stop" and "Snooze". `./linkagent do "stop alarm"` and
  `"snooze"` work too. Turn this on once in the app's menu, "Alarms on the laptop": it needs Android's
  notification access, which covers all notifications. The app only looks at alarms.
- **"find my phone"** rings at full alarm volume for up to three minutes, also on silent. Stop it on either device. Only
  Do Not Disturb with alarms switched off, or turning off LinkAgent's notifications, keeps it quiet.
- **"mute my phone"** sets it to vibrate, "unmute my phone" back to ringing. Alarms are not affected.

"Find" and "mute" need the relay, because the laptop cannot call a phone by itself on the local network. Alarms work on
the same Wi-Fi without it.

| Clock app | Stop and Snooze from the laptop |
|---|---|
| LinkAgent's own reminders | always |
| Samsung Clock, Google Clock | not tried on a real phone yet |
| Others | if the alarm's notification has buttons called Stop, Dismiss or Snooze (English only) |

If a clock app offers no such button, Android lets nobody else stop its alarm. The app then turns the alarm volume down
as far as Android allows and tells you that you still have to stop it on the phone.

## The phone's notifications on the laptop

The other direction is quieter: what programs on the laptop announce is listed inside the app and never becomes a
notification of the phone.

Turn on "Notifications on the laptop" in the app's settings. They show on the desktop, where you can answer messages; closing
one there closes it on the phone. One-time codes get a "Copy" button. Neither the text nor the code is written to a log.

## Phone apps in windows on the laptop

They stand in the menu under "Phone", in the widget, and open with `open whatsapp`. Each gets its own window, while the
phone's own screen stays as it is. This uses scrcpy and Android's USB debugging:

1. On the phone, switch on "USB debugging" in the developer options, connect the cable, and allow this laptop.
2. To use it without the cable, run `./linkagent phone-apps wifi` once while it is connected, and then switch on "Phone apps
   without the cable" in the app's settings. Both must be on the same Wi-Fi, and Android asks once for each new network.

Banking apps and paid video show a black window; that is their choice. `./linkagent phone-apps remove` clears the menu.

**As a webcam:** `./linkagent webcam`, or "Phone camera" in the menu, shows the phone's camera in a window. For video calls it
needs a virtual camera, which only an administrator can add, once after each start of the laptop:

```bash
sudo modprobe v4l2loopback card_label="Phone camera" exclusive_caps=1
```

## Phone calls

Turn on "Calls on the laptop" in the app's settings once. The laptop then shows who is calling, with "Answer",
"Reject" and "Mute" (this call only), and "Hang up" while you talk. `./linkagent do "answer"` and `"hang up"` work too.

**The sound** cannot go through the app: Android gives the sound of a call to no ordinary app. There are two ways:

1. **Bluetooth, to talk through the laptop.** Pair the two in the app, on the Link page. When you call somebody from the laptop
   and choose to speak there, it acts as the phone's hands-free set until that call is over. All other calls stay on the phone.
2. **Without Bluetooth** the app tries to turn on the phone's speaker when you answer from the laptop. Some phones do not
   allow that, and it then says so.

**To call somebody:** "call mum" looks the name up in the phone's contacts and asks whether you want to speak on the phone or on the
laptop. "Call mum from the laptop" does not ask. The laptop needs the Bluetooth way for that.

Neither has been tried with a real phone yet. Details are in `docs/calls.md`. Calls you make on the phone do not show.
On the same Wi-Fi without the relay, also turn on "Alarms on the laptop": otherwise Android may freeze the app
during a long call and "Hang up" arrives late.

## Soundbridge: one pair of headphones for both

"Soundbridge" in the app has two directions. **Laptop to phone** plays the laptop's sound in the headphones of the phone, over the
Wi-Fi. **Phone to laptop** plays the phone's sound on the laptop, over Bluetooth. The page shows which way it flows and has a
volume for each. In the chat: "laptop to phone", "phone to laptop", "stop the soundbridge". Music on the laptop pauses during
a call and carries on afterwards.

## The laptop's kernel log

"Kernel log" on the Laptop page shows what `dmesg` would: problems first, or everything, with a search. Hold a line to copy it. Lines
of the firewall are left out and only counted. It is read from the journal, so your user has to be in the group `wheel`, `adm` or
`systemd-journal`. It works from far away too.

## In the car

Switch it on in the app's settings under "In the car". While the phone plays through your car over Bluetooth, LinkAgent speaks up
when the laptop has news or somebody writes to you: the music gets quieter, a soft knock, one sentence. Then the car's own buttons
answer for eight seconds. **Next** reads it out, **previous** or nothing leaves it for later, and the music goes on.

At first it only says who wrote, never what. Group chats and one-time codes stay silent, it waits until a call is over, and it
speaks up at most once a minute. The phone's own voice reads, without the internet if it has such a voice. Answering with "yeah" is
a switch of its own, because it needs the microphone for those seconds. "Try it here" plays all of it without a car.

It has not been tried in a real car yet. Android Auto may handle the buttons differently.

## The phone's sound on the laptop

**Over Bluetooth**, the usual way: pair the two once, and the laptop is a speaker for the phone. Android asks nothing. Switch it
in "Soundbridge", or say "phone to laptop" and "phone sound off".

**The phone keeps its sound unless you choose otherwise.** Android takes every paired laptop for a speaker and moves the music
there by itself; LinkAgent gives it back at once. Windows with phone apps are silent for the same reason, because with sound they
would take that of the whole phone. If the phone is silent, tap "Sound back to this phone" in Soundbridge.

**Over the Wi-Fi**, without Bluetooth: in the app's menu choose "Play this phone's sound on the laptop", then the microphone, or
music and videos. The app asks every time, and Android asks again before it hands over the sound of apps, with the same words
as for sharing the screen. While sound is live, both devices show a
notification with "Stop". `./linkagent do "listen to my phone"` asks the phone; somebody there has to say yes.

- **Same Wi-Fi only.** The free relay is made for short messages, so sound does not go through it. If the phone leaves
  the Wi-Fi, the sound stops within about five seconds and both devices say so. It does not start again by itself.
- Some apps do not allow their sound to be captured, and Android then sends silence. Phone calls cannot be captured.
- The phone goes on playing music and videos itself.
- Nothing is recorded. The laptop needs `pw-cat`, which belongs to PipeWire.

Not tried with a real phone yet.

## Start at login (optional)

```bash
./linkagent install-autostart
```

It shows the one file it writes outside the folder, asks first, and `./linkagent remove-autostart` deletes it.

## Is it safe?

- Phone and laptop only talk after pairing, and everything between them is encrypted end to end. Somebody on your
  Wi-Fi can see that the two talk, but not what they say, and cannot replay a recorded command.
- The pairing code works once and for two minutes. Anyone who photographs it in that time could pair instead of you;
  the laptop shows a notification for every pairing.
- With no phone paired, the laptop does not listen on the network at all. It ignores addresses outside the local network.
- The relay sees which devices talk, when, and how much. It cannot read, change or invent a message, and a message it
  sends twice runs once.
- Nobody can run shell commands through it, and no setting adds that. Shutting down, restarting, sleeping, sending files and
  whatever else cannot easily be put right again need a yes first, also when the AI suggests them. To answer a question the
  AI may look around with a few reading programs such as `ls`, `df` and `git status`, see "AI".
- **Lost phone:** run `./linkagent revoke` on the laptop, or use "Remove a lost phone" in the app on another paired phone.
  The lost phone could do the same to your other phones, so be quick. Until then, whoever can unlock the phone can use the app.
- **A copy of this folder is like a password.** It holds the laptop's keys, and whoever has them can send your laptop
  commands through the relay. If a copy got away, make new keys as `docs/threat-model.md` describes.

`docs/threat-model.md` goes through each kind of attacker, and `docs/protocol.md` has the technical details.

## Moving or copying the folder

Stop the agent, move or copy the folder, and start it there. Phones, reminders and settings come along. `.toolchain/` and
`target/` are only for building, so a copy can do without them.

Do not run two copies at once: both would show every reminder, and they would take the relay from each other. If you used
autostart, run `./linkagent remove-autostart` before and `./linkagent install-autostart` after moving.

### Built in one place, at home in another

LinkAgent may live on a fast drive while its source, tools and build files stay on a slow one. Its home then holds `bin`,
`data`, `logs`, `run`, `.env.local`, `models/linkagent.gguf`, `ai` (the program that runs the small AI) and a link called
`source` that leads to this folder. Here, links called `bin`, `data`, `logs`, `run` and `.env.local` lead back, so the
scripts in `tools/` build into its home. What `source` leads to stays as closed to the phone and to the AI as LinkAgent's
own folder. The entries of the phone apps in the menu follow at the next start.

## How times are read

- `at 5` means the next 5 o'clock, morning or evening. `tomorrow at 5` means 17:00, `tomorrow at 9` means 09:00.
- A day without a time means 09:00, `tonight` means 20:00. The reply always shows the exact time chosen.
- A one-time reminder is a fixed moment. A repeating one follows the clock on the wall.
- If the laptop was off or asleep, the reminder shows as "Missed" once it is back.

## Remove everything

```bash
./linkagent phone-apps remove
```

```bash
tools/widget.sh remove
```

```bash
./linkagent stop
```

If you used autostart, run `./linkagent remove-autostart`. If you use the relay, remove it from Cloudflare as described
under "Away from home". Then delete this folder. Outside it there were only
the widget, the menu entries of the phone apps, and the autostart file.

What you added yourself also goes by hand: the firewall rule (see "The phone app"), the app on the phone, the Bluetooth
pairing, and the Gemini key at https://aistudio.google.com/api-keys.

To only free the space used for building, delete `.toolchain/` and `target/`; the agent keeps running. The scripts in
`tools/` download what they need again.

## Checks

- `tools/build.sh test` runs the unit tests and builds.
- `tools/test-relay.sh` runs the relay on this machine and tests the whole way through it (needs `tools/relay-setup.sh` once).
- `tools/verify-portable.sh` proves the agent writes nothing outside this folder.
- `tools/measure.sh` reports size, start time, memory and idle CPU. `tools/measure.sh 3600` watches it for an hour.

## Known limits

- **Calls:** the sound of a call cannot go through the app, only over Bluetooth. See "Phone calls".
- **Alarms:** some clock apps let nobody else stop their alarm. See "The phone's alarms".
- **Wayland:** no program may see the screen or press keys in other windows by itself. So brightness, clipboard and
  screenshots go through KDE's own services and need KDE Plasma, and the agent opens apps but does not operate them.
- **Phone apps while the phone is locked:** Android 12 shows nothing of them. They open once it is unlocked.
- If the drive with this folder disappears, the agent goes on from memory and saves again when it is back.
- The laptop rings only while the agent runs. See "Start at login".
- Voice input uses the phone's own speech recognition, which may send your voice to its maker.
- The laptop cannot receive commands while it sleeps. They run if it wakes within 10 minutes, otherwise they expire.
- `./linkagent tell` needs the relay, and a message still waiting for it is lost if the agent stops first.
- A locked-out phone deletes its reminders when it next contacts the laptop or the relay. One that stays offline keeps ringing what it had.

## Planned for the next version

- **More than one phone.** Several can be paired and chat today, but texting, calling, "continue on my phone", the hotspot and the phone's
  battery only know one of them, mostly the one paired first. Planned: every request goes to the phone you name or the one you use right
  now, each phone has its own apps, notifications and battery in the widget, and a new phone fits in by itself once it is paired.
- **More than one laptop.** The app remembers one laptop only. Planned: a list of laptops in the app with a quick switch, "on the other
  laptop" in sentences, and lists, clipboard and files between all of them.

## Ideas for later

- The live screen from away. It needs far more data than the free relay is made for, and KDE has often forgotten its permission after a
  restart ([bug 480235](https://bugs.kde.org/show_bug.cgi?id=480235), [bug 512182](https://bugs.kde.org/show_bug.cgi?id=512182)).

## Lights

- "lights out" (or the switch on the app's Laptop page) turns off all screens, the lights of the keyboard and the mouse and
  the light under the laptop's own keys. The laptop stays on, awake and unlocked. "lights on", or moving the mouse, brings
  everything back.
- LinkAgent never touches the lights unless it is asked to. The keyboard is an MK4100 Mercury (36ae:fe9c), and all that is
  ever sent is its effect: off, and what it was before. That is kept in `data/lights.json` while it is dark.
- The mouse is a Razer DeathAdder Essential (1532:0098). Its lights need a permission once:
  `sudo cp tools/60-linkagent-mouse.rules /etc/udev/rules.d/`, then plug it out and in.

## Credits

Ideas, decisions and daily testing: [Someshwar1006](https://github.com/Someshwar1006).
Code, tests, sounds and texts were written together with Claude (Opus 5.6) by Anthropic, in Claude Code.

The app's font is Adwaita Sans, under the SIL Open Font License ([text](docs/licenses/Adwaita-Sans-OFL.txt)). The landscape is drawn from
the owner's own desktop wallpaper.

The code is under the [MIT licence](LICENSE): use it, change it and share it, as long as the licence stays with it. The programs in
a release contain other free software, whose licences are in `docs/licenses/built-in.txt` there.
