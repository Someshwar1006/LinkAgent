# Checks for the real phone

Everything here still has to be seen on the Note10. The tags m2 to m9 wait for it.

## Before
1. USB debugging on, connected: `tools/adb.sh install -r bin/linkagent.apk`
2. The firewall rule from README.md, `./linkagent start`, then `./linkagent pair` and scan.
3. The Samsung battery settings from README.md.

## M2, same Wi-Fi
- [x] Pairing with the camera and volume (25 December 2026, with the old app).
- [ ] Lock and open an app from the phone.

## M3, needs the deployed relay
- [ ] Wi-Fi off on the phone: a command works and its answer comes back.
- [ ] App closed, screen off: `./linkagent tell "hello"` shows within seconds.
- [ ] Laptop off: a command expires after 10 minutes and says so.

## M4
Seen on a virtual Android 12 phone: made and dismissed on either side, phone without internet, laptop frozen, laptop off.
- [ ] The same on the Note10, and with the laptop really suspended.
- [ ] Made on the phone in flight mode: "not on the laptop yet", and it arrives once online, with the app closed.
- [ ] Two reminders at the same time, one repeating and one cancelled before it rings.
- [ ] Phone lying still, screen off for an hour, battery saver on: rings on time.
  To force it: `tools/adb.sh shell dumpsys deviceidle force-idle`, later `... deviceidle unforce`.
- [ ] Phone clock moved an hour forward and back, and another time zone: no double ring, right moment.
- [ ] Phone restarted and unlocked: the next reminder still rings.
- [ ] `./linkagent revoke`: the phone can do nothing more, and its reminders disappear when it next connects.

