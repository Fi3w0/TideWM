# Native verification checklist

Claims in the docs that were only checked nested, by tests, or not at all. Each row is a test of about a minute that Fi3w0 can run in a native session. Nothing here changes a doc status by itself: flip a row only after the test passes on hardware.

Run them one by one below, or let `scripts/native-verify.sh` walk through them (it asks before every step, restores what it changed, and writes results to `$XDG_STATE_HOME/tidewm/native-verify-<time>.txt`, or `~/.local/state/tidewm/`). `scripts/native-verify.sh --dry-run` prints the plan without running anything, `--safe-only` skips the screen-changing rows, and `--only gamma,dpms` picks steps.

Rows marked **SCREEN** blank or change the picture. Keep a second way to reach the machine (a TTY, or ssh) the first time, and run them with only the monitors you can spare. Safe rows come first.

| # | Step id | Claim | Marks |
| --- | --- | --- | --- |
| 1 | touch | `wl_touch` works on real hardware | safe |
| 2 | tablet | `zwp-tablet-v2` works with a real tablet or pen | safe |
| 3 | inhibit | `toggle-keyboard-shortcuts-inhibit` works | safe |
| 4 | overview | Live overview works natively | safe |
| 5 | gamma | Gamma control changes real colors | SCREEN |
| 6 | gamma (same step) | Gamma resets when the client exits | SCREEN |
| 7 | modeset | A real modeset through `wlr-randr` and its revert | SCREEN |
| 8 | dpms | The CRTC really powers off and on | SCREEN |
| 9 | dpms (same step) | A key or mouse move wakes powered-off monitors | SCREEN |
| 10 | ebb-off | An Ebb cache pass with all screens off | SCREEN |
| 11 | hotplug | Unplug and replug a monitor | SCREEN |
| 12 | touch-rotate | Touch lands correctly on a rotated output with `calibration_matrix` or a udev matrix | SCREEN, needs a touchscreen |

## Safe

### 1. touch

- Claim: `wl_touch`, "Hardware verification is not recorded here".
- Run: `tidectl devices`, then tap, drag and tap a button in a window.
- Expect: a touch device is listed, and the window under your finger gets the taps and drags.
- Flip: `DOCUMENTATION.md`, protocol table, `wl_touch` row. Add "Verified on a ThinkPad touchscreen". Rotation is not covered by this row; see row 12.

### 2. tablet

- Claim: `zwp-tablet-v2`, "real tablet hardware ... has not been available to test". Skip if you have no tablet or pen.
- Run: `tidectl devices`, then draw in any paint app.
- Expect: the tablet is listed, the pointer follows the pen, pressure changes the stroke.
- Flip: `DOCUMENTATION.md`, protocol table, `zwp-tablet-v2` row. Replace the "has not been available" sentence.

### 3. inhibit

- Claim: `zwp-keyboard-shortcuts-inhibit-v1`, "only parse-tested".
- Run: focus a VM or remote desktop client, then `tidectl action toggle-keyboard-shortcuts-inhibit`, press a normal bind, run it again.
- Expect: both runs answer `ok`. While inhibited, the bind goes to the client. After the second run, TideWM binds work again.
- Flip: `DOCUMENTATION.md`, protocol table, `zwp-keyboard-shortcuts-inhibit-v1` row. Drop "only parse-tested".

### 4. overview

- Claim: `TECHNICAL_REPORT.md`, "Live workspace overview ... native not run".
- Run: `tidectl action toggle-overview`, look, run it again. For the live part, have `overview { live = true }` in the config you test with.
- Expect: a grid of workspaces and windows, no tearing or missing cards, and it closes on the second run.
- Flip: `TECHNICAL_REPORT.md`, the live overview row. Change "native not run" to "verified natively".

## SCREEN: changes the picture

### 5 and 6. gamma and gamma-reset

