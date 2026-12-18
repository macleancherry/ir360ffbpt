# Setup

ffb360 replaces iRacing's own force feedback output. iRacing must not drive
the wheel at the same time, and Pit House must not hold the device.

The short version is in [QUICKSTART.md](QUICKSTART.md).

## 1. Turn off iRacing's MOZA 360 Hz API

ffb360 checks this on start: the tray tooltip and the setup window say
`app.ini has loadMozaAPI=1` if it needs changing.

**Easy way:** close iRacing, open the setup window (tray → **Set up
wheel...**) and click **Fix app.ini**. It saves a backup next to the file
(`app.ini.ffb360-backup-<date>`) and then sets `loadMozaAPI=0`.

**By hand:**

1. Close iRacing (it rewrites app.ini when it exits).
2. Open `Documents\iRacing\app.ini` in Notepad.
3. Find `loadMozaAPI` and set it to `0`:

   ```ini
   loadMozaAPI=0
   ```

4. Save.

## 2. Turn off iRacing's force feedback

In iRacing, open **Options → Controls** and untick **Enable force feedback**.

## 3. Fully close Pit House while driving

Set up your base in Pit House first, then close it. Open it again only when
you want to change base settings. Whatever is set on the base stays.

Closing the window is not enough: Pit House keeps running in the system tray.
Right-click its tray icon and choose Exit, or end it in Task Manager. The same
applies to other manufacturers' apps. If Pit House is running, ffb360's tray
tooltip says so, and it pops up a reminder when an iRacing session starts.

ffb360 does not replace Pit House. Keep it installed for firmware updates and
base settings.

## 4. Run ffb360 and set up the wheel

Unzip the release anywhere and run `ffb360.exe`. It starts in the tray. The
first time, the setup window opens:

| Setting | What it does |
|---|---|
| Wheel | The force feedback device to drive. Each base gets its own profile, keyed by USB VID:PID. |
| Base model | Fills in peak torque for known bases. **Other** lets you type it. |
| Peak (N·m) | The base's peak torque from its spec sheet, for reference. |
| iRacing strength | The N·m figure next to **Strength** in iRacing's wheel force feedback settings. Torque at this value is 100% output, exactly as when iRacing drives the wheel. Higher is weaker. Defaults to 40. Used when iRacing doesn't report its Strength. |
| Follow iRacing's Strength automatically | On by default. Reads Strength from iRacing's telemetry, so per-car values and the F9 auto button carry over. The tray tooltip shows which Strength is in use and where it came from. |
| Reduce force when parked (like iRacing) | On by default. At a standstill force drops to iRacing's parked level (`steeringForceParkedPct` in app.ini, 33% unless you changed it), then blends back to full by walking pace (7 km/h). |
| Adjust strength and safety limit | Off by default: exact pass-through, scaled the same as iRacing's own force feedback. Tick it to use the two settings below. |
| Strength | Multiplies iRacing's torque; higher is stronger. Useful if strong cars clip on your base. |
| Safety limit | Hard ceiling on output. |
| Invert direction | Flip if the wheel pulls the wrong way. |
| First drive: 25% strength | On for a new wheel. Scales everything to a quarter until you've confirmed on track that the wheel pulls back to the centre. Untick it after that. |
| Test | A soft 5% nudge, faded in and out: left, then right, over 1.6 seconds. |
| Start ffb360 with Windows | Ticked by default on first setup. Adds ffb360 to your startup apps (no admin rights needed); untick to remove it. |
| Timing precision | Advanced: how long ffb360 busy-waits before each sample (0 to 300 µs, default 300). |
| Optimise timing | Measures this PC and picks the lowest timing precision that keeps the same timing as 300 µs. |

**Save** writes `ffb360.toml` next to the exe; changes apply straight away.
While the setup window is open ffb360 lets go of the wheel so **Test** can
use it.

### Clipping

Hover the tray icon while driving: `clipping 3%` means 3% of samples were at
100% output in the last 10 seconds, the same moments iRacing's force bar shows
red. A few percent in hard corners is normal. If it is much higher, raise
Strength in iRacing (higher is weaker). The log records it every 10 seconds.

### CPU

At 300 µs ffb360 uses about 11% of one CPU core while driving, which is
about 1% of the total in Task Manager on an 8-core PC. The tray tooltip shows
the live figure in Task Manager terms. **Optimise timing** usually finds a
lower setting with the same timing. You can raise it back to 300 µs as long
as you notice no performance issues.

## Editing ffb360.toml by hand

Everything in the setup window is in `ffb360.toml`, with comments. Saved
edits apply within a second. Profiles look like this:

```toml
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

v0.1 settings (`gain`, `device`, `max_torque_nm` and so on at the top of the
file) are ignored from v0.3 with a warning in the log: run the setup window
once to make a profile.

## Updates

On start ffb360 asks GitHub for a newer release (no other data is sent).
If there is one, the tray menu shows **Update available**. Set
`check_updates = false` to turn this off.

## Going back to native

Set `loadMozaAPI=1` (or restore the backup), tick **Enable force feedback**
again and quit ffb360.
