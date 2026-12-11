#!/usr/bin/env bash
# Interactive native-session checks for the claims marked "unverified" in the
# docs. Run it from a terminal inside a native TideWM session, never nested.
# Steps that blank or change the screen are marked [SCREEN] and run last.
# Nothing runs without Enter, and every change is undone before the next step
# and again on exit. See docs/tasks/native-verify-checklist.md.
#
#   scripts/native-verify.sh [--dry-run] [--list] [--only ID[,ID...]] [--safe-only]
set -u

DRY_RUN=0
SAFE_ONLY=0
ONLY=""
LIST=0

usage() {
    cat <<'EOF'
Usage: native-verify.sh [--dry-run] [--list] [--only ID[,ID...]] [--safe-only]

  --dry-run    print every step and command; run nothing, ask nothing,
               write no results file
  --list       print the step ids and exit
  --only IDS   run only these comma-separated step ids
  --safe-only  skip steps marked [SCREEN] (they blank or change the screen)

Results go to $XDG_STATE_HOME/tidewm/native-verify-<time>.txt, or
~/.local/state/tidewm/ when XDG_STATE_HOME is unset.
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --dry-run) DRY_RUN=1 ;;
        --list) LIST=1 ;;
        --safe-only) SAFE_ONLY=1 ;;
        --only)
            shift
            ONLY="${1:-}"
            ;;
        -h | --help)
            usage
            exit 0
            ;;
        *)
            usage >&2
            exit 2
            ;;
    esac
    shift
done

STEPS="touch tablet inhibit overview gamma modeset dpms ebb-off hotplug touch-rotate"
SCREEN_STEPS=" gamma modeset dpms ebb-off hotplug touch-rotate "

STATE_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/tidewm"
RESULTS="$STATE_DIR/native-verify-$(date +%Y%m%d-%H%M%S).txt"

# State to undo on exit.
GAMMA_PID=""
GAMMA_LOG=""
RESTORE_OUTPUT=""
RESTORE_MODE=""
RESTORE_TRANSFORM=""
MONITORS_OFF=0

say() { printf '%s\n' "$*"; }

have() { command -v "$1" >/dev/null 2>&1; }

record() { # id, claim, result (pass|fail|skip|unknown), note
    local line
    line="$(printf '%s | %s | %s | %s' "$1" "$2" "$3" "${4:-}")"
    say "  -> $3"
    if [ "$DRY_RUN" -eq 0 ]; then
        printf '%s\n' "$line" >>"$RESULTS"
    fi
}

# Run a command, or only print it in a dry run.
run() {
    if [ "$DRY_RUN" -eq 1 ]; then
        say "  [dry-run] would run: $*"
        return 0
    fi
    "$@"
}

wait_enter() {
    [ "$DRY_RUN" -eq 1 ] && return 0
    local _
    read -r -p "  Press Enter to run it (Ctrl+C to stop the script): " _
}

# y/n/s question; echoes pass, fail or skip. Dry runs answer skip.
ask() {
    if [ "$DRY_RUN" -eq 1 ]; then
        say "  [dry-run] would ask: $1 (y/n/s)" >&2
        echo skip
        return
    fi
    local a
    while true; do
        read -r -p "  $1 [y/n/s=skip]: " a
        case "$a" in
            y | Y) echo pass; return ;;
            n | N) echo fail; return ;;
            s | S) echo skip; return ;;
        esac
    done
}

cleanup() {
    if [ -n "$GAMMA_PID" ] && kill -0 "$GAMMA_PID" 2>/dev/null; then
        kill "$GAMMA_PID" 2>/dev/null
        wait "$GAMMA_PID" 2>/dev/null
        say "restored: stopped the gamma client (PID $GAMMA_PID)"
    fi
    GAMMA_PID=""
    if [ "$MONITORS_OFF" -eq 1 ]; then
        tidectl action power-on-monitors >/dev/null 2>&1
        say "restored: monitors woken"
        MONITORS_OFF=0
    fi
    if [ -n "$RESTORE_OUTPUT" ] && [ -n "$RESTORE_MODE" ]; then
        wlr-randr --output "$RESTORE_OUTPUT" --mode "$RESTORE_MODE" >/dev/null 2>&1
        say "restored: $RESTORE_OUTPUT back to $RESTORE_MODE"
        RESTORE_OUTPUT=""
        RESTORE_MODE=""
    fi
    if [ -n "$RESTORE_OUTPUT" ] && [ -n "$RESTORE_TRANSFORM" ]; then
        wlr-randr --output "$RESTORE_OUTPUT" --transform "$RESTORE_TRANSFORM" >/dev/null 2>&1
        say "restored: $RESTORE_OUTPUT back to transform $RESTORE_TRANSFORM"
        RESTORE_OUTPUT=""
        RESTORE_TRANSFORM=""
    fi
}
trap cleanup EXIT
trap 'exit 130' INT TERM