## M5
- [ ] "open" a name that two apps match: the question opens in the app, and the answer is remembered.
- [ ] "shut down": asks first. "No" does nothing.
- [ ] Brightness, play/pause, next, battery, screenshot, "what's running". These were only tried in pretend mode.
- [ ] Clipboard both ways, from the app's menu.
- [ ] The microphone button, the Quick Settings tile, and both shortcuts (hold the app's icon).
- [ ] A file each way, with "Share" from the gallery and with `./linkagent send`. Declining one. One over 25 MB.
- [ ] With a key in `.env.local`: "organise my downloads folder by file type", the list, "yes", then "undo".
- [ ] An installed game by its name, once there is one.

## M6
- [ ] Notification access turned on. An alarm in Samsung Clock, screen off: the laptop shows it, Stop and Snooze work.
- [ ] The same while using the phone, where Samsung shows a small banner instead of the full screen.
- [ ] If nothing shows: `tools/adb.sh logcat -s LinkAgent` prints what the clock app's notification looks like.
- [ ] "Upcoming alarm" and "Alarm snoozed" notes do not appear on the laptop as ringing.
- [ ] `./linkagent do "find my phone"`: phone on silent, screen off, app closed. Stops from both sides, and the alarm volume is back to what it was.
- [ ] `./linkagent do "mute my phone"` and "unmute my phone".

## M7
- [ ] Wait 20 seconds before pressing Answer on the laptop, with the app closed: Android must not have frozen the app.
  The same for Hang up after 10 minutes of talking, which may only work with notification access turned on.
- [ ] Permissions given in the app. An incoming call shows name and number on the laptop within about 2 seconds.
- [ ] Answer, Reject, Mute (the ringer is back afterwards) and Hang up, on Wi-Fi and through the relay.
- [ ] Answered from the laptop without Bluetooth: is the phone's speaker on?
- [ ] Bluetooth: `docs/calls.md`, all steps. Write down what works.
- [ ] A call from a hidden number, a missed call, and a second call while talking.

## M8
- [ ] Microphone and "music and videos" play on the laptop. Note the delay and the quality.
- [ ] Stop from the phone's notification, the laptop's notification, the app's menu and `./linkagent do "stop listening"`.
- [ ] `./linkagent do "listen to my phone"`: a notification on the phone, and nothing is sent before a yes.
- [ ] Switch Wi-Fi off in the middle (scenario 13): both devices say that it ended.
- [ ] Screen off for ten minutes: does the sound go on?
- [ ] Which apps send silence (Spotify, YouTube, Netflix)? Does the phone's volume change what the laptop hears?

## M9
- [ ] Battery over 24 hours (scenario 19). Paired, relay connected, app closed, the phone used as usual:
  1. `tools/adb.sh shell dumpsys batterystats --reset`, then unplug.
  2. A day later: `tools/adb.sh shell dumpsys batterystats --charged app.linkagent`, and LinkAgent's share under
     Settings, Battery. Write both into `measurements.md`.
- [ ] With the deployed relay: `tools/measure.sh` still uses a relay on the laptop, so also note `./linkagent status` after
  a day of normal use, which shows the agent's memory.

## The new app, the widget and the two devices together
- [ ] The new app installs over the old one and is still paired.
- [ ] A message shows "Seen" at once, then the answer, on the phone and in the widget.
- [ ] A real Chrome download: progress in the widget and on the phone's lock screen, pause, go on, cancel.
- [ ] "shut down when the download is done", then "keep it on".
- [ ] Brightness no longer freezes the agent (it did for 20 seconds on 25 December 2026).
- [ ] Notifications: one from a chat app is answered on the laptop, a one-time code is copied, closing works both ways.
- [ ] A phone app in a window over the cable. Its size can be changed, and the phone's own screen stays free.
- [ ] `./linkagent phone-apps wifi`, the switch in the app, cable out: the same over the Wi-Fi, also after leaving and coming back.
- [ ] Headphones on the phone: the laptop's sound arrives. Note the delay. Headphones on the laptop: the phone's sound arrives
  while the phone itself is silent.
- [ ] Music on the laptop pauses for a call and goes on afterwards.
- [ ] `./linkagent webcam` in a video call, after the `modprobe` line in README.md.
- [ ] The charger display, the living wallpaper, the home screen widget, the fingerprint lock.

## App 1.3: the features picked on 25 December 2026
- [x] The app shows its own landscape, because this PC's wallpaper is drawn by a program (25 December 2026).
- [ ] The app wears the PC's wallpaper when that is a picture.
- [x] "Show my screen" shows a picture, and the live screen shows moving pictures (25 December 2026).
- [ ] The live screen reacts to touch after the question at the laptop.
- [ ] Phone sound over Bluetooth, on and off, from the app and by a sentence. Android asks nothing.
- [x] Phone app windows over Wi-Fi: phone shape, and tablet layout in full screen (25 December 2026).
- [ ] A phone app that opens by itself after unlocking.
- [ ] "Files": browse a folder and a drive, fetch something above 1 GB, break the Wi-Fi in the middle.
- [ ] "text ... I'm late" as an answer in a chat app and as an SMS, "call ..." shows the number on the phone.
- [ ] "continue on my phone" with a YouTube video, and "Go on there" from the phone.
- [ ] Do Not Disturb on both, and quiet while a game runs.
- [ ] "what did I miss", "how much did I spend this week" with the bank's own wording, the morning brief, a nudge.
- [ ] An automation with headphones and one with leaving home.
- [ ] Pull the plug of the router: hotspot on within two minutes, and off again when the Wi-Fi is back.
- [ ] The app offers its next version by itself.
- [ ] Commands in KDE's search bar after a new login.

## App 1.4: what was fixed and added on 26 December 2026
- [x] Installs over 1.3.1, is still paired and connects by itself (26 December 2026, phone locked).
- [ ] The "+" next to the text field, and the touchpad for some minutes: no crash.
- [ ] After "Force stop" and a restart of the app: old notifications do not come again.
- [ ] The conversation with the keyboard open: field, last message and top bar are all in view.
- [ ] "play yt" on the phone starts it on the laptop, and the answer replaces "asking".
- [ ] "mail" typed on the phone opens the mail app on the phone itself, and nothing on the laptop.
- [ ] A phone app opened in the widget, phone unlocked: its window shows it and the phone's own screen stays usable. Maximised: it does
  not turn.
- [ ] The same with Smart Lock and the laptop as a trusted Bluetooth device.
- [ ] "text ... im late": WhatsApp opens with the words, and with "LinkAgent sends" switched on it goes out by itself.
- [ ] One new WhatsApp message gives one notification on the laptop, not all the old ones again.
- [ ] "call ...", once on the phone and once at the laptop.
- [ ] An alarm of Samsung Clock is stopped with "stop ringing" on the laptop, and the laptop's ringing from the phone.
- [ ] Soundbridge both ways: from the page and with "laptop to phone" and "phone to laptop".
- [ ] `./linkagent ping "hello"` pops up on the phone with the app closed.
- [ ] Link page: signal, delay and way are right on Wi-Fi, over the cable and over Bluetooth; "Reconnect" works.
- [ ] Memory of the app after an hour of use (it was high once: 357 MB while open; 33 MB in the background with 1.4).
- [ ] "In the car", then "Try it here": knock, sentence, and next on the headphones reads it out. Previous and doing nothing leave it.
- [ ] In a real car over Bluetooth: the music gets quieter and comes back, next and previous answer, and skip songs again afterwards.
- [ ] The same with music from the player used most, and with "Also by voice" while the phone is locked in a pocket.
- [ ] In the car a message says only who wrote. Group chats and codes stay silent, and nothing is said during a call.
- [ ] "Kernel log" at home and over mobile data: problems, everything, search, and holding a line copies it.
- [ ] "Go on here" with a paused video in the browser while Spotify plays: the phone gets the video.
