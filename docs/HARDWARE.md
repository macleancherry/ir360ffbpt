# Hardware compatibility

Results reported by testers. Add yours with a
[wheel report](https://github.com/macleancherry/ir360ffbpt/issues/new?template=wheel-report.yml).

ffb360 was built for MOZA bases, which iRacing drives at 60 Hz unless its
MOZA API is on. Fanatec, Simucube, Asetek, VRS and Conspit bases already get
360 Hz from iRacing natively, so ffb360 adds little for them.

| Base | Firmware | Backend | Rate achieved | Jitter p99 | Notes | Reported |
|---|---|---|---|---|---|---|
| MOZA R12 | | dinput | 360 Hz | | Tested by the maintainer. Steady 360 Hz over DirectInput, raw HID not needed. About 1–2% of total CPU. | Dec 2026 |
| MOZA R3 | | dinput | | | | |
| MOZA R5 | | dinput | | | | |
| MOZA R9 | | dinput | | | | |
| MOZA R16 | | dinput | | | | |
| MOZA R21 | | dinput | | | | |

Rate and jitter come from the `stats:` lines in `ffb360.log` while on track.

## Peak torque presets

The setup window fills in peak torque for these bases (manufacturer specs).
Pick **Other** for anything else and enter the base's peak torque.

| Base | Peak torque |
|---|---|
| MOZA R3 | 3.9 N·m |
| MOZA R5 | 5.5 N·m |
| MOZA R9 | 9 N·m |
| MOZA R12 | 12 N·m |
| MOZA R16 | 16 N·m |
| MOZA R21 | 21 N·m |
