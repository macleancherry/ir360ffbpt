# ffb360

A tiny Windows tray app that reads iRacing's 360 Hz steering torque
(`SteeringWheelTorque_ST`) from telemetry and streams it, unprocessed, to a
MOZA R12. No Pit House while driving, no filters, no effects: just gain,
max torque scaling, optional invert and a hard clamp.

> **Status: v0.3.0 beta.** Setup window, per-wheel profiles, app.ini
> check, diagnostics and update check. Not yet verified on an R12: follow
> [docs/TESTING.md](docs/TESTING.md).

## Download

Grab the latest zip from [Releases](https://github.com/macleancherry/ir360ffbpt/releases),
unzip anywhere and run `ffb360.exe`. No installer, no admin rights.

Release exes are not code-signed yet, so Windows SmartScreen will warn on
first run. Click **More info → Run anyway**.

## Setup

See [docs/QUICKSTART.md](docs/QUICKSTART.md). In short:

1. Run `ffb360.exe`; the setup window opens. Pick the wheel and base model,
   click **Test**, then **Save**.
2. Click **Fix app.ini** if it says `loadMozaAPI=1` (iRacing closed).
3. Untick **Enable force feedback** in iRacing.
4. Close Pit House while driving.

Full details, including every setting, in [docs/SETUP.md](docs/SETUP.md).
Tested bases are listed in [docs/HARDWARE.md](docs/HARDWARE.md).

## Config

`ffb360.toml` sits next to the exe. The setup window writes it; hand edits
apply within a second of saving. One profile per wheelbase:

```toml
spin_us = 300           # timing precision, 0 to 300: lower saves CPU
check_updates = true    # check GitHub for a newer release on start

[wheels."346E:0006"]
name = "MOZA R12"
model = "MOZA R12"
max_torque_nm = 12.0    # base's peak torque (maps to 100%)
gain = 1.0              # strength: 1.0 = 100%, higher = stronger
max_output = 0.25       # safety limit, 0.0 to 1.0
invert = false
```

Force sent to the wheel: `clamp(torque_nm / max_torque_nm * gain, -1, 1)`,
inverted if set, then capped at `max_output`.

## Milestones

| | Milestone | Tag |
|---|---|---|
| ✅ | M0: repo, workspace skeleton, CI and release | `v0.0.1` |
| ✅ | M1: `ffb360-hid` HID enumeration and output report dump | `v0.0.1` |
| ✅ | M2: `irsdk` memory map reader with fixture tests | `v0.0.2` |
| ✅ | M3: `pacer` scheduling logic | |
| ✅ | M4: DirectInput backend + watchdog | |
| ✅ | M5: tray app | `v0.1.0-beta.1` |
| | M6 (conditional): raw HID backend | `v0.2.0` |
| ✅ | M7: team release (setup window, profiles, diagnostics) | `v0.3.0-beta.1` |

## Using it

ffb360 starts in the tray and waits for iRacing. The tooltip shows the
state (Waiting for iRacing, Connected, Streaming at 360 Hz with CPU, Error),
the safety limit while it is below 100%, and any setup problem. Right-click
for **Set up wheel...**, **Save diagnostics**, **Update available** (when
there is one) and **Quit**. It takes the wheel only while an iRacing session
is running and releases it when iRacing closes.

`ffb360.log` next to the exe has a stats line every 10 s while streaming:
output rate, how late samples went out (p50/p99/max), missed telemetry
ticks and CPU. Run `ffb360 --console` for a console window with stats every
second.

**Save diagnostics** zips the log, config, system and wheel details (and an
`ffb360-hid` dump) to the Desktop, with your Windows user name removed.

## Building

Releases are built by GitHub Actions on `windows-latest`; no local build is
needed. To build yourself: Rust stable, target `x86_64-pc-windows-msvc`,
`cargo build --release`.

## Releasing

Releases are automatic. To cut one, change `version` under
`[workspace.package]` in `Cargo.toml` in a PR (e.g. `0.1.0`, or
`0.3.0-beta.1` for a tester pre-release). When it merges to `main`, the
Release workflow builds it, creates the `v<version>` tag and publishes the
GitHub Release with the zip and `SHA256SUMS.txt`. Pushes that don't change
the version are skipped. Pushing a `v*` tag by hand also works.

## Licence

MIT. Free to use, share or fork. ffb360 contains no code from irFFB or MAIRA.