header() { # id, title, screen?
    say ""
    say "=== $1: $2"
    if [ -n "${3:-}" ]; then
        say "  [SCREEN] this step blanks or changes the screen and is undone afterwards."
    fi
}

need() { # id, claim, commands...
    local id="$1" claim="$2" cmd
    shift 2
    for cmd in "$@"; do
        if ! have "$cmd"; then
            say "  skipped: '$cmd' is not installed"
            record "$id" "$claim" skip "missing $cmd"
            return 1
        fi
    done
    return 0
}

in_session() {
    tidectl version >/dev/null 2>&1
}

# ---- safe steps -----------------------------------------------------------

step_touch() {
    local claim="wl_touch: touch input on real hardware"
    header touch "$claim"
    need touch "$claim" tidectl || return
    if [ "$DRY_RUN" -eq 0 ] && ! tidectl devices 2>/dev/null | grep -qi touch; then
        say "  skipped: tidectl devices lists no touch device"
        record touch "$claim" skip "no touch device"
        return
    fi
    say "  Command: tidectl devices   (shows the touch device)"
    say "  Then tap a window, drag it, and tap a button in it."
    wait_enter
    run tidectl devices
    record touch "$claim" "$(ask 'Did taps and drags reach the window under your finger?')" ""
}

step_tablet() {
    local claim="zwp-tablet-v2: tablet or pen on real hardware"
    header tablet "$claim"
    need tablet "$claim" tidectl || return
    if [ "$DRY_RUN" -eq 0 ] && ! tidectl devices 2>/dev/null | grep -Eqi 'tablet|pen|wacom'; then
        say "  skipped: tidectl devices lists no tablet or pen"
        record tablet "$claim" skip "no tablet device"
        return
    fi
    say "  Command: tidectl devices   (shows the tablet)"
    say "  Then move the pen over a window, press, and draw in any paint app."
    wait_enter
    run tidectl devices
    record tablet "$claim" "$(ask 'Did the pen move the pointer and draw with pressure?')" ""
}

step_inhibit() {
    local claim="keyboard-shortcuts-inhibit: toggle action"
    header inhibit "$claim"
    need inhibit "$claim" tidectl || return
    say "  Command: tidectl action toggle-keyboard-shortcuts-inhibit (twice)"
    say "  With a VM or remote desktop client focused, shortcuts should go to it"
    say "  after the first run and come back to TideWM after the second."
    wait_enter
    run tidectl action toggle-keyboard-shortcuts-inhibit
    sleep 1
    run tidectl action toggle-keyboard-shortcuts-inhibit
    record inhibit "$claim" "$(ask 'Did both runs answer ok and your normal binds still work afterwards?')" ""
}

step_overview() {
    local claim="live overview on a native session"
    header overview "$claim"
    need overview "$claim" tidectl || return
    say "  Command: tidectl action toggle-overview   (run again to close it)"
    wait_enter
    run tidectl action toggle-overview
    local result
    result="$(ask 'Did the overview open with your workspaces and windows, with no artifacts?')"
    run tidectl action toggle-overview
    record overview "$claim" "$result" ""
}

# ---- screen-changing steps -------------------------------------------------

