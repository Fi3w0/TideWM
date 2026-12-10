# Screencast cursor metadata mode

Opened 2026-12-10. Status: in progress (subagent).

## Problem

Discord (Vesktop) casts show no pointer. Verified natively on 0.92.42 with dbus-monitor:
Chromium's SelectSources sends no `cursor_mode` because the portal advertises
`AvailableCursorModes = 3` (Hidden | Embedded) and Chromium only asks for Metadata (4).
The portal default is Hidden, so `tidectl screencasts` shows `cursor=hidden`.

## Decision (Fi3w0, 2026-12-10)

Add the Metadata cursor mode (bit 4) like GNOME and KDE. Hidden and Embedded keep working.

## Plan

- Advertise `CURSOR_MODES = 1 | 2 | 4`; store the requested mode (not a bool) per session/stream.
- Metadata streams: offer `SPA_META_Cursor` in the stream params; on each frame fill position
  (stream-local, physical px), hotspot, and the cursor bitmap (ARGB/BGRA) when it changes,
  id 0 / zero position when the pointer is off the captured output or window. Do not draw
  the cursor into the frame. Window casts: position relative to the window, hidden outside it.
- Cursor image changes alone must still produce a frame (metadata update) for metadata streams.
- Bound bitmap size (e.g. 256x256 max) and validate metadata region size before writing.
- `tidectl screencasts` reports `cursor=metadata`; chooser protocol lists it if applicable.

## Verify

Gates; unit tests for mode parsing and meta packing; nested: Chromium/Firefox cast shows the
pointer moving. Native (Fi3w0): Discord window + monitor share show the pointer; OBS still fine.
