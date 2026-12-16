# Quick start

Five minutes from download to driving. Full details are in
[SETUP.md](SETUP.md).

1. **Download** the latest zip from
   [Releases](https://github.com/macleancherry/ir360ffbpt/releases), unzip it
   anywhere and run `ffb360.exe`. Windows SmartScreen warns because the exe
   is not code-signed yet: click **More info → Run anyway**.

2. **Set up your wheel.** The setup window opens by itself the first time
   (or right-click the tray icon → **Set up wheel...**).
   - Pick your wheel and its **Base model**. For a base not in the list pick
     **Other** and type its peak torque from the spec sheet.
   - Leave **Follow iRacing's Strength automatically** ticked: ffb360 scales
     torque exactly as iRacing does, using your iRacing **Strength**, so the
     wheel weighs the same as with iRacing's own force feedback. Also type
     the N·m figure next to **Strength** in iRacing's wheel force feedback
     settings into **iRacing strength** (for example 39.6): it's used if
     iRacing doesn't report it.
   - Click **Test**: the wheel nudges slightly left, then right. If it went right
     first, tick **Invert direction** and test again.
   - Leave **First drive: 25% strength** ticked for your first drive.
   - Leave **Adjust strength and safety limit** unticked for exact
     pass-through. Tick it if you want to change **Strength** (higher is
     stronger) or cap output with **Safety limit**.

   <!-- Screenshot: setup window (TODO: capture on the sim PC) -->

3. **Fix iRacing's settings.** If the window says `app.ini has
   loadMozaAPI=1`, close iRacing and click **Fix app.ini** (a backup is saved
   first). In iRacing, untick **Options → Controls → Enable force feedback**.

4. **Fully close Pit House** while driving, including its tray icon
   (right-click → Exit). Set the base up in Pit House first;
   its settings stay on the base. Keep Pit House installed: you still need it
   for firmware updates and base settings.

5. **First drive.** Drive slowly out of the pits at 25% strength. Let go of
   the wheel briefly on a straight: it should settle in the centre. If it
   swings to one side or oscillates, stop, open setup and flip **Invert
   direction**. Once it's right, untick **First drive** and Save.

6. Leave **Start ffb360 with Windows** ticked so it is always ready, then
   **Save**, start iRacing and drive. Hover the tray icon to see
   `Streaming at 360 Hz` and the CPU ffb360 is using.

## Timing precision (optional)

ffb360 busy-waits up to 300 µs before each sample so it lands on time. That
costs about 1% of total CPU on an 8-core PC (much less than Pit House). Click
**Optimise timing** in the setup window to measure this PC and pick the
lowest setting that keeps the same timing, then **Save**. You can raise it
back up to 300 µs any time as long as you notice no performance issues.

## Something wrong?

Right-click the tray icon → **Save diagnostics**. It saves a zip to your
Desktop with the log, config and wheel details (your Windows user name is
removed). Attach it to a
[wheel report](https://github.com/macleancherry/ir360ffbpt/issues/new?template=wheel-report.yml).
