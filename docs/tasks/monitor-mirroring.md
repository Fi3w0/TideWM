# Monitor mirroring

Opened 2026-12-10 (picked by Claude; Fi3w0 delegated the choice). Status: implemented and verified nested; native DRM run outstanding.

Show one output's content on another, scaled to fit and letterboxed (aspect kept, black bars), like a presentation mirror. Opt-in via config and actions; unmirroring restores the normal layout.

## Surface

- Config: `output <name> { mirror = <source> }`. `<name>` and `<source>` use the existing output matcher (connector or `make model serial`).
- Actions (keybinds and `tidectl action`): `mirror-output:<target>:<source>`, `unmirror-output:<target>`. Same path for both.
- IPC: `outputs` entries carry `mirror_of` (source connector or null). A mirrored target stays listed. `output-changed` fires on change.

## Design

- A mirrored target leaves the desktop exactly like an unplugged monitor (`Tide::disconnect_output`): windows and workspaces move to a fallback and keep their home, layer surfaces on it are closed, the `wl_output` global is retracted, the pointer cannot enter. Its scanout surface stays alive. Unmirror runs `connect_output`, so workspaces return through the workspace-home path.
- Rule: a mirror target cannot be a source and a source cannot be a target. That makes cycles and chains impossible; self-mirror is refused; virtual outputs cannot be targets (no display), but can be sources.
- Render: the source is rendered through the capture path (`CaptureCompletion::Mirror`) into an offscreen texture each time the source output renders. The target draws that texture scaled to fit, centered, on black. Different mode, refresh and scale work because the texture is sampled by the target compositor.
- Source unplug or removal restores its targets; a config-owned mirror comes back by itself when the source returns. `unmirror-output` on a config-owned mirror lasts until the next config reload.

## Verification

- Automated: letterbox unit tests, config and action parsing, five fixture tests, the full gate.
- Nested: a virtual output V1 mirrored onto the winit window (1375x900, scale 1.25) shows the whole source frame letterboxed with 63 px bars, follows a second window opening, survives repeated mirror and unmirror, and refuses self, virtual-target and unknown names. The winit target has no `wl_output` while mirrored, so `grim` cannot capture it; the picture was read from the target framebuffer with a temporary debug dump (not committed).
- Not run: real DRM (HDMI-A-2 2560x1440@144 scale 1.25 mirroring DP-4 1920x1080@180, NVIDIA and AMD).
