# LinkAgent

Your laptop and your phone in one conversation. Write what you want done, on the phone or in a widget on the KDE desktop,
typos and all. LinkAgent shows at once that it has your message, does it, and answers. Everything lives in this folder.

- **From the phone:** see how downloads are going, pause them, turn the laptop off when they are done, see its screen,
  control music, volume and brightness, open apps and games, send files.
- **On the laptop:** read and answer the phone's notifications, copy one-time codes, open phone apps in windows of their
  own, use the phone as a webcam, take calls and stop alarms.
- **Together:** reminders ring on both, headphones on either one can play the sound of both, notes and lists are shared,
  and a page or video goes on where you left it on the other one.
- **By itself:** a morning brief, a nudge when somebody waits for your answer, the phone's hotspot in a power cut, and your
  own rules such as "when my headphones connect, play music".

It works on the same Wi-Fi, or from anywhere through a small relay that you host for free.

## Status

Pairing, volume and brightness have worked on the real phone (Galaxy Note10). Everything newer than that is only tested with
a simulated phone: `docs/phone-checks.md` lists what to try, and `docs/scenarios.md` what is tested how.

**The short version:** build the agent and start it (next section), build and install the app, allow the port in the firewall,
and scan the code of `./linkagent pair`. The relay, the AI and starting at login are optional and can come later.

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
| `"download https://..."`, `"tell me when ffmpeg is done"` | downloads a file, or waits for a program |
| `"show my screen"` | a picture of the screen in the conversation |
| `"movie mode"`, `"my routines"` | several things at once, see "Routines" |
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

Then right-click the desktop, choose "Add or Manage Widgets", and add "LinkAgent chat". It shows the conversation, running
downloads, and a page of controls with your routines, newest phone photos and phone apps. It also tells the agent about
downloads and copies, so **without the widget the agent only sees downloads that it started itself**. Chrome, Chromium and
Firefox report theirs once their "Plasma Integration" add-on is installed. `tools/widget.sh remove` takes it away again.

The widget folder also holds "Phone apps", a small card with the apps of the phone you use most, and an entry for KDE's
search bar: type a command there as you would in the chat. The search bar finds it after the next login.

## What you can say

Everything here is understood by rules on the laptop, without AI, also with typos. Some examples:

| About | For example |
|---|---|
| Sound and screen | "volume 30", "spotify volume 20", "its too bright", "next song", "skip 30 seconds" |
| Laptop | "lock it", "sleep in 30 min", "turn off the pc at 11pm", "close chrome", "how hot is my laptop", "is the internet working" |
| Finding | "find file resume", "google cheap flights", "play lofi beats", "open github.com", "translate good night to hindi" |
| Time | "set a timer for 5 minutes", "wake me up at 7", "remind me every monday to take out trash", "how many days until new year" |
| Sums | "15% of 2300", "20% off 1500", "5 miles in km" |
| Phone | "find my phone", "how is my phone battery", "call mom", "text mom I'm late", "hotspot on", "play my phone's sound here" |
| Messages | "what did I miss", "did mom text", "who is waiting for a reply", "how much did I spend this week", "any parcels" |
| Lists | "add milk to my shopping list", "what's on my list", "note buy a charger" |
| Rules | "when I leave home, lock the laptop", "every day at 10pm run good night", "my automations" |

Closing a window, sending a message, switching the laptop or its Wi-Fi off: those ask first.

## Routines

A routine is several commands under one name. Three are there to begin with: "movie mode", "focus mode" and "good night".
Make your own by saying it: `when I say gym time, volume 80 and open spotify`. "my routines" lists them and "forget
routine gym time" deletes one. They are buttons in the app and in the widget.

### Automations

A routine or a single command can start by itself: at a time, when the phone starts or stops charging or runs low, when
headphones connect, when the phone comes home or leaves, in a power cut, or when a game starts. Say it as a sentence:
`when my headphones connect, play music`. "my automations" lists them, "auto rule 2 off" pauses one and "delete automation 2"
removes it. A time that passed while the laptop was off is skipped.

## What happens by itself

"what happens by itself" shows this list with a switch for each:

- **Power cut:** the screen gets darker, you hear how long the battery lasts, and the laptop sleeps before it is empty.
- **Hotspot:** when the laptop loses its Wi-Fi and the phone is near, the phone's hotspot steps in, and ends once the Wi-Fi is
  back. Big downloads wait meanwhile. The laptop must have been in that hotspot once, with its password, and the phone needs
  "Modify system settings" for LinkAgent. By hand: "hotspot on", "hotspot off", "hotspot auto off".
- **Codes:** a one-time code from the phone is copied on the laptop, ready to paste.
- **Phone battery:** almost empty or full is told on the laptop.
- **Games:** notifications stay quiet while one runs.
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
- "Scan" photographs pages, straightens them and puts one PDF on the laptop.
- What the other side sends asks first. Nothing is overwritten, and both devices must be on the same network: the free relay
  is made for short messages, so files never go through it.

## On the other device

- **Go on there:** "continue on my phone" sends the video that plays in the laptop's browser, at the same second, or the address you
  copied. In the app, sharing a link offers "Go on there".
- **Copy and paste:** what you copy on the laptop is ready on the phone. The other way takes one tap, because Android lets no app
  read the clipboard in the background.
- **Texting:** "text mum I'm late" asks, then answers her last message in the same app, or sends an SMS from the phone.
- **Live screen:** the laptop's screen on the phone, with touch, keyboard, touchpad, slide remote and pen. KDE asks once at the
  laptop whether that is allowed. Same network only.
- **Notes and lists** are on both and work without the other one. They meet again when both are near.

## AI, only as a last resort (optional)

Everything above works without AI. For other sentences, such as "organise my downloads folder by file type", the agent
can ask Google's Gemini. Make a free key at https://aistudio.google.com/api-keys, then run this and paste it:

```bash
tools/ai-key.sh
```

It checks the key with Google and keeps it in `.env.local`, readable only by you.

- The AI can only suggest steps the agent already knows, plus sorting the loose files of Downloads, Desktop, Documents,
  Pictures, Music or Videos into subfolders. Volume, music, opening an app and reminders happen at once. For anything else you
  see the list first, and nothing happens until you say yes.
- `./linkagent undo` puts sorted files back. Files are only moved, never deleted or overwritten.
- Only your sentence is sent, no file names or contents. On the free tier Google may use it to improve its products, so
  do not put secrets in it.
- `./linkagent ai-usage` shows how often it was asked. Repeated sentences are answered from memory.
- Settings go in `data/config.json`, for example `{"ai": {"model": "gemini-3.5-flash-lite", "per_minute": 8, "per_day": 200}}`.
  `{"ai": {"enabled": false}}` turns it off. Google shows your real limits at https://aistudio.google.com/rate-limit.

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

1. **Bluetooth, to talk through the laptop.** Pair phone and laptop in both devices' Bluetooth settings, and leave
   "Calls" switched on for the laptop on the phone. The laptop then acts as the phone's hands-free set.
2. **Without Bluetooth** the app tries to turn on the phone's speaker when you answer from the laptop. Some phones do not
   allow that, and it then says so.

Neither has been tried with a real phone yet. Details are in `docs/calls.md`. Calls you make on the phone do not show.
On the same Wi-Fi without the relay, also turn on "Alarms on the laptop": otherwise Android may freeze the app
during a long call and "Hang up" arrives late.

## One pair of headphones for both

"Headphones and sound" in the app shows where your headphones are and lets you hear both devices in them, with a volume
for each. If they are on the phone, the laptop's sound comes to the phone; if they are on the laptop, the phone's sound goes there. Music
on the laptop pauses during a call and carries on afterwards.

## The phone's sound on the laptop

**Over Bluetooth**, the usual way: pair the two once, and the laptop is a speaker for the phone. Android asks nothing. Switch it
in "Headphones and sound", or say "play my phone's sound here" and "phone sound off".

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
- There is no way to run shell commands, and no setting that adds one. Shutting down, restarting, sleeping, sending files
  and whatever else cannot easily be put right again need a yes first, also when the AI suggests them.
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
