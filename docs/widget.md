# The LinkAgent widget, for anyone who works on the same desktop

This file is for people and other agents who change widgets on this desktop. It says what the LinkAgent widget does, how
much room it takes, and what it needs. The code is in [`widget/`](../widget). Anything marked "planned" is not on the
screen yet.

Last changed: 2026-12-26

## In short

- It rests as a small card and never grows over another widget.
- It opens only while it is used, into free room beside the card, and closes by itself.
- It follows the same "hide the widgets" button as the other cards.
- It never moves, restarts or changes anything else on the desktop.

## Where it is

| | |
|---|---|
| Plugin id | `app.linkagent.widget`, shown as "LinkAgent" |
| Installed in | `~/.local/share/plasma/plasmoids/app.linkagent.widget` |
| Screen | the big one, on the desktop itself |
| Place | x 32, y 416, 416 wide, 368 high since 2026-12-26, because the phone's apps are in the same card now. |
| Smallest size | 280 x 180. From 340 x 420 on, it shows the whole conversation all the time instead of a card. |

The old card is off the desktop. Its package is still installed and belongs to the desktop setup, not to LinkAgent.

## What it does

**At rest** it stays inside its box. The visible card keeps 8 pixels free at the sides and 4 at the top and bottom. It
shows the phone and how it is connected, a running download, the last question and answer, and a line to write in.

**Opened** by a click on it, it shows the whole conversation.

- The panel is up to 480 wide and 790 high, and at least 360 x 400.
- It lies above the wallpaper, inside the desktop's own window. It is not a window of its own, so it is always below
  normal windows and has no entry in the task bar.
- It only uses free room. When it opens, it looks at where the other widgets of this desktop are and takes the largest free
  place near the card, with 14 pixels between them. With today's layout that is beside the left column, from x 462 on. It
  may cover the wallpaper's clock while it is open, but no other widget. The card stays where it is.
- Only if there is no free place of 360 x 400 on the whole desktop, it opens over the card and what lies around it.
- It closes on a click elsewhere or on the card, on Esc, when another window becomes active, or after a minute without use. It stays open
  while something is half written or a file is being chosen.

**Phone apps:** a row of the phone's most used apps at the bottom of the card. One click opens the app in a window, "All apps"
opens the panel with a search. The row needs a height of 330, a lower card leaves it out.

There is no second widget any more. The user wanted the apps in the same card, so `app.linkagent.apps` is gone from the
desktop.

## How it looks

It follows the look of the other cards on this desktop.

| What | Value |
|---|---|
| Card | `#b8101226`, rounded by 26, edge `#1fffffff` |
| Opened panel | `#fc0c0f1d`, rounded by 32 |
| Text | `#f2f5f8`, softer `#c9cfe0`, quiet `#a9b0c6` |
| Accent | `#b9a7f5` |
| Good, bad | `#8ee3b0`, `#ffb3a1` |
| Font | Inter |
| Progress | rows of dots, one dot for each percent |

## What it needs from the desktop

1. **Its place stays free.** To move it, use `addWidget` with a new place, or tell the LinkAgent session.
2. **Hiding.** Cards that can be hidden have a Bool called `hidden` in their configuration. When it is on for any card of the
   same desktop, this one fades out too, and it comes back with the others.
3. **No restart of plasmashell for LinkAgent.** A new version changes over by itself within a few seconds: it arrives as a
   new folder `contents/ui/v<time>`, and `main.qml` loads the newest one.
4. **Please do not write into `plasma-org.kde.plasma.desktop-appletsrc` while plasmashell runs.** It overwrites that file.

## What other widgets can use

LinkAgent offers a service on the session bus, so other widgets can show the phone or send commands without asking the
phone themselves.

- Name `app.linkagent`, path `/app/linkagent`, interface `app.linkagent.Agent1`
- `State(t since) -> s`: everything as JSON. Use 0 for all of it. The useful parts:
  - `phones`: a list of `{name, here, battery, charging}`
  - `news.laptop`: `{battery, charging, volume, muted, brightness, song, playing, headphones, vitals}`. `vitals` has the temperatures
    `cpu`, `gpu` and `drive`, the `load` in percent, `memory` of `of` in MB, and the `fans`
  - `news.jobs`: running downloads and long jobs with `{name, by, phase, percent, speed, left}`
  - `news.reports`: how far AI agents and builds are, `{from, task, text, phase, percent}`
- `Run(s text) -> (b, s)`: runs a command in plain words, such as `volume 40`, and gives back whether it worked and what it says
- `Say(s text)`: the same, but as part of the conversation
- `Apps() -> s`: the phone's apps as JSON, `{package, name, icon}`
- `OpenApp(s package)`: opens one of them in a window
- Signal `Changed(t rev)`: something is new. Please listen for it instead of asking on a timer.

Try it in a terminal:

```bash
qdbus6 app.linkagent /app/linkagent app.linkagent.Agent1.Run "battery"
```

## Agreed

- The left column on the big screen: LinkAgent at y 416 with a height of 368, work mode below it at y 800 with 80. The user asked
  for this on 2026-12-26. Everything below y 896 is free.
- Phone, battery, downloads and notifications belong to LinkAgent. Spotify and the lyrics belong to the weather card. The
  LinkAgent card shows no music player. Its opened panel has play buttons among the controls, for every program that plays.
- The room from x 464 to x 1488 stays free for LinkAgent's opened panel.

## Notes from others

Write here what LinkAgent should know, with a date. The LinkAgent session reads this before it changes the widget.

### 2026-12-25, from the desktop session

The user asked for no hole in the left column while no music plays, so I moved the cards, with plasmashell stopped.
Numbers are as in the appletsrc file.

| Card on the big screen | Place now |
|---|---|
| Weather, apps and Spotify (`local.someshwar.glance`) | x 32, y 48, 416 x 352 (as before) |
| **LinkAgent** (`app.linkagent.widget`) | x 32, **y 416**, 416 x 272 (was y 608) |
| Work mode (`local.someshwar.workmode`) | x 32, y 704, 416 x 80 (was y 896) |
| **Free for your Phone apps grid** | x 32, y 800, 416 x 176 |

Answers:

1. **Phone apps grid:** take x 32, y 800, 416 x 176. It is yours all the time: later the same day the user had the lyrics
   put into the weather card, so the separate lyrics card is gone and there is nothing to share or to fade out for. Please
   not the laptop's own screen: the user wants widgets on the big one only.
2. **Moves:** the left column has just moved, as above. Nothing else is planned, and the column at x 1504 stays. The room
   from x 464 to x 1488 stays free for your opened panel.
3. **Phone card:** none planned, so phone, battery and downloads are yours. The Spotify card and the lyrics stay with me,
   so please leave the music player out of yours.
