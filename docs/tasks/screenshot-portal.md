# Screenshot portal

Branch `wip/screenshot-portal` off `test/integration-2026-12-02` (0.92.65). No version bump.

## Goal

TODO Next #6: `org.freedesktop.impl.portal.Screenshot` (`Screenshot`, `PickColor`) in TideWM's own
portal backend instead of falling through to gtk. Accept with a Flatpak screenshot app and a
browser colour picker (native proof, still owed).

## Findings

- The ScreenCast backend does not export `org.freedesktop.impl.portal.Request` objects. Screenshot
  and PickColor do, so the frontend can `Close` a waiting colour pick.
- `pick-color` already queues a one-pixel output capture and applies `block_capture`; its pick state
  waits on a `UnixStream` reply. The portal reuses it unchanged by giving it one end of a socket pair
  (a lease with no connection count, `ConnectionLease::detached`), then reading the one JSON line.
- Output frames already exist as the monitor-stream capture (`CaptureCompletion::Screencast`) with
  the session lock and `block_capture` blackout in the shared readback. A screenshot reuses it with
  a `Hidden` cursor `FrameTarget`, so `capture.rs` is untouched.
- Default scope: all outputs in one image (GNOME and KDE take the whole desktop). The portal spec has
  no output option.
- No chooser or region primitive exists, so `interactive=true` takes the screenshot directly when allowed.
- xdg-desktop-portal 1.20.4 (strings in the installed binary show `permission_store_checked` and the
  `Calling Screenshot with interactive=%d` log line) only runs its own permission prompt for
  non-interactive requests, so the backend must not shoot for a sandboxed app unless
  `permission_store_checked` is true. `may_capture` enforces that.

## What changed

New modules in `src/screencast/`, one concern each:

- `screenshot_portal.rs`: the DBus interface (version 2), the Request object, limits (two
  screenshots at once, bounded app id and handle), the screenshot wait loop.
- `screenshot_pick.rs`: `PickColor`, the socket pair to the `pick-color` flow and the bounded reply
  read.
- `screenshot_request.rs`: compositor-thread side. Queues one capture per output with its layout
  placement, or starts the pick.
- `screenshot_compose.rs`: joins frames by layout at the highest output scale, with caps (16384 an
  edge, 100 Mpx).
- `screenshot_file.rs`: cache directory, private PNG, `file://` URI, keeps the 16 newest.

Shared-file edits (kept small):

- `src/screencast/mod.rs`: four `mod` lines, `ScreencastEvent::Screenshot`, one match arm.
- `src/screencast/dbus.rs`: `ScreenshotPortal::new` and one `serve_at`.
- Review fixes: permission gate (`may_capture`), powered-off outputs skipped and frameless outputs
  dropped, `pick_waiting` after `begin_pick` for the close race, shared rounded edges in the compose
  step (1.5 scale pair test).
- `src/tide_core/ipc.rs`: `ConnectionLease::for_test` renamed `detached` and also built with the
  `screencast` feature (call sites in 4 test files renamed).
- `share/xdg-desktop-portal/tidewm.portal`: Screenshot added to `Interfaces=`.
- `share/xdg-desktop-portal/tidewm-portals.conf`: `org.freedesktop.impl.portal.Screenshot=tidewm`.
- `DOCUMENTATION.md` (new "Screenshot portal" section and table row), `TECHNICAL_REPORT.md`.

## How verified

- Unit tests: layout join (single, fractional scale, mixed scale, negative origin, gaps, padded
  stride, bad input, caps), file mode and decode round trip, pruning, URI encoding, colour reply
  parsing, slot limit, bounded reply read, socket shutdown seen as hangup by `pick_waiting`.
- Nested, private `dbus-run-session`, empty config, `busctl`: version is 2; `Screenshot` (with and
  without `interactive`) returns a `file://` URI of a valid 1375x900 PNG showing the desktop, mode
  0600 in a 0700 directory; an oversized app id gives response 2; `PickColor` times out with
  response 1; `Request.Close` from the same connection ends a waiting `PickColor` at once with
  response 1 and a later screenshot still works. No TideWM warnings in the log.

## Not verified (native checks owed)

1. A Flatpak screenshot app (for example the Spectacle or GNOME Screenshot flatpak) takes a screenshot and can open the file under `~/.cache/tidewm/screenshots`. The
   sandbox may not see the host cache directory; if it does not, the file needs a location the
   frontend or app can read (see open questions).
2. A browser colour picker (Firefox or Chromium eyedropper, or `gnome-color-chooser`) gets the pixel
   after a left click; right click or Escape-equivalent cancels.
3. A `block_capture` window under the click reads black, and is black in a screenshot.
4. Two monitors with different scales: the joined picture lines up.

## Open questions for Fi3w0

- Permission: sandboxed apps without `permission_store_checked` (all interactive ones) are refused
  with response 2 until a dialog exists. Options: (a) keep refusing; (b) a compositor-drawn "allow this app" confirmation;
  (c) reuse the chooser IPC for a confirmation. (b) and (c) are look-and-feel, not built.
- `interactive=true`: no picker exists. Options: (a) keep taking it directly (current); (b) region
  and window selection overlay drawn by the compositor, then the same capture; (c) ask a shell over
  the chooser IPC the way ScreenCast does. Not built.
- Scope: all outputs joined (current). Option: only the focused output, which sidesteps resampling
  but surprises users on multi-monitor setups.
- Location: cache directory (current, as asked). Option: `$XDG_PICTURES_DIR/Screenshots` like
  GNOME, which Flatpak apps with a Pictures permission can read.

## Changelog draft

CHANGELOG.md: Screenshot and colour-picker portal requests are now answered by TideWM itself
(screenshot tools and browser colour pickers work in Flatpak apps, `screencast` feature).

DEV_CHANGELOG.md: Added `org.freedesktop.impl.portal.Screenshot` v2 to the screencast DBus
connection (`screenshot_portal.rs`). `Screenshot` queues a `Hidden`-cursor monitor-stream capture per
output via `ScreencastEvent::Screenshot` (`screenshot_request.rs`), polls the frame targets off the
DBus executor, joins them by layout at the highest output scale (`screenshot_compose.rs`) and writes
a 0600 PNG under `$XDG_CACHE_HOME/tidewm/screenshots` keeping the newest 16 (`screenshot_file.rs`).
`PickColor` gives the `pick-color` flow one end of a socket pair (`ConnectionLease::detached`) and
reads its reply line; the Request object's `Close` shuts the socket so the pick ends. The portal
files route `Screenshot` to `tidewm`.