step_gamma() {
    local claim_a="gamma-control: real color change"
    local claim_b="gamma-control: reset when the client exits"
    header gamma "$claim_a and reset" screen
    local bin=""
    local args=()
    if have wlsunset; then
        bin="wlsunset"
        args=(-t 3500 -T 3501 -S 06:00 -s 18:00)
    elif have gammastep; then
        bin="gammastep"
        args=(-m wayland -O 3500)
    else
        say "  skipped: neither wlsunset nor gammastep is installed"
        record gamma "$claim_a" skip "no wlsunset or gammastep"
        record gamma-reset "$claim_b" skip "no wlsunset or gammastep"
        return
    fi
    say "  Command: $bin ${args[*]}   (runs in the background; the script stops it by PID)"
    say "  The picture should turn clearly warmer, like a night light."
    wait_enter
    if [ "$DRY_RUN" -eq 1 ]; then
        say "  [dry-run] would run: $bin ${args[*]} &"
        say "  [dry-run] would stop it by PID and ask whether colors returned"
        return
    fi
    GAMMA_LOG="$(mktemp)"
    "$bin" "${args[@]}" >"$GAMMA_LOG" 2>&1 &
    GAMMA_PID=$!
    say "  started $bin as PID $GAMMA_PID"
    sleep 3
    if ! kill -0 "$GAMMA_PID" 2>/dev/null; then
        say "  $bin exited early; its output:"
        sed 's/^/    /' "$GAMMA_LOG"
        record gamma "$claim_a" fail "$bin exited, log in $GAMMA_LOG"
        record gamma-reset "$claim_b" skip "client did not stay running"
        GAMMA_PID=""
        return
    fi
    record gamma "$claim_a" "$(ask 'Did the screen turn warmer?')" "via $bin"
    kill "$GAMMA_PID" 2>/dev/null
    wait "$GAMMA_PID" 2>/dev/null
    GAMMA_PID=""
    sleep 1
    say "  stopped $bin; colors should be back to normal now."
    record gamma-reset "$claim_b" "$(ask 'Did the colors return to normal?')" ""
    rm -f "$GAMMA_LOG"
}

