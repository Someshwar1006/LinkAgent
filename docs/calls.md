# Phone calls: what is possible

## Control
Android lets an ordinary app notice a call, answer it and end it, with the user's permission. The functions for that are
marked as outdated since Android 10 but still work. Android does not let it end emergency calls.
Silencing one call would need a system permission, so "Mute" sets the phone to vibrate until the call is over.

## Sound
An ordinary app cannot hear or speak in a phone call. Only the phone's own system can send the sound elsewhere, and it
does so for Bluetooth hands-free sets (the HFP profile). A laptop can be one.

Found on this laptop on 2026-12-23: PipeWire 1.6.12, WirePlumber 0.5.21, BlueZ 5.88. The Bluetooth adapter offers the
"Handsfree" role, the codecs CVSD and mSBC are installed, and PipeWire's call service (`org.pipewire.Telephony` on the
session bus) runs. No configuration should be needed. Not tried with a phone yet.

### Trying it
1. Pair the phone in KDE's Bluetooth settings. On the phone, tap the gear next to the laptop's name: "Calls" must be on.
   This is a system setting outside this folder; "Forget" on both devices undoes it.
2. See whether PipeWire knows the phone. An empty list (`0`) means it is not connected for calls:

```bash
busctl --user call org.pipewire.Telephony /org/pipewire/Telephony org.freedesktop.DBus.ObjectManager GetManagedObjects
```

3. Call the phone from another one and answer on the laptop. The notification says "You can talk through this laptop".
4. If there is no sound, look at the devices in KDE's sound settings during the call, and choose the laptop's own
   microphone and speakers for the phone's streams.

### Known limits
- Bluetooth range, about 10 metres. Speech quality is that of a hands-free set.
- With no echo canceller set up, the other side may hear themselves. Headphones on the laptop solve it.
- While the laptop is the hands-free set, music from the phone may also play on the laptop. Switch off "Audio" for the
  laptop on the phone to prevent it.
- One user of another distribution reported that WirePlumber crashed when a phone connected this way
  (https://forums.gentoo.org/viewtopic.php?p=8867103). If that happens, switch off "Calls" for the laptop on the phone.

## Calling somebody
"call mum" finds the number in the phone's contacts and asks where to speak. The phone dials, which needs its permission for calls. To
speak at the laptop, the phone must be connected to it over Bluetooth as described above; if it is not, LinkAgent says so and the call
stays on the phone. Not tried with a real call yet.
