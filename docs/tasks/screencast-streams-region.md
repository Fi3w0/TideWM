# Portal ScreenCast v6, multiple streams, region sources

Opened 2026-12-10 (TODO › Next 3 and 5, worktree agent `screencast-streams`). Status: done on
`wip/screencast-streams`, native check pending. No built-in region picker: that is a look decision
for Fi3w0 (options below).

## Goal

1. The portal backend claimed ScreenCast interface version 4 and ignored `multiple`. Implement what
   versions 5 and 6 add and return several streams when an app asks.
2. Region sharing: an area of a monitor as a screencast source. TideWM must not ship a new picker
   look without Fi3w0, so build the backend plumbing and let a chooser supply the region.

## Findings

- Spec. The installed xdg-desktop-portal 1.20.4 ships
  `/usr/share/dbus-1/interfaces/org.freedesktop.impl.portal.ScreenCast.xml` describing version 5:
  `multiple` (`b`, SelectSources: "The array will contain a single stream if 'multiple' ... was set
  to 'false', or at least one stream if 'multiple' was set to 'true'"), stream `mapping_id` (`s`,
  "added in version 5", libei region matching for RemoteDesktop). Upstream `main`
  (`data/org.freedesktop.impl.portal.ScreenCast.xml`) describes version 6, which adds stream
  `pipewire-serial` (`t`): "The PipeWire `object.serial` for this stream's node ... never reused.
  Consumers should prefer the serial ... via `PW_KEY_TARGET_OBJECT`". Nothing else changed in 5 or 6.
