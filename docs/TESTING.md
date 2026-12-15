# Manual testing (sim PC)

CI covers the logic with unit tests against fakes. The hardware path is
checked by hand on the sim PC with this script.

> v0.0.1: only step 0 applies.

## 0. Release smoke test

1. Download the release zip and `SHA256SUMS.txt`; check the hash
   (`Get-FileHash <zip>`).
2. Unzip and run `ffb360.exe` and `ffb360-hid.exe` from a terminal; each
   prints its version.

## 1. HID dump (from M1)

Run `ffb360-hid`, save the dump and attach it to the GitHub issue for v0.2.

## 2. First drive (from v0.1.0)

With `max_output = 0.2`, start iRacing, go on track and confirm the wheel
loads up in the right direction. Flip `invert` if not.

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

Read the stats log and record the numbers against these targets:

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
