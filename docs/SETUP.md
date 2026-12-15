# Setup

ffb360 replaces iRacing's own force feedback output. iRacing must not drive
the wheel at the same time, and Pit House must not hold the device.

> v0.0.1 is a skeleton release; the app does not drive the wheel yet. These
> steps apply from v0.1.0.

## 1. Turn off iRacing's MOZA 360 Hz API

1. Close iRacing.
2. Open `Documents\iRacing\app.ini` in Notepad.
3. Find `loadMozaAPI` and set it to `0`:

   ```ini
   loadMozaAPI=0
   ```

4. Save.

## 2. Turn off iRacing's force feedback

In iRacing, open **Options → Controls** and untick **Enable force feedback**.

## 3. Close Pit House while driving

Set up your base in Pit House first, then close it. Open it again only when
you want to change base settings. Whatever is set on the base stays.

## 4. Run ffb360

Unzip the release anywhere and run `ffb360.exe`. It starts in the tray and
attaches when iRacing starts. Edit `ffb360.toml` next to the exe to change
strength or direction.

## Going back to native

Set `loadMozaAPI=1`, tick **Enable force feedback** again and quit ffb360.
