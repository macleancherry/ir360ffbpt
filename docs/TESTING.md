# Manual testing (sim PC)

CI covers the logic with unit tests against fakes. The hardware path is
checked by hand on the sim PC with this script.

> From v0.3.0-beta.1 every step applies. Steps 2 to 5 decide whether v0.2
> (raw HID) is needed; step 6 checks the setup window and tray tools.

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
   `.\ffb360.exe --dump-torque --capture r12-snapshot.bin` (PowerShell needs the `.\`).
   From v0.3.3 everything it prints is also saved to `ffb360-dump.txt`
   next to the exe: send that file rather than redirecting with `>`.
2. Start iRacing and get in the car. Each line shows the time, the tick,
   `track` or `off`, speed in km/h and the 6 torque samples in N·m. Turn the wheel: the numbers
   should move smoothly and change sign with direction.
3. Look for `missed` on any line; note how often it appears.
4. Also try a replay and spectating; note what it prints (it should say
   the torque variable is missing, or keep showing `off`).
5. Direction check (from v0.3.0-beta.7): quit ffb360 from the tray, turn
   iRacing's own force feedback **on**, sit in the car and hold the wheel
   turned right. iRacing pulls it back left; report whether the torque
   numbers are positive or negative. The dump also prints
   `SteeringWheelMaxForceNm` and `SteeringWheelPeakForceNm` when they
   change: report both, with iRacing's force feedback on and off.
6. Close iRacing: it should print that the session ended and wait again.
   Ctrl+C to quit.
7. Attach `r12-snapshot.bin` to the GitHub issue for M2 fixtures. Session
   info (driver names) is zeroed before saving.

## 2. First drive (from v0.3.0)

1. Delete any old `ffb360.toml`, run `ffb360.exe`. The setup window should
   open by itself with the R12 selected, **MOZA R12** / 12 N·m filled in and
   **First drive: 25% strength** and **Follow iRacing's Strength
   automatically** ticked. Type iRacing's **Strength** N·m into **iRacing
   strength**.
2. Click **Test**. The wheel should nudge slightly left, then right. If it went
   right first, tick **Invert direction** and test again.
3. Follow [SETUP.md](SETUP.md): **Fix app.ini** (iRacing closed), iRacing
   FFB off, Pit House closed. **Save**. (Saving a new wheel without pressing
   Test should ask you to confirm.)
4. Quit and run `.\ffb360.exe --console` so you can watch the log and stats.
5. Start iRacing and go on track. The console should show `wheel acquired`
   with the R12's name, then a stats line each second.
6. Drive slowly. Let go of the wheel briefly on a straight: it must settle in
   the centre. If it swings to one side or oscillates, stop and report it
   with the diagnostics zip.
7. In the log, check that `wheel lost` does not repeat. If it does, the line
   now ends with an error code such as `(0x8000FFFF)`: include it.

## 3. Full strength

Open setup, untick **First drive** (and leave **Adjust strength and safety
limit** unticked for exact pass-through), Save, and drive 10 laps. With
**iRacing strength** matching iRacing's Strength N·m, the weight should match
iRacing's own force feedback. Compare feel with native and MAIRA.

Parked force and clipping (from v0.3.1): stopped in the pits, the wheel
should be noticeably lighter than when moving, and get heavier smoothly as you
pull away. While driving, the tray tooltip should show `clipping N%`; report
the figure you see on a typical lap.

Strength following (from v0.3.0-beta.8): on track, hover the tray icon. It
should say `Strength 39.6 N·m from iRacing` (your value). Change Strength in
iRacing's settings while in the car: the tooltip and the log line
`iRacing reports Strength` should follow, and the wheel should get lighter
or heavier to match. If it says `from setup`, iRacing isn't publishing it:
report that.

## 4. Zero-force checks

Each of these must drop force to zero:

- Pull out of the car.
- Alt-tab away.
- Close iRacing.
- Kill ffb360 from Task Manager.

## 5. Record results

Read the stats lines in `ffb360.log` (rate, late p50/p99/max, missed ticks,
CPU) and record the numbers against these targets. Then click **Optimise
timing** in setup, Save, and record jitter and CPU again with the spin it
picked. If Pit House is normally running, note its CPU in Task Manager too
for comparison.

| Measure | Target | Result |
|---|---|---|
| Sustained output rate while on track | 360 Hz ±1% | |
| Inter-sample jitter, p99 | under 0.5 ms | |
| Missed telemetry ticks over 10 laps | 0 | |
| Average CPU (one core = 100%) | under 1% (spin 0); ~11% at 300 µs | |
| CPU in Task Manager (tray tooltip) | | |
| Force to zero after data loss or quit | within 50 ms | |
| `ffb360.exe` size | under 1.5 MB | |
| Memory | under 15 MB working set | |
| Install | unzip and run, no admin, no runtimes | |

## 6. Setup window and tray tools (from v0.3.0)

- With iRacing running, **Fix app.ini** refuses and asks you to close it.
  With iRacing closed it saves `app.ini.ffb360-backup-<date>` first.
- **Optimise timing** takes about 5 seconds and shows the spin it picked
  and the CPU it expects; the Timing precision slider moves to it.
- **Cancel** leaves `ffb360.toml` unchanged; **Save** applies straight away
  (hover the tray: `Output limited to N%` appears while a limit is set).
- Tray → **Save diagnostics** puts `ffb360-diagnostics-<date>.zip` on the
  Desktop. Open it: `ffb360.log`, `ffb360.toml`, `system.txt`, `hid.txt`;
  your Windows user name should appear nowhere.
- With a newer release published, the tray menu shows **Update available**
  and opens the release page.
- **Start ffb360 with Windows** is ticked on first setup. After Save,
  ffb360 shows in Task Manager → Startup apps; sign out and in again and it
  should be in the tray. Unticking and saving removes it.
- Move the ffb360 folder and run the exe from the new place: the startup
  entry should follow (log line `startup entry moved to ...`).
- With ffb360 running, double-click `ffb360.exe` again: no second tray icon
  appears, and the running copy's setup window opens.
- Open Pit House: within 5 s the tray tooltip says `Pit House is running`.
  Start an iRacing session with it open: a pop-up reminder appears once.
  Exit Pit House from its tray icon: the tooltip line goes away.
- The tray icon is a grey ring while waiting, a blue wheel once iRacing is
  running, green while streaming and a red "no" sign on an error (unplug the
  wheel while on track to see it). Check it is clear on your taskbar at your
  display scaling.