- PipeWire copies the bound global's properties onto the `pw_stream` before it reports Paused, so
  `object.serial` is read from `stream.properties()` (the pipewire-rs constant is behind a newer
  feature gate than TideWM's `v0_3_34`, so the key is spelled out). Checked against `pw-dump`.
- Region primitive. No `pick-region` exists (only `pick-window` and `pick-color`, both IPC actions
  with a crosshair). The capture core already crops for wlr-screencopy (`output_capture_rect`), and
  TODO › Design has "Region picker scope" open. So the region comes from the chooser protocol
  (`chooser_cmd` program or `chooser_ipc` shell), which any program can drive (slurp, a shell).

## What changed

- `screencast/portal_streams.rs` (new): `SelectSources` parsing (`types`, `multiple`), one
  PipeWire worker per chosen source, the per-stream result (`position`, `size`, `source_type`,
  `mapping_id`, `pipewire-serial`), IPC tracking per stream. `portal.rs` claims version 6; a session
  holds a list of stream handles and is alive while any stream is. Stopping one stream from IPC ends
  the session.
- `ScreencastEvent::PickSource` carries a `PickerPrompt` (app, persist, multiple) and answers
  `Option<Vec<SourceChoice>>` (`PickResponse`). The built-in picker still answers one source.
- Chooser protocol (still version 1, backwards compatible): request `multiple` is real now, new
  request flag `regions`, new `region` selection `{output, x, y, width, height}` (logical, output
  local, edges 1..32768, must overlap the monitor). Schemas, sample request and `tidectl
  chooser-test` updated.
- `ScreencastSource::Region { output, region: CastRegion }` (`screencast/region.rs`). Frames
  (`region_frames.rs`) render the output and crop the readback (`capture/region.rs`:
  `output_capture_rect` moved out of `handlers/screencopy.rs`, plus `crop_frame`). Region streams
  are MemFd only (`dmabuf_caps::for_source`). Metadata cursor positions are region-relative.
  `tidectl screencasts` shows `kind: region` with the rectangle.
- `screencast { chooser_regions = false }` (new, default off): a chooser that sets it gets
  `regions = true` in its requests and is asked even for a lone monitor, so a one-monitor setup can
  share a region. Off keeps the old auto-select (review fix: existing choosers never answer regions).
- Review fixes: `choices_for` dedups on the resolved source (two regions that clamp to the same
  rectangle are one stream); region frames are cropped straight from the readback and
  `block_capture` rects are shifted onto the crop (no full-output copy); a D-Bus wire round trip
  test for the format 2 token.
- Restore: format 1 tokens unchanged for one source (OBS "remember" keeps working; tokens from
  before still decode). New `kind = "region"` entry. Several sources get a format 2 token
  `("tidewm", 2, <aa{sv}>)` (`restore_session.rs`); it restores only when every entry resolves to a
  distinct source and the request takes several sources.
- Not done: Mutter `RecordArea` (dbus.rs is at its size ratchet; the portal is the path apps use),
  real `position` for monitor streams (still `(0, 0)`, as before), `size` in logical units.

## How verified

- Gates: archcheck ok, fmt ok, clippy `-D warnings` ok, tests 2166 + 126 + 19 + 9 pass, default
  feature `cargo check --all-targets` ok.
- Unit tests: option parsing, stream entries (v5/v6 keys, no serial key when unknown), mapping ids,
  region bounds/clamp/crop, buffer-rect scaling, protocol region validation and schema bounds,
  list tokens (round trip, bounds, bad entries, epoch), region tokens, restore of several sources.
  Fixture test: a real chooser script picks a region (clamped at the output edge) and, with
  `multiple`, a monitor plus a window; two selections without `multiple` fall back to the picker.
- Nested (own `dbus-run-session`, winit output 1375x900 at 1.25, kitty, a test chooser): property
  `version` = 6; a region session returned one 400x250 stream (320x200 logical) with
  `mapping_id` `tidewm-winit-0-320x200+40+30`; a `multiple` session returned three streams (region,
  monitor, window) with distinct mapping ids; every `pipewire-serial` matched `object.serial` in
  `pw-dump`. A scratch PipeWire consumer pulled frames from all four nodes at the right sizes, and
  the region frame equals the `grim -o winit-0` capture cropped at (50, 38) pixel for pixel.
  Region and list tokens restored without the chooser; a list token for a one-source request ran
  the chooser. No WARN or ERROR in the log.
- Not verified: through the real xdg-desktop-portal frontend, and with real apps. Native checks for
  Fi3w0: OBS "remember" still restores after a relog (one source, format 1 token); a browser or OBS
  share with a region chooser script; an app that sets `multiple` (OBS does not; gnome-remote-desktop
  and some WebRTC test pages do).

## Open questions for Fi3w0

Region picker look (needed before the built-in picker can offer regions or a `pick-region` IPC
action exists):

1. Crosshair drag like `pick-window`: dim every output, drag a rectangle, live size label, Enter or
   release to accept, Escape cancels. Closest to slurp and KDE Spectacle. Smallest to build.
2. A "Region" card in the built-in picker's Screens tab that hands off to option 1 and returns to the
   picker with a preview of the chosen area. Keeps one entry point for apps.
3. No compositor-drawn picker: ship a `pick-region` IPC primitive whose drawing is left to the
   shell (Abyssal draws it as a layer surface and answers with the rectangle), plus a shipped
   `slurp` chooser example for users without a shell.

## Changelog draft

- CHANGELOG.md: Screen sharing can stream several sources at once when an app asks, and a chooser
  can share a region of a monitor; the portal backend now speaks ScreenCast version 6.
- DEV_CHANGELOG.md: Portal ScreenCast backend claims interface version 6. `SelectSources` honours
  `multiple`; `Start` opens one PipeWire worker per chosen source (`portal_streams.rs`) and each
  stream reports `mapping_id` (v5) and `pipewire-serial` from the node's `object.serial` (v6).
  `PickSource` answers a list (`PickResponse`). New `ScreencastSource::Region` (`CastRegion`,
  logical output-local) streamed by cropping the output readback (`capture/region.rs`,
  `region_frames.rs`), MemFd only, region-relative metadata cursor. Chooser protocol v1 gains
  `regions` and a `region` selection; `multiple` follows the request. Restore tokens add a
  `region` kind and a format 2 list token for several sources; single-source tokens stay format 1.
  New `screencast { chooser_regions }` (default off) offers regions to a chooser and asks it even
  for a lone monitor; off keeps the old auto-select.
