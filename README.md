# iRacing 360 Force Feedback Pass Through (ir360ffbpt)

A small Windows tray app (`ffb360.exe`) that passes iRacing's own force
feedback through to your wheelbase at 360 Hz. The wheel gets the same torque
and the same weight as iRacing's built-in force feedback, with six times the
update rate. It was built for MOZA bases, which iRacing otherwise drives at
60 Hz.

> **Status: v0.3.0.** Reports from more wheelbases are welcome: use the
> [wheel report form](../../issues/new?template=wheel-report.yml).

## Features

- **360 Hz force feedback.** iRacing calculates steering torque six times per
  telemetry tick. ffb360 reads all six samples and sends each one to the
  wheel at its proper time, so you feel the detail iRacing already computes.
- **Feels like iRacing.** Torque is scaled exactly as iRacing scales it:
  divided by your iRacing **Strength** (N·m). Same weight, same clipping
  point, nothing added or taken away.
- **Follows your iRacing settings.** Strength is read live from iRacing, so
  per-car values and the F9 auto button carry over without touching ffb360.
- **Reduce force when parked.** Like iRacing's own option: force drops to
  iRacing's parked level when the car is stopped and blends back smoothly as
  you pull away.
- **Clipping readout.** The tray tooltip shows how often the force hits 100%,
  so you can tell at a glance whether Strength is set too low.
- **Unfiltered signal.** No added effects, filters or smoothing. Optional
  invert, plus an optional strength and safety limit under **Adjust strength
  and safety limit**.
- **Safe first drive.** A new wheel runs at 25% strength until you've confirmed
  on track that it pulls back towards the centre. Force fades in over a
  second when ffb360 takes the wheel, and over a third of a second after a
  car reset, so it never comes back with a jolt.
- **Guided setup.** A setup window opens on first run. Pick your wheel, press
  Test to check direction, and save.
- **Force drops to zero** when telemetry stops, when you leave the car, when
  iRacing closes and when ffb360 quits or crashes.
- **Profiles per wheelbase.** Each base keeps its own settings, so swapping
  wheels needs no reconfiguring.
- **iRacing settings check.** ffb360 spots `app.ini` settings that would
  conflict with it and can fix them for you, keeping a backup.
- **Light on CPU.** It uses about 1 to 2% of total CPU on a typical 8-core PC
  while driving, and almost none while iRacing is closed. The tray tooltip shows the live figure.
  **Optimise timing** measures your PC and lowers that further where it can
  without losing accuracy.
- **One-click diagnostics.** Save diagnostics writes a zip of the log, config
  and wheel details to your Desktop, with your Windows user name removed.
- **Update notice.** The tray menu shows when a newer release is available.
- **Starts with Windows.** Ticked by default in the setup window, so ffb360 is
  already waiting when you launch iRacing. Opening it a second time brings up
  the running copy's setup window instead of starting another one.
- **Pit House warning.** If Pit House is still running when you start a
  session, ffb360 tells you, because it can hold the wheel and use CPU in the
  background.
- **Portable.** It is a single small exe that runs from any folder without an
  installer or admin rights.

## Download

Get the latest zip from [Releases](../../releases), unzip it anywhere and run
`ffb360.exe`.

Release exes are not code-signed yet, so Windows SmartScreen will warn on
first run. Click **More info → Run anyway**.

## Setup

[docs/QUICKSTART.md](docs/QUICKSTART.md) takes about five minutes. In short:

