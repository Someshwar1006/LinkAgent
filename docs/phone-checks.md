# Checks for the real phone

Everything here still has to be seen on the Note10. The tags m2, m3 and m4 wait for it.

## Before
1. USB debugging on, connected: `tools/adb.sh install -r bin/linkagent.apk`
2. The firewall rule from README.md, `./linkagent start`, then `./linkagent pair` and scan.
3. The Samsung battery settings from README.md.

## M2, same Wi-Fi
- [ ] Pairing with the camera; volume, lock and open an app from the phone.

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
