# ffb360

A tiny Windows tray app that reads iRacing's 360 Hz steering torque
(`SteeringWheelTorque_ST`) from telemetry and streams it, unprocessed, to a
MOZA R12. No Pit House while driving, no filters, no effects: just gain,
max torque scaling, optional invert and a hard clamp.

> **Status: M2.** `ffb360-hid` dumps HID force feedback report layouts and
> `ffb360 --dump-torque` prints iRacing's 360 Hz torque samples. The wheel
> isn't driven yet. See the milestones below.

## Download

Grab the latest zip from [Releases](https://github.com/macleancherry/ir360ffbpt/releases),
unzip anywhere and run `ffb360.exe`. No installer, no admin rights.

Release exes are not code-signed yet, so Windows SmartScreen will warn on
first run. Click **More info → Run anyway**.

## Setup

Before driving with ffb360 (full steps in [docs/SETUP.md](docs/SETUP.md)):

1. Set `loadMozaAPI=0` in `Documents\iRacing\app.ini`.
2. Untick **Enable force feedback** in iRacing.
3. Close Pit House while driving (open it only to change base settings).

## Config

`ffb360.toml` sits next to the exe and is written with defaults on first run:

```toml
gain = 1.0              # strength: higher = stronger (1.0 = 100%)
max_torque_nm = 12.0    # base's peak torque; set once, not a strength control
invert = false          # flip sign if the wheel pulls the wrong way
max_output = 1.0        # hard ceiling, 0.0 to 1.0
device = "MOZA R12"     # product name match, or "vid:pid"
backend = "dinput"      # "dinput" or "hid" (v0.2)
stale_ms = 50
log_level = "info"
```

Force sent to the wheel: `clamp(torque_nm / max_torque_nm * gain, -1, 1)`,
then capped at `max_output`.

## Milestones

| | Milestone | Tag |
|---|---|---|
| ✅ | M0: repo, workspace skeleton, CI and release | `v0.0.1` |
| ✅ | M1: `ffb360-hid` HID enumeration and output report dump | `v0.0.1` |
| ✅ | M2: `irsdk` memory map reader with fixture tests | `v0.0.2` |
| ✅ | M3: `pacer` scheduling logic | |
| ✅ | M4: DirectInput backend + watchdog | |
| | M5: tray app | `v0.1.0` |
| | M6 (conditional): raw HID backend | `v0.2.0` |
| | M7: team release | `v0.3.0` |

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