1. Run `ffb360.exe`. In the setup window, pick your wheel, enter your iRacing
   Strength (used if iRacing doesn't report it), press **Test**, then
   **Save**.
2. If the window reports `loadMozaAPI=1`, close iRacing and press
   **Fix app.ini**.
3. In iRacing, untick **Options → Controls → Enable force feedback**.
4. Fully close Pit House or your base's own app before driving, including its
   tray icon. Settings stored on the base stay in effect.

Every setting is explained in [docs/SETUP.md](docs/SETUP.md). Tested bases are
listed in [docs/HARDWARE.md](docs/HARDWARE.md).

## Using it

ffb360 sits in the tray and waits for iRacing. It takes control of the wheel
when a session starts and releases it when iRacing closes. Hover the icon to
see its state and CPU use. Right-click for **Set up wheel**,
**Save diagnostics**, **Update available** and **Quit**. To stop it starting
with Windows, untick **Start ffb360 with Windows** in the setup window or
disable it in Task Manager's Startup apps tab.

The tray icon shows the state at a glance:

![Tray icons: grey ring while waiting for iRacing, blue wheel when connected, green wheel while streaming, red "no" sign on error](docs/images/tray-icons.png)

`ffb360.log` next to the exe records a stats line every 10 seconds while
driving. Run `.\ffb360.exe --console` (PowerShell, in the ffb360 folder) to watch them live.

## Config

The setup window writes `ffb360.toml` next to the exe. You can also edit it by
hand, and saved changes apply within a second.

```toml
spin_us = 300           # timing precision, 0 to 300: lower saves CPU
check_updates = true    # check GitHub for a newer release on start

[wheels."346E:0006"]
name = "MOZA R12"
model = "MOZA R12"
max_torque_nm = 12.0    # base's peak torque, for reference
iracing_nm = 39.6       # iRacing's Strength in N·m: this torque = 100% output
auto_strength = true    # follow iRacing's Strength when telemetry has it
reduce_when_parked = true  # less force at a standstill, like iRacing
adjust = false          # false: exact pass-through (gain and max_output unused)
gain = 1.0              # strength: 1.0 = 100%, higher = stronger
max_output = 1.0        # safety limit, 0.0 to 1.0
invert = false
```

With `adjust = false`, force sent to the wheel is `torque / Strength`,
clamped to ±1 and inverted if set: the same mapping iRacing uses with its own
force feedback. With `adjust = true` it is also multiplied by strength and
capped at the safety limit. `first_drive = true` multiplies by 0.25.
`reduce_when_parked = true` multiplies by iRacing's `steeringForceParkedPct`
(app.ini, default 0.33) at a standstill, rising to 1.0 by 2 m/s (7 km/h).
Strength is iRacing's own value from telemetry when `auto_strength` is on and
iRacing publishes it, otherwise `iracing_nm`.

## Supported wheels

ffb360 works with any wheelbase that supports DirectInput force feedback.
MOZA bases benefit most. Fanatec, Simucube, Asetek, VRS and Conspit bases
already receive 360 Hz from iRacing, so ffb360 adds little for them.

## Your base's own software

ffb360 does not replace Pit House or your base manufacturer's app. Keep it
installed for firmware updates and base settings such as rotation, damping
and filters. Make your changes there, close it, then drive with ffb360. The
base keeps those settings after the app is closed.

Close it completely before driving. Many of these apps keep running in the
system tray when you close their window, so right-click the tray icon and
choose Exit, or end it in Task Manager. While running they can hold the
wheel and use CPU in the background.

Please report how it works on your base with the
[wheel report form](../../issues/new?template=wheel-report.yml).

## Building

Releases are built by GitHub Actions on Windows. To build it yourself, install
stable Rust with the `x86_64-pc-windows-msvc` target and run
`cargo build --release`.

## Releasing

Change `version` under `[workspace.package]` in `Cargo.toml` and merge to
`main`. The Release workflow builds the zip, tags `v<version>` and publishes
the release with `SHA256SUMS.txt`. If `docs/releases/v<version>.md` exists, it
becomes the release text. Versions with a suffix such as `0.3.0-beta.1` are
published as pre-releases.

## Milestones

| | Milestone | Release |
|---|---|---|
| ✅ | M0: workspace, CI and release pipeline | `v0.0.1` |
| ✅ | M1: `ffb360-hid` device report dump | `v0.0.1` |
| ✅ | M2: iRacing telemetry reader | `v0.0.2` |
| ✅ | M3: 360 Hz pacing | |
| ✅ | M4: DirectInput output and zero-force watchdog | |
| ✅ | M5: tray app | `v0.1.0-beta.1` |
| | M6 (if needed): raw HID output. Not needed so far: DirectInput holds a steady 360 Hz | |
| ✅ | M7: setup window, profiles, diagnostics, update check | `v0.3.0` |

## Licence

MIT. ffb360 contains no code from irFFB or MAIRA.