- Claim: `zwlr-gamma-control-manager-v1`, "real color-change unverified on hardware".
- Run: `wlsunset -t 3500 -T 3501 -S 06:00 -s 18:00 &` then `echo $!`. Look at the screen. Then `kill <that PID>`. The script does this and kills by PID. (If you prefer your own call, `wlsunset -t 4000 -T 6500` shows no change during the day.) `gammastep -m wayland -O 3500` works the same.
- Expect: the picture turns clearly warm while it runs, and returns to normal as soon as the client exits.
- Flip: `DOCUMENTATION.md`, protocol table, gamma row. Row 5 covers "real color-change"; row 6 covers the reset.

### 7. modeset

- Claim: `wlr-output-management-unstable-v1`, "Real modesets and hotplug while switching modes are verified on hardware separately".
- Run: `wlr-randr`, then `wlr-randr --output <name> --mode <other-mode>` and `wlr-randr --output <name> --mode <original-mode>`. The script picks a second mode at the same size when there is one and reverts by itself after 15 s.
- Expect: the monitor re-syncs, shows a picture, and returns to the original mode. `tidectl outputs` reports the matching mode each time.
- Flip: `DOCUMENTATION.md`, protocol table, `wlr-output-management` row. Replace "verified on hardware separately" with the date and the monitor tested.

### 8 and 9. dpms and dpms-wake

- Claim: `wlr-output-power-management-unstable-v1`, "real CRTC power toggle unverified on hardware".
- Run: `tidectl action power-off-monitors`, then press a key or move the mouse. The script waits 20 s and runs `tidectl action power-on-monitors` itself.
- Expect: the monitors go fully dark (backlight off, not a black picture), and wake on the key or mouse with a normal picture. Row 9 is the wake by input.
- Flip: `DOCUMENTATION.md`, protocol table, `wlr-output-power-management` row. Row 8 covers the toggle, row 9 covers `dpms_wake_on_input`.

### 10. ebb-off

- Claim: `TECHNICAL_REPORT.md` Ebb status, "native pressure and screens-off passes remain unverified". This row covers only the screens-off pass.
- Run: `tidectl ebb stats --json | jq .data.cache_passes.passes`, `tidectl action power-off-monitors`, `tidectl ebb run --deep`, wake the monitors, read the counter again.
- Expect: the counter goes up by one and the desktop comes back intact.
- Flip: `TECHNICAL_REPORT.md`, the Ebb paragraph. Remove "screens-off passes" from the unverified list. Native memory pressure stays open: it needs real kernel pressure and is not a one-minute test.

### 11. hotplug

- Claim: same `wlr-output-management` row, "hotplug ... verified on hardware separately".
- Run: with a second monitor, `tidectl outputs`, unplug its cable, wait 3 s, plug it back, `tidectl outputs` again.
- Expect: the output disappears and returns with its workspace, layout and windows intact. Never unplug the monitor you are using.
- Flip: same row as 7.

### 12. touch-rotate

- Claim: `DOCUMENTATION.md`, "Touchscreen rotation": rotated use depends on `calibration_matrix` (or a udev `LIBINPUT_CALIBRATION_MATRIX`) and is not yet verified on hardware. Needs a touchscreen; the script skips it when `tidectl devices` lists none.
- Run: `udevadm info -q property -p /sys/class/input/<eventN>` for the touch device and look for `LIBINPUT_CALIBRATION_MATRIX`. `grep -n calibration_matrix ~/.config/tidewm/config.wave` (and the files it includes). Then `wlr-randr --output <name> --transform 90` (the script reverts to the original transform by itself) and touch the four corners of the screen, one at a time.
- Expect: each corner touch lands under the finger. If a matrix is set, note which one. If touches are rotated or mirrored, the matrix is missing or wrong for that transform.
- Flip: `DOCUMENTATION.md`, "Touchscreen rotation". Replace "is not yet verified on hardware" with the device, the transform and the matrix that worked.

## Not covered here

These need more than a minute or special setups: tearing native retest (`TECHNICAL_REPORT.md`, a fullscreen game plus `tidectl perf`), native Ebb memory pressure, and floating physics, Ocean compass and minimap natively (`TECHNICAL_REPORT.md`, "tested nested only").
