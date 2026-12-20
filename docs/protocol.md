# Protocol and threat model

## Pairing
1. `linkagent pair` shows `LINKAGENT:1:<laptop public key>:<secret>:<port>:<addresses>` as a QR code. The secret is 32 random
   bytes, works once, and expires after two minutes or five wrong attempts.
2. The phone connects and runs `Noise_XKpsk3_25519_ChaChaPoly_SHA256`. It knows the laptop's key from the code, sends its own
   key encrypted, and proves with the secret that it saw the code.
3. Each side stores the other's public key. The laptop shows a desktop notification.

## Commands
Every command is a new TCP connection: one mode byte, then frames with a two-byte length. The handshake is
`Noise_XK_25519_ChaChaPoly_SHA256` with the stored keys, then JSON messages inside encrypted frames.
Keys are fresh for each connection, so a recording is useless later. The laptop looks the phone up for every message, so
revoking works in the middle of a connection. If an answer is lost after sending, the app says so and does not resend.

Command ids and clock times are already sent and checked from milestone 3, when commands can wait in a relay.

## Finding each other
The app tries the last address that worked, then looks for `LinkAgent-<id>` over mDNS. The id is the start of the laptop's
public key. Avahi adds the laptop's host name to its answers, as it does for everything it announces.

## Who can do what
| Attacker | Can | Cannot |
|---|---|---|
| On your Wi-Fi | see that the devices talk, when and how much; block it; see the laptop's id and host name over mDNS | read or change commands, replay them, pair without the code |
| Saw the pairing code within two minutes | pair their own phone, which shows on the desktop and in `devices` | use the code after you did |
| Has your unlocked phone | send every command the app can | use it after `revoke`; run a shell |
| Has a copy of the laptop's folder | pretend to be the laptop, read reminders and logs | control a laptop |
| Other programs running as you on the laptop | everything the agent can, because they are you | |

Ten failed attempts from one address within a minute and that address is ignored for a minute. At most eight connections at once.
The phone's private key is encrypted with a key held in Android's keystore and is excluded from backups.
