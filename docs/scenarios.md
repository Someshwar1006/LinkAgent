# The scenarios from the brief

"Simulated phone" means the tests in `agent/tests/`: a real agent in pretend mode, and the same network and encryption code
the app uses. The last column says what is still open on the Note10. The steps
are in `phone-checks.md`. Tests are run with `tools/build.sh test`, and those marked (relay) with `tools/test-relay.sh`,
against a relay on this machine.

| # | Scenario | What was checked | Still open |
|---|---|---|---|
| 1 | A reminder made on the phone away from home rings on both, and dismissing one clears the other | `made_and_dismissed_on_the_phone`, `done_on_the_laptop`, `reminders_both_ways` (relay) | mobile data and a deployed relay |
| 2 | Laptop asleep: the phone rings, the laptop shows it as missed later | agent stopped and started again (`tools/smoke.sh`), and frozen while a virtual phone rang | a really suspended laptop |
| 3 | Phone without internet: still rings | seen on a virtual phone | the Note10 in flight mode |
| 4 | "open gta v" without AI or internet | `opens_a_steam_game`, with copies of the files that Steam, Heroic and Lutris write | an installed game |
| 5 | "open chrome" with Chrome and Chromium: asks once, then remembers | `asks_which_and_remembers` | the question on the phone's screen |
| 6 | "organise my downloads": plan, yes, undo | `ai_plan_needs_a_yes` with a pretend Gemini; moving and undoing in `files.rs` | Gemini itself, once there is a key |
| 7 | AI out of quota or offline: a clear message, and everything else works | `ai_out_of_reach_or_quota` | |
| 8 | A command that arrives hours late does not run | `replayed_stale_and_early_commands_do_not_run`, `while_the_laptop_is_off` (relay) | |
| 9 | A recorded command sent again is refused and logged | `recorded_command_is_rejected`, `same_id_runs_once`, and through the relay as in 8 | |
| 10 | Lost phone removed: it can do nothing more | `revoked_phone_is_out_at_once`, `revoke_from_another_phone`, `revoked_phone_is_out` (relay) | |
| 11 | Incoming call: shown on the laptop, answer and reject | `calls` | all of it on a real phone, and sound over Bluetooth |
| 12 | The phone's alarm stopped from the laptop | `stop_and_snooze_from_the_laptop` | Samsung Clock |
| 13 | The phone leaves the Wi-Fi while sound plays: ends within seconds, and both say so | `live_sound` | a real phone and real sound |
| 14 | "find my phone" on silent | `find_my_phone` (relay) | whether it is loud |
| 15 | Two reminders at once, a repeating one, one deleted in time | `same_time_cancelled_and_late_copies`, `next_times` | |
| 16 | Clock changed, another time zone, daylight saving | `time_zone_change`, `wall_clock` | the phone's side |
| 17 | Phone in battery saver: rings on time | not checked. The app uses the kind of alarm that Android promises to ring on time | all of it |
| 18 | The folder copied elsewhere works, and deleting it leaves nothing | `copied_folder`, `tools/verify-portable.sh` | |
| 19 | One hour idle, and 24 hours on the phone | see `measurements.md` | battery use over 24 hours |

## Added later

| Scenario | What was checked | Still open |
|---|---|---|
| Messages typed in a hurry | about 80 sentences in `messy.rs`, 45 others that must stay not understood, random letters, `messy_typing` | your own way of typing |
| Conversation, downloads, plans for after them | `agent/tests/chat.rs` | a real browser download |
| Notifications, answers and codes | `notifications`, `buttons_on_a_real_bus` | real apps |
| Phone apps in the menu | `apps_in_the_menu` | scrcpy with the Note10 |
| Phone apps over the Wi-Fi | only that the phone is found among others | all of it |
| Shared headphones, music and calls | `hears_the_laptop`, `music_waits_for_calls` | real sound |
| Alerts | `each_trouble_is_told_once` | |
| 415 sentences and the right tool for each | `core/tests/said.rs`, `tools/try-commands.sh` | |
| Steps one after the other, files on both devices | `steps` in `agent/tests/ecosystem.rs` | the Note10's own files |
| The small AI | `small_ai_is_asked_first` with a pretend one; `tools/train/check.py` measures the real one | its training |
| The large AI looks first, and another model steps in | `ai_looks_first` | |
| Claude and other agents: reports, pings, questions | `pings`, `a_question_from_another_program`, `a_message_waits_for_the_phone`, and the tests in `mcp.rs` and `works.rs` | |
| Everyday sentences | about 60 in `daily.rs`, and `everyday_sentences` | |
| Messages, money, parcels, nudges | `what_messages_say`, and the rules in `insight.rs` | your bank's own wording |
| Automations | `rules` in `agent/tests/ecosystem.rs` | headphones and places for real |
| Power cut and hotspot | every step in `spot.rs` and `care.rs`, and `agent/tests/drive.rs` for a lost drive | a real power cut with the Note10 |
| Files of any size, folders | `large_files_and_folders` | speed on the real Wi-Fi |
| Live screen, touchpad, pen | `agent/tests/live.rs` with pretend pictures | KDE's permission, and how it feels |