step_modeset() {
    local claim="output-management: real modeset and revert"
    header modeset "$claim" screen
    need modeset "$claim" wlr-randr jq || return
    if [ "$DRY_RUN" -eq 1 ]; then
        say "  [dry-run] would read the first enabled output with: wlr-randr --json"
        say "  [dry-run] would switch it to another mode with: wlr-randr --output <name> --mode <WxH@HzHz>"
        say "  [dry-run] would revert to the original mode and ask whether the picture came back"
        return
    fi
    local json out cur alt
    json="$(wlr-randr --json 2>/dev/null)"
    out="$(printf '%s' "$json" | jq -r '[.[] | select(.enabled)][0].name // empty')"
    if [ -z "$out" ]; then
        say "  skipped: wlr-randr reports no enabled output"
        record modeset "$claim" skip "no output"
        return
    fi
    cur="$(printf '%s' "$json" | jq -r --arg o "$out" \
        '.[] | select(.name==$o) | .modes[] | select(.current) | "\(.width)x\(.height)@\(.refresh)Hz"' | head -1)"
    alt="$(printf '%s' "$json" | jq -r --arg o "$out" \
        '.[] | select(.name==$o) | (.modes | map(select(.current))[0]) as $c
         | ([.modes[] | select(.current | not) | select(.width==$c.width and .height==$c.height)][0]
            // [.modes[] | select(.current | not)][0])
         | select(. != null) | "\(.width)x\(.height)@\(.refresh)Hz"')"
    if [ -z "$cur" ] || [ -z "$alt" ]; then
        say "  skipped: $out has no second mode to switch to"
        record modeset "$claim" skip "single mode"
        return
    fi
    say "  Output $out: $cur  ->  $alt  ->  back to $cur"
    say "  The screen may flicker or go black for a moment. It reverts by itself after 15 s."
    wait_enter
    RESTORE_OUTPUT="$out"
    RESTORE_MODE="$cur"
    if ! wlr-randr --output "$out" --mode "$alt"; then
        record modeset "$claim" fail "switch to $alt was refused"
        return
    fi
    local seen
    seen="$(printf '%s' "$(wlr-randr --json | jq -r --arg o "$out" \
        '.[] | select(.name==$o) | .modes[] | select(.current) | "\(.width)x\(.height)@\(.refresh)"')")"
    say "  compositor now reports: $seen"
    local answer=""
    read -r -t 15 -p "  Can you see a picture in the new mode? Enter y within 15 s to keep testing: " answer
    wlr-randr --output "$out" --mode "$cur" >/dev/null 2>&1
    RESTORE_OUTPUT=""
    RESTORE_MODE=""
    say ""
    say "  reverted to $cur"
    if [ "$answer" = "y" ] || [ "$answer" = "Y" ]; then
        record modeset "$claim" "$(ask 'Is the original mode back with a normal picture?')" "$cur -> $alt -> $cur on $out"
    else
        record modeset "$claim" fail "no picture seen in $alt on $out, reverted"
    fi
}

step_dpms() {
    local claim="output-power-management: real CRTC power toggle"
    header dpms "$claim" screen
    need dpms "$claim" tidectl || return
    say "  Command: tidectl action power-off-monitors"
    say "  Every monitor goes dark. Wake them with a key press or by moving the mouse."
    say "  The script waits 20 s, then wakes them itself with"
    say "  tidectl action power-on-monitors, so a stuck wake cannot leave you blind."
    wait_enter
    if [ "$DRY_RUN" -eq 1 ]; then
        say "  [dry-run] would run: tidectl action power-off-monitors, wait 20 s, then power-on-monitors"
        return
    fi
    MONITORS_OFF=1
    tidectl action power-off-monitors
    sleep 20
    tidectl action power-on-monitors >/dev/null 2>&1
    MONITORS_OFF=0
    say ""
    say "  monitors woken by the script (power-on-monitors)."
    record dpms "$claim" "$(ask 'Did the monitors go fully dark (backlight off) and come back with a normal picture?')" ""
    record dpms-wake "output-power-management: wake on key or mouse" \
        "$(ask 'Did a key press or mouse move wake them before the 20 s ended?')" ""
}

step_ebb_off() {
    local claim="Ebb: cache pass while all screens are off"
    header ebb-off "$claim" screen
    need ebb-off "$claim" tidectl jq || return
    say "  Commands: tidectl ebb stats --json (before), tidectl action power-off-monitors,"
    say "  tidectl ebb run --deep, tidectl action power-on-monitors, then"
    say "  tidectl ebb stats --json (after). Monitors stay dark for about 15 s and"
    say "  the script wakes them itself."
    wait_enter
    if [ "$DRY_RUN" -eq 1 ]; then
        say "  [dry-run] would compare cache_passes.passes before and after a deep pass with screens off"
        return
    fi
    local before after
    before="$(tidectl ebb stats --json | jq -r '.data.cache_passes.passes')"
    MONITORS_OFF=1
    tidectl action power-off-monitors
    sleep 3
    tidectl ebb run --deep >/dev/null 2>&1
    sleep 12
    tidectl action power-on-monitors >/dev/null 2>&1
    MONITORS_OFF=0
    sleep 2
    after="$(tidectl ebb stats --json | jq -r '.data.cache_passes.passes')"
    say "  cache passes before: $before, after: $after"
    local result
    result="$(ask 'Did the desktop come back intact (windows, wallpaper, no flicker)?')"
    if [ "$result" = "pass" ] && [ "$after" = "$before" ]; then
        result="fail"
        say "  the pass counter did not move; the deep pass did not run"
    fi
    record ebb-off "$claim" "$result" "passes $before -> $after"
}

step_hotplug() {
    local claim="output hotplug on real connectors"
    header hotplug "$claim" screen
    need hotplug "$claim" tidectl || return
    say "  Use a SECOND monitor only; never unplug the one you are looking at."
    say "  Command: tidectl outputs   (before and after)"
    say "  Unplug that monitor's cable, wait 3 s, plug it back in."
    wait_enter
    if [ "$DRY_RUN" -eq 1 ]; then
        say "  [dry-run] would print tidectl outputs before and after the replug"
        return
    fi
    local before after
    before="$(tidectl outputs | cut -d' ' -f1 | sort | tr '\n' ' ')"
    say "  outputs now: $before"
    local _
    read -r -p "  Replug the cable now, then press Enter once the monitor is back: " _
    after="$(tidectl outputs | cut -d' ' -f1 | sort | tr '\n' ' ')"
    say "  outputs after: $after"
    local result
    result="$(ask 'Did the monitor go away and return with its windows and layout intact?')"
    if [ "$before" != "$after" ]; then
        say "  note: the output list changed between the two readings"
    fi
    record hotplug "$claim" "$result" "outputs: $before -> $after"
}

step_touch_rotate() {
    local claim="touch on a rotated output: calibration_matrix or udev matrix"
    header touch-rotate "$claim" screen
    need touch-rotate "$claim" tidectl || return
    if [ "$DRY_RUN" -eq 0 ] && ! tidectl devices 2>/dev/null | grep -qi touch; then
        say "  skipped: tidectl devices lists no touch device (needs a touchscreen)"
        record touch-rotate "$claim" skip "no touch device"
        return
    fi
    local config="${XDG_CONFIG_HOME:-$HOME/.config}/tidewm/config.wave"
    if [ "$DRY_RUN" -eq 1 ]; then
        say "  [dry-run] needs a touchscreen; skipped when tidectl devices lists none"
        say "  [dry-run] would read udevadm info for each ID_INPUT_TOUCHSCREEN device (LIBINPUT_CALIBRATION_MATRIX)"
        say "  [dry-run] would grep calibration_matrix in $config"
        say "  [dry-run] would rotate the first enabled output with: wlr-randr --output <name> --transform 90"
        say "  [dry-run] would ask you to touch the four corners, then restore the original transform"
        return
    fi
    need touch-rotate "$claim" udevadm wlr-randr jq || return
    local dev props found=0
    for dev in /sys/class/input/event*; do
        props="$(udevadm info -q property -p "$dev" 2>/dev/null)"
        printf '%s\n' "$props" | grep -q '^ID_INPUT_TOUCHSCREEN=1' || continue
        found=1
        say "  $(basename "$dev"): $(printf '%s\n' "$props" | grep -E '^(ID_MODEL|LIBINPUT_CALIBRATION_MATRIX)=' | tr '\n' ' ')"
    done
    if [ "$found" -eq 0 ]; then
        say "  skipped: udev reports no touchscreen"
        record touch-rotate "$claim" skip "no udev touchscreen"
        return
    fi
    say "  (no LIBINPUT_CALIBRATION_MATRIX above means udev supplies none)"
    say "  calibration_matrix in $config:"
    grep -n calibration_matrix "$config" 2>/dev/null || say "    none found (included files are not searched)"
    local out cur
    out="$(wlr-randr --json 2>/dev/null | jq -r '[.[] | select(.enabled)][0].name // empty')"
    cur="$(wlr-randr --json 2>/dev/null | jq -r --arg o "$out" '.[] | select(.name==$o) | .transform // "normal"')"
    if [ -z "$out" ]; then
        say "  skipped: wlr-randr reports no enabled output"
        record touch-rotate "$claim" skip "no output"
        return
    fi
    say "  Output $out will turn from transform $cur to 90, and back afterwards."
    say "  Then touch the four corners of the screen, one at a time."
    wait_enter
    RESTORE_OUTPUT="$out"
    RESTORE_TRANSFORM="$cur"
    if ! wlr-randr --output "$out" --transform 90; then
        record touch-rotate "$claim" fail "rotating $out was refused"
        return
    fi
    local result
    result="$(ask 'Did every corner touch land under your finger on the rotated screen?')"
    wlr-randr --output "$out" --transform "$cur" >/dev/null 2>&1
    RESTORE_OUTPUT=""
    RESTORE_TRANSFORM=""
    say "  restored transform $cur on $out"
    record touch-rotate "$claim" "$result" "$out $cur -> 90 -> $cur"
}

# ---- driver ---------------------------------------------------------------

wanted() {
    local id="$1"
    if [ -n "$ONLY" ]; then
        case ",$ONLY," in
            *",$id,"*) return 0 ;;
            *) return 1 ;;
        esac
    fi
    if [ "$SAFE_ONLY" -eq 1 ]; then
        case "$SCREEN_STEPS" in
            *" $id "*) return 1 ;;
        esac
    fi
    return 0
}

