# Measurements

`tools/measure.sh` on the i7-10750H laptop. Budgets: binary under 10 MB, idle memory under 15 MB, start under 100 ms, about 0% CPU idle.

| Milestone | Binary | Start | Idle memory | CPU in 60 s idle | Wake-ups in 60 s |
|---|---|---|---|---|---|
| M1 | 1.98 MB | 43 ms | 1.7 MB | 0 ms | 0 |
| M2, one phone paired | 2.28 MB | 72 ms | 4.2 MB | 0 ms | 1 |
| M3, one phone paired, relay connected | 3.48 MB | 4 ms | 3.1 MB | 0 ms | 4 |
| M4, the same | 3.56 MB | 8 ms | 5.5 MB | 0 ms | 4 |
| M5, the same | 3.92 MB | 3 ms | 6.0 MB | 0 ms | 5 |
| M6, the same | 3.95 MB | 3 ms | 4.1 MB | 0 ms | 5 |
| M7, the same (*) | 3.97 MB | 5 ms | 1.6 MB | 10 ms | 30 |
| M8, the same, no sound playing | 4.17 MB | 3 ms | 3.9 MB | 0 ms | 5 |
| M9, the same, over one hour | 4.16 MB | 44 ms | 3.9 MB at most | 0.2 ms | 4 |

(*) Taken while another program filled the memory and the laptop was swapping, so memory, CPU and wake-ups are not
comparable. Repeated at M8.

**One hour idle** (scenario 19, 24 December 2026, one phone paired, connected to a relay on the same machine): 10 ms of CPU
and 250 wake-ups in 3600 seconds. The M9 row shows this per minute. At the end 1.4 MB was in memory and 0.4 MB swapped out;
it never used more than 3.9 MB. The laptop was swapping for part of that hour, which lowers the first figure, so the highest
one is the fair one to compare. The 24 hours on the phone are not measured yet: `phone-checks.md` says how.

**25 December 2026, with the chat, the widget's service, routines and messy typing:** the agent is 4.79 MB, used 6.3 MB of
memory shortly after its start without a phone, and answered typed commands in 2 to 9 ms. Its idle hour has not been
measured again. The app is 4.43 MB, most of the growth being Jetpack Compose.

The Android app is 1.80 MB at M9 (budget: under 8 MB; 1.12 MB at M3, before the time zone data that reminders need). It keeps nothing running in the background; a push or an alarm starts it.

M1 and M2 timed the very first start, which also creates the keys and files. From M3 on that is listed apart: it took
88 to 414 ms in four runs, because it waits for the disk. Every later start takes a few milliseconds. The M3 memory figure is
for a local relay without TLS, and varied between 3.1 and 5.4 MB. Not measured yet: a deployed relay over TLS.

The idle figure is for an agent that has not shown a notification yet. Disk at M1: 970 MB toolchain, 992 MB build output, 2.5 MB everything else.
The Android toolchain for M2 adds about 5 GB, and the virtual phone 4 to 5 GB more while it is installed.
Disk at M9, without the virtual phone: 5.9 GB toolchain, 4.1 GB build output, 0.3 GB everything else. The first two are only
for building.

## Small AI on the laptop (25 December 2026)

Made-up messages, processor only (i7-10750H, 4-6 threads, other work running), no video memory used by either.

| Model | Size | Memory | Speed | Needs a reply? (with examples) | Summaries |
|---|---|---|---|---|---|
| SmolLM2 135M Instruct Q8 | 145 MB | 256 MB | 59 tokens/s | 4 of 8, always "no" | Drops facts, copied a word from the example |
| Qwen3.5 0.8B Q4_K_M | 533 MB | 1065 MB | 19 tokens/s, 2.7 s each | 5 of 8 | Usable, but mixes up who does what |

So facts (amounts, times, codes, who waits for a reply) come from code. The model only shortens long chats, and the messages stay one tap away.
