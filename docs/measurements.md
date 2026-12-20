# Measurements

`tools/measure.sh` on the i7-10750H laptop. Budgets: binary under 10 MB, idle memory under 15 MB, start under 100 ms, about 0% CPU idle.

| Milestone | Binary | Start | Idle memory | CPU in 60 s idle | Wake-ups in 60 s |
|---|---|---|---|---|---|
| M1 | 1.98 MB | 43 ms | 1.7 MB | 0 ms | 0 |
| M2, one phone paired | 2.28 MB | 72 ms | 4.2 MB | 0 ms | 1 |

The Android app is 0.89 MB (budget: under 8 MB). It runs nothing in the background yet.

The idle figure is for an agent that has not shown a notification yet. Disk at M1: 970 MB toolchain, 992 MB build output, 2.5 MB everything else.
The Android toolchain for M2 adds about 5 GB, and the virtual phone 4 to 5 GB more while it is installed.
