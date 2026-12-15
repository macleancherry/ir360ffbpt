# Manual testing (sim PC)

CI covers the logic with unit tests against fakes. The hardware path is
checked by hand on the sim PC with this script.

> From v0.1.0-beta.1 every step applies. Steps 2 to 5 decide whether v0.2
> (raw HID) is needed.

## 0. Release smoke test

1. Download the release zip and `SHA256SUMS.txt`; check the hash
   (`Get-FileHash <zip>`).
2. Unzip and run `ffb360.exe` and `ffb360-hid.exe` from a terminal; each
   prints its version.

## 1. HID dump (from M1)

1. Plug in the R12. Pit House can stay closed; nothing is sent to the wheel.
2. Double-click `ffb360-hid.exe` (or run it from a terminal). It lists every
   HID interface, dumps the ones marked `[FFB]`, and saves
   `ffb360-hid-dump.txt` next to where it ran.
3. If the R12 is not marked `[FFB]`, run `ffb360-hid --all` instead.
4. Check the **Findings** section names a Set Constant Force Report.
5. Attach `ffb360-hid-dump.txt` to the GitHub issue for v0.2, with the R12
   firmware version from Pit House.

The dump has VID/PID, product names and report layouts only: no serial
numbers or device paths.

## 1b. Telemetry check (from M2)

1. Open a terminal in the unzipped folder and run
   `ffb360 --dump-torque --capture r12-snapshot.bin`.
2. Start iRacing and get in the car. Each line shows the tick, `track` or
   `off`, and the 6 torque samples in N·m. Turn the wheel: the numbers
   should move smoothly and change sign with direction.
3. Look for `missed` on any line; note how often it appears.
4. Also try a replay and spectating; note what it prints (it should say
   the torque variable is missing, or keep showing `off`).
5. Close iRacing: it should print that the session ended and wait again.
   Ctrl+C to quit.
6. Attach `r12-snapshot.bin` to the GitHub issue for M2 fixtures. Session
   info (driver names) is zeroed before saving.

## 2. First drive (from v0.1.0)

1. Follow [SETUP.md](SETUP.md) (app.ini, iRacing FFB off, Pit House closed).
2. Set `max_output = 0.2` in `ffb360.toml`.
3. Run `ffb360 --console` so you can watch the log and stats.
4. Start iRacing and go on track. The console should show `wheel acquired`
   with the R12's name, then a stats line each second.
5. Confirm the wheel loads up in the right direction. Flip `invert` and
   save if not; it applies within a second.
6. If you see `no match for config device`, check the name it picked and
   set `device` to it (or to the VID:PID from `ffb360-hid`).

## 3. Full strength

Raise `max_output` to 1.0 and drive 10 laps. Compare feel with native
(`loadMozaAPI=1`) and MAIRA.

## 4. Zero-force checks

Each of these must drop force to zero:

- Pull out of the car.
- Alt-tab away.
- Close iRacing.
- Kill ffb360 from Task Manager.

## 5. Record results

Read the stats lines in `ffb360.log` (rate, late p50/p99/max, missed ticks,
CPU) and record the numbers against these targets. If CPU is over 1%, try
`spin_us = 0` and record jitter and CPU again.

| Measure | Target | Result |
|---|---|---|
| Sustained output rate while on track | 360 Hz ±1% | |
| Inter-sample jitter, p99 | under 0.5 ms | |
| Missed telemetry ticks over 10 laps | 0 | |
| Average CPU (one core = 100%) | under 1% | |
| Force to zero after data loss or quit | within 50 ms | |
| `ffb360.exe` size | under 1.5 MB | |
| Memory | under 15 MB working set | |
| Install | unzip and run, no admin, no runtimes | |