if [ "$LIST" -eq 1 ]; then
    for id in $STEPS; do
        case "$SCREEN_STEPS" in
            *" $id "*) say "$id [SCREEN]" ;;
            *) say "$id" ;;
        esac
    done
    exit 0
fi

if [ "$DRY_RUN" -eq 0 ]; then
    if ! have tidectl || ! in_session; then
        say "tidectl cannot reach a running TideWM. Run this inside a native session." >&2
        exit 1
    fi
    if [ "$(tidectl diagnostics --json 2>/dev/null | jq -r '.data.backend // empty' 2>/dev/null)" = "winit" ]; then
        say "This is a nested session. These checks are for a native session." >&2
        exit 1
    fi
    mkdir -p "$STATE_DIR"
    : >"$RESULTS"
    say "Results file: $RESULTS"
    say "Safe steps run first. Steps marked [SCREEN] blank or change the screen."
else
    say "Dry run: nothing is executed, asked or written."
fi

for id in $STEPS; do
    wanted "$id" || continue
    case "$id" in
        touch) step_touch ;;
        tablet) step_tablet ;;
        inhibit) step_inhibit ;;
        overview) step_overview ;;
        gamma) step_gamma ;;
        modeset) step_modeset ;;
        dpms) step_dpms ;;
        ebb-off) step_ebb_off ;;
        hotplug) step_hotplug ;;
        touch-rotate) step_touch_rotate ;;
    esac
    cleanup
done

say ""
if [ "$DRY_RUN" -eq 0 ]; then
    say "Done. Results: $RESULTS"
    say "Flip a doc row only for a 'pass' line; see docs/tasks/native-verify-checklist.md."
fi
