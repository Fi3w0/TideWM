# TideWM Documentation

> Prefer the searchable web wiki, guides, and interactive config sandbox? Visit **[tidewm.fiwlabs.dev](https://tidewm.fiwlabs.dev)**. This file stays as the single-file legacy Markdown reference for offline reading and repo search.

Full reference for configuring and controlling TideWM: every config key, every action string, IPC, and the protocol matrix.

- [Command-line flags](#command-line-flags)
- [Config file](#config-file)
- [Wallpaper behavior](#wallpaper-behavior)
- [Config reference](#config-reference)
- [Action strings](#action-strings)
- [IPC and `tidectl`](#ipc-and-tidectl)
- [Protocol matrix](#protocol-matrix)

## Command-line flags

| Flag | Notes |
| --- | --- |
| `-c, --config <path>` | Load this file instead of `$XDG_CONFIG_HOME/tidewm/config.wave`. Applies to the hot-reload watcher too, not just the initial load. |
| `-s, --spawn <command>` | Spawn one specific command right after startup, instead of nothing. Quoted arguments work, but no shell parsing (same rule as the `spawn` config key). |
| `-v, --version` | Print the version and exit. |
| `-h, --help` | Print usage and exit. |
| `--validate` | Re-read the config once and exit without starting a session: 0 when the running compositor would accept it, 1 when it would reject it. Only `-c, --config` and `--strict` may accompany it. |
| `--strict` | With `--validate`, exit 1 on warnings too. |

`TideWM --validate [-c <path>] [--strict]` is the headless config check for packaging scripts, CI and a look before relogging. Nothing is created: a missing file is an error instead of a first-run default, and no display, backend or socket is opened. Without `-c` it reads the usual config location, and with neither `XDG_CONFIG_HOME` nor `HOME` set it asks for `-c` instead of falling back to a temporary directory. `--help` and `--version` cannot be combined with `--validate`.

A clean config prints `ok` on stdout and exits 0. A load error prints `error: ...` on stderr and exits 1. Config warnings print on stderr as `warning: file:line: message` when a source position is available, including for settings from an included file. A misspelled setting or block can include a suggested correction. Warnings leave the exit code at 0 unless you pass `--strict`, which exits 1.

No backend runs, so the `tide` table holds empty defaults (`tide.backend` and `tide.gpu.vendor` are empty strings, `tide.outputs` is empty, `tide.workspace` is `0`): `tide.gpu.vendor` and the other hardware conditionals do not see the machine, and a hardware-specific branch is only checked by running the same command on the target machine. CI example: `TideWM --validate -c config.wave`.

When launched inside an existing desktop session, the nested output follows the host window's monitor refresh and scale. Moving it between monitors updates refresh even when size and scale stay the same. If the host temporarily reports no refresh, TideWM retains the last known rate; before any monitor report it uses a 60 Hz fallback. Reported valid rates are not restricted to a fixed hardware range. Frame deadlines skip missed periods instead of adding rendering time to each period; the host compositor still controls actual presentation.

Shortcuts in a nested session: the host desktop sees every key first and may grab some shortcuts, often the ones that use Super, before the nested TideWM gets them. If a bind does nothing in the nested window, the host probably took it. In the copied test config, define a different modifier, for example `@mod = ALT`, so every `$mod` bind uses it, and keep your live config on its usual modifier.

## Config file

`$XDG_CONFIG_HOME/tidewm/config.wave`, or `~/.config/tidewm/config.wave` if `XDG_CONFIG_HOME` isn't set (or the path given to `--config`, see above). Written out on first run as a short starter file, together with `keybinds.wave` and `ebb.wave`: it only holds what people usually change, with a note on each section and a link to this reference, and everything it leaves out keeps the default listed here. TideWM never rewrites an existing file, so a config from an older version keeps its own lines. Almost every change hot-reloads on save — no restart needed — and a bad edit is shown in a persistent compositor-owned panel that reserves space above tiled windows (with file/line detail) while the previous config keeps running. Fixing the file clears the panel; the existing short reload/debug toast remains separate. Config warnings also appear in `tidectl diagnostics`. They include the source file and line when available and suggest corrections for nearby setting or block names. `engine` is hot-reloadable too: a change migrates every live window between the Classic and Ocean models in place instead of requiring a restart (workspace stacks become reefs laid out on the lateral line, and back; see the Ocean section below for the mapping). Startup-owned exceptions are `xwayland { enabled }` and Ocean reef/bookmark declarations; changing one shows a restart-required warning. Ocean's `camera_step` remains hot-reloadable. Keyboard layout and already-connected touchpads also apply immediately.

### Wave format

TideWM's own config format. The surface is declarative data, and underneath it is Lua: every value is an expression, and statements (`if`, `for`, `fn`, `script`, `on`) are first-class. Read `WAVE.md` for the design rationale and the exact desugaring contract; this section is the working summary.

A line is one of three things:

- **`key = value`**, a setting. The value is a typed literal (number, `true`/`false`, a color like `#8EDDFF`, a duration like `600ms`/`1.5s`/`90m`, a bare string like `spawn:kitty` or `SUPER+Return`, a `[list, of, things]`), or an expression: `gaps = 8 * scale`, `deep = primary.darken(0.35)`.
- **`name { ... }`**, a block, written over several lines or on one line: `border { width = 2 }`, `rule { app_id = kitty max_fps = 30 }`. Entries in a one-line block are separated by whitespace or `;`, blocks may nest (`input { touchpad { tap_to_click = true } }`), a nested block after a leaf needs a `;` in front, and `wavefmt` expands one-line blocks to the multi-line form. `vessels { }` means "all defaults". See [WAVE.md](WAVE.md#inline-blocks). `output eDP-1 { ... }` and `rule { ... }` are blocks; a block's keyword becomes a Lua table you can reference (`theme.primary`), and inside a block, sibling fields resolve: `deep = primary.darken(0.35)` reads the `primary` leaf above it.
- **A statement**: `@name = value` defines a variable, `include "path.wave"` includes, `bind`, `if`, `for`, `fn`, `script`, `on`.

**`@` defines, `$` references.** `@mod = SUPER` defines a variable (the only place `@` appears); `$mod` in a bare string references it (the only place `$` appears); expressions use the plain name (`drag_modifier = mod`). Quoted strings are literal: `"$HOME"` in a spawn command is verbatim text. An undefined `$name` is a compile error with the fix in the message. `$wave(a, b, c, ...)` in a bare string is the portable-candidate builtin: it resolves to the first candidate that is a real executable (directly or via `$PATH`), falling back to the last candidate untried — `terminal = wave(kitty, alacritty, foot)` is the expression form of the same thing. A candidate can be a whole command (`wave("wofi --show drun", "rofi -show drun")`): its first word is the program that has to be installed. When no candidate is installed and a bind spawns the fallback anyway, the press does nothing and logs once at debug level instead of showing an error card. A bare `--` starts a comment, so quote candidates that contain one.

```wave
@mod = SUPER
terminal = wave(kitty, alacritty, foot)

bind $mod+Return { spawn-terminal }
bind $mod+Q      { close-window }
bind $mod+D      { "spawn:rofi -show drun" }
```

Binds are node form: `bind <combo> { <action> }`, one action per line (or comma-separated on one line). `terminal` is a top-level key, not a `@name` variable — reference it as `$terminal` only after defining `@terminal = ...`.

**Memory sizes are values.** `400MB * 2` is `800MB`; `1GB + 500MB` is `1.5GB`. `B`, `KB`, `MB`, and `GB` use decimal bytes (1 MB = 1,000,000 B); `KiB`, `MiB`, and `GiB` use powers of 1024. Size arithmetic keeps the left operand’s unit and requires nonnegative whole bytes, at most 9,007,199,254,740,991 B. Variables, lists and `tidectl eval` support sizes. Quoted sizes remain strings. Sizes do not add size support to unrelated numeric configuration keys.

**Typed values.** Durations and colors are real values with math: `600ms * 2` is `1200ms`, `1.5s * 2` is `3s`, `2 * 300ms` is `600ms`; `primary.darken(0.35)` and `primary.lighten(0.15)` derive real palette colors. `alpha(a)` is accepted in the same expressions but currently a no-op — it returns the color unchanged rather than adjusting its alpha, matching the config surface's own "alpha in the color form is ignored" behavior (see the `ripple { }` `color` field below). Every duration key accepts a unit (`cursor_hide_after = 2s`) or a bare millisecond number.

**Reactive config.** `on "event" { ... }` registers a handler body that runs when the event fires, with the live `tide` table (`tide.backend`, `tide.gpu.vendor`, `tide.outputs`, `tide.workspace`) refreshed first:

```wave
on "workspace-changed" {
    if tide.workspace == 3 then
        spawn("kitty --class notes")
    end
}
```

`spawn(cmd)` and `action(string)` inside a handler queue an action that runs after the dispatch. Events: `window-opened`, `window-closed`, `window-changed`, `workspace-changed`, `focus-changed`, `urgent-changed`, `depth-changed`, `depth-settings-changed`, `depth-background-changed`, `config-reloaded`, `layout-changed`, `device-added`, `device-removed`, `output-changed`, `mode-changed`, `engine-changed`, `scroll-changed`, `ebb-warning`, `ebb-pressure`, `system-bell`, `screencast-started`, `screencast-stopped`, `screencast-changed`, `screencast-choose`, `screencast-choose-closed`, `overview-changed`, `region-picked`, `region-pick-cancelled`. The `device-*` events come from the udev backend and the `screencast-*` events from builds with the `screencast` feature. A handler is called with no arguments: it knows which event fired from where it was registered and reads the current state from the refreshed `tide` table, but it does not receive the event payload (use `tidectl subscribe` for that). A handler that errors logs a warning and the next one still runs.

The same `tide` table powers hardware conditionals at load time: `if tide.backend == "udev" and tide.gpu.vendor == "nvidia" then ... end`. `tide.backend` is `"udev"` on a standalone session and `"winit"` when nested. `tide.gpu.vendor` is `"nvidia"`, `"amd"`, `"intel"` or `"unknown"`: it starts from the lowest-numbered DRM card in sysfs, and the udev backend replaces it with the GPU it actually selects. `tide.outputs` is a list of `{ name, width, height }` for the connected outputs, and `tide.workspace` is the active workspace on the first output (`0` in Ocean or with no output).

**Timers.** `tide.after(delay, fn)` runs `fn` once and `tide.every(interval, fn)` runs it repeatedly (both return an integer id); `tide.cancel(id)` stops either and returns a boolean. `delay` and `interval` are milliseconds, or a duration variable (`@settle = 2s`, then `tide.after(settle, fn)`; a `2s` literal does not parse inside raw Lua). `after` accepts `0` to `24h`, `every` `16ms` to `24h`, and at most 64 timers live at once; anything else is a Lua error at the call. Callbacks run on the compositor thread like `on "event"` handlers: `spawn(cmd)` and `action(str)` work, the `tide` table is refreshed first, and the handler instruction and time budget and `lua_memory_limit` apply. A failing callback is logged (rate limited) and a repeating timer that fails three times in a row is stopped. A config reload drops every timer and the new config registers its own; timers keep running while the session is locked. Full details and an example are in [WAVE.md](WAVE.md#timers).

**Live queries.** `tidectl eval <expression>` evaluates on the running session's Lua — config variables, section tables, and the live `tide` table are all answerable (`tidectl eval "tide.workspace"`, or `tidectl eval "theme.primary"` when your config has a `theme { }` block).

**Multi-file:** `include "path.wave"` as its own statement, repeatable (one per line), in any file (the main one, or one it includes). Each path resolves relative to the file that lists it; `~/` expands to your home directory. Rules:

- `input { }`, `input { touchpad { } }`, `input { mouse { } }`, `input { trackpoint { } }`, `input { trackball { } }`, `cursor { }`, `env { }`, `gpu { }`, `switch_events { }`, and a given `mode <name> { }` merge field-by-field across files — the same key set from two files combines rather than one replacing the other.
- `input { device <name> { } }`, `output <name> { }`, `rule { }`, and `layer_rule { }` blocks accumulate — entries from every file all end up present. Later device blocks with the same exact name replace only the fields they set.
- A later `include` overlays an earlier one.
- **The including file's own keys always win over anything it includes.** If `config.wave` includes `overrides.wave`, and both set `gaps`, `config.wave`'s own value wins — put an override directly in the file doing the including, not in a file you list last.
- A broken include (missing, unreadable, unparseable, or a cycle) is skipped with a warning; it doesn't fail the whole config.
- The config directory is watched recursively (`*.wave` files only, dotfiles/dotdirs skipped): editing any included file hot-reloads exactly like editing the main file. A save is one reload: events are coalesced until the files have been quiet for 150 ms, and a `tidectl reload` run right after the save absorbs the pending watcher reload instead of being followed by a second one.
- An unrecognized *top-level key* (`key = value`) warns and is ignored. An unrecognized *block keyword* is different: if its body only sets keys that aren't valid at the top level, it's indistinguishable from a Lua computation block like `theme { }` and is silently dropped with **no warning at all**. A misspelled block name therefore does nothing, silently.

### wavefmt

`wavefmt` prints, or rewrites, Wave files in the canonical layout. It is built from this repository (`cargo build --bin wavefmt`) and uses the same formatting code as the compositor. It takes one or more file paths. It does not read stdin and has no output-path option.

| Flag | Notes |
| --- | --- |
| none | Print each formatted file to stdout. |
| `-w`, `--write` | Rewrite each file in place through a temporary file next to it. Permissions are kept, a symlink is followed to the real file, and a file that is already formatted is left alone. |
| `-c`, `--check` | Write nothing. For each file that is not formatted, print `wavefmt: <file>: would reformat` on stderr. With `-c` and `-w` together, `-c` wins. This `-c` is `--check`, not a config path. |
| `-h`, `--help` | Print usage on stderr and exit 0. |

Exit codes: `0` when every file was read and, with `-c`, was already formatted. `1` when a file could not be read or written, or `-c` found one that needs formatting. `2` for an unknown flag or no file. Example: `wavefmt -w config.wave keybinds.wave`.

## Wallpaper behavior

TideWM provides the bundled `assets/tide-aqua-4k.png` artwork by default, so a fresh session needs no separate daemon. The source is decoded once at its native 3840×2160 resolution and scales to each output with centered `cover` cropping. Standard Wayland layer-shell background clients render above it. Set `builtin_wallpaper = false` when using an external wallpaper daemon to skip the bundled image's decode and texture.

Video wallpapers work through a layer-shell player such as `mpvpaper`. For example:

```wave
builtin_wallpaper = false
spawn = ["mpvpaper -p -o 'loop-file=inf no-audio terminal=no' HDMI-A-1 /path/to/video.mp4"]
```

Use separate commands for different videos on each output. Add the hardware-decoding option supported by your player/GPU and verify the decoder actually selected; the NVIDIA test here required `hwdec=nvdec-copy`, because `nvdec` fell back to software. Animated backgrounds cause blur and custom shaders to update, so measure their cost with your actual windows.

Layer callbacks follow actual render visibility. `mpvpaper -p` can pause while its surface is fully occluded, and resumes when exposed. Visible backdrop effects keep layer clients updating because glass and shaders may still sample them. Occlusion requires client-provided opaque regions: a visually opaque client that advertises no opaque region can keep the wallpaper playing. Transparent fullscreen windows also keep it playing.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `builtin_wallpaper` | bool | `true` | Draw the bundled image. Set `false` when an external wallpaper client runs. See Top-level keys. |
| `spawn` | list | none | Starts the external wallpaper client (`swaybg`, `mpvpaper`, ...) at startup. See Top-level keys for how arguments are split. |

TideWM has no video wallpaper key of its own. A video wallpaper is a layer-shell player started with `spawn`, as above.

For water glass that moves continuously, select `glass { animation = ambient }` in a multi-line block. The default `reactive` mode settles after movement or ripple disturbances; backdrop recaptures do not restart it.

## Config reference

Numeric settings with a documented range are clamped to it. A number outside the range is not an error: TideWM moves it to the nearest bound and adds a config warning naming the key, the value you gave and the value it used (`tidectl diagnostics`, the warning panel and the reload toast show it). A value inside the range gives no warning, and a non-number is ignored with its own warning. Ranges below are the clamp ranges.

### Top-level keys

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `terminal` | string | unset | What `spawn-terminal` (the shipped `$mod+Return` bind) opens. Unset, TideWM uses the first installed of `kitty`, `alacritty`, `foot`, `wezterm`, `ghostty`, `konsole`, `gnome-terminal`, `xterm`, checked when the config loads. Set it to a program or command to override that, for example `terminal = foot` or `terminal = wave(foot, kitty)`. Also shown on the welcome card. |
| `engine` | `classic` \| `ocean` \| `scroll` | `classic` | Selects one of TideWM's three spatial engines (see [SPATIAL_MODEL.md](SPATIAL_MODEL.md)). Classic keeps numbered workspaces. Ocean has no workspaces: outputs are cameras into one continuous 2D world. Scroll gives each output a scrolling strip. Hot-reloadable: every reload migrates every live window in place to the file's engine, including after a live `tidectl engine` switch (if a switch is temporarily blocked by a lock, exclusive layer, drag, gesture or pointer grab, TideWM shows a toast naming the reason and retries every 250 ms for up to 60 seconds). Classic→Ocean turns each output's populated workspace trees into reefs on the lateral line at `X = (N-1) * (output width + 128)` with the camera at the previously-active workspace; depth-deck windows are recalled to their tiles, floating windows translate to world coordinates around their workspace's reef, and pinned windows become Ocean screen pins. Ocean→Classic turns reefs sorted left-to-right into workspaces `1..N` on the output whose camera is nearest, selects the active workspace from each camera, clamps floating windows into the visible area, and restores pins. Tab groups and fullscreen/maximized entries carry across both directions; Ocean bookmarks and camera history are dropped (no Classic counterpart). |
| `drag_modifier` | modifier or `+`-joined modifiers | `super` | Modifier physically held for compositor mouse actions: left-drag moves floating windows or drags tiles (cross-monitor drops insert into the destination active layout in Classic/Ocean; cancellation restores the source); right-drag resizes floating or tiled windows; also anchors Ocean's pointer zoom and pan. Under Ocean, `ocean { modifier_drag_pans }` (default on) makes the left-drag pan the canvas instead, and Shift added moves the window. Accepts `super`/`logo`/`mod4`, `alt`/`mod1`, `ctrl`/`control`, and `shift`, joined with `+`. Independent of `@mod`: the shipped config sets `drag_modifier = mod` so it follows `@mod`, but a config without the key keeps Super. |
| `welcome_hint` | bool | `false` | Shows a persistent empty-desktop card: your live keys for a terminal and the app launcher (with the tool TideWM found, or what to install when none is), the main window and workspace keys, screenshot/volume/brightness keys whose tools are installed, the docs link and a four-step first config edit. Every key is read from your binds. The card shrinks or drops its key lists to fit small outputs. Disappears when a real window maps; delete this key (or set it `false`) to stop it returning. The shipped `config.wave` writes `welcome_hint = true`, so a fresh install shows the card; a config that does not contain the key keeps it off. |
| `reload_toast` | bool | `true` | Shows the short compositor card after a successful hot reload. `false` hides that confirmation only; parse errors and configuration warnings remain visible so a bad config cannot silently lock itself in. |
| `water_effects` | bool | `true` | Master toggle for TideWM's water/aqua render identity. When `false` these are bypassed: water glass, frost, glass backdrop capture (custom shaders keep theirs under `shaders { enabled }`), impulse ripples (including repeated urgent pulses), caustics, wave workspace transitions, Cascade pour/drain, `depth { }` (windows never fall asleep), `buoyancy { }`, floating physics (`physics { }`), floating sway, Ocean currents, the Ocean compass, swim, the top-level `viscosity` key, and connected-vessel resize. Not bypassed: shadows, borders, rounding, tabs, the Ocean minimap and canvas guides, `animations { }` window motion, the non-water animation packs, `animations { interactive { } }`, and `toggle-float-ambient`. |
| `builtin_wallpaper` | bool | `true` | Whether the embedded 4K aqua fallback wallpaper is decoded and drawn. A layer-shell wallpaper (swaybg/swww/hyprpaper) renders above it regardless, so set this `false` to skip the decode and its GPU texture entirely and reclaim the CPU and VRAM it would otherwise cost — useful on low-RAM machines or when an external wallpaper daemon is always present. Live-reloadable: a running session stops drawing it the moment this becomes `false`. |
| `viscosity` | float, `0`–`4` | `1.0` | Interactive window move/resize damping. `0` follows the pointer immediately; higher values settle more slowly. Render-only: logical geometry and hit-testing stay at the pointer target. Disabled by `water_effects = false`. |
| `backdrop_capture_scale` | int, `1`–`4` | `1` | Linear downscale for the per-window backdrop capture that feeds frost glass, water glass, and layer-shell blur. `1` captures at native resolution (unchanged look). `2`/`4` allocate a texture with 1/4 or 1/16 the area — real VRAM/GPU savings with several glass windows open at once — at the cost of a visibly softer captured image once magnified back up to the window's size. Changes how the water identity looks, so it defaults to the unchanged behavior rather than a pre-picked value. Captures are also released automatically after their last output stops presenting the surface, including hidden Classic workspaces and off-camera Ocean windows. See `report.md`'s P-13/P-14 entries for the measurements behind this knob. |
| `background_effect` | bool | `true` | Serves `ext-background-effect-v1` blur requests. A client (a shell bar, a terminal with a translucent background) asks for the desktop behind part of its surface to be blurred: layer surfaces draw with the global `frost { }` look, while windows use their resolved `frost { }` config (including per-window `rule { frost { } }` overrides, window opacity and rounding). It is on by default because nothing happens until a client asks. `false` stops advertising the global (live, on reload) and stops drawing blur that clients already requested. The blur also needs `frost { enabled = true }`, and a window whose matching rule sets `frost { enabled = false }` is not blurred; the capability is only advertised while both hold. Independent of `water_effects`. A window with its own `glass` mode (while `water_effects` is on) or custom `shader`, or a layer with `layer_rule { blur = true }` or a layer `shader`, keeps that and ignores the client's region. Served for xdg toplevels (inside the window geometry) and layer-shell surfaces; popups and subsurfaces are not blurred. A region is capped at 64 add or subtract rectangles, extra ones are ignored. |
| `hardware_cursor` | bool | `true` | Permits native KMS cursor planes with automatic software fallback. Set `false` to force cursor composition when a driver accepts planes but displays them poorly. Appearance and visibility settings are unchanged. |
| `cursor_always_visible` | bool | `false` | Forces the udev backend's cursor to stay visible even when a client asks to hide it (e.g. a terminal hiding its own pointer glyph after inactivity). Off by default — respecting a client's own hide request is correct behavior; this is an opt-in override. |
| `cursor_hide_after` | duration | `0` | udev backend only: hides the software cursor after this long without real pointer motion (niri's `cursor.hide-after-inactive-ms`), e.g. `2s` or `2000ms`; `0` disables it. Independent of `cursor_always_visible` — that overrides a *client's* hide request, this is a compositor-driven idle timer, and the two can be combined. |
| `auto_back_and_forth` | bool | `false` | Re-selecting the already-active workspace jumps back to whichever one was active immediately before it, instead of no-opping (niri's own feature of the same name). |
| `workspace_name` | repeatable key | none | Names a workspace number for use in `workspace:<name>`/`move-to-workspace:<name>` (niri's `set-workspace-name`, Hyprland's `workspace name:foo`) — `workspace_name = "3 web"` (quoted: number, then name), repeat the key once per name. Purely an addressing convenience: the workspace's real identity is still its number. An unknown name at action time warns and no-ops rather than switching; over IPC (`tidectl`) it answers with an error. Classic and Scroll resolve names this way; under Ocean, `workspace:<name>` opens an Ocean bookmark instead and `move-to-workspace` does nothing. |
| `gaps` | integer, `-64` to `256` | `8` | Pixel gap the tiling engine applies around and between tiles in every layout: Classic's four algorithms (`bsp`, `master`, `cascade`, `floating`), Scroll columns and Ocean reef trees. An `output { gaps }` override and a `workspace_gaps` entry beat it. All three accept `-64` to `256`; a value outside that range is clamped and shows a config warning. |
| `workspace_gaps` | repeatable key | none | Per-workspace gap override (`-64` to `256`, clamped with a warning): `workspace_gaps = "3 0"` (quoted; workspace 3, no gaps), repeat the key once per workspace. Accepts a `workspace_name` alias in place of the number. Beats both the output-level `gaps` override and the global `gaps`. |
| `workspace_count` | integer, `0`–`64` | `0` (off) | When set, workspaces `1..=N` are advertised as existing on every output even while empty — by the IPC `workspaces` query and the `ext-workspace-v1` protocol (see below), so a bar can show a persistent strip instead of only the workspaces that currently have windows. `0` restores the original behavior: only a workspace with a window, or the one currently active, is reported. Workspaces themselves stay lazily created either way — this only affects what gets advertised to external tooling, not `Layouts`' own on-demand tree creation, and a manual switch past `N` is still reported truthfully. |
| `lua_memory_limit` | size, `1MiB` to just under `4GiB` | `256MiB` | Heap cap of the Lua state that runs the config, `on` handlers, timer callbacks and `tidectl eval`. A script that allocates past it gets an ordinary Lua memory error and the compositor keeps running; the first time that happens in a session the compositor logs a warning. The new value applies when the config has finished loading (the file itself is read under the default) and on every reload. A value outside the range is reported and the default stays. See [WAVE.md](WAVE.md) for the sandbox limits. |
| `layout` | `bsp` \| `master` \| `cascade` \| `floating` | `bsp` | Starting tiling algorithm for a workspace with no runtime override (see `layout:bsp`/`layout:master`/`layout:cascade`/`layout:floating` actions below). Classic tiles ignore a client's XDG minimum size, as sway, i3 and Hyprland do: every tile gets its layout share, and keyboard and pointer resizes are not stopped by a client minimum. A client that draws larger than its tile stays tiled and is cut to the tile, so it never covers a neighbour: the border, rounding and shadow follow the tile, pointer input stops at the tile edge, and only its popups reach past it. Floating windows still honour client minimum and maximum sizes, and a fixed-size window (minimum equal to maximum) still floats when it opens. Ocean reefs keep making room for client minimums. `bsp` is dwindle-style: split orientation follows each window's own aspect ratio. A new window splits the focused tile, unless that would leave a half narrower than `2 * gaps + 64` logical pixels on the split axis; then it splits the largest tile on the workspace that can still be split that way (ties go to the one nearest the focused tile), and when no tile can, the largest one. A dozen windows opened in a row therefore end up as a grid instead of a spiral of slivers, and tiles never overlap, however many windows are open. A tree that still runs out of pixels (for example a Scroll strip switched to Classic with many windows) is rebuilt in window order. Fewer windows, where every tile is big enough, tile exactly as before. `master` is one master pane plus an evenly-split stack. `cascade` wraps windows into rows left to right, top to bottom, choosing the row count so the grid's shape best matches the output's own aspect ratio -- TideWM's own "fills the basin" mode. Row height and cell width are manually draggable the same way as BSP (an empty-gap border drag, or a modifier+body drag on the window), except a drag only ever redistributes the two immediate neighbors either side of it, not BSP's wider connected-vessel chain; opening or closing a window keeps a row's manual sizing as long as that row's own window count didn't change. `floating` (spatial roadmap Phase 4) has the same BSP tree underneath, but a newly mapped window is converted to floating immediately instead of tiled -- `rule { tile = true }` still force-tiles a specific window into it, and `toggle-floating`/drag-to-tile still move a window between floating and this tree by hand, exactly as under any other algorithm. Because the tree normally stays empty (every window floats itself back out at map time), the `layout:<name>` runtime-switch keybind's existing "no-op on an empty workspace" behavior applies here too -- it takes effect once at least one window has been manually tiled into it. |
| `master_side` | `left` \| `right` \| `top` \| `bottom` | `left` | Which side the master pane sits on under `layout = master`. `left`/`right` stack the other windows vertically in the remaining strip; `top`/`bottom` stack them horizontally instead. One global setting, not per-workspace. |
| `split_bias` | `auto` \| `horizontal` \| `vertical` | `auto` | Manual override for `layout = bsp`'s per-split axis choice. `auto` is the existing aspect-ratio-driven behavior, unchanged. `horizontal`/`vertical` force every split one way regardless of window/output shape (Hyprland dwindle's `force_split` idea). One global setting, not per-workspace. |
| `pseudo_tile_scale` | float, `0.05`–`1.0` | `0.7` | Fraction of its tile a pseudo-tiled window keeps, centered within it. Out-of-range values are clamped, not rejected. |
| `adaptive_sync` (aliases `vrr`, `variable_refresh_rate`) | `off` \| `on` \| `on-demand` | `off` | Global adaptive-sync (VRR) preference; an `output <name> { }` block's own `adaptive_sync` beats it. The udev backend applies the resolved value through DRM; `on-demand` enables VRR only while an unlocked fullscreen window owns the output. The nested winit backend has no DRM surface, so this setting is inert there. |
| `allow_tearing` | bool | `false` | Global opt-in for asynchronous (tearing) page flips on fullscreen direct-scanout windows on native DRM atomic outputs when the client requests async presentation via `wp_tearing_control_v1`. Per-output `output { allow_tearing = true\|false }` overrides it (setting `false` on an output also blocks tearing rules on that monitor), and `rule { allow_tearing = true\|false\|force }` overrides it per app. VRR stays as configured; if DRM rejects an async flip, TideWM falls back to vsync cleanly. Inert on nested winit. |
| `async_cursor_move` | bool | `true` | While a fullscreen window tears, a hardware cursor that only moved (same image) is moved with the legacy DRM cursor ioctl so the game keeps tearing. A cursor image change still takes one vsync frame. Applies to outputs with `transform = normal` and a single cursor plane; other outputs keep the vsync frame. Set `false` if the cursor stutters, lags or jumps on your GPU while tearing. Inert unless tearing is active. |
| `lid_close_disables_panel` | bool | `true` | Native udev backend only: closing the laptop lid while another output is connected and enabled disables the built-in panel (eDP, LVDS or DSI) and migrates its windows and workspaces; opening the lid restores it with its configured mode. See [Display power](#display-power). |
| `dpms_wake_on_input` | bool | `true` | Wakes monitors powered off by `power-off-monitors` or `toggle-dpms` on key press, pointer motion, pointer button press, or touch press/motion. Consumes the waking key press and its release; delivers pointer and touch input normally. See [Display power](#display-power). |
| `spawn` | list | none | Commands launched once at startup, as a real list: `spawn = [waybar, "sh -c 'exec swaybg -i ~/wallpaper.png -m fill'"]`. Args split on whitespace, with quoting for arguments that contain spaces: `'...'` is literal, `"..."` honors `\"` and `\\`, and `\` escapes the next character outside quotes. No shell is involved, so `~`, `$VARS`, globs and pipes stay literal: the program receives `~/wallpaper.png` as written, so use an absolute path unless the program expands `~` itself. Use `sh -c '...'` when you need a shell, e.g. `spawn = ["kitty sh -c 'fastfetch; exec fish'"]`. An unterminated quote falls back to a plain whitespace split. |

### Pseudo-tiling

`toggle-pseudo-tile`, or `rule { pseudo_tile = true }`, marks a tiled window as pseudo-tiled. It keeps its slot in the layout, so the other tiles do not move, but the window is drawn and sized at `pseudo_tile_scale` (default `0.7`) of its tile, centered in it. The `windows` query reports it as `pseudo_tiled`.

- It needs a tiled window. On a floating or pinned window the action does nothing, and a rule is ignored when `float` or `pin` also apply.
- `toggle-floating` clears the state, so a window you float and tile again comes back as an ordinary tile.
- A fullscreen window fills the output whatever its pseudo-tiled state.
- A pseudo-tiled window cannot be grouped into tabs and is left alone by the Depth Deck.
- Ocean has no pseudo-tiling: entering Ocean clears it for every window.

### Classic edge and corner snap

`snap { }` gives Classic floating windows a Windows-style manual placement
gesture. While a compositor move grab is active, bringing the pointer within
`distance` logical pixels of an output edge shows one bounded solid preview;
releasing the initiating button commits the same rectangle. A cancelled grab,
lock transition, disappearing window, or release outside a target only clears
the preview. TideWM uses the pointer's output for detection and that output's
usable tiling area for placement, so exclusive bars are respected. A
cross-output drop moves the floater's durable ownership to the destination
output's currently active workspace and updates its fractional scale.

This is Classic-only. Ocean's freeform-window smart tiling remains separate.
Only ordinary floating windows participate; tiled, fullscreen, and maximized
windows do not. Client-requested XDG moves and TideWM's modifier+left drag share
the same grab and release semantics. `snap:<zone>` actions provide keyboard
parity using the focused floater's current output. `distance = 0` disables only
pointer edge detection; keyboard actions remain available when their zone is
enabled.

Dropping dead-center on the top edge, clear of the corner targets, is its own
`fullscreen` zone: it resizes the floater to fill the whole usable area, the
same rect-resize mechanism every other zone uses -- not real xdg-shell
fullscreen protocol state, so it stays a plain floating window and can be
dragged/snapped away again immediately. Previewed as a full-output highlight.
The center band is fixed at the middle third of the output's width, so it's
comfortable to hit without fighting the ordinary top-edge half-snap on either
side of it. `snap:fullscreen` gives it keyboard/IPC parity like every other
zone.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `true` | Global master switch. A `rule`/`workspace_rule` can opt a window or workspace out while this is enabled; neither can turn snapping on when the master is off. |
| `preset` | `halves` \| `quarters` | `quarters` | `halves` enables the four cardinal half-output targets. `quarters` additionally lets corners choose quarter-output targets. |
| `zones` | list | preset | Exact replacement for the preset: any non-empty list of `left`, `right`, `top`, `bottom`, `top-left`, `top-right`, `bottom-left`, `bottom-right`, `fullscreen`. |
| `distance` | integer, `0`–`512` | `24` | Pointer activation distance from the full logical output edge. |
| `gap` | integer, `0`–`256`, or `workspace` | `workspace` | Insets the chosen target, `fullscreen` included. `workspace` inherits the resolved destination workspace/output gap. |
| `preview` | bool | `true` | Shows or hides the drop rectangle without changing drop behavior. |
| `preview_color` | color | `#2EC7FF` | Solid preview color: `#RRGGBB` or `#RRGGBBAA` (the alpha byte is ignored; use `preview_opacity`). Write `#`-less hex in quotes (`"2EC7FF"`), because an unquoted all-digit value such as `000000` is read as a number and loses its leading zeros. |
| `preview_opacity` | float, `0`–`1` | `0.22` | Preview alpha. `0` makes it invisible without disabling snapping. |
| `fullscreen` | bool | `true` | Whether the top-center drop zone is active. Independent of `preset`; an explicit `zones` list still overrides it either way. |

```wave
snap {
    enabled = true
    preset = quarters
    distance = 24
    gap = workspace
    preview = true
    preview_color = #2EC7FF
    preview_opacity = 0.22
    fullscreen = true
}
```

### Workspace transitions

Workspace actions use a directional wave wipe while both `water_effects` and `enabled` in the `transition { }` block are true. The block is named `transition`, not `workspace_transition`. The default `water` style is a full-screen transition: a blue body with moving caustic streaks, a curling foamy crest, and spray floods across the outgoing workspace; once water covers the whole output, it continues across to reveal the incoming workspace. The alternate `glow` style retains the slimmer colored sinusoidal boundary wipe. Cursor and compositor chrome remain live above either style.

TideWM captures the outgoing desktop after its submitted frame and keeps the incoming workspace live underneath the effect. State is bounded to one pending target and one transient ARGB8888 full-output texture per output (about 7.9MiB at 1080p or 31.6MiB at 4K), with newer switches replacing rather than queueing. Optional workspace motion captures the incoming desktop too, doubling that transient cost only while its slide runs; both textures are released when the transition ends. Both procedural styles are shader-only and allocate no other textures. Disabling either toggle makes workspace switching immediate.

The enable/duration/curve split follows niri’s useful per-animation configuration shape; the direction, speed, wavefront, and geometry controls are TideWM-specific. Values are snapshotted when a transition begins, so hot reload affects the next workspace switch.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `true` | Disables only workspace transitions; other water effects stay active. |
| `style` | `water` \| `glow` | `water` | `water` fills the output before revealing the new workspace. `glow` uses the original thin colored boundary. |
| `duration` | duration | `520` | Transition lifetime: `600ms`, `1.5s`, `0.6s`. |
| `speed` | float, `0.1`–`10` | `1.0` | Speed multiplier applied to `duration`: `2.0` is twice as fast and `0.5` is half speed. |
| `curve` | enum | `cubic-in-out` | Progress easing: `linear`, `cubic-out`, `cubic-in-out`, `quad-out`, or `exp-out`. `ease` is an alias. |
| `direction` | enum | `auto` | `auto` sweeps right-to-left for a higher-numbered workspace and left-to-right for a lower-numbered one. `left-to-right`/`ltr` and `right-to-left`/`rtl` force one direction. |
| `workspace_motion` | bool | `false` | Captures both desktops and slides the outgoing one out while the incoming one enters under the wave. Costs one additional transient full-output texture. `move_workspaces` is an alias. |
| `workspace_motion_delay` | duration | `150` | Delay after the water begins before both desktops start sliding, e.g. `150ms`. Values beyond 95% of the effective transition lifetime are clamped to that point. |
| `wave_amplitude` | float, `0`–`500` | `34` | Maximum horizontal displacement of the moving boundary in physical pixels. `0` produces a straight wipe. `amplitude` is an alias. |
| `wave_frequency` | float, `0`–`20` | `3` | Sine cycles from the output’s top edge to its bottom edge. `0` removes vertical waviness. `frequency` is an alias. |
| `edge_width` | float, `0.5`–`250` | `18` | Half-width of the soft cross-fade boundary in physical pixels. Lower is sharper; higher is softer. |
| `color` | color | `8EDDFF` | Main water color, or the wavefront tint under `glow`. Accepts bare `RRGGBB` or bare `#RRGGBB` — quoting is never required for a well-formed 6/8-digit hex color (see the `ripple { }` `color` field below for why). |
| `wave_size` | float, `0`–`250` | `10` | Curl/lobe size under `water`, or colored core half-width under `glow`, in physical pixels. `size` is an alias. |
| `wave_alpha` | float, `0`–`1` | `0.9` | Colored core opacity under `glow`. `alpha` is an alias. |
| `glow_size` | float, `0`–`500` | `46` | `glow` style only: reach beyond the colored core in physical pixels. |
| `glow_alpha` | float, `0`–`1` | `0.25` | `glow` style only: outer glow opacity. |
| `water_depth` | float, `1`–`2000` | `260` | `water` style only: depth/shading scale and off-screen travel margin in physical pixels. `depth` is an alias. |
| `water_alpha` | float, `0`–`1` | `0.88` | `water` style only: opacity of the body while it fills the output. Lower values reveal more of the workspace beneath the water. |
| `foam_color` | color | `E8FCFF` | `water` style only: crest, spray, and caustic highlight color. Uses the same color formats as `color`. |
| `foam_size` | float, `0`–`250` | `18` | `water` style only: foamy crest width in physical pixels. |
| `foam_alpha` | float, `0`–`1` | `0.95` | `water` style only: crest and spray opacity. |
| `spray_amount` | float, `0`–`1` | `0.7` | `water` style only: density/opacity of droplets ahead of the entering crest. `spray` is an alias. |
| `turbulence` | float, `0`–`2` | `0.7` | `water` style only: strength of secondary crest harmonics and moving caustic streaks. |

```wave
transition {
    enabled = true
    style = water
    duration = 600ms
    speed = 1
    curve = cubic-out
    direction = auto
    workspace_motion = true
    workspace_motion_delay = 150ms
    wave_amplitude = 52
    wave_frequency = 2.5
    edge_width = 14
    color = 159DFF
    wave_size = 28
    wave_alpha = 0.9
    glow_size = 54
    glow_alpha = 0.3
    water_depth = 260
    water_alpha = 0.88
    foam_color = F2FDFF
    foam_size = 22
    foam_alpha = 1
    spray_amount = 0.8
    turbulence = 0.9
}
```

To retain the earlier boundary-only animation, set `style = glow`; the shared timing, direction, color, and geometry fields continue to apply, while the `wave_alpha`, `glow_size`, and `glow_alpha` fields control that style’s appearance.

### `cascade { }`

Adds a liquid lifecycle to the specific tiled window opening or closing in a
Classic workspace whose active layout is `cascade`. Other cells keep their
ordinary geometry reflow; floating windows, BSP/master workspaces, and Ocean
placements are unaffected. The effect samples each existing client texture
directly, including subsurfaces, using whole-window coordinates. Closing uses
the same bounded retained texture handles as `animations.close`, so it adds no
framebuffer or copied window texture.

The `wave` preset is the default balanced crest. `trickle` is narrower and
calmer; `splash` uses a larger turbulent front and sparse droplets; `none`
disables that lifecycle leg. The crest/noise functions are shared with the
full-output water transition, while the window mask remains a much cheaper
single surface pass. `water_effects = false` bypasses both legs.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `pour` | `wave` \| `trickle` \| `splash` \| `none` | `wave` | Reveal applied to a newly opened Cascade tile. |
| `drain` | `wave` \| `trickle` \| `splash` \| `none` | `wave` | Recede applied to the bounded close snapshot. |
| `replace_motion` | bool | `false` | `false` layers liquid over ordinary open/close geometry and opacity. `true` makes liquid the lifecycle motion; neighboring reflow animations are unchanged. |
| `pour_duration` | duration, `50ms`–`5s` | `240ms` | Pour lifetime. |
| `drain_duration` | duration, `50ms`–`5s` | `210ms` | Drain lifetime and snapshot retention time. |
| `curve` | enum | `cubic-out` | Progress easing: `linear`, `cubic-out`, `cubic-in-out`, `quad-out`, or `exp-out`; `ease` is an alias. |

```wave
cascade {
    pour = wave
    drain = wave
    replace_motion = false
    pour_duration = 240ms
    drain_duration = 210ms
    curve = cubic-out
}
```

### `animations { }`

Controls window opening, closing, and layout movement. TideWM applies focus,
input, and final layout geometry immediately; animation is only a visual
offset/opacity settling over that real state. Retargeting movement mid-flight
starts from the current on-screen rectangle, avoiding a snap to either the old
or new position or size. With `movement.animate_size = true` (the default),
client surfaces, subsurfaces, popups, rounded clipping, borders, shadows,
glass, and depth geometry resize together. This is a direct render-element
transform and allocates no intermediate framebuffer. Closing uses the last
already-imported surface textures recorded by the normal frame walk, so direct
xdg-role destruction and null-buffer unmap both remain drawable after Smithay
releases the live surface. Cloning these GPU handles does not allocate another
framebuffer or copy the window.

`preset` selects a complete baseline: `tide` (the calm default), `wave` (more
visible oscillation), `riptide` (short and sharp), `hypr-smooth`, or one of
the non-water motion packs: `silk`, `snappy`, `gentle`, `cinematic`, and
`minimal`. The five non-water packs enable smooth workspace and interactive
move/resize motion even when `water_effects = false`; all values remain
individually editable in Wave. Existing presets and the default keep those two
new controls disabled for compatibility. The
`hypr-smooth` preset mirrors a typical smooth Hyprland animation setup:
open geometry uses the 300ms `overshot` curve, close geometry uses the 300ms
`easeInOut` curve, both slide through the nearest output edge, both fade on a
separate 400ms `easeInOut` clock, and layout motion uses 400ms `easeInOut`.
Explicit values in the same block always override the preset, even when
`preset` appears later. The top-level `enabled` disables all animation groups.
`slowdown` multiplies both geometry and opacity durations (`0.5` is twice as
fast, `2` twice as slow). `max_closing_snapshots` (default `64`) caps detached
windows retained for close animation, while `close_snapshot_output_budget`
(default `2.0`) caps their estimated physical pixels to that multiple of the
live outputs' aggregate mode area. These are complementary: the count protects
against floods of tiny windows, and the output-relative area budget scales with
the actual nested, HiDPI, or multi-monitor session without assuming a screen
resolution. Setting either to `0` disables detached close snapshots.

The keys of the `animations { }` block itself:

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `preset` | name | `tide` | Complete baseline: `tide`, `wave`, `riptide`, `hypr-smooth`, `silk`, `snappy`, `gentle`, `cinematic` or `minimal`. An unknown name warns and is ignored. Values in the same block override the preset wherever `preset` is written. See the table below. |
| `enabled` | bool | `true` | Disables every animation group at once. |
| `slowdown` | float, `0.1`-`10` | `1.0` | Multiplies geometry and opacity durations: `0.5` is twice as fast, `2` twice as slow. `speed_scale` is an alias. |
| `max_closing_snapshots` | integer, `0`-`4096` | `64` | Cap on detached windows kept for the close animation. `0` disables close snapshots. |
| `close_snapshot_output_budget` | float, `0`-`16` | `2.0` | Cap on the snapshots' estimated physical pixels, as a multiple of the live outputs' combined mode area. `0` disables close snapshots. |
| `open { }`, `close { }`, `movement { }` | blocks | | Window lifecycle and layout motion; keys in the next table. |
| `workspace { }` | block | off | Non-water workspace slide; keys below. |
| `interactive { }` | block | off | Pointer-driven move and resize smoothing; keys below. |

What each preset sets. Durations are in milliseconds. `hypr-smooth` is described above. The five non-water packs use the `glide` effect (no sideways swell or oscillation), the `cubic-bezier(0.16,1,0.3,1)` curve, open from `0.15` opacity with a short upward offset, and turn `workspace { }` and `interactive { }` on. The other presets leave those two off.

| Preset | Open | Close | Movement | Effect | Workspace slide | Interactive `half_life` |
| --- | --- | --- | --- | --- | --- | --- |
| `tide` | 190 | 160 | 190 | `tide` | off | off |
| `wave` | 280 | 230 | 250 | `wave` | off | off |
| `riptide` | 155 | 135 | 165 | `wave` | off | off |
| `silk` | 170 | 140 | 200 | `glide` | `slide-fade`, 220 ms, travel `0.20` | 28 ms |
| `snappy` | 120 | 100 | 140 | `glide` | `slide-fade`, 150 ms, travel `0.12` | 16 ms |
| `gentle` | 240 | 200 | 260 | `glide` | `slide-fade`, 280 ms, travel `0.16` | 42 ms |
| `cinematic` | 320 | 260 | 340 | `glide` | `slide-fade`, 360 ms, travel `0.65` | 52 ms |
| `minimal` | 100 | 90 | 110 | `glide` | `fade`, 130 ms, no travel | 14 ms |

`minimal` also removes the open and close offsets. The preset values are the numbers shipped in the code. Try a few with `preset = ...` and a hot reload.

What each of the five non-water presets feels like. All five open from 15% opacity with an 18 px upward offset on open (12 px on close), except `minimal`, which has no offset:

- `silk`: balanced and smooth. Open 170 ms, move 200 ms, workspace slide 220 ms, and windows follow the pointer with a 28 ms half-life.
- `snappy`: the fastest of the sliding presets. Open 120 ms, move 140 ms, workspace slide 150 ms with little travel (`0.12`), and a 16 ms half-life so windows stay close to the pointer.
- `gentle`: slower and softer than `silk`. Open 240 ms, move 260 ms, workspace slide 280 ms, and a 42 ms half-life that lags the pointer a little.
- `cinematic`: the slowest. Open 320 ms, move 340 ms, and a 360 ms workspace slide that travels far (`0.65`), with a 52 ms half-life.
- `minimal`: shortest and plainest. Open 100 ms, move 110 ms, no offset, and workspaces cross-fade for 130 ms instead of sliding. Half-life 14 ms.

Each `open`, `close`, and `movement` sub-block supports:

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `true` | Disables only this transition. |
| `animate_size` | bool | movement `true`, lifecycle `false` | Interpolates the outer window size together with movement. It currently affects the `movement` block; `resize`, `size`, and `animate-size` are aliases. |
| `duration` | duration | open `190ms`, close `160ms`, movement `190ms` | Geometry lifetime before the visual state reaches its logical target. |
| `curve` | easing | see example | `linear`, `quad-out`, `cubic-out`, `cubic-in-out`, `exp-out`, CSS-compatible `cubic-bezier(x1,y1,x2,y2)`, or `spring(mass,stiffness,damping)` (three numbers; a value the spring cannot use warns and is ignored). `ease-out-quad`, `ease-out-cubic`, and `ease-out-expo` aliases are accepted. A cubic-bezier or spring value contains parentheses, so write it in quotes: `curve = "cubic-bezier(0.16,1,0.3,1)"`. Named easings need no quotes. |
| `opacity_duration` | duration | follows `duration` | Independent opacity lifetime. |
| `opacity_curve` | easing | follows `curve` | Independent opacity easing. Accepts the same values as `curve`; `fade_curve` and `opacity_ease` are aliases. |
| `origin` | direction | `offset` | `offset` uses the configured travel. `nearest-edge` mirrors an unforced Hyprland `slide`; `top`, `right`, `bottom`, and `left` force an output edge. `slide_from`, `slide-from`, and `direction` are aliases. |
| `offset` | `<x>x<y>` | open `0x24`, close `0x18` | Opening begins at this logical-pixel offset and settles to zero. Closing travels from zero to this offset. Used when `origin = offset`; movement derives its offset from old/new geometry. `travel` is an alias. |
| `from_opacity` | float, `0`–`1` | open `0.28`, close/movement `1` | Opacity at transition start. |
| `to_opacity` | float, `0`–`1` | open/movement `1`, close `0` | Opacity at transition end. |
| `effect` | `glide`, `tide`, or `wave` | `tide` | `glide` follows only the eased path. `tide` adds one broad perpendicular swell. `wave` adds a decaying oscillation. `motion` is an alias. |
| `wave_amplitude` | float, `0`–`512` | open `4`, close `2.5`, movement `1.25` | Maximum perpendicular displacement in logical pixels. `amplitude` is an alias. |
| `wave_cycles` | float, `0`–`8` | `0.5` | Oscillations across the lifetime for `wave`; `tide` always uses one broad swell. `cycles` and `frequency` are aliases. |
| `wave_decay` | float, `0`–`8` | varies | How quickly the extra water trajectory settles near the target. `decay` is an alias. |

```wave
animations {
    preset = tide
    enabled = true
    slowdown = 1.0
    max_closing_snapshots = 64
    close_snapshot_output_budget = 2.0

    open {
        duration = 190ms
        curve = "cubic-bezier(0.16,1,0.3,1)"
        origin = offset
        offset = 0x24
        from_opacity = 0.28
        to_opacity = 1
        effect = tide
        wave_amplitude = 4
        wave_decay = 2.2
    }

    close {
        duration = 160ms
        curve = cubic-out
        origin = offset
        offset = 0x18
        from_opacity = 1
        to_opacity = 0
        effect = tide
        wave_amplitude = 2.5
        wave_decay = 2
    }

    movement {
        animate_size = true
        duration = 190ms
        curve = "cubic-bezier(0.16,1,0.3,1)"
        effect = tide
        wave_amplitude = 1.25
        wave_decay = 2.4
    }

    workspace {
        enabled = false
        style = slide-fade
        duration = 220ms
        curve = "cubic-bezier(0.16,1,0.3,1)"
        travel = 0.2
    }

    interactive {
        enabled = false
        half_life = 28ms
    }
}
```

For a completely non-water setup with smooth motion, the short form is:

```wave
water_effects = false
animations {
    preset = silk
}
```

Only an empty block can be written on one line (`vessels { }`); a block with keys must span lines.

`workspace { }` is a non-water transition drawn from one temporary outgoing
workspace snapshot over the live incoming workspace. `style` accepts `slide`,
`slide-fade`, or `fade`; `duration` and `curve` use the same forms as window
motion. `travel` is a `0`–`1` fraction of the output's live physical width,
not a fixed pixel distance. At most one snapshot is retained per output, it is
dropped when the transition ends or the output disappears, and the existing
water workspace transition takes precedence when both are enabled.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `false` | Turns the slide on. |
| `style` | `slide` \| `slide-fade` \| `fade` | `slide-fade` | `effect` is an alias. |
| `duration` | duration, `1ms`-`10s` | `220ms` | |
| `curve` | easing | `cubic-bezier(0.16,1,0.3,1)` | Same forms as the window `curve` key. `ease` is an alias. |
| `travel` | float, `0`-`1` | `0.2` | Horizontal travel as a fraction of the output width. `distance` is an alias. |

`interactive { }` smooths pointer-driven move and resize without enabling the
water identity. `half_life` is the refresh-independent exponential settling
time (`0ms` makes the path immediate). It keeps one small record per actively
moving window and allocates no texture or framebuffer.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `false` | Turns the smoothing on. |
| `half_life` | duration, `0ms`-`10s` | `28ms` | `half-life` is an alias. |

### Interactive viscosity

The top-level `viscosity` key controls TideWM's liquid drag and resize feel
independently of the fixed-duration `animations { movement { } }` transition.
Pointer grabs update the real window position, resize target, layout ratios,
and hit-testing immediately. The rendered window rectangle follows with
refresh-rate-independent exponential damping, including floating move/resize,
tiled drag-to-swap, direct split-border resize, and modifier-drag tiled resize.
Repeated pointer events retarget from the current on-screen rectangle, so
motion stays continuous.

The state is bounded to one small record per moving window and stores no pointer
history, textures, or framebuffers. `0` disables it, `1.0` is the default,
and values up to `4.0` progressively slow settling. `water_effects = false`
bypasses this route. When `animations.interactive.enabled = true`, its
direct `half_life` takes precedence and works regardless of `water_effects`.
A matching `rule { viscosity = ... }` overrides only the liquid value
for one app.

Both settle the same way: `viscosity` is a half-life of 30 ms times its value, so `1.0` is 30 ms and `2.0` is 60 ms, against `interactive.half_life` in plain milliseconds (28 ms by default). Set `animations { interactive { } }` (or an animation pack that turns it on) for an exact settling time that also works with `water_effects = false`. Set `viscosity` for a value that follows `water_effects` and can be tuned per app with `rule { viscosity }`. While `interactive` is on, it is the only one in effect and `viscosity`, including the per-app rule, is not read.

### `vessels { }`

Connected-vessel resize spreads BSP pressure beyond the nearest split. The
split selected by a direct border drag, modifier-right-drag, or keyboard resize
receives the full displacement. Parallel ancestor splits receive progressively
less pressure according to `falloff ^ tree-distance`, so nearby tiles move more
than distant ones. Perpendicular ancestors are untouched.

Window-body and keyboard resize track which child contains the target window,
so positive horizontal/vertical motion grows it consistently even when it is
the second child of a split. A direct border drag retains literal pointer
direction. Ratios and spans are captured once at gesture start, and topology or
split-axis changes invalidate the handles instead of retargeting another node.
The implementation stores only a short handle vector for an active grab and
allocates no render resources.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `true` | Enables spatial BSP resize propagation. `false` restores the original one-split path without disabling viscosity or other water effects. |
| `falloff` | float, `0`–`1` | `0.5` | Pressure retained per ancestor tree level. `0` is equivalent to one-split resize. `damping` is an alias. |
| `max_splits` | integer, `1`–`8` | `4` | Maximum handles per resized axis, including the primary split. `depth` is an alias. |

```wave
vessels {
    enabled = true
    falloff = 0.5
    max_splits = 4
}
```

`water_effects = false` is the master bypass and also restores one-split BSP
resize. Master/stack layout has no BSP split chain, so this block has no effect
there.

### `sway { }`

Optional lateral sway for floating windows while they are dragged, like they
are sitting in water. Each horizontal drag step kicks a damped oscillation
that offsets only what is drawn; the window's real position, focus, and
hit-testing always follow the pointer immediately. Once the drag stops, the
offset swings side to side and decays back to rest on its own, then stops
consuming frames entirely.

The effect is explicitly opt-in: `enabled` defaults to `false`, and a matching
`rule { sway = true }` opts a single app in (or out) without changing the
global value. `water_effects = false` bypasses it regardless of this block.
State is one small closed-form record per swaying window — no motion history,
textures, or framebuffers.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `false` | Master switch for the mechanic. A per-app `rule { sway = ... }` overrides it. |
| `response` | float, `0`–`1` | `0.08` | Fraction of each horizontal drag step converted into sway displacement. `0` freezes the effect. `gain` is an alias. |
| `max_offset` | float, `0`–`128` | `24.0` | Hard cap on lateral displacement in logical pixels. `amplitude` is an alias. |
| `frequency` | float, `0.1`–`10` | `1.6` | Oscillations per second. |
| `damping` | float, `0.1`–`20` | `3.0` | Exponential decay rate; higher settles back sooner. |

```wave
sway {
    enabled = true
    response = 0.08
    max_offset = 24
    frequency = 1.6
    damping = 3.0
}
```

### `physics { }`

Optional tiered motion for floating windows. It is explicitly opt-in: `tier`
defaults to `off`, and `water_effects = false` bypasses it regardless of this
block. To set the tier for one app, put `float_physics = off`, `light` or
`full` inside a `rule { }` block (see the rule table). A drag kick uses the
window's resolved tier when it is not `off`, and falls back to `sway`
(when enabled) otherwise, so the two never stack on one window. A sway that is already running
when you change the config can still finish. `light` is a render-only
bob-and-drift that decays to rest; light-tier kicks stop requesting frames once
they settle. `full` simulates floating windows as mass-spring bodies with
collisions and an optional traveling wave field, and is intended for capable
hardware. Window maps and workspace transitions also kick nearby floaters.

`toggle-float-ambient` toggles continuous motion on the focused floating
window. It does not depend on the tier and can be called with
`water_effects = false`, and a tiled window ignores it. The motion keeps its
output redrawing until you toggle it off. A config reload that changes anything
turns it off for windows with no active physics (tier `off`, or
`water_effects = false`). Its size comes from `max_offset`
and its speed from `ambient_period_s`.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `tier` | `off` \| `light` \| `full` | `off` | Selects the mechanic. |
| `response` | float, `0`–`1` | `0.08` | Fraction of each disturbance converted into displacement (`light`) or velocity (`full`). `gain` is an alias. |
| `max_offset` | float, `0`–`128` | `24.0` | In logical pixels: caps a `light` kick's combined offset and a `full` spring's offset, and is the amplitude of the ambient motion. `0` removes the cap on kicks and springs and gives the ambient motion zero amplitude. `amplitude` is an alias. |
| `frequency` | float, `0.1`–`10` | `1.6` | `light`: oscillations per second. `full`: spring natural frequency. |
| `damping` | float, `0.1`–`20` | `3.0` | `light`: decay rate. `full`: spring drag. |
| `bob_ratio` | float, `0`–`2` | `0.6` | `light` only: share of a disturbance always added to the vertical term. |
| `radius` | float, `0`–`2048` | `256` | Logical pixels around a disturbance within which neighbors are also rocked. `0` limits kicks to floaters centered on the disturbance. |
| `falloff` | bool | `true` | Neighbors inside `radius` share a scaled fraction of each disturbance. `false` limits kicks to floaters centered on the disturbance. |
| `ambient_period_s` | float, `0.5`–`60` | `5.0` | Period of the dominant oscillation of the `toggle-float-ambient` motion, in seconds. |
| `restitution` | float, `0`–`1` | `0.3` | `full` only: collision bounciness. `bounciness` is an alias. |
| `bounce_off_edges` | bool | `true` | `full` only: windows bounce off their output edge. |
| `wave { }` | block | enabled | `full` only: `enabled` (bool, default `true`), `amplitude` (float `0`–`128`, default `10`), `wavelength` (float `10`–`4096`, default `400`), `speed` (float `-2000`–`2000`, default `60`). |

```wave
physics {
    tier = full
    response = 0.08
    max_offset = 24
    frequency = 1.6
    damping = 3.0
    bob_ratio = 0.6
    radius = 256
    falloff = true
    ambient_period_s = 5.0
    restitution = 0.3
    bounce_off_edges = true
    wave {
        enabled = true
        amplitude = 10
        wavelength = 400
        speed = 60
    }
}
```

### `currents { }`

Ocean-only ambient current for floating windows. An unfocused floater follows
a slow, bounded downstream eddy in render space; its authoritative Ocean
rectangle, focus target, pointer hit testing, and IPC geometry never move.
Focusing or directly dragging the window pauses its phase and eases the visual
offset back to zero. Unfocusing fades it gently back into the same flow instead
of jumping or catching up the time spent paused.

This effect is explicitly opt-in because an eligible visible window keeps the
frame pump active. Tiled, fullscreen, and screen-pinned windows are excluded,
as are all Classic workspaces. State is one small phase record per visible
eligible floater, with no texture, framebuffer, or motion history.

Currents have no per-app rule key. Currents, floating physics (including
`toggle-float-ambient`) and the `buoyancy { }` sink are separate render-only
offsets that add together on one window, and none of them changes its real
rectangle. In Ocean, `rule { weight }` is the only per-app control: with
`buoyancy.enabled`, the current and the physics offsets are scaled by
`1 - weight * flow_reduction`, so `weight = 1` with `flow_reduction = 1`
stops the drift for that window, at the cost of sinking it by `max_sink`.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `false` | Enables currents in Ocean. `water_effects = false` remains the master bypass. |
| `direction` | cardinal or degrees | `right` (`0`) | `right`/`east`, `down`/`south`, `left`/`west`, `up`/`north`, or any numeric angle. Screen coordinates use clockwise-positive degrees. |
| `strength` | float, `0`–`64` | `10.0` | Maximum render-offset envelope in logical pixels. `0` disables animation work. |
| `period` | duration, `1s`–`120s` | `14s` | Time for one smooth downstream eddy. |

```wave
currents {
    enabled = true
    direction = right
    strength = 10
    period = 14s
}
```

### `buoyancy { }`

Weighted buoyancy gives floating windows an apparent mass without moving their
real rectangles. An unfocused floater sinks by its configured weight; focus or
direct dragging eases it back to zero so the drawn window meets its input
geometry while it is being used. Classic and Ocean both get the sink. In Ocean,
weight also reduces the render-only contribution from currents and floating
physics, so a heavy window follows the same flow less than a light one.

The effect is opt-in, floating-only, and excludes fullscreen and pinned
windows. Tiled placement remains owned by the layout. At rest it consumes no
frames: only the short focus/drag transition animates. `water_effects = false`
is the master bypass.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `false` | Enables weighted buoyancy in both Classic and Ocean. |
| `default_weight` | float, `0`–`1` | `0.35` | Weight inherited by floaters without a matching `rule { weight }`. `0` opts a window out. |
| `max_sink` | float, `0`–`64` | `18.0` | Downward render offset at weight `1`, in logical pixels. |
| `settle` | duration, `0ms`–`5s` | `240ms` | Approximate focus/drag transition duration. `0ms` changes immediately. |
| `flow_reduction` | float, `0`–`1` | `0.65` | Ocean-only reduction of currents/physics at weight `1`; `0` preserves full response. |

```wave
buoyancy {
    enabled = true
    default_weight = 0.35
    max_sink = 18
    settle = 240ms
    flow_reduction = 0.65
}

rule {
    app_id = pavucontrol
    weight = 0.85
}
```

### `swim { }`

Continuous lateral navigation between workspaces: a horizontal trackpad swipe
pans the viewport continuously instead of the ordinary one-shot discrete
switch. Workspace identity is unchanged -- still the ordinary `u32` number --
only the visual camera offset while dragging is continuous. A drag past the
half-spot mark advances the real workspace live; releasing springs the
residual offset back to zero over `snap_duration_ms`. Pressing against either
end of the workspace axis (workspace 1, or `u32` overflow) resists rather than
wrapping into nothing.

Classic only: swim moves between numbered workspaces, so it has no effect in
Scroll or Ocean. In Scroll the same `workspace_swipe_fingers` swipe pans the
strip instead (see `gesture_distance` and `gesture_invert` under `scroll { }`),
and Ocean has no workspaces. Swiping left moves to the next higher workspace
and swiping right to the previous one, the same as the discrete swipe switch.

Driven by the same `wp-pointer-gestures` compositor-consumed swipe path
`input { touchpad { } }` `workspace_swipe_fingers`/`workspace_swipe_distance` already
use, so those two settings still apply: `workspace_swipe_distance` is one full
spot-width of swipe travel, and `workspace_swipe_fingers` picks which
finger-count swipe drives it. Adjacent tiled, floating, fullscreen, maximized,
pseudo-tiled, and grouped-window content slides into view during the pan.
Those windows are rendered directly from their retained workspace ownership;
they are not mapped into the active `Space`, so focus, hit testing, IPC
visibility, and the discrete workspace authority do not change before the
half-spot crossing. Only strips intersecting the viewport are assembled, and
none are assembled at rest. Gesture events are real-libinput-touchpad-only
(the udev backend), never emitted under the nested winit backend used for
day-to-day development, so the drag-driven path requires a real touchpad pass.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `false` | Master switch. `false` falls back to the ordinary discrete workspace switch (and its wave transition, if enabled). |
| `neighbors` | integer, `1`–`4` | `1` | Maximum adjacent workspace distance available to the render-only preview on each side. Only viewport-intersecting strips are assembled; `1` covers ordinary pans. `window` is an alias. |
| `response` | float, `0.1`–`4` | `1.0` | Swipe-to-offset gain. `1.0` maps one `workspace_swipe_distance` of travel to one spot-width of camera motion. `gain` is an alias. |
| `snap_duration_ms` | integer, `0`–`2000` | `220` | Spring-to-rest animation length after the fingers lift. `snap_ms` is an alias. |

```wave
swim {
    enabled = false
    neighbors = 1
    response = 1.0
    snap_duration_ms = 220
}
```

`water_effects = false` is the master bypass, same as `sway`/`viscosity`.

### `ocean { }`

Configures the workspace-free Ocean engine selected with
`engine = ocean`. Windows have stable world rectangles on both X and
Y. Each output stores an independent continuous camera. By default,
`shared_canvas = false`: windows and tiling trees belong to their monitor, so
zooming or panning cannot reveal another monitor's windows. Set
`shared_canvas = true` to let cameras view windows from the same shared world,
including deliberate travel into another monitor's region. Screen-pinned
windows always remain exclusive to their pinned monitor. Moving a camera
never moves or resizes a window. A new window opens beside the focused
one (`placement = beside`) instead of dividing an existing area. Reefs are
named local BSP tiling zones you put windows into on purpose, not pages, and bookmarks are named camera return points. The
optional camera-anchored guide field moves and scales with the world, so empty
travel remains legible instead of looking like windows sliding over a fixed
wallpaper. Pointer hit-testing and client pointer coordinates follow the same
camera scale, so a click stays under the cursor at every zoom level.

Rendering derives one placement snapshot from each output's current camera and
shares it across every consumer in that render pass, including glass capture,
tab strips, and final composition. Reefs outside that camera are rejected
before their BSP trees are walked. In independent mode, foreign windows are
also excluded from rendering, effect capture, focus navigation, app slots,
compass and minimap. No placement snapshot persists across frames.

With no `reef` declaration TideWM creates `main` at `0x0`. Its dimensions come
from the real logical output viewport—there is no 1080p resolution constant.
An explicitly declared reef may omit either dimension to inherit and expand
to the largest real viewport that uses Ocean, or set a positive dimension to
make that world zone intentionally fixed/larger. Once populated, independent
reefs expand only for their own monitor; another monitor's reef cannot limit
their growth. Implicit per-monitor regions start at that monitor's viewport.
Numbered `workspace:N` and `workspace-on:<output>:N` actions do not create
workspaces. They jump to app slot N: the Nth window, in opening order, that was
opened since Ocean became the live engine and is still open. Windows carried
over from Classic or Scroll are not in the slot list. Independent views count
only the windows visible on that output, shared views share ordinary windows,
and a screen pin counts only on its own output. A valid slot requests focus on
that window and centers the camera on it when the window has world geometry. A
missing slot does nothing while any slot exists on any output; when there are
no slots at all, the camera goes to the world origin. `workspace:<name>` jumps
to the bookmark of that name, `workspace-on:<output>:<name>` does nothing, and
both forms of `move-to-workspace` warn and do nothing. Reef and
configured-bookmark declarations are startup-owned;
runtime saved bookmarks last for the session. The remaining Ocean camera,
zoom, guide, depth and shared-canvas toggles/tuning hot-reload. Switching from
shared to independent splits mixed tiling trees by monitor; enabling shared
visibility again keeps those trees. Returning to Classic preserves connected
monitor membership for independent tiles and floaters, and the viewport
position of screen pins.

```wave
engine = ocean
ocean {
    shared_canvas = false
    freeform_windows = true
    canvas_pan_button = left
    canvas_pan_requires_modifier = false
    camera_step = 480
    camera_animation_ms = 260
    camera_speed = 12
    drift = 0.5
    scroll_pan = true
    touchpad_pan_speed = 1.5
    swipe_pan_fingers = 3
    pinch_zoom = true
    modifier_drag_pans = true
    edge_pan = true
    edge_pan_zone = 80
    edge_pan_speed = 900
    fit_padding = 80
    canvas_guides = true
    canvas_grid_size = 240
    canvas_grid_alpha = 0.10
    canvas_marker = true
    canvas_marker_fade_ms = 4200
    zoom_enabled = true
    modifier_zoom = true
    min_zoom = 0.1
    max_zoom = 4.0
    zoom_step = 1.2
    depth_enabled = true
    overview {
        dim = 0.6
        padding = 64
    }
    reef main {
        x = 0
        y = 0
        # width/height omitted: use real output geometry
    }
    reef code {
        x = 4000
        y = 0
        width = 3440
        height = 1440
    }
    bookmark home {
        x = 0
        y = 0
    }
}
```

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `shared_canvas` | boolean | `false` | Independent monitor membership by default. `true` lets cameras reveal windows from other monitors. Reloads live; screen pins always remain exclusive. |
| `freeform_windows` | boolean | `true` | In Ocean, beginning the configured move/resize gesture on a reef tile detaches it at the same world rectangle and continues as a free zoom-aware drag. `toggle-floating` can tile it into a reef again. `false` retains tile swap/split resize behavior. With the default `smart_tiling = true`, a modifier-left drag of a tile is still a smart-tiling swap and only the modifier-right drag detaches it into a free resize; with `smart_tiling = false`, the modifier-left drag detaches and moves it. |
| `placement` | `beside` \| `reef` | `beside` | Where a newly mapped window goes. `beside` opens it as a free window next to the focused window, or the cluster of windows it touches, at the size the client asked for (half the output wide and 60 % high when it has none; never larger than the visible canvas, and a client minimum is honoured only up to 16384). Nothing else moves or shrinks, so the canvas grows instead of filling up. Rows grow to the right of the focused window while the row still fits the width of the view; then the next window starts a new row under the whole cluster, left-aligned with it, so windows build a compact grid where you work. Spots are `gaps` apart. If a spot is taken the order is: the focused window's right side, a new row, then below, left and above it and the other windows of its cluster, preferring spots fully on screen. If the camera cannot see the focused window, or nothing is focused, the window opens in the centre of the view (or beside the window nearest the centre when that is taken). The camera moves only if the new window ends up off screen. Dialogs still open centred on their parent, and `rule { float }`, `position` and `size` apply as usual. Placement happens once, at map; a window that grows later is not moved, like any float. Placed windows are free windows (floating look, borders, shadows and physics apply). When you switch to Classic or Scroll they are tiled, in reading order, on the workspace each monitor shows; windows you floated yourself stay floating. `reef` keeps the older behaviour: every new window is tiled into the nearest reef, which divides its area. A `rule { tile = true }` tiles one window either way, and `toggle-floating` moves a window into or out of a reef at any time. Hot-reloadable, read when a window maps. |
| `smart_tiling` | boolean | `true` | Keeps modifier-left drags of tiled Ocean windows in the reef for tile-to-tile swaps, and reattaches a floating window released close to an existing tile. The dragged window lifts out and follows the pointer, and the tile it would swap into on release gets an active-border magnet highlight. When `freeform_windows` is also on, `smart_tiling` decides the modifier-left drag of a reef tile (a swap, not a detach); `freeform_windows` then applies to the modifier-right drag. |
| `smart_tiling_preserve_size` | boolean | `true` | Keeps the floating window's current size after smart reattachment. The window remains a member of the reef tiling tree while its custom size is rendered around its tile slot. |
| `canvas_pan_button` | `left` \| `middle` \| `right` \| `none` | `left` | Button that directly drags genuinely empty Ocean canvas. `none` disables mouse camera grabbing and reserves no button. Layer surfaces and windows keep their clicks. |
| `canvas_pan_requires_modifier` | boolean | `false` | When true, empty-canvas dragging also requires the currently configured `drag_modifier`; false gives direct Drift-style canvas movement. |
| `camera_step` | integer, `32`–`8192` | `480` | Logical pixels moved by an `ocean-pan-*` keyboard action. Hot-reloadable. |
| `camera_animation_ms` | integer, `0`–`5000` | `260` | Any value but `0` lets the camera ease toward its target (see `camera_speed`); `0` makes every camera move jump straight there. `animations { enabled = false }` jumps too. The number no longer sets the camera's pace, only the duration of the `ocean-overview` zoom. |
| `camera_sway` | float, `0`–`256` | `18` | Retired with the fixed-duration camera tween. Accepted so old configs load, and ignored. |
| `camera_speed` | float, `1`–`60` | `12` | How fast the camera chases its target, per second: input moves a target and every frame the camera closes that share of the gap, whatever the frame rate. About 12 is a quarter second to settle. New input never restarts the motion, so held keys, wheel bursts and touchpad scrolls never stall or lose steps. |
| `drift` | float, `0`–`5` | `0.5` | Pan momentum: seconds for a released pan to lose half its speed. Touchpad swipes, two-finger scrolls and mouse drags that end mid-flick keep gliding at the speed they had (taken from the last 80 ms of motion). `0` stops dead on release. |
| `scroll_pan` | boolean | `true` | Two-finger touchpad scroll pans the canvas over empty space, and with `drag_modifier` held anywhere, windows included. Plain scroll over a window still goes to the window. Off, `drag_modifier`+scroll zooms again (see `modifier_zoom`). |
| `touchpad_pan_speed` | float, `0.1`–`10` | `1.5` | Gain on touchpad swipes and scrolls that pan the canvas. A mouse drag stays 1:1 with the pointer. |
| `swipe_pan_fingers` | `0`, `3` or `4` | `3` | A swipe with this many fingers pans the canvas anywhere, over windows too. `0` hands every swipe back to clients. A `gesture_swipe_fingers`/`workspace_swipe_fingers` swipe with the same count wins. |
| `pinch_zoom` | boolean | `true` | Pinch zooms around the pointer over empty space, and with `drag_modifier` held anywhere. Needs `zoom_enabled`. A pinch with `gesture_pinch_fingers` set and `pinch_in`/`pinch_out` bound still runs those actions. |
| `modifier_drag_pans` | boolean | `true` | `drag_modifier`+left-drag pans the canvas, over windows too. Add Shift to move the window instead (`drag_modifier`+Shift+left-drag); `drag_modifier`+right-drag still resizes. `false` gives `drag_modifier`+left-drag back to moving windows. |
| `edge_pan` | boolean | `true` | Dragging a free window into the edge band of an output pans the canvas that way and the window goes with it. An edge shared with another monitor never pans. |
| `edge_pan_zone` | integer, `10`–`400` | `80` | Width in pixels of the edge band. The outer fifth of it is a dead zone and the speed ramps up linearly toward the edge. |
| `edge_pan_speed` | float, `50`–`6000` | `900` | Pan speed in screen pixels per second at the very edge. |
| `fit_padding` | integer, `0`–`400` | `80` | Screen pixels left around the windows by `ocean-fit-all` and `ocean-frame-window`. |
| `canvas_guides` | boolean | `true` | Draw the world-anchored adaptive reference grid behind windows. Independent from water effects and depth. |
| `canvas_grid_size` | integer, `32`–`8192` | `240` | Logical world units between guide lines; density adapts as the camera zooms out. |
| `canvas_grid_alpha` | float, `0`–`1` | `0.10` | Guide visibility. `0` is also a complete visual bypass. |
| `canvas_marker` | boolean | `true` | Show a small point at the viewport center only after the Ocean camera moves. Independent from the grid. |
| `canvas_marker_fade_ms` | integer, `0`–`30000` | `4200` | Inactivity fade duration for the center point. `0` disables it. |
| `zoom_enabled` | boolean | `true` | Enables all Ocean zoom actions and the modifier-wheel gesture. When disabled the live camera is held at `1.0`. Zoom scales both rendering and pointer coordinates to the client surface. |
| `modifier_zoom` | boolean | `true` | With zoom enabled, physically holding `drag_modifier` while turning a mouse wheel zooms around the pointer. Wheel notches build on where the zoom is heading, so a burst adds up. A touchpad two-finger scroll with the modifier pans instead while `scroll_pan` is on. |
| `min_zoom` / `max_zoom` | float, `0.05`–`8` | `0.1` / `4.0` | Camera scale limits, magnifying above `1.0` included. A value outside `0.05`–`8` is clamped with a config warning. |
| `zoom_step` | float, `1.01`–`3` | `1.2` | Multiplicative keyboard/wheel zoom step. |
| `depth_enabled` | boolean | `true` | Enables Ocean sink/dredge/surface and Depth Up/Down. Does not affect the 2D camera or zoom. |
| `overview { }` | nested block | see below | The zoomed-out find-a-window overview (`ocean-overview`). |
| `reef <name> { x, y, width?, height? }` | nested block | implicit `main` | Local tiling zone in world coordinates. Omitted dimensions follow actual output geometry. `x` and `y` are limited to +/-1073741824 and `width`/`height` to 1048576; out-of-range values are ignored with a warning. |
| `bookmark <name> { x, y }` | nested block | `home = 0x0` | Named camera top-left position. Each reef also gets a bookmark named by its number (declaration order) and one named by the reef, reachable with `ocean-bookmark:<N>` and `ocean-bookmark:<name>`. |

#### `ocean { overview { } }`

`ocean-overview` zooms the output's camera out until every window on it is in
view, windows still live, and lets you type to find one. Bind it like any
action (`bind $mod+Ctrl+G { ocean-overview }`) or run `tidectl action
ocean-overview`. Ocean only: under Classic or Scroll the action answers an
error naming the engine. It is also refused while the session is locked, while
the region pick or the screen share picker is up, and with `zoom_enabled =
false`, which turns off the zoom it needs. With animations off the zoom is
instant, with them on it takes `camera_animation_ms`.

While it is open it owns the keyboard and pointer, so clients get none of
either, and a layer surface that held the keyboard lets go of it.

| Input | Does |
| --- | --- |
| Typing | Edits the query. A window matches when each word of the query is a case-insensitive part of its title or app id. The best match (a name that starts with the word beats one that merely contains it, a title beats an app id) is selected. Windows that do not match dim, matches wear a faint active border and the selection the active border. |
| Backspace | Removes the last character. |
| Arrow keys | Move the selection to the nearest matching window in that direction on the canvas. |
| Tab / Shift+Tab | Next / previous match, best first. |
| Enter, or a left click on a window | Focuses it, closes the overview and frames the window in the middle at the zoom the camera had before. |
| Escape, or a click on empty canvas | Closes the overview and returns the camera to where it was. |
| A chord (Ctrl, Alt or Logo held) | Does nothing, except the bind of `ocean-overview` itself, which closes it. |

A small chip near the top of the output shows the query, in the same style as
the screen share picker's labels. It is not part of screen captures, like the
other compositor UI.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `dim` | float, `0`–`1` | `0.6` | How dark a window that does not match the typed query is drawn. `0` turns the dimming off. Nothing is dimmed while no query is typed. |
| `padding` | integer, `0`–`512` | `64` | Margin kept clear around the windows when the camera zooms out, in logical pixels. |

The zoom-out never goes in: it stops at the zoom the camera already had. It
may go below `min_zoom` to fit a very wide canvas (down to the renderer's
`0.05`). A screen-pinned window is drawn where it is pinned and can be found
and picked, but arrow keys never move to it. A window that is fullscreen or
maximized is drawn at its world rectangle while the overview is up. The
overview closes by itself when its output goes away, the engine changes or the
session locks; the camera goes back where it was unless the output or the
engine is gone.

`tidectl overview` and the `overview-changed` event report it with `mode`
`ocean`, plus `query` and `matches` (the `window_id`s that match). Shells can
use these to show their own search chrome.

### `compass { }`

Bioluminescent edge-glow compass for the Ocean engine.
When a window sits outside the output camera's viewport, a soft glow appears
at the viewport edge in that window's direction, keeping off-screen windows
discoverable without navigating to them:

- **Urgent** windows glow bright cyan in any direction (left, right, up,
  down, or diagonally toward a corner).
- **Deep** windows (at least one screen below the surface line: sunk via
  `sink-window`, or in a lower reef) glow cool blue.
- **Ordinary** off-screen windows glow too, in `normal_color` (the deep
  color unless set).

Each kind can be turned off. Nearer windows glow brighter; the cue fades
linearly to nothing at `max_distance` and can shrink with distance.
Screenshots and screencasts include the cues. The cues are ambient and render-only: they do not respond
to clicks, and camera travel stays on the existing pan/zoom/bookmark/depth
actions. No element is produced at all when nothing is off-screen, so an
idle desktop ticks zero frames. One analytical shader, no texture or
framebuffer, and a cue cap (urgent first, then deep, then ordinary, nearest
first within a kind). An urgent `pulse` is the one option that keeps the
output drawing frames, and only while an urgent cue is on screen.

Ocean-only: it has no effect under the Classic or Scroll engine, and
`water_effects = false` disables it regardless of this block.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `true` | Master switch for the compass under Ocean. |
| `urgent_color` | color | `76F1FF` | Glow color for off-screen urgent windows. `urgent` is an alias. |
| `deep_color` | color | `2D7096` | Glow color for windows below the viewport. `deep` is an alias. |
| `max_distance` | float, `> 0` | `3000` | World-logical pixels beyond the viewport edge at which a cue fades to zero. |
| `size` | float, `8`–`1024` | `96` | Glow rect side, logical pixels. |
| `alpha` | float, `0`–`1` | `0.85` | Peak glow alpha at zero distance. `peak_alpha` is an alias. |
| `shape` | string | `circle` | Cue shape: `circle`/`glow`/`blob`, `arrow`/`triangle`, `chevron`/`wedge`, `ring`, `diamond`. Arrows and chevrons point toward the window. |
| `show_urgent` / `show_deep` / `show_normal` | bool | `true` | Which kinds get a cue. |
| `normal_color` | color, optional | `deep_color` | Ordinary off-screen windows. |
| `inset` | float, `0`–`512` | `0` | Extra space between a cue and the screen edge. |
| `glow` (`softness`) | float, `0.1`–`4` | `1` | Glow reach around the shape; larger is softer and wider. |
| `far_scale` | float, `0.1`–`1` | `1` | Size at `max_distance` as a fraction of `size` (1 keeps every cue the same size). |
| `max_cues` | integer, `1`–`64` | `16` | Cue cap. |
| `pulse` | float, `0`–`1` | `0` | Urgent cue pulse depth; `0` is off. |
| `pulse_speed` | float, `0.05`–`10` | `1.2` | Pulses per second. |
| `labels` | `off` \| `app` \| `title` | `off` | Text on a small pill beside each cue. |
| `label_color` | `RRGGBB[AA]` | light | |
| `label_font` (`font`) | path | bundled font | TTF/OTF file. |
| `label_size` (`font_size`) | float, `4`–`96` | `12` | Logical pixels. |

```wave
compass {
    enabled = true
    urgent_color = 76F1FF
    deep_color = 2D7096
    max_distance = 3000
    size = 96
    alpha = 0.85
    shape = circle
}
```

### `minimap { }`

Whole-world overview minimap for the Ocean engine, the compass's
companion. Hold the configured `key` to peek: a
schematic map of the triggering monitor's windows and camera in independent
mode. With `ocean.shared_canvas = true`, it shows every window in the shared
world, plus every connected output's current camera viewport (its own viewport
drawn with the active accent color, every other output's viewport plainer),
scaled to fit the screen. Click a window or region while still holding to
travel that output's camera there and dismiss the peek; release without
clicking just dismisses it, same place you started.

Built once per peek rather than every frame. Screen-pinned windows aren't
drawn (a pin is glued to one output's screen space, not a world location,
so it has nothing to show on a world map). An urgent window highlights in
the same accent color as the triggering output's own "you are here"
viewport glow.

Ocean-only. Unlike the compass, **not** gated by `water_effects` -- the
minimap reads as navigation utility rather than a visual effect, so it
stays available with water off.

`preset` picks a visual baseline; `background_color`/`window_color`/
`accent_color` still override individual colors on top of whichever preset
is active, the same shape `compass`'s `shape` + `urgent_color`/`deep_color`
already uses.

- `plain` -- the original flat schematic: sharp corners, no glow, same
  dark-panel/labeled-box language as `toggle-overview`'s Classic grid.
- `bioluminescent` (default) -- deep-water gradient backdrop, rounded
  glassy window boxes, and a cyan/teal glow rim, matching the compass's
  own bioluminescent palette.
- `glass` -- frosted, low-contrast rounded panels with a neutral drop
  shadow instead of a colored glow, for a subtler look.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `true` | Master switch for the minimap under Ocean. |
| `key` | chord string | `Super+Space` | Hold this chord to peek. A single modifier+key combo (no multi-key helper chords). It is read from the live config on every key event, so a hot reload changes the hold key for the next peek. |
| `preset` | string | `bioluminescent` | Visual baseline: `plain`, `bioluminescent`, or `glass`. |
| `background_color` | color, optional | preset default | Overrides the backdrop. `background` is an alias. |
| `window_color` | color, optional | preset default | Overrides window box fill. `window` is an alias. |
| `accent_color` | color, optional | preset default | Overrides the viewport-beacon/urgent-highlight/glow color, and the window border. `accent` is an alias. |
| `background_top` / `background_bottom` | color, optional | preset | Backdrop gradient ends (beat `background_color`). |
| `background_opacity` | float, `0`–`1` | preset | Alpha of the backdrop. Replaces the preset's value; a number outside `0`–`1` is clamped. |
| `window_opacity` | float, `0`–`1` | preset | Window box fill opacity. |
| `window_border_color` | color, optional | preset | Beats `accent_color` for window borders. |
| `viewport_color` | color, optional | preset | Frames of the other monitors' views. |
| `radius` | float, `0`–`64` | preset | Window box corner radius. |
| `glow_color` / `glow_spread` / `glow_opacity` | color / `0`–`64` / `0`–`1` | preset | Soft rim around boxes; `glow_opacity = 0` turns it off. |
| `show_titles` / `show_output_names` | bool | `true` | Labels on window boxes and on monitor views. |
| `font` / `font_size` / `title_color` | path / `4`–`96` / `RRGGBB[AA]` | bundled / `13` / light grey | Label text. |
| `size` | float, `0.15`–`1` | `1` | Panel size as a fraction of the monitor. |
| `position` | `center`, `top`, `bottom`, `left`, `right`, `top-left`, `top-right`, `bottom-left`, `bottom-right` | `center` | Where a smaller panel sits. |
| `margin` | float, `0`–`512` | `24` | Space between a smaller panel and the screen edge. |
| `panel_radius` | float, `0`–`128` | `18` when smaller, else `0` | Panel corner radius. |
| `cursor_color` / `cursor_size` / `cursor_shape` | `RRGGBB[AA]` / `4`–`128` / `crosshair`, `ring`, `dot`, `none` | accent / `20` / `crosshair` | The pointer marker over the map. |

The map is rasterized at the monitor's real scale. With a smaller panel, a click beside it closes the map without moving the camera.

```wave
minimap {
    enabled = true
    key = "Super+Space"
    preset = bioluminescent
}
```

### `overview { }`

The live workspace overview, for Classic and Scroll. `toggle-overview` zooms
the desktop out into one row per workspace on the current output, and every
row is the real workspace, drawn from the same window scene the desktop uses:
windows keep updating inside their cards. Click a card to switch to its
workspace and focus that window, or use the keyboard. It is off by default;
with `live = false` (and under Ocean) `toggle-overview` opens the schematic
grid described under the action list, unchanged. The same block configures the
[spread](#the-spread), the second overview mode.

```
overview {
    live = true
    zoom = 0.5
    curve = "spring(1, 800, 56.6)"
}
```

| Key | Type | Notes |
| --- | --- | --- |
| `live` | bool | Default `false`. Turns the live rows on. Changing it with a reload closes an open overview. |
| `mode` | `rows` | Default `rows`: one row per workspace, stacked top to bottom. The only value: the spread is opened by name (`overview-open:spread`), not by this key. |
| `zoom` | float, `0.1`-`0.75` | Default `0.5`. How small a row is drawn, as a fraction of the screen. A stack taller than the screen scrolls with the selection. |
| `curve` | string | Default `"spring(1, 800, 56.6)"`. The zoom spring as `spring(mass, stiffness, damping)`, quoted, with the same limits as an `animations` spring. The default is critically damped, so the zoom settles without overshoot. A second open or close during the zoom bends the motion toward its new target without a jump. |
| `gap` | integer, `0`-`200` | Default `24`. Pixels between rows. |
| `dim` | float, `0`-`1` | Default `0.45`. A flat black fill over the wallpaper behind the cards, faded in with the zoom. `0` draws none. |
| `live_fps` | integer, `0`-`240` | Default `30`. Frame callbacks per second for the cards of windows that are hidden on the real desktop (the other workspaces' windows), so a video or terminal on another workspace keeps moving without waking the output at refresh rate. `0` leaves them at the output's rate. It paces on the same mechanism as the `max_fps` window rule, and the longer gap wins when both apply. Windows on the current workspace, and the selected or hovered card, always get every frame. |
| `max_live_cards` | integer, `1`-`256` | Default `32`. How many hidden cards stay at `live_fps`, taking the rows nearest the selection first. The rest refresh about once a second. |
| `selection_ring` | bool | Default `true`. Draws the stock border around the selected card when borders are off, so there is always a mark showing what Enter picks. |
| `clip` | bool | Default `true`. Scroll only: cut each row at its screen edge, showing the strip at the current scroll offset, with a card that crosses the edge cut off there in a straight line. A cut card keeps its border, shadow and rounded corners on every side the row does not cut; only the corners on the cut side are squared. `false` lets the strip spill sideways past the row, like niri's overview. Classic rows always fit their row. |
| `spread_scope` | `output` or `workspace` | Default `output`. Which windows the [spread](#the-spread) shows: every workspace of the output, or only the current one. |
| `spread_padding` | integer, `0`-`400` | Default `48`. Pixels kept free around the spread's grid, inside the usable area (a bar's exclusive zone stays clear). |
| `spread_max_upscale` | float, `0.25`-`4` | Default `1`. The most a spread card may be larger than its window. `1` never shows a window bigger than it really is. |
| `spread_titles` | bool | Default `true`. Draws each spread card's window title under it. |
| `spread_fade` | float, `0`-`0.9` | Default `0.3`. How much the spread fades cards of other workspaces: the window is drawn at `1 - fade` opacity over a black backing of its own shape, like a parked card. `0` draws them plain. Those cards also fade in and out with the zoom, so none is left on screen when the spread closes. |

What the rows show:

- Every workspace with a window gets a row, plus the current workspace even when it is empty. Scratchpads have no row. With Scroll `workspaces = sections` there is one row, the shared strip.
- A pinned window shows once, in the current workspace's row, with a small dot in its top-right corner.
- A window parked in the Depth Deck (`depth_deck { enabled = true }`) shows in the row of its workspace as a small dimmed card in a trailing slot: after the row's last tile, in the same row, newest first, never overlapping a tile. A card is 30% of the row's height tall (its window's aspect ratio sets the width) and sits 24 px after the last tile, centred on the row; a slot too long for the screen shrinks as a whole to fit. In a clipped Scroll row the slot follows the strip and is cropped to the row like every card. Keyboard and wheel navigation reach the parked cards after the tiles, in the same order. A parked card has the same rounded corners as a tile and is dimmed by `overview.dim`: its window is drawn at `1 - d` opacity over a black backing of the same shape, where `d = min(dim * 1.25, 0.9)` scaled by the zoom (the default `dim = 0.45` gives `d = 0.56`, and `dim = 0` leaves parked cards undimmed). A workspace that holds only parked windows still gets a row. Picking a parked card (click, or Enter on it) switches to its workspace and recalls the window through the deck's own pick, so the window is focused, and, as with the deck's picker, a compatible focused tile takes its slot in the deck. Opening the overview closes the deck's own picker overlay, but never unparks anything. `tidectl overview` lists a row's parked windows under `parked`.
- The selected card wears the active border, whatever the real keyboard focus is; the card under the pointer wears a faint version of it. Border width, corner radius and shadow shrink with the zoom.
- With `animations { enabled = false }` the rows appear and disappear at once, with no zoom.
- A session lock closes the overview, and `toggle-overview` refuses while the session is locked. A workspace switch from anywhere but the overview itself (a keybind, `tidectl`) closes it too.

The overview is modal: nothing reaches a client underneath it.

The overview also takes the keyboard. If a layer-shell surface (a bar, a launcher) holds keyboard focus when it opens, that surface gets a keyboard leave and nothing typed goes to it. When the overview closes, the keyboard goes back to where it was: the layer surface if it still exists and still wants the keyboard, otherwise the window you picked, or the window that was focused before. A pick always focuses the picked window, even when a layer with exclusive keyboard interactivity held the keyboard when the overview opened: that layer steps aside for the pick and gets the keyboard back only by being focused again (a click, a new map). Closing without a pick (Escape, or toggling the overview) returns the keyboard to the layer as above. A focused window keeps its focus while the overview is open. Nothing opens or grabs the keyboard while the session is locked.

| Input | Does |
| --- | --- |
| Arrow keys, `h` `j` `k` `l` | Move the selection to the next card left, right, up or down. |
| `Tab`, `Shift+Tab` | Next or previous card in reading order, wrapping. |
| `Enter`, `Space` | Pick the selected card: switch to its workspace, focus the window, zoom in. |
| `Escape` | Close and stay where you were. |
| Left click | On a card, pick it. On an empty row, switch to that workspace. Outside every row, close. |
| Other buttons | Close. |
| Mouse wheel | Step to the row above or below. |
| Touch | A tap acts like a left click. |

Keys with Ctrl, Alt or Logo held are left to the keybind table, so the toggle
and every other bind still work while the rows are up. Drag-and-drop between
rows, blur, badges and gestures are not part of this phase.

#### The spread

`overview-open:spread` and `toggle-overview:spread` open a second overview
mode: one flat grid of window cards on the current output, like Exposé, with no
rows. Every window is a live card of the same real window the rows draw, and
the zoom runs on the same spring (`curve`) and honours `animations { enabled }`.
The bare `toggle-overview` and `overview-open` keep opening the rows; bind
`toggle-overview:spread` to the key you want for the spread. The spread needs
no `live = true`: asking for it by name is the switch. Under Ocean it does what
`toggle-overview` does there, the schematic overview.

```
bind $mod+O { toggle-overview:spread }
overview {
    spread_scope = "output"
    spread_padding = 48
    spread_max_upscale = 1.0
    spread_titles = true
    spread_fade = 0.3
}
```

What the grid shows:

- **Scope.** With `spread_scope = "output"` every workspace of the output; the windows of workspaces other than the current one are faded (`spread_fade`), and picking one switches to its workspace and focuses it. `"workspace"` shows only the current workspace. Scratchpad windows are never shown. A pinned window shows once, as part of the current workspace, with the pin dot. A window parked in the Depth Deck is a dimmed card, dimmed like the rows' parked cards. A tab group is one card, its visible tab.
- **Scroll.** The strips are ignored: every column's windows, on-screen or not, get a card in the grid.
- **Layout.** Every window gets one equal cell of a grid, and a card is its window shrunk to fit the cell with its aspect ratio kept, never past `spread_max_upscale` times its real size, so cards never overlap. The grid shape (columns by rows) is the one that shows the most window; an unfinished last row is centred. Which window takes which cell minimises the total distance from each window's real position to its card, so windows fan out instead of crossing. The same windows always give the same grid. The cells are `gap` pixels apart and leave `spread_padding` free around the grid. With more than 120 windows the cells are taken in reading order instead. At most 256 windows are shown.
- **Zoom.** The current workspace's cards travel from where their windows really are to their slots. Cards of other workspaces grow from half size at their slot, behind the others, and fade in with the zoom. Closing runs it backwards, onto the workspace you picked.
- **Titles.** `spread_titles` draws one line of text under each card, 13 px, in the popup text colour, centred and cut with an ellipsis at the card's width; cards of other workspaces get a dimmer title. A title is rasterised once and again only when it, the card's width (taken in steps of 16 px, so a zooming card does not redraw every frame) or the output scale changes. They fade in with the second half of the zoom. A card narrower than 24 px has no title. A character the bundled font lacks, such as a CJK ideograph, is drawn from a system font that fontconfig (`fc-match`) names for it, in every piece of compositor-drawn text (titles, popups, tab strips); only that glyph is read from the font file, so a large CJK font costs a few megabytes while a line is drawn and nothing after. Without fontconfig or a font that has the character, it draws as the bundled font's fallback box. Latin text is unchanged.
- **Frame pacing.** Cards of other workspaces get frame callbacks at `live_fps`, with the `max_live_cards` budget, exactly as the rows' hidden cards do.
- **No windows.** An empty spread (an empty current workspace with `spread_scope = "workspace"`, say) shows the dimmed wallpaper; any plain key or any click closes it.

Keys and pointer, in the grid:

| Input | Does |
| --- | --- |
| Arrow keys, `h` `j` `k` `l` | Move to the nearest card left or right in the same grid row, or in the next grid row up or down. |
| `Tab`, `Shift+Tab` | Next or previous card in reading order (left to right, top to bottom), wrapping. |
| `Enter`, `Space` | Pick the selected card: switch to its workspace, focus the window, zoom in. |
| `Escape` | Close and stay where you were. |
| Left click | On a card, pick it. On the background, close. |
| Middle click | On a card, ask that window to close, through the same path as the `close-window` action; the spread stays up. On the background, close. |
| Other buttons | Close. |
| Mouse wheel | Step to the grid row above or below. |
| Touch | A tap acts like a left click. |

The keyboard rules are the rows': the spread is modal, keys with Ctrl, Alt or
Logo go to the keybind table, and it takes the keyboard from a layer surface
while it is up. A session lock closes it, and a workspace switch from anywhere
but the spread itself closes it too. `tidectl overview` reports `mode`
`spread`; `windows` and `rows` list the workspaces as they do for the rows.

### `depth_deck { }`

Enables the per-workspace Depth Deck, which the Classic and Scroll engines
share. The block is named `depth_deck`; it is separate from `depth { }`. This
is structural parking, apart from the automatic visual cooling in `depth { }`,
and defaults off. `depth-down`/`depth-up` are the main workspace-like path:
they rotate the focused tile forward/backward through that workspace's deck
without opening a modal UI. The first Down on an empty deck parks the focused
window and reveals the next surface tile. `sink-window` performs that park
explicitly. It removes the focused ordinary tiled window from
the active layout while keeping its client alive and owned by the same real
workspace. `dive` opens a title-card deck for that workspace. Selecting a card
replaces the focused surface tile exactly and parks the displaced window in the
same slot; with no compatible focused tile, it restores the selected window as
an ordinary tile.

Grouped, fullscreen, maximized, pinned, pseudo-tiled, and floating windows are
left unchanged in this first version. Disabling the block on hot reload restores
every parked window to its owning workspace tree, so opting out cannot strand a
client. This switch is independent of both `water_effects` and `depth.enabled`:
plain deck, visual-only depth, both, and neither are all supported.

Direct switches use a distinct analytical pressure wave: Down travels from the
top of the output to the bottom; Up reverses it. Unlike the workspace water
wipe, this is a narrow undulating crest with wake bands and bubbles, does not
capture either workspace/window into a texture, and adds no retained framebuffer.
Set `animation = false` (or duration `0`) for an immediate switch.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `false` | Master switch. When false, deck actions are removed from keyboard matching and remain inert over IPC. |
| `animation` | bool | `true` | Enables the vertical pressure-wave switch cue. |
| `animation_duration_ms` | duration | `420` | Sweep duration; `0` is immediate. |
| `wave_color` | color | `3EC4E0` | Pressure crest/wake tint. `color` is an alias. |
| `wave_alpha` | float, `0`–`1` | `0.72` | Transition strength. `alpha` is an alias. |

```wave
depth_deck {
    enabled = true
    animation = true
    animation_duration_ms = 420
    wave_color = 3EC4E0
    wave_alpha = 0.72
}

# No keys are added for you; bind the actions yourself, for example:
bind Super+D       { depth-down }
bind Super+Shift+D { depth-up }
bind Super+Ctrl+D  { dive }
```

The deck has no built-in keys. While the `dive` overlay is open, nothing intercepts keys or clicks: `depth-next`, `depth-prev`, `depth-select` and `depth-cancel` work only through binds you write (or `tidectl action`), and a `mode { }` is one way to keep them off your normal keys.

Under Ocean the same `depth-down`, `depth-up` and `sink-window` actions do
something else (see Ocean camera actions) and follow `ocean.depth_enabled`,
not this block.

### `depth { }`

Depth is a screensaver for windows left in the background, such as a chat or music app you keep open all day. A window that goes `after` without keyboard focus or input falls asleep: TideWM draws it with the chosen `look` and the app stops spending CPU and GPU on drawing, while it keeps running underneath. Music keeps playing, downloads keep loading, notifications and calls keep arriving. A window that holds keyboard focus never falls asleep, and neither does the window a focused dialog belongs to: a modal Save dialog keeps its editor awake. The parent comes from `xdg_toplevel.set_parent`, which xwayland-satellite also sets from an X11 `WM_TRANSIENT_FOR`, and the whole chain counts when a dialog opens another dialog.

What a sleeping app is told:

- Its frame callbacks stop. Rendering no longer answers `wl_surface.frame` for it; instead TideWM sends at most one callback per second, the way niri serves windows it cannot see, so an app blocked waiting for one (an OpenGL or Vulkan swap) keeps moving instead of hanging. Apps that draw on frame callbacks (GTK, Qt, Chromium and Electron, Firefox, mpv, most games) drop to about one frame per second.
- Under the deep looks (`last-frame`, `color`, `image`) the window is also marked `suspended` (xdg-shell version 6 or newer). Chromium and Electron treat it as hidden and free their GPU tiles, Firefox as occluded, Qt, mpv and SDL stop drawing. `dim` and `desaturate` are the light sleep: no `suspended`, so the live content stays on screen and refreshes about once a second.

Both are cleared the moment the window wakes. Depth never pauses, freezes or signals the process, and does not reduce the app's memory.

Busy windows never fall asleep:

- the client holds an idle inhibitor (video players, a playing video in a browser);
- the window is being captured or screencast (a capture in the last two seconds);
- the window is fullscreen;
- the app is playing or recording audio, or using a camera, according to PipeWire. TideWM watches PipeWire's stream nodes (`Stream/Output/Audio`, `Stream/Input/Audio`, `Stream/Input/Video` in the running state) on a small background thread and matches each stream's `application.process.id` and its PipeWire client's `pipewire.sec.pid` (for sandboxed apps), or the nearest parent process with a window, to the window's client. This also covers the app sharing your screen, since it reads the screencast as a video stream. It needs a build with the `screencast` feature (which already links PipeWire) and runs only while Depth is enabled. Without PipeWire, Depth logs one warning, retries every 30 seconds and relies on the other signals. Cameras opened directly through V4L2 instead of PipeWire are not seen.

A busy window that is already asleep wakes within a second. A matching `rule { depth = false }` keeps a window awake forever; `rule { depth = true }` restores the normal behavior over an earlier `false`. Last matching rule wins, same as `sway`/`viscosity`/`glass`. X11 apps all share xwayland-satellite's process, so audio cannot be matched to one of them, and satellite ignores `suspended`; they still get the cover and the slower callbacks.

Waking:

- `wake = click` (default): the first click on a sleeping window wakes and focuses it and is not delivered to the app. Hovering or scrolling over a sleeping window does not send pointer events or focus-follows-mouse to it.
- `wake = hover`: moving the pointer onto a sleeping window wakes it.
- Giving the window keyboard focus (alt-tab, a keybind, `tidectl`, IPC) always wakes it.

Looks. Every look follows the window's own rounded corners and sits inside its normal border (same rounded path, `radius_offset`, antialiasing and border gradient), so a sleeping window keeps its shape.

| `look` | Shows | Sleep |
| --- | --- | --- |
| `dim` (default) | The live window under a dark wash. | Light |
| `desaturate` | The live window in grey. | Light |
| `last-frame` | The app's last frame under the same dark wash. | Deep |
| `color` | A solid cover in `color`, or the window's inactive border gradient when `color` is unset. | Deep |
| `image` | The shared `image` cropped to the window, with the cover color behind letterboxing. | Deep |

The image is a PNG, JPEG, static WebP or looping GIF, shared by every sleeping window: it is decoded once off the compositor thread, imported once per GPU and never copied per window. A GIF keeps one decoder timer alive while a sleeping window is on a powered-on, unlocked output, so a still image is the cheaper choice. The file is limited to 64 MiB, 8192px per side and one 64 MiB frame; a file that fails to load falls back to the cover color without retrying every frame (reload the config to retry). Relative paths resolve against the main config's directory, `~/` expands to the home directory, and the file joins the config watch set. `water_effects = false` turns Depth off.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `false` | Opt-in. |
| `after` | duration (`ms`, `s`, `m`), up to `1440m` | `30s` | Inactivity before a window falls asleep. `sink_after_ms` and `delay_ms` are aliases. |
| `wake` | `click` \| `hover` | `click` | How the pointer wakes a sleeping window. |
| `look` | `dim` \| `desaturate` \| `last-frame` \| `color` \| `image` | `dim` | How a sleeping window is drawn. Unset with an `image` set means `image`. |
| `color` | color or `none` | `none` | Cover color for `color` and behind `image`. `none` follows the window's inactive border gradient. `schematic_color` is an alias. |
| `image` | path or `none` | `none` | Artwork for `look = image`. `background` is an alias. |
| `fit` | `cover` \| `contain` | `cover` | `cover` is a centered crop, `contain` shows the whole image letterboxed. `background_fit` is an alias. |

Keys from the older tiered model still parse so no config breaks: `show_title`, `tier_interval_ms`, `max_tier`, `tier_one_alpha`, `cool_color`, `cool_alpha`, `schematic_alpha`, `border_color`, `urgent_color` and `urgent_alpha` (and the aliases `interval_ms`, `tiers`, `live_alpha`) are ignored with one warning. An old block that only set `background` now gets `look = image`.

```wave
depth {
    enabled = true
    after = 10m
    look = image
    image = "~/Pictures/depth.png"
}
rule {
    app_id_regex = "steam_app_.*"
    depth = false
}
```

Live controls (no file rewrite; a config reload restores the file's values):

```sh
tidectl depth
tidectl depth set --enabled on --after-ms 600000 --wake click
tidectl depth set --look color --color 102330
tidectl depth set --look image --image "$HOME/Pictures/depth.png" --fit contain
tidectl depth set --image none
tidectl depth set --enabled off
```

`tidectl depth` returns the settings (with the effective `look`), how many windows are asleep, how many running PipeWire streams Depth sees, and the artwork's readiness, error, current-frame bytes, imported renderer-context count and presented-frame count. CLI relative paths resolve from the caller's working directory; raw IPC relative paths use the main config directory. Passing `--image` again reloads that file, even with the same path. IPC-selected files are snapshots until reselected or a config reload; only paths from the on-disk config join its watcher.

For a settings UI, `{"request":"depth"}` reads state and `{"request":"set-depth","enabled":true,"look":"image","image":"/path/art.png","fit":"contain","wake":"hover","color":"102330","sink_after_ms":600000}` changes the supplied fields atomically (`after_ms`, `background` and `background_fit` are accepted aliases). Invalid types, looks, fits, colors or ranges reject the entire request. Loading is asynchronous: selection can succeed before decoding fails; inspect `artwork.error` or subscribe to `depth`. `depth-changed` carries `tier` `1` when a window falls asleep and `0` when it wakes. `depth-settings-changed` reports an IPC update; `depth-background-changed` reports artwork readiness, failure, animation/static or visibility transitions, never every GIF frame. Both carry the `depth` query shape. Config reloads keep `config-reloaded`. `diagnostics` and `perf` also include depth state; `perf.tide_texture_estimate.depth_background_bytes` counts the shared imported artwork.


### `frost { }`

Configures Phase R2 frosted glass. A tiled or floating window selects it with `glass = frost` in a matching `rule { }`. The preferred path is client-provided background transparency (for example Kitty’s `background_opacity`): the client keeps text/foreground pixels opaque while TideWM blurs what its transparent background reveals. A TideWM `opacity` rule remains available, but it multiplies the entire surface, including text. For backward compatibility, an `opacity` below `1.0` with no explicit glass mode still selects water refraction. `glass = none` keeps ordinary compositor transparency without a captured-backdrop shader. `water_effects = false` bypasses both modes.

The frost shader uses a fixed-cost 25-tap Gaussian kernel over the existing window-sized backdrop capture, followed by adjustable strength, saturation, vibrancy, contrast, brightness, noise, and tint treatment. Its `liquid` control adds edge-local inward refraction, a soft top-left highlight, and restrained opposite-edge shade so the material reads as a pane with optical thickness rather than a flat blur. This treatment is inspired by Apple's Liquid Glass material and Hyprland's practical contrast/vibrancy/noise blur controls, but remains a static, bounded shader: changing these values does not allocate more buffers, increase the tap count, or keep an idle output repainting.

Capture runs immediately before the visible output bind so interactive moves sample the current window geometry in the same frame; one reusable ARGB8888 texture is kept per eligible window and resized only when the visible dimensions change. Tiled glass samples the shared behind-scene inside its tile while configured gaps remain untouched. Classic and Ocean use the same placement-aware path, including Ocean camera transforms. Every key in this table also works inside a matching `rule { frost { } }` sub-block; omitted per-app keys inherit the global value.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `true` | Disables frost windows without changing water glass or their opacity rules. |
| `liquid` | float, `0`–`1` | `0.6` | Optical edge thickness: local refraction plus directional highlight/shade. `0` disables the liquid rim while retaining ordinary frost. `liquid_strength` is an alias. |
| `radius` | float, `0`–`64` | `16` | Maximum blur reach in physical pixels. `blur_radius` is an alias. Zero disables diffusion. |
| `strength` | float, `0`–`1` | `1.0` | Mix of sharp capture to fully diffused result. `blur_strength` and `frost` are aliases. |
| `opacity` | float, `0`–`1` | `1.0` | Opacity of the processed backdrop layer. Lower values mix the frost with the real, sharp desktop beneath it. `glass_opacity` and `background_opacity` are aliases. This does not change client text/content opacity. |
| `saturation` | float, `0`–`2` | `1.0` | `0` is grayscale, `1` preserves the captured color, values above `1` increase color. |
| `contrast` | float, `0`–`2` | `0.92` | Contrast modulation; the slightly softened default follows the practical Hyprland-style material treatment. |
| `brightness` | float, `0`–`2` | `1.04` | Multiplier applied after saturation. |
| `noise` | float, `0`–`0.25` | `0.008` | Static grain that can hide banding in smooth blurred gradients. `grain` is an alias. |
| `noise_scale` | float, `0.25`–`16` | `1.0` | Physical size of the noise cells. `grain_scale` is an alias. |
| `vibrancy` | float, `0`–`1` | `0.16` | Extra saturation beyond the base `saturation`. |
| `vibrancy_darkness` | float, `0`–`1` | `0.35` | Biases extra vibrancy toward darker pixels. |
| `tint_color` | color | `8EDDFF` | Optional frost tint. `color` is an alias. It has no effect while `tint_alpha = 0`. |
| `tint_alpha` | float, `0`–`1` | `0.04` | Strength of the tint mix. The default adds a very light aqua cast; set `0` for neutral glass. |
| `corner_radius` | float, `0`–`256` | `0` | Rounded clipping radius in physical pixels. `rounding` is an alias. |
| `corner_softness` | float, `0.25`–`8` | `1.0` | Antialias/feather width at the rounded edge, in physical pixels. |

```wave
frost {
    enabled = true
    liquid = 0.6
    radius = 16
    strength = 1.0
    opacity = 1.0
    saturation = 1.0
    contrast = 0.92
    brightness = 1.04
    noise = 0.008
    noise_scale = 1.0
    vibrancy = 0.16
    vibrancy_darkness = 0.35
    tint_color = 8EDDFF
    tint_alpha = 0.04
    corner_radius = 0
    corner_softness = 1.0
}

rule {
    app_id = kitty
    float = true
    glass = frost
    frost {
        radius = 20
        opacity = 0.9
        noise = 0.015
        tint_alpha = 0.0
        corner_radius = 12
    }
}
```

For the example above, configure Kitty with `background_opacity 0.72` (or launch it with `kitty -o background_opacity=0.72`). Add TideWM’s own `opacity = 0.72` only when intentionally making the complete client surface—including its text—translucent.

### `shadow { }`

Configures Phase R2 compositor-drawn drop shadows. TideWM combines niri’s CSS-like `softness`, signed `spread`, `offset`, and draw-behind behavior with Hyprland’s `render_power`, `sharp`, and `scale` controls. The shader is an analytical rounded-rectangle distance field: it allocates no texture or framebuffer and adds no cache whose size can grow with time. Shadows are inserted immediately behind their own window in real front-to-back z-order, including screenshot, screencast, backdrop, and workspace-transition capture paths.

Shadows are ordinary decoration and therefore independent of `water_effects`. The default `draw_behind_window = false` is especially important for transparent/frosted apps: TideWM cuts the actual window body out of the shadow, so the shadow cannot become a dark or colored filter over the client. Set it to `true` only when a client’s unknown rounded CSD shape would otherwise leave artifacts.

Every key also works inside `rule { shadow { } }`; omitted fields inherit the global block and multiple matching shadow sub-blocks merge field by field. Colors accept `RRGGBB`, `RRGGBBAA` and `#RRGGBBAA`.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `true` | Master switch for this scope. A rule can re-enable or disable it per app. |
| `softness` | float, `0`–`256` | `28` | Soft falloff reach in logical pixels. `range` and `size` are aliases. Zero gives a hard edge. |
| `spread` | float, `-128`–`256` | `2` | CSS-style expansion before falloff; negative values contract the shadow. |
| `offset` | pair | `0x8` | Logical-pixel X/Y offset. Accepts `<x>x<y>`, `x y`, or `{x, y}`. `offset_x`/`offset_y` can override one axis. |
| `scale` | float, `0`–`1` | `1.0` | Scales the base shadow rectangle around the window center. |
| `render_power` | float, `1`–`8` | `2` | Higher values make the falloff disappear faster. `falloff_power` is an alias. |
| `sharp` | bool | `false` | Bypasses the soft falloff and draws a hard shadow shape. |
| `draw_behind_window` | bool | `false` | If false, cuts the window body out to protect transparent content from tinting. `draw_behind` is an alias; historical Hyprland `ignore_window` is accepted with inverse meaning. |
| `color` | RGBA color | dark blue-black, alpha `0.48` | Focused shadow color. `active_color` is an alias. |
| `inactive_color` | RGBA color | dark blue-black, alpha `0.30` | Unfocused shadow. `color_inactive` is an alias. |
| `urgent_color` | RGBA color | aqua, alpha `0.72` | TideWM extension: bioluminescent attention shadow. `color_urgent` is an alias. |
| `opacity` | float, `0`–`1` | `1.0` | Extra focused alpha multiplier, applied after color alpha. `active_opacity` is an alias. |
| `inactive_opacity` | float, `0`–`1` | `1.0` | Extra unfocused alpha multiplier. |
| `urgent_opacity` | float, `0`–`1` | `1.0` | Extra urgent alpha multiplier. |
| `corner_radius` | float, `0`–`256` | `0` | Rounded shadow geometry in logical pixels. `rounding` is an alias. |
| `floating_only` | bool | `false` | When true, tiled windows do not get compositor shadows. |
| `fullscreen` | bool | `false` | Enables fullscreen shadows. Usually wasted beyond the output edge, so off by default. |

```wave
shadow {
    enabled = true
    softness = 28
    spread = 2
    offset = 0x8
    scale = 1.0
    render_power = 2
    sharp = false
    draw_behind_window = false
    color = 040E137A
    inactive_color = 03080C4D
    urgent_color = 2EC7FFB8
    opacity = 1.0
    inactive_opacity = 1.0
    urgent_opacity = 1.0
    corner_radius = 0
    floating_only = false
    fullscreen = false
}

rule {
    app_id = kitty
    shadow {
        softness = 36
        spread = 4
        offset_y = 12
        color = 04131A80
        corner_radius = 12
    }
}
```

### `rounding { }`

Controls compositor-owned window geometry. TideWM clips the main toplevel surface and its subsurfaces while leaving real xdg-popups independent, matching niri’s `geometry-corner-radius` plus `clip-to-geometry` behavior. The same resolved radius drives borders, water/frost glass, and shadows so transparent corners cannot reveal a square effect layer underneath. Values are logical pixels and scale with the output.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `true` | Enables rounded geometry. |
| `radius` | one or four floats | `12` | One radius for all corners, or CSS order: top-left, top-right, bottom-right, bottom-left. `radii` and `geometry_corner_radius` are aliases. |
| `top_left`, `top_right`, `bottom_right`, `bottom_left` | float | inherited | Sparse per-corner overrides. |
| `power` | float, `1`–`10` | `2` | Superellipse exponent. `2` is circular; higher values produce squarer Hyprland-style corners. `rounding_power` is an alias. |
| `antialias` | float, `0`–`8` | `1` | Edge feather width in physical pixels. |
| `clip` | bool | `true` | Clips actual client content. `clip_to_geometry` is an alias. |
| `floating_only` | bool | `false` | Leaves tiled windows square when enabled. |
| `fullscreen` | bool | `false` | Allows rounding while fullscreen. |

```wave
rounding {
    enabled = true
    radius = [18, 18, 12, 12]
    power = 2.35
    antialias = 1
    clip = true
}
```

Inside `rule { }` and `workspace_rule { }`, `corners { }` is accepted as an alias for `rounding { }`. The global block is only `rounding { }`. Inside a rule, `rounding = 20`, `rounding = off`, and `clip_to_geometry = true` are convenient shorthands.

### `border { }`

Draws a fixed-cost rounded border immediately above its window. Equal start/end colors produce a solid border; different colors produce a linear gradient. Active, inactive, and urgent states have independent gradients and opacity. Rotation/pulse animation is opt-in because an animated border keeps its visible output redrawing, at `animation_fps` frames per second (60 by default) when the border is the only thing animating there. Animation continuation and floating physics updates are scoped to each output's render scene. Shared views and overlapping floating windows can still redraw multiple outputs.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `true` | Master switch for this scope. |
| `width` | float, `0`–`64` | `2` | Logical-pixel thickness, rounded to whole physical pixels (at least one) on scaled outputs. `size` and `border_size` are aliases. |
| `placement` | `outside`, `center`, `inside` | `outside` | Chooses how much border overlaps client geometry. |
| `active_from`, `active_to` | RGBA colors | aqua gradient | Focused gradient. `color`/`active_color` alias the start color. |
| `inactive_from`, `inactive_to` | RGBA colors | dark aqua gradient | Unfocused gradient. |
| `urgent_from`, `urgent_to` | RGBA colors | bright blue gradient | Bioluminescent attention gradient. |
| `angle` | degrees | `135` | Static gradient angle. `gradient_angle` is an alias. |
| `opacity`, `inactive_opacity`, `urgent_opacity` | float, `0`–`1` | `1` | State alpha multipliers applied after color alpha. |
| `animate` | bool | `false` | Continuously rotates and optionally pulses the gradient. |
| `animate_focused` | bool | `true` | Allows motion while focused. `animate_active` and `animate_on_focus` are aliases. |
| `animate_inactive` | bool | `true` | Allows motion while unfocused. Disable this for focus-only animation while retaining a static inactive border. |
| `animate_urgent` | bool | `true` | Allows motion in the urgent state. |
| `inactive_enabled` | bool | `true` | Shows the inactive border. `focus_only = true` disables it while keeping focused/urgent borders. |
| `animation_speed` | degrees/second | `28` | Signed rotation speed. |
| `animation_fps` | integer, `0`–`1000` | `60` | Frame rate an animated border is drawn at. `0` follows the output's refresh rate. Rotation and pulse keep the same speed in wall-clock time and are only drawn in fewer steps. Applies to focused, inactive and urgent borders. Only an output whose sole animation is a border is paced: anything else animating there (ripples, transitions, window motion, glass, caustics, toasts) keeps its full-rate frames, and client damage and input still render immediately. A value above the refresh rate behaves like the refresh rate. Out of range values warn and keep the default. Hot-reloadable. |
| `pulse_amount` | float, `0`–`1` | `0` | Brightness/alpha modulation depth. |
| `pulse_speed` | cycles/second | `1` | Pulse frequency. |
| `radius_offset` | float | `0` | Expands or contracts border rounding relative to window rounding. |
| `antialias` | float, `0`–`8` | `1` | Physical-pixel edge feather. |
| `floating_only` | bool | `false` | Omits borders from tiled windows. |
| `fullscreen` | bool | `false` | Allows fullscreen borders. |

```wave
border {
    width = 3
    placement = outside
    active_from = 22BEEFFF
    active_to = 61FFD6FF
    inactive_from = 123746B8
    inactive_to = 071821B8
    urgent_from = 7BEFFFFF
    urgent_to = 586FFFFF
    angle = 135
    animate = true
    animate_focused = true
    animate_inactive = true
    animate_urgent = true
    inactive_enabled = true
    animation_speed = 45
    animation_fps = 60
    pulse_amount = 0.12
    pulse_speed = 1.2
}
```

Every field can be overridden inside `rule { border { } }`; matching blocks merge field by field. `border = on|off|none` is the rule shorthand.

### `tabs { }`

Look of grouped-window tabs (`group-*`, Scroll `toggle-column-tabbed`). With no block they follow the theme: tab colors come from `border { }` (active, inactive and urgent gradients and angle) and corners from `rounding { }`, capped at 8 px. Tabs are rasterized at each monitor's real scale, so text stays sharp at 1.25×, and are drawn directly above their own window, so floating windows and popups stay on top of them. Hidden while the group's window is fullscreen. Hot-reloadable.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `style` | `bar` \| `indicator` | `bar` | `bar`: one tab per window with its title. `indicator`: slim bars, no text (niri-style). |
| `position` | `top` \| `bottom` \| `left` \| `right` | `top` | Edge of the group. A side `bar` stacks rows of `size` height in a column `side_width` wide. |
| `placement` | `outside` \| `inside` | `outside` | `outside`: the window shrinks so the tabs never cover its content (Classic and Scroll). `inside`: drawn over the window edge. Ocean always draws them inside. |
| `size` (`height`, `thickness`) | float, 1–256 | `26` bar, `4` indicator | Bar height or indicator thickness, logical pixels. |
| `side_width` | float, 16–1024 | `180` | Column width of a `left`/`right` bar. |
| `gap` | float, 0–64 | `4` | Space between tabs. |
| `margin` | float, 0–128 | `4` | Space between the tabs and the window (inside: from the window edge). |
| `padding` | float, 0–128 | `10` | Space before a title. |
| `radius` (`rounding`) | float, 0–128 | from `rounding { }`, max 8 | Tab corner radius, capped to half the size. |
| `font` | path | bundled font | A TTF/OTF file (`~/` allowed, up to 32 MiB); falls back to the bundled font with a warning. |
| `font_size` | float, 4–96 | `13` | Logical pixels. |
| `active_color` / `active_color_to` | `RRGGBB[AA]` | from `border { }` | Active tab; one color is solid, two make a gradient. |
| `inactive_color` / `inactive_color_to` | `RRGGBB[AA]` | from `border { }` | The other tabs, with the same one-or-two color rule. |
| `urgent_color` / `urgent_color_to` | `RRGGBB[AA]` | from `border { }` | The tab of an urgent window, with the same rule. |
| `angle` | degrees | `border { angle }` | Gradient direction. |
| `text_color` / `inactive_text_color` | `RRGGBB[AA]` | light / dimmer | Title color on the active (and urgent) tab, and on the others. |
| `opacity` | float, 0–1 | `1.0` | Multiplies the whole tab row. |
| `frost` | boolean | `false` | Blurs the scene through translucent tabs using `frost { }` settings. Set a translucent tab color or lower `opacity` to show it. Rounding and gaps follow the tab shape. Capture-blocking rules disable tab frost in output captures. |
| `shadow` | boolean | `false` | Draws a shadow around the strip using the colors, offset, and falloff from `shadow { }`. Independent of the window shadow toggle. |
| `switch_animation` | boolean | `false` | Crossfades the active tab highlight and title colors. Window activation is immediate. Respects `animations.enabled` and `animations.slowdown`. |
| `switch_duration_ms` | milliseconds, 1–2000 | `150` | Duration of the highlight crossfade before animation slowdown. |

```
tabs {
    style = bar
    position = top
    placement = outside
    font = ~/.local/share/fonts/Inter-Medium.ttf
    font_size = 12
}
```

### `popup { }`

Themes TideWM's own popup chrome: the config warning panel and the toast. Everything auto-follows the theme by default, so first-party UI matches window decoration without a second palette to keep in sync. Border thickness tracks `border.width` clamped into the 1-4px band a small pill can carry; border color tracks the same accent gradient window borders use; radius tracks the average `rounding { }` radius. Set a field only to pin that one piece away from the theme; the rest keep following it.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `border_width` | float, `0`–`8` | `border.width` (clamped `1`–`4`) | Popup border stroke thickness in logical pixels. `border-width` is an alias. |
| `border_color` | RGBA color | accent gradient | Flat popup border color. When set, the gradient position is ignored and every sampled point uses this color. `border-color` is an alias. |
| `radius` | float, `0`–`64` | average `rounding { }` radius | Popup corner radius in logical pixels. `0` gives square corners. |
| `style` | `pill`, `banner`, `outline` or `underline` | `underline` | `pill` is the card with the TideWM mark. `banner` is a wide bar with an accent edge and a countdown bar along the bottom that fills while the popup is shown. `outline` is the same box with no border: the accent outline traces clockwise from the top-left corner and closes when the time is up. `underline` is the same box with no border and a full-width countdown line along its bottom edge. `card`, `bar`/`strip`, `frame`/`border` and `line` are aliases. |
| `height` | float, `24`–`96` | `46` | Box height for `banner`, `outline` and `underline`, in logical pixels. Icon and text stay vertically centered (above the line for `underline`). |
| `min_width` | float | `320` | Minimum box length for those styles; longer messages still grow the box, and it never exceeds the output width. `width` and `min-width` are aliases. |
| `line_width` | float, `1`–`16` | `3` (banner), `4` (underline) | Thickness of the countdown line in `banner` and `underline`, in logical pixels. `line-width` and `bar_width` are aliases. |
| `animation` | `fade` or `slide` | `slide` | `fade` appears in place and fades out over 450 ms. `slide` slides in from the right screen edge (easing out) and slides back out (easing in) instead of fading, like Hyprland's notifications; `slide_ms` sets how long each slide takes. `transition` is an alias. |
| `slide_ms` | integer, `50`–`3000` | `600` | Slide in and slide out time for `animation = slide` (Hyprland uses 600 ms). `slide_duration` is an alias. |
| `duration_ms` | integer, `300`–`60000` | `2400` | How long a timed popup stays fully visible before its 450 ms fade; the banner's countdown bar spans this time. `duration` is an alias. Popups of the error kind (for example a command that failed to spawn) use the same duration and animation. Config errors are not popups: they use a separate persistent panel that stays until a reload succeeds (see Config file). |

```wave
popup {
    border_width = 3
    border_color = FF0000
    radius = 20
}

popup {
    style = outline      # square box whose border is the countdown
    radius = 0
    duration_ms = 1500
    animation = slide    # in and out from the right edge
}
```

### `ripple { }`

Configures the Phase R1 impulse ripple shared by window-map, focus-change, and urgent-attention events. A newly mapped window that automatically receives focus emits only its map ripple; the lifecycle focus step is coalesced so `map_preset` and `focus_preset` do not overlap. Later pointer, keyboard, or command-driven window-to-window focus changes emit the focus ripple normally. `water_effects = false` disables every ripple regardless of this block. The active ripple list is capped at 16 so rapid mapping cannot grow render state without bound.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `true` | Enables ripples in this scope. |
| `preset` | enum or name | `water-drop` | Polished analytical appearance: `water-drop`, `jelly`, `bubble`, `splash`, `tide`, `legacy`, or the name of a `ripple_preset <name> { }` block. `jiggle` and `giggle` alias `jelly`; `style` aliases this key. Every polished preset remains one fixed-cost shader element. |
| `map_preset` | preset | inherited | Appearance used only when a window opens. `map_style` is an alias. |
| `focus_preset` | preset | inherited | Appearance used only when focus changes. `focus_style` is an alias. |
| `urgent_preset` | preset | inherited | Appearance used only for an urgent-attention impulse. `urgent_style` is an alias. |
| `focus_on_map` | bool | `false` | When `true`, automatic focus during map also emits `focus_preset`, deliberately stacking it over the map effect. `stack_focus_on_map` is an alias. Later focus handoffs are unaffected. |
| `urgent_repeat` | bool | `true` | When `true`, the urgent ripple re-fires every `urgent_repeat_interval_ms` until the window is focused or its hint clears, instead of firing once. `urgent_pulse` is an alias. |
| `urgent_repeat_interval_ms` | integer | `1500` | Milliseconds between urgent-repeat pulses, clamped to `100`–`60000`. `urgent_interval_ms` and `urgent_interval` are aliases. |
| `shapes` | list, e.g. `[ring, droplet]` | `ring` | Compatibility mode: any combination of `ring`, `square`, `droplet`, and `cross`. Assigning this key automatically selects `preset = legacy`. `shape` and `form` are aliases. |
| `color` | color | `8CD9FF` | RGB tint. Use bare `RRGGBB` or bare `#RRGGBB`/`#RRGGBBAA` — the parser looks ahead for six or eight hex digits after `#` and only treats it as a comment when that lookahead fails, so quoting is never required for a well-formed hex color. A malformed one (wrong digit count, or extra characters right after the digits with no separating space/`,`/`]`/`)`/`}`) *is* read as `#` starting a comment, silently dropping everything after it on that line — the field then keeps its previous or default value with no warning, so a truncated hex color is a silent no-op, not a parse error. Alpha in the color form is currently ignored; use `peak_alpha`. |
| `secondary_color` | color | `E8FAFF` | Gradient, membrane, and highlight tint. `accent_color` and `highlight_color` are aliases. |
| `peak_radius` | positive float | `220` | Maximum radius in logical pixels. `radius` is an alias. |
| `size_mode` | enum | `fixed` | `fixed` uses `peak_radius`; `window` uses half the diagonal; `width`, `height`, `min`, and `max` use half that window dimension. `radius_mode` and `scale_mode` are aliases. |
| `size_scale` | float | `1.0` | Multiplies window-derived sizes, clamped to `0.01`–`8.0`. `radius_scale` and `window_scale` are aliases. |
| `min_radius` | float | `24` | Lower clamp applied after adaptive sizing. |
| `max_radius` | float | `2048` | Upper clamp applied after adaptive sizing. |
| `thickness` | positive float | `8` | Outline half-width in logical pixels. |
| `duration` | duration | `650` | Ripple lifetime. |
| `peak_alpha` | float | `0.88` | Peak opacity, clamped to `0.0`–`1.0`. `alpha` is an alias. |
| `glow` | float | `0.55` | Soft halo strength, clamped to `0.0`–`2.0`. `glow_strength` is an alias. |
| `wobble` | float | `0.7` | Organic displacement strength, clamped to `0.0`–`2.0`. `jiggle` and `distortion` are aliases. |
| `detail` | float | `0.8` | Strength of inner rings, highlights, lobes, and spray, clamped to `0.0`–`2.0`. `complexity` is an alias. |
| `ease` | enum | `cubic-out` | `linear`, `cubic-out`, `cubic-in-out`, `quad-out`, or `exp-out`. |
| `anchor` | enum | `center` | `center`, `cursor`, `top`, `bottom`, `left`, `right`, `nearest-edge`, or any corner. `nearest-edge` projects the current pointer onto the closest side. |
| `edge_position` | float | `0.5` | Position along a fixed side anchor: `0.0` is its left/top end, `1.0` its right/bottom end. |
| `edge_offset` | float | `0` | Signed distance normal to a side: positive moves outside the window, negative moves inside. |
| `offset` | `<dx>x<dy>` | `0x0` | Logical-pixel offset added to the selected anchor. |
| `layer` | enum | `above-windows` | `above-all`, `above-windows`, `below-windows`, or `below-all`. |
| `triggers` | list, e.g. `[map, urgent]` | `map` | Any combination of `map`, `focus`, and `urgent`. |

```
ripple_preset edge-jelly {
    preset = jelly
    size_mode = min
    size_scale = 0.8
    min_radius = 80
    max_radius = 420
    anchor = nearest-edge
    edge_offset = 8
    color = 89B4FA
    secondary_color = CBA6F7
    glow = 0.7
    wobble = 1.2
    detail = 0.9
}

ripple {
    preset = water-drop
    map_preset = splash
    focus_preset = edge-jelly
    urgent_preset = bubble
    focus_on_map = false
    color = 89B4FA
    secondary_color = CBA6F7
    duration = 650ms
    glow = 0.65
    wobble = 0.9
    triggers = [map, focus, urgent]
}
```

Named presets are reusable sparse bundles. They can select a built-in or
another named preset, and include any ripple field. Cycles and unknown names
warn and safely fall back. Selection order is system defaults → named preset
→ global overrides → per-app named preset → per-app overrides, so a rule can
reuse a bundle and still change one field locally.

### `glass { }`

Controls how the water-glass refraction distortion moves over time. The glass
layer itself is selected per window by the `glass` rule. When a window has no
`glass` rule, a rule `opacity` below `1.0` selects water glass for it: this is
the normal, intended behavior, so a translucent window gets glass behind it
without any extra key. Set `glass = none` to keep plain transparency. This
block only controls how the refraction animates once glass is selected. `water_effects = false` bypasses the whole effect.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `animation` | enum | `reactive` | `static` is the original fixed distortion (no time uniform, never ticks frames on its own). `reactive` energizes the distortion when the window moves or a ripple passes underneath, then settles back to still over `settle_ms`. `ambient` drifts constantly, ticking frames while glass is visible by design. `mode` is an alias. |
| `speed` | float | `1.0` | Phase drift multiplier, clamped to `0`–`8`. |
| `amplitude` | float | `1.0` | Distortion strength multiplier on the shader's built-in UV offset, clamped to `0`–`4`. `strength` is an alias. |
| `settle_ms` | integer | `1200` | Reactive-mode settle time after the last disturbance, clamped to `100`–`10000`. `settle` is an alias. |

```
glass {
    animation = reactive
    speed = 1.0
    amplitude = 1.0
    settle_ms = 1200
}
```

### `caustics { }`

Ambient caustic light patterns over the wallpaper, below windows. One
analytical shader pass per output, rendered at quarter resolution into a
cached pattern texture and upscaled onto the output. Each output keeps that
texture plus one alternate used while the pattern updates, so the cost is two
small textures per output (counted in `tidectl perf`'s texture estimate), with
no element at all when disabled or locked. Works under the Classic, Scroll and
Ocean engines. `water_effects = false` is the master bypass.

The motion model preserves the idle-zero-frames rule by default: `fps = 0`
animates only on frames that are already being rendered for some other reason
(damage, an active animation elsewhere), so an idle desktop shows static
caustics that read as part of the wallpaper. A non-zero `fps` opts into
continuous drift at roughly that rate while you are active. After idle
thresholds with no input the rate steps down, never up: by default to 30 fps
after 5 minutes, 15 fps after 10 minutes and 10 fps after 30 minutes (each
capped at `fps`). Each elapsed tier can only lower the current rate, never raise
it. A tier of 0 freezes the caustics and stops their frames. If the two lists
differ in length, the extra entries of the longer one are ignored.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `false` | Enables the overlay. |
| `intensity` | float | `0.35` | Peak light alpha, clamped to `0`–`1`. `strength` and `alpha` are aliases. |
| `color` | color | `8CD9FF` | RGB tint of the light ridges. Uses the same color formats as `ripple.color`. |
| `scale` | float | `1.0` | Pattern size multiplier; higher packs more cells per output, clamped to `0.1`–`8`. |
| `speed` | float | `1.0` | Phase drift speed multiplier, clamped to `0`–`8`. |
| `fps` | integer | `0` | `0` piggybacks on damage-driven frames. `1`–`60` opts into continuous motion at roughly that rate while you are active, subject to idle decay. |
| `idle_fps` | list of integers | `[30, 15, 10]` | Rates for the idle tiers, a list of one or more. Each tier is capped at `fps`. |
| `idle_after` | list of durations | `[5m, 10m, 30m]` | Idle time for each tier, ascending, a list of one or more. Pairs with `idle_fps` by position. The key is `idle_after`, not `idle_after_ms`. |

```
caustics {
    enabled = true
    intensity = 0.35
    color = 8CD9FF
    scale = 1.0
    speed = 1.0
    fps = 0
}
```

### Custom shaders

`shaders { }` and `shader "<name>" { }`: your own GLSL effects, drawn over a window's captured backdrop in the slot its frost or water glass would use. The feature is off by default and follows its own master switch, so it works with `water_effects = false` and leaves that toggle's meaning alone.

A definition with `scope = output` is not tied to a window: it post-processes a whole output's frame (grayscale, colour grading, a CRT look). See [Output shaders](#output-shaders).

Custom shaders are trusted native GPU programs. TideWM checks that a file keeps to the contract below and caps how much memory effects may use, but it cannot sandbox GPU execution: a slow or looping shader can stall or hang the GPU driver. Only load shaders you have read.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `shaders { enabled }` | bool | `false` | Master switch for custom shaders. Independent of `water_effects`. Turning it off removes every effect at once. |

```wave
shaders {
    enabled = true
}

shader soft-blur {
    render_scale = 2
    stage {
        file = "shaders/blur-h.frag"
        params {
            radius = 2
        }
    }
    stage {
        file = "shaders/blur-v.frag"
        params {
            radius = 2
        }
    }
}

rule {
    app_id = kitty
    shader = soft-blur
}
```

`rule { shader = <name> }` assigns a definition to matching windows, last matching rule wins. `workspace_rule { shader = <name> }` sets a default for every window on that workspace, and a window rule's own `shader` (including `shader = none`) takes precedence over it. Bars, launchers and other layer surfaces only get an effect from an explicit `layer_rule { shader = <name> }`; there `ignore_alpha` masks the effect out of the layer's transparent pixels, and the last stage draws without rounding. An unknown name, or a definition that failed to load and never compiled, leaves the window on its normal render path. The repository ships example files in `share/shaders/` (`tint.frag`, `blur-h.frag`, `blur-v.frag`, `edge-mix.frag`) and a few experimental ready-made materials. Use them without copying through `file = "preset:<name>.frag"` (see [Shader presets](#shader-presets-experimental)), or copy the ones you want next to your `config.wave`.

**Definitions.** A later `shader` block with the same name replaces the earlier one whole, so a definition's stages are always the ones written in one block. At most 32 definitions load.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `scope` | `window` or `output` | `window` | A window effect draws over one window's backdrop. An output effect post-processes a whole output's frame; see [Output shaders](#output-shaders). |
| `output` | string | every output | `scope = output` only. A connector name or a `make model serial` monitor description, the same selectors an `output "<name>" { }` block takes. |
| `enabled` | bool | `true` | `scope = output` only. `false` defines the effect but starts it off until `toggle-output-shader` turns it on. |
| `source` | `backdrop` or `"shader:<name>"` | `backdrop` | `backdrop` is the scene behind the window, captured the same way frost glass captures it. `"shader:<name>"` starts from another definition's output instead; see below. |
| `invalidate` | `damage-box` | `damage-box` | Redraws only when the captured backdrop, geometry, rounding, opacity, parameters or the program change. `always` and `manual` are not supported yet. |
| `render_scale` | int, `1`–`4` | `2` | Downscale for this effect's capture and stage textures. Each costs `ceil(w / scale) * ceil(h / scale) * 4` bytes. Not allowed with `scope = output`, which runs at the output's own size. |
| `stage { }` | block, 1 to 4 | | Ordered; see below. |

A definition that asks for anything unsupported, or breaks a rule below, is left out with a warning on the config panel instead of drawing something other than what it asked for.

**Stages.** Every stage but the last renders into an offscreen texture sized to the capture, in written order, before the visible frame is drawn. The last stage draws on screen and applies the window's rounding and opacity once; earlier stages are never clipped or faded.

| Key | Type | Notes |
| --- | --- | --- |
| `file` | string, required | A `.frag` file, or `preset:<name>.frag` for a file embedded in TideWM (not watched). Relative paths resolve from the directory of the main `config.wave` (not the including file); `~/` and absolute paths also work. Must be a regular UTF-8 file of at most 64 KiB; all shader files together are capped at 1 MiB. The file is watched like an include, so saving it reloads the effect. |
| `params { }` | block | Up to 8 `name = value` uniforms: a number (`float`), a list of 2 to 4 numbers (`vec2`–`vec4`), or a color (`vec4` RGBA). A color whose hex digits are all numbers must be quoted with its `#` (`"#123456"`), or it reads as a number. Names are GLSL identifiers of at most 64 bytes and may not start with `u_`, `gl_` or `tide_`. Changing a value does not recompile. |
| `source` | `backdrop` or `"get:<name>"` | The stage's `tex`. Defaults to the previous stage's output (the backdrop for the first stage). |
| `save` | name | Lets later stages read this stage's output with `"get:<name>"`. A name must be saved by an earlier stage before anything reads it, and the last stage cannot save. |
| `textures { }` | block | Up to 4 extra `sampler2D` uniforms, each `name = backdrop` or `name = "get:<name>"`, bound to texture units 1 to 4. |

```wave
shader edged {
    stage {
        file = "shaders/blur-h.frag"
        params {
            radius = 3
        }
    }
    stage {
        file = "shaders/blur-v.frag"
        params {
            radius = 3
        }
        save = "blurred"
    }
    stage {
        file = "shaders/edge-mix.frag"
        source = "get:blurred"
        params {
            margin = 0.08
        }
        textures {
            original = backdrop
        }
    }
}
```

**Building on another definition.** With `source = "shader:<name>"`, the named definition's stages run first and this definition's stages run on their result, so `soft-blur` above can be tinted without copying its stages:

```wave
shader tinted-blur {
    source = "shader:soft-blur"
    stage {
        file = "shaders/tint.frag"
        params {
            strength = 0.3
            tint_color = 88CCFF
        }
    }
}
```

The first stage's `tex` is the source's output, and `backdrop` anywhere in this definition (a stage `source` or a `textures` binding) also means that output. The source's own stages still see the real backdrop. This definition's `render_scale` applies to the whole chain, the four-stage limit counts the source's stages too, and sources can themselves have sources. The source's parameters are its own, so a definition that needs different ones is written as its own block. A source that doesn't exist, a loop of sources, going over four stages, or saving a name the source already saves leaves the definition out with a warning. If one of the source's files fails to load, windows using this definition render without it, the same as windows using the source.

**The fragment contract.** A file defines `vec4 tide_effect(vec2 uv)` and may add its own helper functions, structs and constants. It returns premultiplied RGBA; TideWM clamps alpha to `0`–`1` and RGB to alpha. `uv` addresses the input texture with `(0, 0)` at its top-left on both backends. TideWM writes everything else: the `#version 100` GLSL ES 1.00 header, precision, every uniform declaration, `main`, rounding and opacity. So a file may not contain `#version`, `#extension`, `#include`, `#line` or `#pragma` (`#define`, `#undef`, `#if`/`#ifdef`/`#ifndef`/`#elif`/`#else`/`#endif` and `#error` are fine), token pasting (`##`), `uniform`, `attribute`, `varying`, `precision` or `invariant`, and it may not use `main`, `alpha`, `tint`, `v_coords`, `gl_FragColor` or `gl_FragData`, or declare `tex`, `size` or anything starting with `u_`, `gl_` or `tide_`. The check reads GLSL tokens, so comments may mention any of these.

| Uniform | Type | Meaning |
| --- | --- | --- |
| `tex` | `sampler2D` | The stage input. |
| `u_size` | `vec2` | Destination size in physical pixels: the window's rect for the last stage, the stage texture for earlier ones. |
| `u_texture_size` | `vec2` | Size of `tex` in texels. |
| `u_content_rect` | `vec4` | Content origin and extent inside `tex`, in texels. Currently always the whole texture. |
| `u_texel` | `vec2` | `1.0 / u_texture_size`. |
| `u_time` | `float` | Seconds since the effect started on this window, modulo 4096, sampled once per update. Under `damage-box` it does not by itself cause redraws. |
| `u_delta` | `float` | Seconds since the previous update, clamped to `0`–`0.1`; `0` on the first. |
| `u_corner_radii` | `vec4` | Destination corner radii in physical pixels, top-left, top-right, bottom-right, bottom-left. Zero in earlier stages and on layers. |
| `u_rounding_power`, `u_antialias` | `float` | The resolved rounding shape and edge softness. |

Porting a Hyprland `screen_shader` usually means deleting its `precision` line and the `varying`/`uniform` declarations TideWM already provides, renaming `void main()` to `vec4 tide_effect(vec2 uv)`, using `uv` for `v_texcoord`, and turning `gl_FragColor = x;` into `return x;`. Shaders written for desktop GLSL (`#version 330`, `texture(...)`, `textureSize(...)`) need rewriting for GLSL ES 1.00 (`texture2D`, `u_texture_size`).

**Errors and reloads.** A file that can't be read or breaks the contract shows on the config warning panel with its definition, stage and path. A compile failure shows the driver's first error line, with Mesa's line number rewritten to the line in your file. A failed stage never recompiles until its source changes, and until then the effect keeps drawing with the last program that compiled; if none has, the window renders without the effect. At most one new program compiles per frame. Removing a definition or turning `shaders.enabled` off always takes effect immediately.

**Budgets and privacy.** At most 128 windows draw a custom effect at once, and all effect captures and stage textures together are capped at 64 MiB. A window over either cap renders normally with a warning until there is room. Locking the session clears every effect's state and stage textures. Screenshots and screencasts of a whole output include effects exactly as shown on screen. A window captured on its own includes its effect too, unless a `block_capture` window or layer overlaps it, in which case the capture leaves the effect (and any glass) out so blocked content can't show through it. `tidectl perf --json` reports definitions, compiled programs, compiles and failures, live windows, capture and stage bytes, windows over budget, update counts and active output shaders under `custom_shaders` (plain `tidectl perf` prints a shorter summary).

##### Shader presets (experimental)

A few ready-made window shaders ship with TideWM so you can play with glass-like materials without writing GLSL. They are experimental: the look, the parameters and the names may change, and they are separate from the water glass and frost. Nothing uses them until you turn on `shaders { enabled = true }` and assign one with `rule { shader = <name> }` (see above). They cost more GPU than `glass = frost`: each stage is one more pass over the window's backdrop, and a window with an effect keeps its backdrop captured. The blur presets run their passes at half the window's size (`tinted-frost` at a third), and the blur is a smooth Gaussian whose taps sit a texel apart, so it shows no streaks or ghosted lines. A quarter-size capture (`render_scale = 4`) can skip thin lines in the backdrop, which is why the presets stay at 2 or 3. Measure with `tidectl perf` before leaving one on every window.

The files are embedded in the binary, so nothing needs copying: `file = "preset:acrylic.frag"` names a file shipped in `share/shaders/` (`acrylic`, `blur-h`, `blur-v`, `crt`, `edge-mix`, `gauss-h`, `gauss-v`, `gradient-tint`, `grayscale`, `prism`, `template`, `tint`; the `.frag` is optional). Embedded files are not watched for edits. To change one, copy it next to your config, or use `tidectl shader new` (below).

Paste one block into `config.wave`, together with `shaders { enabled = true }` and a rule:

**`acrylic`**. A light, soft blur with a faint neutral tint and fine grain, so the desktop stays easy to see through it. `tint_strength` (0 to 1) and `tint_color` set the tint, `saturation` boosts (above 1) or drains (below 1) the blurred colors, and `grain` (0 to 0.2) is the noise strength. `sigma` in the two blur stages (0.5 to 3, in texels of the stage texture) sets how soft the blur is. Three stages.

```wave
shader acrylic {
    stage {
        file = "preset:gauss-h.frag"
        params {
            sigma = 2.0
        }
    }
    stage {
        file = "preset:gauss-v.frag"
        params {
            sigma = 2.0
        }
    }
    stage {
        file = "preset:acrylic.frag"
        params {
            tint_color = "#20262E"
            tint_strength = 0.10
            saturation = 1.15
            grain = 0.03
        }
    }
}
```

**`tinted-frost`**. A stronger frosted blur (a third-size capture) pulled toward one color, still translucent. `strength` (0 to 1) and `tint_color`. Three stages.

```wave
shader tinted-frost {
    render_scale = 3
    stage {
        file = "preset:gauss-h.frag"
        params {
            sigma = 2.5
        }
    }
    stage {
        file = "preset:gauss-v.frag"
        params {
            sigma = 2.5
        }
    }
    stage {
        file = "preset:tint.frag"
        params {
            strength = 0.28
            tint_color = "#6FD6C0"
        }
    }
}
```

**`gradient-tint`**. An almost sharp backdrop under a color that fades from `top_color` to `bottom_color`. `strength` (0 to 1) scales the wash, `angle` turns it (0 runs top to bottom, 90 left to right), and each color's alpha weights its end. Three stages.

```wave
shader gradient-tint {
    stage {
        file = "preset:gauss-h.frag"
        params {
            sigma = 1.0
        }
    }
    stage {
        file = "preset:gauss-v.frag"
        params {
            sigma = 1.0
        }
    }
    stage {
        file = "preset:gradient-tint.frag"
        params {
            top_color = "#FF5FA8"
            bottom_color = "#3F8CFF"
            strength = 0.34
            angle = 0
        }
    }
}
```

**`prism`**. One stage, the cheapest of the four: the middle of the window stays clear and the backdrop bends inward near the border, with the red, green and blue channels pulled apart a little. `bend` (0 to 0.1) is the pull, `split` (0 to 1) the color separation, `edge_width` (0.05 to 1) how far in it reaches.

```wave
shader prism {
    stage {
        file = "preset:prism.frag"
        params {
            bend = 0.06
            split = 0.6
            edge_width = 0.35
        }
    }
}
```

```wave
rule {
    app_id = kitty
    shader = acrylic
}
```

`tidectl [--json] shader new <name> [--from <preset>] [--config <path>]` writes a starter `shaders/<name>.frag` (mode `0600`) next to `config.wave` and prints the `shader <name> { }` and `rule { }` blocks that use it. Without `--from` the file is a small one-stage wash to edit; with it, the file is the last stage of one of the presets above, and the earlier stages keep pointing at the embedded blur files. It does not edit `config.wave` and refuses to overwrite an existing file. The name starts with an ASCII letter, holds ASCII letters, digits, `-` or `_` (at most 48 bytes, lowercased, and cannot be `none`). `tidectl [--json] shader list` lists the presets. It works without a running compositor; `--config` picks another config location and `--json` (before `shader` or after the subcommand, `-j` for short) prints the result as JSON.

#### Output shaders

`scope = output` runs a definition over a whole output instead of a window. The output's composited frame (windows, layers, wallpaper, overlays, the software cursor) is drawn into an offscreen texture, and your stages turn that texture into the picture the monitor shows. The effect is off until a definition sets `scope = output` (and `shaders { enabled = true }`), and nothing is drawn or allocated for an output while no effect is active on it.

```wave
shaders {
    enabled = true
}

shader gray {
    scope = output
    enabled = false             # starts off; a bind turns it on
    stage {
        file = "shaders/grayscale.frag"
        params {
            amount = 1.0
        }
    }
}

shader crt {
    scope = output
    output = "DP-4"             # this monitor only (connector or "make model serial")
    stage {
        file = "shaders/crt.frag"
        params {
            curvature = 0.05
            scanlines = 0.35
            vignette = 0.5
        }
    }
}

bind $mod+G { toggle-output-shader:gray }
bind $mod+Shift+G { toggle-output-shader }
```

Both `preset:grayscale.frag` and `preset:crt.frag` are embedded and work directly without copying files (their source copies in `share/shaders/` also list parameters in their header comments if you want to copy and edit them next to `config.wave`).

**Which effect an output shows.** An effect applies to the outputs its `output` selector matches (at most 256 bytes, no control characters), or to every output when it has none. One effect draws per output: among the definitions that are on and match, the one with an `output` selector wins over one without, then the first by name. To combine effects, use `source = "shader:<name>"` (both definitions must be `scope = output`; a window effect and an output effect cannot source each other). A window `rule { shader }`, `workspace_rule { shader }` or `layer_rule { shader }` naming an output definition draws nothing.

**Toggling.** `toggle-output-shader:<name>` (or `toggle-output-shader <name>`) flips one definition and `toggle-output-shader` flips them all (every definition goes off while any effect is showing, and on otherwise). Binds and `tidectl toggle-output-shader:<name>` take the same path. The state lasts for the session, survives a config reload and is never written to the config. Over IPC the action answers an error when `shaders { enabled }` is off, when no definition sets `scope = output`, or for a name that is not an output definition. `tidectl perf --json` lists the outputs showing an effect under `custom_shaders.output_shaders`.

**Uniforms.** The contract is the one above: `tex` is the output's frame, `uv` runs over the whole output with `(0, 0)` at the top-left, and `u_size`, `u_texture_size` (both the output's size in physical pixels, after the transform), `u_texel`, `u_content_rect`, `u_time`, `u_delta` and your `params` work as for windows. `u_corner_radii` is zero. Two differences: `u_time` counts seconds since TideWM started (modulo 4096) rather than since the effect appeared, so a screenshot and the live frame agree, and `u_delta` is the time since the output's previous frame (`0.0` in screenshots and captures). Stages, `save`, `source` and `textures { }` work as above; `backdrop` means the output's frame.

**Redraws and cost.** The frame is drawn offscreen with damage tracking, then one full-screen pass applies the last stage, plus one more full-screen pass for every extra stage. A shader that never reads `u_time` or `u_delta` is static: while nothing on the screen changes it costs nothing and the output stays idle, and a damaged region redraws the result without redrawing the whole scene. A shader that reads `u_time` or `u_delta` changes by itself, so its output draws a new frame every refresh, on top of the extra pass. Keep clock reads out of effects you leave on all day. The offscreen frame and each extra stage cost `width * height * 4` bytes per active output (about 14 MiB for 2560x1440 and 32 MiB for 4K), allocated when the effect turns on and freed when it turns off. They are outside the 64 MiB window-effect budget.

**Scanout and the cursor.** While an effect is active on an output, that output cannot use direct scanout, overlay planes or async page flips (tearing), because those hand a client buffer to the display without the effect. The next frame after the effect goes off uses them again, and other outputs are not affected. A hardware cursor stays on its plane and is not processed; a software cursor is part of the frame and is.

**Screenshots and screencasts.** An output screenshot or monitor screencast shows what the monitor shows, effect included (a window captured on its own is not processed). The one exception: while a layer with `block_capture` is drawn on the output, captures of that output leave the effect out, because an effect that moves pixels could carry blocked content out of the area the capture blacks out. A capture draws one extra full-screen pass of its own.

**Errors.** A file that fails the contract or does not compile shows on the config warning panel like a window effect; the output keeps its normal picture, and a file that compiled earlier keeps drawing until the fix. Nothing about a broken effect can stop the compositor from drawing the output.

### `env { }`

`KEY = VALUE` pairs, applied to TideWM's own process before the backend starts (so e.g. `XCURSOR_THEME` here actually changes the cursor theme TideWM itself loads, not just what child processes see) and exported on standalone sessions to the systemd/D-Bus activation environment alongside `WAYLAND_DISPLAY`. That external export is an ordered, best-effort background task: direct children receive TideWM's process environment immediately, while a missing or wedged session helper may delay session-activated services seeing the update without delaying the compositor, input, or startup commands. Invalid Unix environment names/values are ignored with a config warning; values are never repeated in that diagnostic because they may contain secrets.

Changes apply on save, with no relogin. Programs started afterwards (keybinds, `spawn`, autostart helpers) get the new values, and standalone sessions push them to systemd/D-Bus as `KEY=VALUE` (a removed key is unset in the systemd user manager and cleared to an empty value in the D-Bus activation environment, which has no remove operation). Removing a key restores the value it had before TideWM set it. Changing `XCURSOR_THEME` or `XCURSOR_SIZE` reloads TideWM's cursor immediately, which also covers apps that use the cursor-shape protocol (most current GTK/Qt apps, Firefox, kitty). Programs that are already running keep the environment they started with; that is how process environments work everywhere, so restart a program to give it new values.

```
env {
    XCURSOR_THEME = Adwaita
    XCURSOR_SIZE = 24
    QT_QPA_PLATFORMTHEME = gtk3
    GDK_BACKEND = wayland
}
```

**Cursor theme and size.** When neither the login environment nor `env { }` sets `XCURSOR_THEME` or `XCURSOR_SIZE`, TideWM reads them at startup from `$XDG_CONFIG_HOME/gtk-3.0/settings.ini` (`gtk-cursor-theme-name`, `gtk-cursor-theme-size`), then KDE's `kcminputrc` (`[Mouse]`: `cursorTheme`, `cursorSize`), field by field, and otherwise uses the `default` theme at size 24. That is the cursor TideWM draws, and programs it starts (X11 apps through xwayland-satellite included) get `XCURSOR_SIZE` and, when a settings file names a theme, `XCURSOR_THEME`. Standalone sessions also publish them to systemd/D-Bus. Setting either key in `env { }` overrides the discovered value; `cursor { }` is a shorter way to set the same two keys.

**Toolkit fallbacks.** Programs TideWM starts also get `_JAVA_AWT_WM_NONREPARENTING=1` (Java apps otherwise open blank windows) and `QT_QPA_PLATFORM=wayland;xcb` (Qt apps use Wayland, or X11 when the Qt Wayland plugin is missing), but only when your login environment and `env { }` leave them unset. TideWM does not set `GDK_BACKEND`, `MOZ_ENABLE_WAYLAND` or `ELECTRON_OZONE_PLATFORM_HINT`. To keep one of the two unset, give it an empty value: `env { QT_QPA_PLATFORM = "" }`.

### `input { }`

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `repeat_delay` | integer (ms) | `200` | Delay before a held key starts repeating. |
| `hold_delay` | integer (ms) | `400` | Default hold threshold for `:hold` keybinds (range `100` to `5000`). Invalid or out-of-range values warn and keep the previous or default value. |
| `bind_drag_threshold` | integer (logical px) | `8` | Distance the pointer must travel with a pointer-button bind held before it counts as a drag instead of a click (range `1` to `200`). Invalid or out-of-range values warn and keep the previous or default value. |
| `repeat_rate` | integer (Hz) | `25` | Repeat rate once it starts. |
| `focus_follows_mouse` | bool | `true` | Moving the pointer over a window focuses it. |
| `unfocus_on_empty` | bool | `false` | With hover focus enabled, moving onto empty desktop/Ocean canvas clears keyboard focus instead of retaining the last window. |
| `numlock` | bool | `false` | Turn Num Lock on when the session keyboard is created. Applied at startup only; a config reload leaves the current state alone. |
| `xkb_layout` | string | unset | xkbcommon layout(s), comma-separated for a switchable multi-layout setup (e.g. `us,de`). Unset falls back to the `XKB_DEFAULT_*` env vars. Hot-reloaded; an invalid value is logged and ignored, keeping the previous keymap. |
| `xkb_variant` | string | unset | xkbcommon variant(s), one per layout. |
| `xkb_options` | string | unset | xkbcommon options, e.g. `grp:alt_shift_toggle` to cycle multiple layouts. |
| `xkb_model` | string | unset | xkbcommon keyboard model. |
| `xkb_rules` | string | unset | xkbcommon rules file. |
| `track_layout` | `global` \| `window` | `global` | `global` keeps one layout for the whole session (today's behaviour). `window` gives each window its own XKB layout group: focus changes store the layout of the window being left and restore the new window's layout, so typing Russian in one window and English in another needs no manual switch. A window's first focus starts at the first layout. `switch-layout` and `layout-changed` work the same either way; with `window`, `layout-changed` also fires on focus-driven switches. |
| `mouse { }` | block | unset | Libinput settings for mice, trackpoints and trackballs; see below. |
| `trackpoint { }` | block | unset | Same keys as `mouse { }`, applied only to pointing sticks after `mouse { }`; see below. |
| `trackball { }` | block | unset | Same keys as `mouse { }`, applied only to trackballs after `mouse { }`; see below. |

### `input { device <name> { } }`

Per-device output mapping, calibration and libinput pointer settings are available on the standalone udev backend. The block header is the exact, case-sensitive name reported by `tidectl devices` and `libinput list-devices`. This follows Hyprland's exact device-name selection while using niri's `map-to-output` and six-number calibration semantics. Multiple matching blocks fold in config order, with the last value for each field winning.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `map_to_output` | output name | unset | Maps absolute pointer, touch, and tablet coordinates into that output's logical geometry. Relative devices are confined to the same output. If the output is disconnected, the device temporarily uses TideWM's ordinary fallback and binds again when the output returns. |
| `calibration_matrix` | list of 6 finite floats | unset | Sends `[a, b, c, d, e, f]` to libinput as the first two rows of its affine calibration matrix: `x' = ax + by + c`, `y' = dx + ey + f`. Removing the key on reload restores the device's libinput/udev default matrix. |
| `accel_speed` | float | unset | `-1.0` (slowest) to `1.0` (fastest). Out-of-range and non-finite values are ignored. |
| `accel_profile` | string | unset | `adaptive` or `flat`. |
| `scroll_method` | string | unset | `none`, `two-finger`, `edge` or `on-button-down`. libinput refuses a method the device cannot do (a mouse has no two-finger scroll) and TideWM logs a warning. |
| `natural_scroll` | bool | unset | Reverse scroll direction for this device. |
| `left_handed` | bool | unset | Swap left and right buttons for this device. |
| `middle_emulation` | bool | unset | Emulate a middle click from a simultaneous left+right press. |
| `enabled` | bool | unset | `false` disables the device completely; `true` re-enables it. Unset leaves the current send-events mode alone, so a touchpad toggled off with `toggle-touchpad` stays off. When set, it wins over `toggle-touchpad`: the toggle skips this device. |

These pointer settings override the `mouse { }`, `trackpoint { }`, `trackball { }` and `touchpad { }` blocks for this device. They apply at hotplug and again on every config reload. Removing one of them on reload does not restore libinput's default; restart TideWM or set the value explicitly. `calibration_matrix` keeps its existing reset behaviour.

```
input {
    device "ELAN Touchscreen" {
        map_to_output = eDP-1
        calibration_matrix = [1, 0, 0, 0, 1, 0]
    }

    device "Wacom Intuos Pro M Pen" {
        map_to_output = DP-1
    }
}
```

#### Touchscreen rotation

TideWM does not turn touch coordinates when an output has a `transform`: `map_to_output` only scales the touch into that output's rectangle, and the position then goes through libinput's calibration matrix. A touchscreen on a rotated output (a tablet or convertible held sideways, or a panel mounted rotated) therefore needs `calibration_matrix` set to match. Touch works on a ThinkPad touchscreen; rotated use depends on `calibration_matrix` (or a udev-provided `LIBINPUT_CALIBRATION_MATRIX`) and is not yet verified on hardware.

Find the touchscreen's exact name with `tidectl devices`, then set the matrix for the rotation you want. These are libinput's standard matrices:

| Rotation (clockwise) | `calibration_matrix` |
| --- | --- |
| none | `[1, 0, 0, 0, 1, 0]` |
| 90 | `[0, -1, 1, 1, 0, 0]` |
| 180 | `[-1, 0, 1, 0, -1, 1]` |
| 270 | `[0, 1, 0, -1, 0, 1]` |

```
output eDP-1 {
    transform = 90
}

input {
    device "ELAN Touchscreen" {
        map_to_output = eDP-1
        calibration_matrix = [0, -1, 1, 1, 0, 0]
    }
}
```

If touches land mirrored along one axis, swap the 90 and 270 matrices (the panel's `transform` and libinput's clockwise naming can disagree for your orientation). The matrix is applied on hotplug and reload; removing the key on reload restores the device's own libinput default. This is udev backend only, since a nested session has no real touchscreen.

An unmatched device takes the exact input path it used before these blocks existed. Mapping is cached on config/device/output changes, so motion does not allocate names or scan outputs per event. TideWM still exposes one Wayland seat, named after the libseat seat on a native session (`seat0`, or `seatN` on a multiseat machine) and `winit` when nested; independent multi-seat routing and per-seat cursor/idle policy are not implemented.

### `input { touchpad { } }`

udev backend only — winit's nested host input never reaches a real libinput device, so these sit unused there. `tap_to_click`, `tap_and_drag` and `disable_while_typing` are on unless you set them `false`, as in KDE, GNOME, niri and Hyprland (libinput alone leaves tapping off). Every other key is opt-in: omit it and that setting is left at whatever your driver already defaults to, so natural scrolling stays off unless you turn it on. Applied per touchpad-capable device (libinput's tap-finger-count check) at startup/hotplug and re-applied to already-connected touchpads on config reload.

| Key | Type | Notes |
| --- | --- | --- |
| `tap_to_click` | bool | Tap the touchpad to click. On by default. |
| `tap_and_drag` | bool | Tap-then-drag to move a dragged item without holding a button. On by default. |
| `drag_lock` | bool | Keep dragging after a brief tap-and-drag release. |
| `disable_while_typing` | bool | Ignore the touchpad while the keyboard is in use. On by default. |
| `natural_scroll` | bool | Reverse scroll direction (touch-surface convention). |
| `left_handed` | bool | Swap left/right buttons. |
| `middle_emulation` | bool | Emulate a middle-click from simultaneous left+right press. |
| `click_method` | string | `clickfinger` or `button-areas`. |
| `scroll_method` | string | `two-finger`, `edge`, `on-button-down`, or `none`. |
| `accel_speed` | float | `-1.0` (slowest) to `1.0` (fastest). |
| `accel_profile` | string | `adaptive` or `flat`. |
| `workspace_swipe_fingers` / `workspace_swipe_distance` | integer / float | Compatibility shortcut for adjacent-workspace horizontal swipes. Fingers: `0` (off) or at least `3`. A left swipe goes to the next higher workspace, a right swipe to the previous one (Classic); in Scroll the same swipe pans the strip. Distance defaults to `200`. |
| `gesture_swipe_fingers` | integer | Finger count for the four `swipe_*` action bindings below. |
| `swipe_left`, `swipe_right`, `swipe_up`, `swipe_down` | action | Runs any ordinary TideWM action after a dominant-axis swipe crosses `workspace_swipe_distance` (default 200). |
| `gesture_pinch_fingers` | integer | Finger count for `pinch_in` / `pinch_out`. |
| `pinch_in`, `pinch_out` | action | Runs after the completed pinch reaches scale 0.8 / 1.2 respectively. |
| `modifier_pan_fingers` | integer, unset by default | A swipe with this many fingers, held together with `drag_modifier`, moves/pans the same way `drag_modifier`+left-drag does -- the touch itself is the "grab," no button needed. Over a window it picks the window up (tiled or floating, same decision the mouse path makes, including Ocean smart-tiling swap and reattachment); over empty Ocean canvas it pans the camera. |

If `workspace_swipe_fingers` and `gesture_swipe_fingers` are the same count and at least one `swipe_*` action is bound, the bound actions win: that swipe runs the action and neither switches workspaces nor pans the Scroll strip. A swipe that matches only `workspace_swipe_fingers` switches workspace, or pans the strip in Scroll, or drives `swim { }` when it is enabled in Classic. `modifier_pan_fingers` is checked after both, so an overlapping count goes to the swipe actions first.

```
input {
    repeat_delay = 200
    repeat_rate = 25
    xkb_layout = us

    touchpad {
        natural_scroll = true
        tap_to_click = true
        gesture_swipe_fingers = 3
        swipe_left = workspace:2
        pinch_in = toggle-overview
    }
}
```

### `input { mouse { } }`

udev backend only, like the touchpad block. Applies to every libinput device that has the pointer capability and no tap fingers, so mice, trackpoints and trackballs get these settings while touchpads keep using `touchpad { }`. Use `trackpoint { }` or `trackball { }` below to give those two their own values. Every key is opt-in: omit it and libinput's current value stays.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `natural_scroll` | bool | unset | Reverse scroll direction. |
| `left_handed` | bool | unset | Swap left and right buttons. |
| `middle_emulation` | bool | unset | Emulate a middle click from a simultaneous left+right press. |
| `accel_speed` | float | unset | `-1.0` (slowest) to `1.0` (fastest). Out-of-range and non-finite values are ignored. |
| `accel_profile` | string | unset | `adaptive` or `flat`. |
| `scroll_method` | string | unset | `none` or `on-button-down`. `two-finger` and `edge` need a touchpad and are ignored here. |

```
input {
    mouse {
        accel_profile = flat
        accel_speed = -0.5
        natural_scroll = true
    }
}
```

Applied at startup/hotplug and re-applied to already-connected devices on config reload.

### `input { trackpoint { } }` and `input { trackball { } }`

Same keys as `mouse { }`. TideWM tells a pointing stick or a trackball from a mouse by the udev properties `ID_INPUT_POINTINGSTICK` and `ID_INPUT_TRACKBALL` (the same source libinput's tools use). `mouse { }` still applies to every non-touchpad pointer, then the matching `trackpoint { }` or `trackball { }` block applies on top, so a key set in both takes the more specific value. A device with no udev data counts as a mouse. Unset keys leave libinput's defaults alone, so a config without these blocks changes nothing.

```
input {
    mouse { accel_profile = flat }
    trackpoint {
        accel_speed = 0.4
        middle_emulation = true
        scroll_method = on-button-down
    }
    trackball { natural_scroll = true }
}
```

### `cursor { }`

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `theme` | string | unset | Cursor theme name, as in `~/.icons` or `/usr/share/icons`. No slashes. |
| `size` | integer | unset | Cursor size in pixels, `1` to `512`. |

Shorthand for `XCURSOR_THEME` and `XCURSOR_SIZE` in `env { }`: the values reach TideWM's own cursor, every program it starts and, on standalone sessions, the systemd/D-Bus activation environment, and a reload applies them live like any `env { }` change. A key set here wins over the same variable in `env { }`. An unset key falls back to `env { }`, then the login environment, then the first-run default described under `env { }` (GTK or KDE settings, else the `default` theme at size 24). Invalid values are ignored with a warning.

```
cursor {
    theme = "Bibata-Modern-Ice"
    size = 28
}
```

### `xwayland { }`

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `enabled` | bool | `true` | Whether `xwayland-satellite` is spawned at startup. Takes effect on next launch — not hot-reloaded. |
| `path` | string | `xwayland-satellite` | Path to the `xwayland-satellite` binary. |
| `pin_x11_scale` | bool | `true` | Tell X11 apps the largest monitor scale (see below). Rarely needed: set `false` only to go back to satellite's own value, for example when a mixed-scale desk makes X11 apps too large on the lower-scale monitor. Hot-reloaded. |

**X11 app scale.** X11 apps get one UI scale for every monitor: satellite draws X11 windows at native pixels and the app decides how big to draw from `Xft.dpi` and XSETTINGS. Satellite on its own publishes the smallest monitor scale, so on a 1.0 plus 1.25 desk X11 apps look 20% smaller than Wayland apps on the 1.25 monitor. TideWM publishes the largest scale of the connected monitors instead (the value KWin uses) and follows scale changes and hotplug live. With a 1.25 monitor that is `Xft.dpi` 120, XSETTINGS `Xft/DPI` 122880, `Gdk/WindowScalingFactor` 1 and `Gdk/UnscaledDPI` 122880. An internal helper child owns the XSETTINGS selection on satellite's display and keeps the `Xft.dpi` line of the X resource database, writing it back after satellite rewrites it. Other resource lines are left alone. When the helper stops (`pin_x11_scale = false`, or satellite exits), satellite takes XSETTINGS back and the helper restores the `Xft.dpi` it replaced. Any X error is logged once and leaves X11 apps on satellite's values.

- Follows it: Steam client, Chromium, Electron and CEF apps, Qt 6 apps (whole UI, fractional), GTK 3 and GTK 2 text, Xft-based Xlib apps.
- Does not follow it: Qt 5 widgets unless the app opts into high DPI (`QT_SCALE_FACTOR=1.25` per app), Java (`-Dsun.java2d.uiScale`), Wine and Proton (the prefix's DPI in `winecfg`), and GTK 3 widgets at fractional values (GTK scales widgets by integers only, so 1.25 scales its text but not its widgets). Fullscreen games render at the window's pixel size and are not affected; use the game's own UI scale.
- The value is global. On a mixed-scale desk X11 apps on the lower-scale monitor draw larger than Wayland apps there (25% larger on a 1.0 monitor next to a 1.25 one), still crisp.
- Many apps read the DPI only at startup. After a monitor scale change, restart them. Qt 6 and Chromium-based apps usually follow XSETTINGS changes live.
- A user `xsettingsd` started later takes XSETTINGS over and the helper leaves it alone, but `Xft.dpi` stays pinned. Run `xrdb -merge` changes to `Xft.dpi` with `pin_x11_scale = false`. If Steam's own UI Scale (Settings, Accessibility) was raised to make up for small X11 apps, set it back to 100%.

X11 override-redirect windows that satellite exposes as ordinary toplevels (such as unparented notification overlays) can keep the position the X11 client chose by the time it mapped: floating, without taking focus on map and without compositor borders, shadows, rounding, glass or depth. This needs no `rule { }`. An internal read-only observer child snapshots the ordered X11 creation/configuration events at mapping and matches the record to satellite's Wayland toplevel by identity and size. Unmapping clears the record and permits reuse of the same X11 window. `xwayland { enabled = false }` disables the observer along with satellite.

This is a first-map compatibility path: satellite does not expose the X11 window ID or an overlay role to TideWM. Size alone never identifies a window, conflicting identities and equally ranked records are refused, and a missing or late record leaves ordinary placement in effect. When the X server supports RECORD, TideWM also follows position changes requested by the owning X11 client after mapping. Requests from satellite are ignored to prevent a placement feedback loop. This observes ConfigureWindow requests only, never input events. The existing observer child uses an additional X11 connection and reader thread; without RECORD only first-map placement is available. Updates stay on the overlay's original output; cross-output transfers and Ocean/strip anchoring remain follow-ups.

### `screencast { }`

Needs the `screencast` build feature. When an app asks to share the screen, TideWM shows its own picker. A chooser command replaces that picker with any program you like, so a shell can draw the choice in its own style. A long-running shell can take the request over IPC instead (`chooser_ipc`, below).

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `chooser_cmd` | string | empty | Program to run for each source choice. Empty keeps the built-in picker. Split like `spawn` (quotes work, no shell, no `$` or pipes); write `sh -c '...'` when you want a shell. |
| `chooser_ipc` | bool | `false` | Send each request to a subscribed shell over IPC instead of spawning `chooser_cmd`. See "IPC mode" below. Wins over `chooser_cmd` when both are set. |
| `chooser_regions` | bool | `false` | The chooser can answer with a region of a monitor. Turns on `regions` in its requests, and asks it even when one monitor is the only possible source, so it can narrow that monitor. Off, a lone monitor is shared without a prompt. Needs `chooser_cmd` or `chooser_ipc`. |
| `chooser_timeout` | duration | `120s` | How long the chooser may take before TideWM kills it (or, in IPC mode, stops waiting for the shell's answer). Clamped to 1 s through 10 min. |
| `restore` | bool | `true` | Honour and return portal restore tokens so a remembered share survives a relog. `false` never skips the picker and never returns a token. |
| `remember_default` | bool | `true` | Whether "remember" starts on: the value the built-in picker uses and the `remember.default` a chooser sees. |
| `max_fps` | integer | none | Highest frame rate a screencast offers and sends, 1 to 1000. Without it a cast runs at the refresh rate of the output it shows (a window cast uses the output the window was on when it started), and a client that asks for less, such as OBS set to 60, gets what it asked for. A value outside 1 to 1000 is ignored with a warning. An output with an unknown refresh rate falls back to 30. |
| `dmabuf` | bool | `true` | Offer DMA-BUF buffers to screencast consumers (OBS, browsers, Discord). `false` offers shared memory (MemFd) only, which costs a CPU copy per frame but works with any consumer and any driver. A DMA-BUF that cannot be allocated or drawn into already falls back to shared memory on its own; this switch is for forcing it. Applies to the next cast. |

All keys hot-reload and apply to the next request (`max_fps` and `dmabuf` to the next cast). A request with only one possible source (for example one monitor and nothing else allowed) is answered without asking anyone, except that a chooser with `chooser_regions = true` is still asked when monitors are allowed, so it can offer a region.

**Several sources.** An app can ask for more than one stream (the portal's `multiple` option). A chooser can then answer with several selections, and each becomes its own PipeWire stream in one portal session, listed separately by `tidectl screencasts`. The built-in picker still picks one source, which the portal spec allows. Stopping any one of them with `tidectl screencast stop` ends the whole portal session. Each stream reports its `source_type`, a `mapping_id` naming the source (`tidewm-DP-1`, `tidewm-window-12`, `tidewm-DP-1-800x600+100+50`, `tidewm-virtual`) and its `pipewire-serial` (the node's `object.serial`, which PipeWire never reuses, unlike the node id).

**Regions.** A chooser that sets `chooser_regions = true` can share a rectangle of a monitor instead of the whole monitor (a `region` selection, below). Two selections that end up as the same rectangle after cutting are streamed once. The stream carries only that rectangle, at the monitor's pixel density: an 800x600 region on a 1.25 scale monitor streams 1000x750 pixels. A region that hangs over the monitor's edge is cut to the part on it. It is offered as part of the monitor source type, uses shared memory (MemFd) only because the frame is cropped on the CPU, and follows the monitor's mode and scale: a change renegotiates the stream like a window resize. `block_capture` layers are blacked out, the lock screen is shown instead of the desktop, and a `Metadata` cursor is reported inside the region. Any program that can draw a selection can feed it, for example `slurp` in a `chooser_cmd` script. The built-in picker offers regions too, through its "Share part of a screen" button (below), whatever `chooser_regions` says.

**Buffers.** Unless `dmabuf = false`, a cast offers DMA-BUF first, in the modifiers the rendering GPU can draw into, and shared memory (MemFd) second; the app picks. With DMA-BUF TideWM allocates the buffers on the rendering GPU and renders each frame straight into them, with no readback or copy. If the app cannot import DMA-BUF, an allocation fails, or TideWM cannot draw into the buffers (10 frames in a row fail, for example while the shown monitor is off), the cast switches to shared memory instead (one warning in the log). While any layer rule sets `block_capture`, monitor casts offer shared memory only, because blacking those layers out needs the CPU copy; a monitor cast that started on DMA-BUF ends when such a rule appears, and the app's next request gets shared memory.

**Hidden windows.** A window cast keeps running when the window is not on screen: on another workspace (of this or another monitor), off the strip in Scroll, off camera in Ocean, or a parked tab. The cast follows the window to the output that owns it, and each frame request of the cast also answers the window's pending `wl_surface.frame` callback, so a video keeps playing and a terminal keeps redrawing in the stream. The window is answered like a visible one while a cast or capture is reading it: at the output's refresh rate (slowed to half the cast's frame interval when the stream is slower than the output) and at its `rule { max_fps }` cap when it has one, so its pictures stay fresh instead of lagging a capture behind. A quarter of a second after the last capture the window falls quiet again, as any hidden window does. A `block_capture` window still renders black frames and is never woken. The picker and `RecordWindow` list windows on other workspaces too. A window that resizes (or an output that changes mode) does not end the stream: it renegotiates on the same node, at most four times a second, and the consumer gets the new size.

**Forgetting remembered shares.** An app that persists its choice (Discord and other Electron apps, OBS) is restored silently on every later share and may have no button to pick again. `tidectl screencast forget` (or a bind with the action `screencast-forget`) invalidates every restore token issued so far, for all apps at once: their next restore request opens the picker, and if you tick Remember there, the app gets a fresh token that works again. Tokens carry the epoch they were issued in; the epoch is kept in `$XDG_STATE_HOME/tidewm/screencast-restore-epoch` (`~/.local/state/tidewm/` when unset), so a forget survives a relog. If that file cannot be written, the forget lasts until TideWM restarts and a warning is logged. Tokens from before the first forget keep working until then.

**The built-in picker.** A centered panel on the focused output, about 920 px wide at scale 1 and narrower on small outputs, scaled with the output, over a dim on every output. The header names the app that asks ("OBS Studio wants to record your screen") with its icon. The name and icon come from the app's desktop entry and your icon theme. Only PNG icons are shown; an app without one gets a tile with its initials, and an app that sends no id is called "An app". The X at the top right cancels. When the request offers both monitors and windows, Screens and Windows tabs sit under the header, each with its count. The Screens tab draws your monitors in their real arrangement, each with a live preview, its make and model (or connector name) and its resolution and refresh rate, a "Share part of a screen" button below them, and next to it a "Share a new virtual screen instead" button when the app allows virtual sources. "Share part of a screen" hides the picker and runs the region drag of [`pick-region`](#pick-requests): drag a rectangle on any monitor and let go (or press Enter), Escape or another button goes back without one. The picker then comes back with the button selected, the chosen area outlined on that monitor's preview and the primary button reading "Share 320 × 200 region"; pressing the button again drags a new one. The region is shared like a chooser's region (the stream carries only that rectangle) and Remember returns a region restore token. A request that allows monitors always opens the picker, even with one monitor and nothing else, so the region button is within reach. A request whose only source is a window or a virtual screen is still shared at once, as is any single source when a `chooser_cmd` or `chooser_ipc` is configured without `chooser_regions`. The Windows tab shows up to three cards per row, each with a live preview, the app icon, the window title and the app name, and scrolls when there are more than fit. A preview that cannot be drawn shows "Preview unavailable", and the source can still be picked. The "Remember for <app>" switch shows only when the app asks to persist its choice; it starts as `remember_default` and decides whether a restore token is returned. The primary button names the selection ("Share DELL U2720Q", "Share <window title>" or "Share virtual screen"). Previews update only while the picker is open: windows are drawn live, and monitors are captured four times a second, with `block_capture` rules applied. With animations on, the picker fades in and out. Input goes only to the picker while it is open.

| Input | Does |
| --- | --- |
| Arrow keys | Move between sources. With nothing selected, Left and Right switch between Screens and Windows, and Up or Down selects the first source. |
| `Tab` | Switch between Screens and Windows. Each keeps its own selection. |
| `Enter` | Share the selected source. |
| `Escape` | Cancel. A click outside the panel cancels too. |
| `Space` | Flip the "Remember for <app>" switch. |
| Click | Select a monitor, window or the virtual screen button. Double-click shares it. Close, Cancel, Share and the switch act when the button is released over them. |
| Wheel | Scroll the sources. |

Share stays disabled until something is selected.

**Cursor modes.** The portal advertises `Hidden` (1), `Embedded` (2) and `Metadata` (4), and Mutter's `cursor-mode` accepts 0, 1 and 2 for the same three. Through the portal, an app that sends no mode gets `Hidden` (and an unadvertised mode ends the portal session); through Mutter, `RecordMonitor` defaults to `Embedded` and `RecordWindow` defaults to `Hidden` for a missing or unknown value. Browsers and Discord ask for `Metadata`. With `Metadata` the pointer is not drawn into the frames. Each buffer carries a `SPA_META_Cursor` with the pointer position in stream pixels, its hotspot and, when the image changed (and every 60 frames), the cursor bitmap in BGRA, so the viewer draws the pointer itself. A monitor cast reports the position on that monitor; a window cast reports it inside the window and its popups. When the pointer is hidden, off the cast, or the session is locked, the stream carries a one-pixel transparent cursor. Named theme cursors and `wl_shm` cursors from apps are sent; a cursor that is not a readable `wl_shm` buffer of at most 256x256 pixels (a DMA-BUF cursor, for example) is replaced by the default arrow, and only the cursor surface itself is read, not its subsurfaces. A bitmap larger than the size the viewer negotiated (64x64 by default, up to 256x256) is scaled down to fit. The pointer follows the same rules as a cursor drawn into a frame: it hides after `cursor_hide_after`, while the pointer is locked, and `cursor_always_visible` keeps it shown. A viewer that does not ask for cursor metadata (OBS, for example) gets plain frames.

**Restore tokens.** The portal backend speaks ScreenCast interface version 6 (restore tokens from version 4, `mapping_id` from version 5, `pipewire-serial` from version 6). When an app asks to persist its choice (`persist_mode` 1 or 2) and the share is remembered, `Start` returns a `restore_data` token `("tidewm", 1, <a{sv}>)` that xdg-desktop-portal keeps in its permission store; TideWM keeps no per-app token file (only the global epoch file under `$XDG_STATE_HOME/tidewm/screencast-restore-epoch` once `screencast-forget` has been used). The token names a monitor by connector plus the EDID make, model and serial when the monitor reports them, a window by `app_id`, a region by its monitor plus the rectangle, or the virtual display. A share of several sources gets a list token, `("tidewm", 2, <aa{sv}>)`, with one entry per source; it restores only when every source in it is found again and the app asks for several sources again, otherwise the picker opens. On the next `Start` with a valid token, TideWM skips the picker and shares the same source: a monitor is found again by its EDID identity even if its connector was renamed, and a window is found by `app_id` only when exactly one open window has it (none or several open the picker). A token never widens: a window token never becomes a monitor share, and a token for a source type the app did not request is ignored. Tokens from another backend, an unknown version, malformed or oversized data, and any token when `persist_mode` is 0 are ignored and the picker opens. `block_capture` window rules still apply while the stream runs. A chooser sees `remember.supported` (the `restore` setting) and `remember.default`, and its `remember` answer overrides the default.

**Protocol (version 1).** TideWM starts the program with `TIDEWM_CHOOSER=1` in its environment, writes one JSON object on its stdin and closes it, then reads one JSON line from its stdout. The exit status must be 0. The program does not need to read stdin to answer, and anything it prints on stderr goes to the TideWM log at debug level.

Request fields: `version` (1), `type` (`"pick-sources"`), `app.app_id` (the requesting app, when the portal knows it), `source_types` (`monitor`, `window`, `virtual`: what the app allows), `multiple` (`true` when the app asked for several sources), `regions` (`true` when a `region` selection is accepted: `chooser_regions` is on and monitors are allowed; absent means `false`), `cursor_modes` (`hidden`, `embedded`, `metadata`: the modes the portal offers; the answer does not choose one), `remember` (`{supported, default}`: `supported` is `false` when `restore = false`, so hide a remember toggle), `preselect` (a selection to highlight first), `timeout_ms`, `outputs` (`name`, `description`, `make`, `model`, `width`, `height`, `refresh_mhz` (millihertz, left out when unknown), `scale`, `x`, `y`, `focused`, `pointer`), `windows` (`id`, `app_id`, `title`, `width`, `height`, `output`, `workspace`, `focused`), and `virtual_display` (`width`, `height`, present only when offered). A window `id` is the `window_id` that `tidectl windows` shows; an output is identified by its connector `name`. Text is cut to 256 characters, and the lists are capped at 64 outputs and 256 windows and at 256 KiB in total (windows are dropped from the end of the list, and a dropped window cannot be selected). Window titles are written by the apps, so treat them as untrusted text.

Response, one line of at most 16 KiB:

```json
{"version": 1, "selections": [{"kind": "window", "id": 12}], "remember": false}
{"version": 1, "selections": [{"kind": "monitor", "output": "DP-1"}]}
{"version": 1, "selections": [{"kind": "virtual"}]}
{"version": 1, "selections": [{"kind": "region", "output": "DP-1", "x": 100, "y": 50, "width": 800, "height": 600}]}
{"version": 1, "selections": [{"kind": "monitor", "output": "DP-1"}, {"kind": "window", "id": 12}]}
{"version": 1, "cancelled": true}
```

`cancelled` ends the request the way Escape does in the built-in picker. Unknown fields are ignored. `remember` (when present) decides whether a restore token is returned for this choice. A selection must name something the request offered, and there is exactly one unless the request set `multiple` (then 1 to 16; a repeated selection counts once). A `region` names an offered monitor and a rectangle on it in logical pixels from the monitor's top-left corner (`x`, `y` may be negative; `width` and `height` are 1 to 32768); it must overlap the monitor. `slurp` prints positions in the global layout (the ones `grim -g` takes), so subtract the monitor's `x` and `y` from the request before answering.

**When the chooser fails.** If the program cannot start, exits non-zero, runs past `chooser_timeout`, prints nothing or something that is not a valid response, speaks another `version`, exceeds the size limit, or selects something that was not offered, TideWM kills it (its whole process group, SIGTERM then SIGKILL), writes one warning to the log, shows a short error toast and opens the built-in picker for the same request. A `cancelled` answer is not a failure and shows nothing. A newer request replaces a chooser that is still running. If you want a menu tool that exits 1 on Escape to cancel quietly, translate its status into a `cancelled` answer as `examples/dmenu-chooser.py` does.

**IPC mode.** `screencast { chooser_ipc = true }` is for a shell that is already running (Quickshell and similar) and does not want a process spawn per request. The request and the answer are the same objects as in the protocol above, and the answer goes through the same validation; only the transport differs.

1. The shell subscribes to the `screencast-choose` channel (`{"request":"subscribe","events":["screencast-choose"]}`, or `tidectl subscribe screencast-choose`). The channel is opt-in: a subscription with no names does not receive it and does not count as a shell.
2. A portal request arrives as `{"event":"screencast-choose","data":{"id":N,"request":{...}}}`. `request` is exactly the object a `chooser_cmd` program reads on stdin (protocol version 1, same limits, though the byte budget inside an event is 128 KiB so a very long window list loses its last windows sooner). `id` is a positive number that is never reused during a session.
3. The shell shows its picker and answers with the action `screencast-answer <id> <response-json>` (`{"request":"action","action":"screencast-answer 7 {\"version\":1,...}"}`, or `tidectl screencast answer 7 '<response-json>'`). The response is the object a `chooser_cmd` program prints: the offered selections (one unless the request set `multiple`), or `{"version":1,"cancelled":true}`, at most 16 KiB. The reply is `{"ok":true}` once the portal request has been answered (a cancel included), and an IPC error otherwise. An answer is accepted once; an unknown, expired, superseded or already answered id is an error that changes nothing. Keybinds accept the same action string.
4. `{"event":"screencast-choose-closed","data":{"id":N,"reason":"superseded"|"timeout"|"rejected"}}` tells the shell a request it was shown has ended without its answer, so it can close its picker.

Only one request is pending at a time: a newer portal request replaces the older one (the older id becomes unknown and gets a `superseded` close). TideWM opens the built-in picker for the same request, with one log warning and the same error toast as a failed `chooser_cmd`, when no shell has subscribed to `screencast-choose` when the request arrives, when the subscribed shell disconnects before it answers, when `chooser_timeout` passes without an answer, or when an answer is invalid (not JSON, another `version`, nothing selected, more sources than the request allows, not offered, over 16 KiB). The shell gets the error for an invalid answer. A `cancelled` answer cancels the request quietly. With `chooser_ipc = false` (the default) and no `chooser_cmd`, nothing changes: the built-in picker shows.

`share/tidewm/chooser/examples/ipc-chooser.py` is a small working shell side (python3, standard library only) that subscribes and answers every request with the first monitor.

**Files.** In the source tree and installed under `share/tidewm/chooser/` (`/usr/share/tidewm/chooser/` from the Gentoo ebuild, `/usr/local/share/tidewm/chooser/` from `install.sh`): `request.schema.json` and `response.schema.json` (JSON Schema, 2020-12) describe both sides, and `tidectl chooser-schema request|response` prints the same text from the binary. `share/tidewm/chooser/examples/dmenu-chooser.py` is a small working chooser for any dmenu-style menu (`TIDEWM_CHOOSER_MENU="rofi -dmenu"`), and `sample-request.json` is a complete request. `ipc-chooser.py` is the IPC mode example.

**Testing a chooser.** `tidectl chooser-test [--request FILE] [--timeout SECONDS] PROGRAM [ARG...]` runs the program against the sample request (or yours) with the same limits and validation as the compositor and says what TideWM would do with the answer. It does not need a running compositor and exits 1 when TideWM would fall back.

A chooser can take thumbnails with the `ext-image-capture-source` toplevel sources like any client. TideWM itself knows nothing about the program on the other end.

### Region picker

The rectangle drag behind `tidectl pick-region` and the screencast picker's "Share part of a screen" button. It looks like the screencast picker: the same dim, a 2 px outline in the picker's text colour and a size label in the picker's panel colours.

```wave
region_picker {
    dim = 0.55
    border_width = 2
    border_color = #EDEDED
    size_label = true
}
```

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `dim` | float | `0.55` | How dark every output gets outside the rectangle, 0 (no dim) to 1. |
| `border_width` | integer | `2` | Outline around the rectangle in logical pixels, 0 to 16. `0` draws none. |
| `border_color` | colour | `#ededed` | Outline colour, `#RRGGBB` or `#RRGGBBAA`. |
| `size_label` | bool | `true` | Show the rectangle's logical size and the pixels its stream gets (`464 × 288 (580 × 360 px)`) under its bottom-right corner, or above it when there is no room below. |

All keys hot-reload and apply from the next frame. Out-of-range numbers are clamped with a warning.

### Screenshot portal

Needs the `screencast` build feature and the shipped portal files (`share/xdg-desktop-portal/`), which route `org.freedesktop.impl.portal.Screenshot` to TideWM. Flatpak and other portal-aware screenshot tools, and browser or editor colour pickers, then work without `xdg-desktop-portal-gtk` for this part. Nothing needs configuring.

- **Screenshot.** Captures every output, without the cursor, and answers with the `file://` URI of a PNG in `$XDG_CACHE_HOME/tidewm/screenshots` (`~/.cache/tidewm/screenshots`). The directory and files are private to you, and the 16 newest screenshots are kept. One output keeps its exact pixels. Several outputs are joined by their place in the layout at the highest output scale (a lower-scale output is resampled up, gaps are black, and fractional scales leave no seams). Capture is the shared output capture, so `block_capture` windows and layers read as black, effects show as on screen, and a locked session is refused.
- **Interactive screenshots.** A request with `interactive` set runs the region drag of [`pick-region`](#pick-requests): every output dims, you drag a rectangle on one output (a finger or a pen drags too) and let go, and the screenshot is that rectangle, at the output's pixels, as one PNG in the same cache directory. The drag is the consent, so a sandboxed app needs no other prompt. Escape, another mouse button, the 30 second timeout or the app closing the request answer response 1 (cancelled) and take nothing; a locked session or an output that goes away mid-drag answers response 2. The dim and the size label are never in the picture. `region_picker { }` styles the drag. Every output shows a chip at the top saying who asked (`Screenshot requested by Firefox`): the name from the app's desktop entry, else its app id, else "An app". A sandboxed app cannot take the pointer from you: while any pick runs (`pick-region`, `pick-window`, `pick-color`, another app's drag) or the screencast picker is open, an interactive request is refused with response 2 and the pick you started goes on. An app that cancelled (Escape, another button, the timeout or closing the request) cannot start another interactive screenshot for 5 seconds; it gets response 2 until then. Touchpad swipes and pinches are ignored while a region drag runs, and a pen that leaves range lets go of the drag like lifting its tip.
- **Permission.** TideWM has no confirmation dialog, so a screenshot that is not interactive is only answered for a host application (empty app id) or one whose permission `xdg-desktop-portal` already checked (`permission_store_checked`). Any other such request is refused with response 2. Outputs that are powered off are left out of a full screenshot.
- **PickColor.** Same as `tidectl pick-color`: the pointer turns into the pick cursor, the next left click answers with the composited pixel under it, and another button, a 30 second timeout or the app closing the request cancels it. A `block_capture` pixel reads as black.
- **Limits.** Two screenshots at once; a picture over 16384 pixels an edge or 100 million pixels is refused.

### Global shortcuts (portal)

Needs the `screencast` build feature and the shipped portal files (`share/xdg-desktop-portal/`), which route `org.freedesktop.impl.portal.GlobalShortcuts` to TideWM. Apps such as Discord (push-to-talk) and OBS register shortcuts through the portal and get them while another window has focus. Nothing needs configuring.

- **Binding.** TideWM draws no dialog. When an app binds its shortcuts, each one gets the app's `preferred_trigger` (`CTRL+ALT+m`, `LOGO+F9`; Wave spellings such as `Super+F9` work too) when that chord is free. A chord is not free when a Wave bind in the base table or any mode uses it, when another app's shortcut already holds it, or when it is one of TideWM's own chords (`Ctrl+Alt+Escape`, `Ctrl+Alt+F1` to `F12`, the minimap peek). A trigger without Ctrl, Alt or Super is only taken for keys that never type text (F-keys, media and other `XF86` keys, Pause, Scroll Lock, Print), so an app cannot take a letter or Space away from every window. A shortcut that gets no trigger stays registered with an empty `trigger_description`; `tidectl global-shortcuts` says why.
- **Pressing.** A press of the chord sends `Activated` to the app and its release sends `Deactivated`, so push-to-talk works. Neither reaches the focused window. Shortcuts do not fire while the session is locked or while a window holds a keyboard-shortcuts inhibitor (a VM capturing input). If a release is lost (focus leaving the nested window, a VT switch), `Deactivated` is sent anyway.
- **Giving a shortcut a trigger from Wave.** Bind a chord to `global-shortcut:<app_id>:<shortcut_id>`, for example `bind Super+F9 { "global-shortcut:com.discordapp.Discord:push-to-talk" }`. The bind becomes that shortcut's trigger (press and release, like the app's own), it replaces the app's preferred trigger, and the app sees the combo as its `trigger_description`. The app id is what the portal reports (an app it could not identify has an empty one: `global-shortcut::<id>`). `tidectl global-shortcuts` lists the ids to use. Binds apply on config reload, and apps whose triggers change get `ShortcutsChanged`.
- **Who keeps a chord.** A shortcut keeps the trigger it holds while its app runs. When an app closes its session, a shortcut that was waiting for that chord gets it.
- **Limits.** 64 sessions in total and 8 per app, 64 shortcuts per session (a longer list is refused), shortcut ids up to 256 bytes, descriptions up to 1024 bytes, triggers up to 128 bytes, app ids up to 255 bytes. An entry with an empty, oversized or unprintable id, or an oversized description or trigger, is dropped; a repeated id keeps its first entry. Sessions end when the portal closes them or when the caller leaves the bus. Nothing is stored across restarts.

### Display power

These are top-level Wave settings. Both default to `true`.

| Key | Behavior |
| --- | --- |
| `lid_close_disables_panel` | On the native DRM backend, closing the lid with an external display enabled disables the built-in eDP, LVDS or DSI panel and migrates its windows and workspaces. Opening the lid restores the panel using its configured mode. With no external display enabled, the panel stays available to the session manager's lid policy, and unplugging the last external display while the lid is closed brings the panel back. A panel disabled in the `output` block stays off. |
| `dpms_wake_on_input` | A key press, pointer motion, pointer button press or touch press/motion wakes outputs turned off by `power-off-monitors` or `toggle-dpms`. TideWM consumes the waking key and its release. Pointer and touch events still reach normal input dispatch. A locked session wakes to its lock screen. Input injected by a client (virtual keyboard or pointer) never wakes. Outputs powered off through wlr-output-power-management do not wake on input. |

Set either option to `false` to turn off that behavior. To change which
outputs are enabled, use the `output` block or an output-management client.

### `output <name> { }`

Per-connector overrides, mostly **udev backend only**: winit's single simulated output has no real mode list or transform-as-monitor-orientation meaning, though `mirror` also works on winit and `scale`/`position`/`transform`/`gaps` apply to `virtual_output` blocks on both backends. Purely opt-in: an output with no matching block auto-configures (native size at its highest refresh rate, auto-positioned to the right of whatever's already mapped, a scale from its physical size, no rotation; see the `mode` and `scale` rows). One block per connector; repeat the block (in the same or another included file) for a second monitor. A block may also address the monitor by its `make model serial` description (the three values the `outputs` query reports, joined with single spaces, a missing one reading `Unknown`), so the same block follows the monitor to whichever connector it is plugged into; quote a header containing spaces, `output "Dell Inc. DELL U2720Q 8YJ0Q13" { }`, the same way `input { device "ELAN Touchscreen" { } }` works. The first matching block in config order wins, so put the connector block before the description block if you want it to take precedence. Position validation uses the selected output's live logical size after mode, transform, and scale: TideWM does not assume a resolution, refresh rate, or maximum monitor count. A configured position whose rectangle or complete desktop span cannot be represented warns and uses automatic placement instead.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| header | string | — | Connector name, e.g. `eDP-1`, `DP-2`, or the monitor's `make model serial` as `tidectl outputs` prints them. Check your logs or the `outputs` IPC query for what TideWM detected. |
| `enabled` | bool | `true` | Set `false` to leave a connected output unused. It stays listed as a disabled head in wlr-output-management, so `wlr-randr --output <name> --on` can bring it up. |
| `mode` | string, optional | automatic | `1920x1080` or `1920x1080@60`. Unset or unmatched, TideWM takes the native size (the biggest mode the connector flags as preferred, or the EDID's preferred timing when it flags none) at the highest refresh rate it offers there, as long as that is at least 50 Hz, since many high refresh monitors flag a 60 Hz mode as preferred. A native size below 50 Hz gives way to the biggest mode of at least 50 Hz. 32:9 monitors take their biggest, fastest 32:9 mode. Interlaced modes are only used when the preferred mode is interlaced, and VGA connectors skip the refresh step. If the automatic mode fails to light up, TideWM retries with the connector's preferred mode. Clients still see the connector's own preferred mode flagged as preferred. |
| `position` | `WxH`, optional | auto-layout | e.g. `1920x0`. Falls back to the live layout's right edge if unset or outside the logical coordinate domain; if no adjacent position fits at that edge, the output safely overlaps the live minimum corner. |
| `scale` | float, optional | automatic | Unset, the scale follows the monitor's physical size and mode: its density over a target of 135 dpi under 20 inches and 110 dpi from 20 inches, then 1.0 below 1.20, an integer when within 0.06 of one, and the nearest quarter step from 1 to 4 that leaves at least 800x480 logical pixels. Common 24 inch 1080p and 27 inch 1440p monitors get 1.0, a 32 inch 4K monitor 1.25, a 14 inch 2880x1800 laptop 1.75. A monitor that reports no size, or an aspect ratio instead of one, gets 1.0. The startup log shows each choice (`Output scale`). |
| `transform` | string | `normal` | One of `normal`, `90`, `180`, `270`, `flipped`, `flipped-90`, `flipped-180`, `flipped-270`. |
| `gaps` | integer, `-64` to `256`, optional | global `gaps` | Per-output gap override for every workspace shown on this connector (clamped with a warning outside the range). A `workspace_gaps` entry beats it. |
| `adaptive_sync` (aliases `vrr`, `variable_refresh_rate`) | `off` \| `on` \| `on-demand`, optional | global `adaptive_sync` | Per-output override; see the global key above for DRM and `on-demand` behavior. |
| `allow_tearing` | bool, optional | global `allow_tearing` | Per-output tearing override. Setting `false` disables tearing on this monitor even when a matching window rule sets `allow_tearing = true` or `force`. |
| `mirror` | string, optional | none | Show another monitor's picture on this one, scaled to fit with black bars (aspect kept), like a presentation mirror. The value is a connector name or `make model serial`, as for the header (at most 128 UTF-8 bytes, no control characters). While mirrored the monitor is out of the desktop like an unplugged one: its workspaces and windows move to another monitor and come back when the mirror ends, layer surfaces on it are closed (a shell recreates them on return), the pointer cannot enter it, and it leaves wlr-output-management. DPMS power actions still include mirrored targets. Multiple targets may mirror the same source, but a mirror target cannot also be a source, a monitor cannot mirror itself, and a virtual output can be a source but not a target. If the source is missing the mirror waits and attaches when it appears. Costs one extra render of the source per frame. See `mirror-output`. |

```
output eDP-1 {
    enabled = true
    mode = 1920x1080@60
    position = 0x0
    scale = 1.0
    transform = normal
}
```

On config reload, every connected output that has a block gets its `enabled`, `mode`, `position`, `scale` and `transform` applied live as one transaction, the same one wlr-output-management uses (see the protocol matrix), and `mirror` blocks are reconciled (detaching removed mirrors, switching changed sources, and re-applying config mirrors suppressed by `unmirror-output`). If the current mode already matches `mode`, it stays. A `mode` the monitor does not offer keeps the current mode and shows a notice. If any part of the transaction fails, every output goes back to where it was and a notice says why. Outputs without a block keep their state. A block without `scale` returns the output to its automatic scale; a block without `mode` keeps the current mode.

### `virtual_output <name> { }`

A compositor-only monitor with no display behind it: a real `wl_output` with its own workspaces, for streaming to another device (Sunshine, OBS, a portal screencast) or as extra space to park windows. Works on both backends.

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| header | string | — | Output name: letters, digits, `-`, `_`, `.` (up to 64). Must not match a connected monitor. |
| `mode` | `WxH` or `WxH@Hz` | `1920x1080@60` | Size and refresh it advertises. Each edge 1–16384. |

Scale, position, transform and gaps come from an ordinary `output <name> { }` block with the same name; without one it gets scale 1 and is placed beyond every connected monitor. Blocks are created after the real monitors at startup and reconciled on reload: a new block creates its output, a changed `mode` applies live, a removed block removes it.

Behavior:

- **Rendered only when watched.** Nothing draws a virtual output on a timer. A screenshot, `grim -o <name>`, or a screencast of it renders it through the capture path. Clients on it otherwise get a frame callback about once a second, so they keep running without burning frames.
- **Never under the cursor.** The pointer stays on monitors you can see (virtual outputs count only when nothing else is connected), `focus-monitor-*`/`*-to-monitor-*` directions skip them, and moving a window or workspace there by name leaves the cursor where it is. Use the `:<name>` forms (`move-window-to-monitor:TV`, `move-workspace-to-monitor:TV`, `focus-monitor:TV`).
- **Removal is safe.** Its windows move to a monitor you can see; an unplugged real monitor's windows never fall back onto a virtual one.
- A session lock does not wait for a virtual output to draw; its captures show the lock like any other frame. DPMS changes are bookkeeping only.

```
virtual_output TV {
    mode = 1920x1080@60
}
output TV {
    scale = 1.5
}
```

Runtime outputs come from actions (see the action list): `create-virtual-output:1600x900`, `create-virtual-output:TV:1920x1080@60`, `remove-virtual-output:TV`. The `outputs` IPC query marks each entry with `"virtual": true|false` and `"mirror_of": "<source>"|null`.

### `gpu { }`

Standalone udev/DRM sessions can select the GPU that owns TideWM's own GLES rendering and every output. This block is startup-only; restart TideWM after changing it.

| Key | Type | Default |
| --- | --- | --- |
| `render` | `auto`, `/dev/dri/...` path, or `vendor:amd`, `vendor:nvidia`, `vendor:intel` | `auto` |
| `exclude` | list of device paths and/or vendor tags | `[]` |

`auto` preserves the original primary-GPU-first heuristic and falls back to the first opened GPU with a connected display. An explicit selector is tried first and safely falls back to `auto` with a warning when it is missing or has no connected display. Excluded GPUs are never opened by TideWM. Every opened non-primary GPU remains render-only: clients may use it through PRIME/offload, and Smithay copies their DMA-BUF content onto the selected primary before TideWM's existing GLES effects render it. TideWM does not currently split outputs across GPUs.

`render` can only select a GPU that actually has a connected display -- that's a KMS/hardware fact, not a software limit. A desktop where the monitor cable is plugged into the discrete GPU already picks it under plain `auto`, and `render` there just makes the choice explicit/pinned instead of relying on the heuristic. On the common laptop wiring, the internal panel is hardwired to the iGPU alone; the dGPU has no display output of its own there, so `render = vendor:nvidia` cannot make it the scanout GPU no matter what -- it falls back to `auto` (the iGPU) with a warning instead of producing a black screen. The dGPU is still usable in that case, just as a render-only offload target for games (`exclude` it instead if you don't want it opened at all).

```wave
# Desktop: monitor is on the discrete GPU, pin it explicitly and keep the
# iGPU fully untouched (not even opened as a render-only offload node).
gpu {
    render = vendor:amd
    exclude = ["/dev/dri/card0"]
}
```

```wave
# Hybrid laptop: panel is wired to the iGPU, so `render` stays auto (the
# only GPU that can actually drive the screen); the dGPU is left available
# for PRIME-offloaded games without pinning it to anything.
gpu {
    render = auto
}
```

### `switch_events { }`

Laptop lid / tablet-mode switch bindings, **udev backend only** (winit has no host-independent access to libinput's switch capability). Each entry takes any [action string](#action-strings) — in practice almost always `spawn:...`, since the things you'd react with (suspend, lock, brightness, an onboard keyboard) live outside the compositor.

| Key | Type | Default |
| --- | --- | --- |
| `lid_close` | action string, optional | unset |
| `lid_open` | action string, optional | unset |
| `tablet_mode_on` | action string, optional | unset |
| `tablet_mode_off` | action string, optional | unset |

A seat/session manager may already apply its own lid policy independently of TideWM — for example systemd-logind's or elogind's `HandleLidSwitch=` setting. Use `lid_close` for an extra action or when your setup has no such policy. `systemctl suspend` is systemd-specific; elogind users can use `loginctl suspend`, while Void/OpenRC setups commonly use a distro-appropriate command such as `zzz` or `s2ram`.

```
switch_events {
    lid_close = spawn:zzz
    lid_open = spawn:brightnessctl s 50%
}
```

### `rule { }`

Per-app placement applied the moment a window first maps, before it's ever tiled/rendered at a default spot (i3/sway's `for_window`, Hyprland's `windowrule`). One block per rule; repeat for more. A misspelled key or an unusable value is reported in the error panel and in `tidectl diagnostics`.

New windows floated by `float`, `pin`, parent/dialog size hints, or `layout = floating` open centered in the chosen output's visible tiling work area, respecting layer-shell reservations and workspace gaps. Explicit position/size overrides centering wherever it fits; oversized windows shrink as far as client/rule minima allow. Dialogs without an explicit output follow their parent's output.

Dialogs float by themselves, with no rule. A window is a dialog when it names a parent window: directly (`xdg_toplevel.set_parent`, used by in-app GTK and Qt dialogs) or through `xdg-foreign-v2`, which is how a portal file chooser (`xdg-desktop-portal-gtk`, `-kde`, `-gnome`) attaches itself to the app that asked for it. A window marked modal through `xdg-dialog-v1` floats too, even without a parent. A dialog opens centered over its parent and kept inside the work area; when the parent is on another output or out of view (scrolled off the Scroll strip, outside the Ocean camera), it opens centered on the output instead. This applies in Classic, Scroll and Ocean. Firefox and Chromium Picture-in-Picture players (Firefox titles it `Picture-in-Picture`, Chromium `Picture in picture`) float by default as well; pinning them stays up to a rule such as the example below. `rule { tile = true }` keeps any of these tiled. Ordinary windows are unaffected. A parent that disappears before the dialog maps (a revoked export, a destroyed window) is ignored. This is a first-map policy: interactive `toggle-floating` keeps a visible window's geometry and only rescues coordinates outside the work area. Ocean placement uses its camera's world-coordinate work area; a new window that takes focus is revealed by its output camera when the place it opened is off-camera (for example after a pan or minimap travel), while an already-visible map leaves the camera still.

| Key | Type | Notes |
| --- | --- | --- |
| `app_id` | string, optional | Matches the whole app ID, ignoring ASCII case. At least one of `app_id`/`title`/`app_id_not`/`title_not`/`app_id_regex`/`title_regex`/`app_id_regex_not`/`title_regex_not`/`pid`/`xwayland`/`urgent`/`is_cast_target`/`initial_class`/`initial_title`/`initial_class_regex`/`initial_title_regex`/`at_startup`/`tag`/`on_workspace`/`toplevel_tag` is required: a rule with none of these never matches anything. |
| `title` | string, optional | Matches case-insensitively, anywhere in the string. |
| `app_id_not` | string or list, optional | Matches exactly and case-insensitively, like `app_id`, but the rule applies only when the window's app ID is none of these. Combined with positive criteria, all of them must hold. A rule with only negative matchers applies to every window except the excluded ones, so `app_id_not = [firefox, kitty]` with `float = true` floats everything else. A window with no app ID passes (it is not any of them). |
| `title_not` | string or list, optional | Case-insensitive substring, like `title`, but the rule applies only when the window's title contains none of these. A window with no title passes. A single value that starts with `[` (such as `title_not = "[1] Inbox"`) is one literal item, not a list. |
| `app_id_regex_not` | regular expression or list, optional | Rust regex matched against the full app ID string, unanchored like `app_id_regex`; the rule applies only when no pattern matches. Every valid pattern in a list is kept; an invalid one is dropped with a warning. A window with no app ID passes. A single value that starts with `[`, like `[0-9]` or `[Pp]rivate`, is one regex. |
| `title_regex_not` | regular expression or list, optional | Same exclusion rule for the title, unanchored like `title_regex`. Use `(?i)` for case-insensitive matching. |
| `toplevel_tag` | string, optional | Matches the client's `xdg-toplevel-tag-v1` tag exactly and case-sensitively. Apps that set one keep it across title and app-id changes, so a rule keyed on it stays put through renames. A window that never set a tag never matches; `windows` reports the current tag or `null`. |
| `app_id_regex` | regular expression, optional | Rust regex matched against the full app ID string. Combines with other criteria in the same rule. |
| `title_regex` | regular expression, optional | Rust regex matched against the title. Use `(?i)` for case-insensitive matching. |
| `pid` | integer, optional | Exact match against the window's real client PID (sway's `[pid=...]`). Never matches a window whose PID couldn't be read (a dead client). |
| `xwayland` | bool, optional | Tri-state: unset matches either kind of window; `true`/`false` requires the window to be (or not be) an X11 client running through `xwayland-satellite` (Hyprland's `xwayland:1`/`xwayland:0`). `is_xwayland` is an alias. |
| `urgent` | bool, optional | Tri-state urgent-hint match. Re-checked live — a matching rule takes effect immediately when a window becomes urgent or is focused/cleared, not only at map time. |
| `is_cast_target` | bool, optional | Tri-state: `true` matches a window that a window screencast is capturing right now, `false` one that none is. Re-checked live: rules apply when a cast starts, stops or is retargeted with `screencast-target`. Output casts and screenshots do not count, and TideWM draws no badge of its own; pair it with effects, for example `rule { is_cast_target = true opacity = 0.6 }` or a `border { color = ... }` block, to mark the shared window. |
| `initial_class` | string, optional | Like `app_id`, but checked once against the identity a window reported at its *very first* map (Hyprland `initialClass`) — a later `set_app_id`/title rename can't make this stop or start matching. |
| `initial_title` | string, optional | Spawn-time-only title match, same substring semantics as `title` (Hyprland `initialTitle`). |
| `initial_class_regex` | regular expression, optional | Spawn-time-only regex class match. |
| `initial_title_regex` | regular expression, optional | Spawn-time-only regex title match. |
| `at_startup` | bool, optional | Tri-state match on whether the window mapped within roughly 5 seconds of compositor launch (niri `at-startup`) — lets a rule target session-autostarted apps (`spawn`) differently from ones opened later by hand. |
| `tag` | string or list, optional | Matches exactly (case-sensitive, unlike `app_id`) when the window carries any tag listed here (Hyprland `tag:name`, niri marks). Checked against the window's *current* tag set, not a spawn-time snapshot — a tag added mid-session (`tag-window`, `untag-window`, or another rule's `add_tag`) takes effect on the next resolve, the same live behavior `urgent` has. A window starts with no tags. |
| `on_workspace` | integer, optional | Matches whichever workspace number the window currently lives on, on any output — the same "workspace number on any output" convention `workspace_gaps`/`workspace_rule` use. Re-checked live, like `tag`/`urgent`: moving a window on or off the matched workspace (`move-to-workspace`, `swap-workspaces:<output-name>`) takes effect immediately, and it's also resolved once at first map, after initial placement settles. `None` (a window not yet tracked, or under Ocean, which has no workspace concept) never matches. This is how a persistent, workspace-scoped window-rule override is built: unlike `workspace_rule { }`'s own border/rounding/shadow/layout base, a `rule { on_workspace = N }` block layers on top of `workspace_rule { }`'s base the same way an ordinary `app_id` rule already does. It can drive any *live* effect (`opacity`, `glass`, `viscosity`, `tag`, `shadow`/`rounding`/`border`, ...), but not a *placement* effect (`float`, `tile`, `size`, `position`, `workspace`, `output`, `pin_output`, `no_focus`) — placement is what decides which workspace a window lands on in the first place, so a rule can't match on the outcome of its own placement decision. |
| `workspace` | integer, optional | Initial workspace, same numbering as `workspace:N` keybinds (including `0`, the scratchpad). This is a one-shot placement effect, not a match criterion — see `on_workspace` above for matching by current workspace. |
| `output` | string, optional | Initial connector name, or `focused` (aliases `camera`, `current`) to resolve the focused window/camera output at first map, independently of the pointer output and `focus_follows_mouse`. Without window focus, dynamic values fall back to `primary_output()`. Unset/unconnected connectors fall back to the parent window's output, then normal placement. One-shot, like `workspace`; `pin_output` accepts only literal connector names. |
| `pin_output` | string, optional | Pins the window to a specific output by connector name (niri's per-workspace `open-on-output` and Hyprland's `monitor:` windowrule are both spawn-time-only placement; TideWM's per-output-numbered-workspace model has no per-workspace equivalent to hang a persistent binding on, so this binds the *window* instead). Takes priority over `output` for initial placement, and is remembered for the life of the window: if the pinned output disconnects, the window falls back like any other, but reconnecting that same output recalls it automatically. `swap-workspaces:<output-name>` is an explicit user action and moves everything on the swapped workspace, pins included — see the `toggle-output-pin` action below for the interactive equivalent. |
| `float` | bool | Default `false`. |
| `pseudo_tile` | bool | Default `false`. No-op unless the window ends up tiled; ignored if `float`/`pin` also apply. |
| `pin` | bool | Default `false`. Implies `float`. |
| `tile` | bool | Default `false`. Forces tiled even if the auto-float heuristic (a window with a parent, e.g. a dialog or a portal file chooser, an `xdg-dialog-v1` modal, a browser Picture-in-Picture player, or one whose min/max size are equal, e.g. a splash screen) would otherwise float it. No effect if `float`/`pin` also match. |
| `snap` | bool, optional | Live Classic snap opt-in/out for matching floating windows. A window rule wins over its `workspace_rule`; the global `snap.enabled` switch remains the master. For a cross-output pointer target, a window-rule decision wins first, otherwise the destination active workspace's rule is used. |
| `no_focus` | bool | Default `false`. Maps without stealing focus — whatever was focused before stays focused. |
| `maximize` | bool | Default `false`. Opens maximized and implies floating placement. |
| `fullscreen` | bool | Default `false`. Opens fullscreen on its selected output. |
| `block_capture` | bool | Default `false`. A capture of this window on its own (a window source for screen sharing or a toplevel capture) renders opaque black instead of showing it. A rule added or removed by a live reload applies from the next frame of a running share. Whole-output captures (a screenshot of an output, a monitor screencast) still contain the window; to black out an area in those, use `layer_rule { block_capture }` for a layer surface. A capture of one window leaves out its glass and custom shader effect when a blocked window or layer overlaps it, an output capture leaves out glass over a blocked layer, and tab frost is left out of every capture while any `rule` or `layer_rule` sets `block_capture`, so blocked pixels cannot show through a blur. `pick-color` answers black for a pixel where a blocked window or layer is drawn on top. |
| `allow_tearing` | `true` \| `false` \| `force` | Per-app fullscreen tearing policy on native DRM atomic outputs. `true` (`on`/`allow`) honors `wp_tearing_control_v1` async hints even when global `allow_tearing` is off; `false` (`off`/`deny`) blocks tearing for matching windows; `force` (`always`) allows fullscreen direct-scanout tearing even without a client async hint. An explicit per-output `allow_tearing = false` still blocks tearing on that monitor. |
| `swallow` | bool | Default `false`. Marks matching windows as swallowers (Hyprland's `misc:enable_swallow`): when a tiled match spawns a process that opens its own window, the match is hidden and the new window takes over its exact tile; closing that window puts it back in the same slot. Detection is PID ancestry via `/proc`, so any terminal works without shell integration. Tiled matches only — a floating terminal keeps both windows visible. The new window must also open tiled (a rule `float`, a dialog hint or the `floating` layout keeps it a separate floater), and the swallowed window must be visible on the same output and workspace with its client process as a strict ancestor of the new window's process. Swallowing does not happen under Ocean, and entering Ocean puts every hidden window back. This rule key is the only setting: there is no global `swallow` key, and `/proc` is only read while some rule sets it. |
| `opacity` | float | Base per-window alpha multiplier, clamped to `0.0`–`1.0`. Applies to the whole window surface tree. A value below `1.0` also gives the window water glass unless a rule sets `glass` (see `glass` below). |
| `active_opacity` | float | Extra multiplier while the window is focused. `focused_opacity` is an alias. |
| `inactive_opacity` | float | Extra multiplier while the window is unfocused. `unfocused_opacity` is an alias. |
| `fullscreen_opacity` | float | Extra multiplier while fullscreen; takes priority over active/inactive state. |
| `glass` | `water`, `frost`, or `none` | Captured-backdrop treatment for tiled and floating windows. Explicit `water`/`frost` works with client-provided alpha. When no matching rule sets `glass`, a TideWM `opacity` below `1.0` selects `water` (translucent windows get glass by default). `none` opts out and preserves plain transparency. Gaps stay unblurred. `glass_mode` is an alias. |
| `shader` | definition name, or `none` | Custom effect from a `shader "<name>" { }` definition, drawn in place of the window's glass while `shaders { enabled = true }`. `none` also opts out of a `workspace_rule` default. See "Custom shaders". |
| `viscosity` | float, `0`–`4` | Per-app interactive move/resize damping. Last matching rule wins; `0` disables it for the matched app. |
| `sway` | bool | Per-app opt-in/out for floating sway. Last matching rule wins; unset falls back to `sway.enabled`. |
| `float_physics` | `off` \| `light` \| `full` | Per-app tier for `physics { }`. Last matching rule wins; unset falls back to `physics.tier`. |
| `weight` | float, `0`–`1` | Per-app apparent weight for `buoyancy { }`. Last matching rule wins; unset falls back to `buoyancy.default_weight`; `0` opts the matched floater out. |
| `depth` | bool | Per-app Depth exception. `false` keeps the window awake forever (never covered or slowed); `true` affirms the normal behavior. Last matching rule wins; unset falls back to `depth.enabled`. |
| `ebb` | `off`, `low`, `balanced`, `aggressive` | Per-app cache-maintenance mode for this window’s rebuildable caches. `off` keeps them out of every Ebb pass; the other values change when its hidden caches become eligible. Last matching rule wins; unset falls back to `ebb.mode`. |
| `max_fps` | integer, `1`-`1000`, or `off` | Off unless set. Caps how often the window gets `wl_surface.frame` callbacks while it is unfocused, in callbacks per second, so a client that paints on every callback (a video player, a music app, a browser tab) stops waking the output at refresh rate. See the `max_fps` example below. The cap covers the whole surface tree, subsurfaces and popups included, and is measured in wall-clock time. The focused window always gets a callback on every frame, so gaining focus lifts the cap on the next frame and losing it applies the cap from then on. A layer-shell surface that takes the keyboard (a bar, a launcher, an on-screen display) does not count as losing it: the window that was focused before stays the focused window, and stays uncapped, until focus moves to another window or that window closes (then the window focus falls back to is the focused one). A request the cap holds back is never dropped: it stays queued and is answered at the next slot, even if the output has nothing else to draw. The rate rounds to the nearest output frame, so on a 180 Hz output `30` gives about 30 and `100` gives about 90. Rules combine in config order and the last matching rule that sets `max_fps` wins, so a later rule can change the number or write `max_fps = off` to cancel a cap an earlier rule set; a rule that does not mention `max_fps` leaves it alone. A value that is neither `off` nor a whole number from `1` to `1000` is reported in the error panel with its file and line (a near miss such as `of` or `offf` suggests `off`), and the option is ignored. Hot reload applies it to windows that are already open. Presentation feedback and `wp_commit_timing` are not changed. A client that paces itself only through `wp_fifo` waits for presentation, not for frame callbacks, so the cap does not limit it. |
| `frost { }` | sub-block | Per-app overrides for every global frost field. Unspecified fields inherit the global block; multiple matching rules merge field by field. |
| `shadow` | bool / `on`, `off`, `none` | Shorthand to enable or disable compositor shadows for matching windows. |
| `shadow { }` | sub-block | Per-app overrides for every global shadow field. Unspecified fields inherit the global block; multiple matching rules merge field by field. |
| `rounding` | radius / `on`, `off`, `none` | Shorthand for per-app rounding radius or enablement. `corners` is an alias. |
| `clip_to_geometry` | bool | Per-app shorthand for `rounding.clip`. |
| `rounding { }` | sub-block | Per-app radius, power, clipping, antialias and scope overrides. Matching rules merge field by field. |
| `border` | bool / `on`, `off`, `none` | Shorthand to enable or disable compositor borders. |
| `border { }` | sub-block | Per-app border geometry, state-gradient, animation and scope overrides. Matching rules merge field by field. |
| `position` | `<x>x<y>`, optional | Initial floating coordinates (global for Classic/Scroll; world coordinates for Ocean). Preserved wherever the window fits its output work area; out-of-bounds coordinates are moved back on screen. No-op unless floating. |
| `size` | `<width>x<height>`, optional | Initial floating size, constrained by client/rule limits and the chosen output work area. Explicit sizes that fit are preserved. An unavoidable client minimum larger than the area wins, with the leading edge kept accessible. No-op unless floating. |
| `persistent_size` | bool | Default `false`. Remembers this app's last floating size across launches (Hyprland `persistentsize`) and reapplies it at the next map in place of `size`, if `size` isn't also set on the same match. Sizes are keyed by app ID alone (the first 128 bytes of it, at most 256 app IDs), not per rule, and a window with no app ID is never remembered. The size is saved when a window that matches the rule closes while floating, whether a rule floated it or you did with `toggle-floating`; a tiled window leaves nothing to save. It is applied only when the next window of that app opens floating, and the `min_width`/`max_width`/`min_height`/`max_height` bounds still apply to it. In-memory only, does not survive a compositor restart. |
| `min_width` / `max_width` / `min_height` / `max_height` | integer, optional | Positive floating-size bounds in logical pixels (niri), intersected with committed client hints. Apply to natural/explicit/persistent opening, pointer and keyboard resize in Classic/Ocean, Classic snapping, and tiled-to-floating conversion. Reloads, live rule matches, and client-hint commits apply limits to existing floaters, including hidden ones; active resizing defers to the next motion/settled commit. Removing a limit keeps the current size. Snap evaluates `on_workspace` at the destination, keeps selected edges attached, and centers the remaining axis; a minimum may exceed its zone. Impossible ranges favor the minimum. Fullscreen/maximized geometry remains output-owned, with current bounds applied on normal restoration. |
| `scroll_factor` | float, `≥ 0` | Default `1.0` (unset). Multiplies libinput scroll-wheel/finger axis deltas while the matched window has pointer focus (niri `scroll-factor`). Only the continuous scroll amount is scaled, not discrete wheel-click counts. |
| `add_tag` | string or list, optional | Adds the listed tags to the window the moment it first maps (Hyprland `tag = +name`). Every matching rule's list accumulates rather than last-wins, since tags are additive. There's no rule-level tag removal; `untag-window` is the only way. |
| `ripple { }` | sub-block | Per-app overrides for any global ripple field; unspecified fields inherit the global block. `ripple = none` suppresses ripples for matching windows. |

The effective surface opacity is `opacity × state opacity`, clamped to `0`–`1`; for example, `opacity = 0.9` plus `inactive_opacity = 0.8` renders at `0.72`. This compositor opacity affects text and foreground pixels too. For colorless frost with opaque text, keep these at `1.0`, set per-app `frost.tint_alpha = 0.0`, and use the app's own background transparency when available.

Multiple rules can match the same window, and they combine field by field in config order.

- Optional single-value fields take the last matching rule that sets them: `workspace`, `output`, `pin_output`, `position`, `size`, `glass`, `shader`, `viscosity`, `sway`, `float_physics`, `weight`, `depth`, `ebb`, `snap`, `allow_tearing`, `min_width`, `max_width`, `min_height`, `max_height`, `scroll_factor` and `max_fps`.
- The four opacity keys (`opacity`, `active_opacity`, `inactive_opacity`, `fullscreen_opacity`) each follow that rule separately. Opacities from different rules are not multiplied together: the window's alpha is the final `opacity` times the one state multiplier that applies, so one rule can set `opacity` and a later one only `inactive_opacity`.
- `frost { }`, `shadow { }`, `rounding { }`, `border { }`, and `ripple { }` sub-blocks merge field by field.
- Plain boolean effects accumulate (any match sets one, never unsets it): `float`, `pseudo_tile`, `pin`, `tile`, `no_focus`, `maximize`, `fullscreen`, `block_capture`, `swallow` and `persistent_size`.
- `add_tag` accumulates too, since tags are naturally additive.

```
rule {
    app_id = pavucontrol
    float = true
}

rule {
    title = Picture-in-Picture
    float = true
    pin = true
}

rule {
    app_id = Slack
    workspace = 3
}

rule {
    # Float every X11 client by default -- most are legacy dialogs/tools
    # that don't tile well.
    xwayland = true
    float = true
}

rule {
    app_id = kitty
    swallow = true
    active_opacity = 1.0
    inactive_opacity = 0.92
    fullscreen_opacity = 1.0
    glass = frost
    frost {
        radius = 18
        strength = 1.0
        opacity = 1.0
        tint_alpha = 0.0
        noise = 0.015
    }
}

rule {
    # A terminal float remembers whatever size you last resized it to,
    # bounded so a stray tiny/huge resize never sticks.
    app_id = foot
    float = true
    persistent_size = true
    min_width = 400
    min_height = 300
}

rule {
    # Only apps this compositor itself launched at login, not a foot
    # window opened by hand later.
    at_startup = true
    initial_class = waybar-companion
    workspace = 1
}

rule {
    # Tag every terminal "work", then dim any tagged window regardless of
    # which app it is -- a `tag-window:work`/`untag-window:work` keybind
    # can add or remove the same tag on anything else by hand.
    app_id = kitty
    add_tag = work
}

rule {
    tag = work
    inactive_opacity = 0.85
}

rule {
    # Every window that ends up on workspace 3 -- whichever app, whichever
    # output -- dims while unfocused. Moving a window on or off workspace 3
    # takes effect immediately, not just at map time.
    on_workspace = 3
    inactive_opacity = 0.8
}

rule {
    # Float every window except these two apps.
    app_id_not = [firefox, kitty]
    float = true
}

rule {
    # Spotify redraws on every frame callback even while it sits unfocused;
    # 30 a second is plenty. Focusing it lifts the cap on the next frame.
    app_id = spotify
    max_fps = 30
}

rule {
    # Rules combine in order: this later rule lifts the cap again for one
    # Spotify window, whose title matches.
    app_id = spotify
    title = "Now Playing"
    max_fps = off
}

rule {
    # A monitoring dashboard always lives on the second monitor, even if
    # it's unplugged and reconnected mid-session.
    app_id = grafana
    pin_output = "HDMI-A-1"
}
```

### `layer_rule { }`

Matches a layer-shell surface (a bar, panel, or launcher, not an ordinary app window) by namespace. One block per rule; repeat for more. Hyprland `layerrule` parity items, from the 2026-08-06 config audit:

| Key | Type | Notes |
| --- | --- | --- |
| `namespace` | string, optional | Matches case-sensitively, anywhere in the surface's namespace string (the name the client itself sets — rofi's is `rofi`). Required — a rule with no `namespace` never matches anything. |
| `block_capture` | bool | Default `false`. When `true`, the matched surface's rect renders as solid black in `wlr-screencopy`/`ext-image-copy-capture` output instead of its real content, without hiding it from your own screen (niri's `layer-rule { block-out-from ... }`) — for something like a password-manager quick-access panel that shouldn't end up in a recording. |
| `z_order` | integer, optional | Reorders the matched namespace within its own layer-shell stratum (Background/Bottom/Top/Overlay) instead of the client's natural mapping-order stacking — Hyprland's `order`. Higher sorts more to the front. Last matching rule that actually sets it wins. |
| `dim_around` | bool | Default `false`. While a matching surface on the Overlay or Top stratum is mapped, dims everything rendered behind it — every non-fullscreen window, lower layers, and the wallpaper — Hyprland's `dimaround`. |
| `dim_amount` | float 0.0-1.0, optional | The dim overlay's alpha. Default `0.35` when `dim_around` is on and this is unset. |
| `above_lock_screen` | bool | Default `false`. Keeps the matched surface rendered on top of the session-lock surface instead of being blanked with everything else — Hyprland's `abovelock`. Render-only: input still never reaches anything but the lock surface itself while locked, so this cannot be used to bypass the lock. Screenshots/screencasts taken while locked still honor `block_capture` for an `above_lock_screen` surface. |
| `blur` | bool | Default `false`. Frost-glasses the matched surface's own backdrop — Hyprland's `layerrule = blur`. Requires the global `frost { enabled = true }` (checked separately from this per-namespace opt-in); always frost, there's no water-refraction choice for a bar. |
| `ignore_alpha` | float 0.0-1.0, optional | Masks layer blur (or a layer's `shader`) using the composed alpha of the complete layer surface tree. Pixels below the threshold do not blur, which prevents a transparent full-output click-catcher from frosting the entire monitor. Has no effect unless `blur = true` or `shader` is set. |
| `shader` | definition name, or `none`, optional | Custom effect from a `shader "<name>" { }` definition over the layer's backdrop while `shaders { enabled = true }`, in place of its frost if `blur = true` is also set (frost takes over again while the shader has no compiled program). Last matching rule with a `shader` wins; layers never inherit a window or workspace shader. See "Custom shaders". |

```
layer_rule {
    namespace = rofi
    block_capture = true
}

layer_rule {
    namespace = waybar
    z_order = 10
}

layer_rule {
    namespace = launcher
    dim_around = true
    dim_amount = 0.5
}

layer_rule {
    namespace = volume-osd
    above_lock_screen = true
}

layer_rule {
    namespace = waybar
    blur = true
    ignore_alpha = 0.1
}
```

### Workspaces and monitor hotplug

Classic and Scroll workspaces remember the monitor they live on. Nothing is configured: this is always on.

- **Unplug.** Each workspace of the vanished monitor moves, whole, to a monitor you can see (any output only when no such monitor is left). It keeps its number when that slot is free on the destination, otherwise it takes the lowest free number. Workspaces are never merged, so the destination keeps the workspace it was showing and every moved workspace keeps its tile tree, window order, Scroll columns and sizes, floating windows, tabs and parked Depth Deck windows. Windows already open on the destination are left alone. Workspace-sticky floaters and scratchpads behave as before.
- **Replug.** When the original monitor comes back, its workspaces return to it under their original numbers, with the same layout, focus order and Scroll view. The monitor shows the workspace it showed before it was unplugged, and the monitor that took over keeps showing what it was showing (it goes back to what it showed before the unplug only if the workspace it was looking at has just left). Keyboard focus stays where it is unless it was on a workspace that moved and is no longer visible.
- **Which monitor is "the same".** The connector name plus `make model serial` when the monitor reports a serial, matched the same way as `output { }` headers and `workspace_rule { output }`. The same monitor on another port still counts as home, and a different monitor on the old port does not. Without a serial only the connector name counts. Virtual outputs match by name.
- **What stays put.** A workspace you create on the fallback monitor while the home monitor is gone belongs to the fallback. A workspace you move yourself (`move-workspace-to-monitor`, `swap-workspaces`) belongs to the monitor you put it on. A `workspace_rule { output }` binding wins over the remembered home: a workspace whose number is bound to another monitor is not pulled back. Windows moved one at a time with `move-window-to-monitor` are not workspaces and are not tracked; windows pinned with `pin_output` still return through their pin.
- **Ocean** has no workspaces and is unchanged: its windows keep today's fallback behaviour and no home is remembered. Switching to Ocean forgets every remembered home.
- **IPC.** `tidectl workspaces` and the `workspaces` reply add `home_output` (the home connector) to a workspace that currently sits on a fallback monitor, and the line ends with `home=<connector>`. Replug emits the usual `workspace-changed` and `window-changed` events and updates `ext-workspace-v1`, so shells follow without new code. Runtime workspace names set with `set-workspace-name` belong to the output and are dropped when it is unplugged; names from `workspace_name` come back with the numbers. Strip-anchored floaters (`scroll { float_anchor = strip }`) are translated by output origin like a plain disconnect rather than re-anchored.

### `workspace_rule { }`

Per-workspace-number overrides — Hyprland's `workspace_rule` block. Matches by raw workspace number on any output, the same convention `workspace_gaps` already uses (no `workspace_name` alias support yet). One block per rule; a later block naming the same number overrides an earlier one field by field, last-match-wins. `default_name` isn't a field here — `workspace_name = "<N> <name>"` (top-level key) already names a workspace unconditionally, so it isn't duplicated.

| Key | Type | Notes |
| --- | --- | --- |
| `workspace` | integer, required | The workspace number this rule applies to. A rule with no `workspace` never matches anything. |
| `output` | string, optional | Connector name or `make model serial` description (same matching as `output { }` blocks, case-insensitive for descriptions). The workspace opens on this output when it is connected, and falls back to the focused output when disconnected. Also routes new windows with `rule { workspace = N }` (unless the window rule sets `output` or `pin_output`) and `move-to-workspace`. |
| `layout` | `bsp` \| `master` \| `cascade` \| `floating` | Default tiling algorithm for this workspace number, on any output. Loses to an explicit runtime `layout:<algo>` action already applied to that specific (output, workspace) pair — that's the user actively choosing something right now, not the workspace's resting default. |
| `orientation` | `horizontal` \| `vertical` | Scroll strip direction for this workspace number, on any output, in place of the global `scroll { orientation }`. A workspace without the key follows the global value, so one session can mix horizontal and vertical strips. Only the Scroll engine reads it. Under `scroll { workspaces = sections }` a monitor's workspaces share one strip, so the key is ignored there (and a config warning says so), except on scratchpad workspaces. Moving a window to a workspace with the other direction needs no conversion: columns become rows and back, in the same order. |
| `border` | bool, or a `border { }` sub-block | Same shorthand/sub-block shape as `rule { border }` above. Acts as the base every matching `rule { }` block's own `border` builds on for a window living on this workspace, underneath the global `border { }` block. |
| `rounding` | bool, radii, or a `rounding { }` sub-block | Same shape as `rule { rounding }`, same base-layer role as `border` above. |
| `shadow` | bool, or a `shadow { }` sub-block | Same shape as `rule { shadow }`, same base-layer role as `border` above. |
| `snap` | bool, optional | Enables/disables Classic snap for floaters on this workspace. A matching window `rule { snap = ... }` wins; `snap.enabled = false` remains a global master off switch. Cross-output pointer targeting evaluates the destination output's active workspace. |
| `shader` | definition name, or `none`, optional | Default custom effect for windows on this workspace. A matching window `rule { shader = ... }` wins. See "Custom shaders". |
| `on_created_empty` | string, optional | Command run the first time this workspace is switched into while it has zero windows. TideWM's numbered workspaces always exist as addressable slots — there's no real create/destroy lifecycle the way Hyprland has — so this fires once per (output, workspace) pair for the process lifetime, the closest honest analog available, rather than repeating on every later empty visit. |

```
# Workspace 2 scrolls top to bottom while the rest of Scroll runs left to right.
workspace_rule {
    workspace = 2
    orientation = vertical
}

workspace_rule {
    workspace = 8
    output = "DP-2"
    layout = master
    on_created_empty = "discord"
    border {
        active_color = #8EDDFF
    }
}
```

### `bind`

`bind <chord> { <action> }` — one action per line inside the block, or comma-separated on one line. XKB modifiers (`Super`/`Logo`/`Mod4`,
`Ctrl`/`Control`, `Alt`, `Shift`) can be combined freely. Ordinary keys can
also be held as user-defined helpers: `bind P+H { focus-left }` suppresses P
while held and runs the action when H is pressed; `P+R+H` and combinations
such as `P+Ctrl+H` work too. P has no reserved meaning—it is a normal key
unless a bind uses it. A completely bare action such as
`bind F { toggle-fullscreen }` is valid and intentionally captures F from
clients. Key names match the unshifted keysym, case-insensitively. Matching
uses the active layout first, then the Latin keysym the same physical key
produces in the other configured layouts, so `Super+V` still fires after
switching to `ru` (where that key reports `Cyrillic_em`). A bind written for a
non-Latin keysym wins while its layout is active.

Variables are reusable chord pieces. The shipped default uses one,
`@mod = SUPER`, for everything; nothing stops splitting binds across
independent layers of your own instead, e.g. `@mod = ALT`, `@helper =
SUPER`, `@move = CTRL`.
Parsed Wave bindings are authoritative: no built-in table or feature-specific
bindings are invisibly merged underneath them. The one mechanism outside the
normal table is the recovery chord `Ctrl+Alt+Escape`; it temporarily activates
a known-safe fallback table without rewriting the file. The fallback clears
on the next successful config reload or TideWM restart.

See [Action strings](#action-strings) for every value a bind can take. A later
`bind` on the same chord overrides an earlier one.

#### Long-press (hold) binds

Append `:hold` or `:hold=<ms>` (case-insensitive keyword, integer milliseconds from `100` to `5000`, no spaces) to any keybind combo in top-level binds, `mode <name> { }`, or Lua `bind(...)` (pointer-button binds do not accept `:hold`). `:hold` uses `input { hold_delay }` (default `400` ms). Any unknown suffix or out-of-range delay logs a warning and skips that bind. Flags stack (`:release:locked`); see Key bind flags below.

- **Tap only**: behaves as before and fires immediately on press.
- **Hold only**: press starts the hold timer and consumes the key; a short press does nothing, and the matching release is also consumed so it never leaks to clients.
- **Tap and hold on the same combo**: press starts the hold timer and defers the tap action. Releasing before the threshold fires the tap action on release; holding past the threshold fires the hold action once and swallows the release without running the tap. When both match, a side with strictly more held helper keys wins and the less specific side is ignored.
- **Cancellation and repeats**: releasing any required modifier or helper key before the threshold cancels the hold without firing either action (the trigger key's release is still swallowed). Auto-repeat presses of an already tracked key are consumed without restarting the timer. Pending holds are also cancelled without firing on host focus loss, VT switch, session lock, keyboard focus change, mode change, config reload, rescue-keybind activation, or an active keyboard-shortcuts inhibitor.
- **Inspection**: `tidectl binds` displays hold binds as `<combo> (hold <ms>ms) -> <action>` (with the existing `[mode] ` prefix for mode binds).

#### Key bind flags (`:release`, `:locked`, `:repeat`, `:cooldown=<ms>`)

Key combos in top-level binds, `mode <name> { }` and Lua `bind(...)` take these flags after the `:`, one per colon, in any order and case-insensitive: `bind XF86AudioRaiseVolume:locked:repeat:cooldown=50 { ... }`. A press bind and a `:release` bind may share a combo. An unknown, repeated or clashing flag (`:hold` with any of the four, `:release` with `:repeat`) logs a warning and skips that bind. `combo` in `tidectl binds` and IPC leaves the flags off.

- **`:release`** fires when the key comes up. The press must match the combo exactly (modifiers and helper keys) and arms it; the press and the release are swallowed together so clients see neither. The release fires even when a modifier was released before the key. When the trigger key is itself a modifier (`Alt_L:release`, `Super_R:release`), the bind arms with any other modifiers held (Shift held before Alt+Tab still commits; `Super+Alt_L:release` requires Super) and its press and release still reach clients. This is the primitive for an Alt+Tab switcher: a press bind shows or advances it, `Alt_L:release` and `Alt_R:release` commit. Armed releases are dropped without firing on host focus loss, VT switch and config reload.
- **`:locked`** lets the bind run while the session is locked; nothing else does (see the lock gate: with a lock up, only binds that name `:locked` are looked at, everything else goes to the lock screen). Off by default and never implied. It is the user's call which actions are safe on a lock screen; `spawn:` of volume, brightness or media tools is the intended use. It also applies to `:release` binds and wheel binds. Not valid with `:hold`.
- **`:repeat`** re-fires a held bind after `input { repeat_delay }` and then every `1000 / repeat_rate` ms, using the keyboard repeat settings (a `repeat_rate` of `0` or less disables it). Compositor binds do not repeat without it (the client-side repeat of a swallowed key never runs). It stops on release of the key, release of any modifier of the chord, a session lock (unless `:locked`), and host focus loss. One repeat runs at a time; the host's own repeated presses of a repeating key are ignored. A press bind that shares its chord with a `:hold` bind is deferred until release, so `:repeat` is dropped from it with a config warning; `:cooldown` still applies to the deferred tap.
- **`:cooldown=<ms>`** (`1` to `10000`) allows at most one firing per window. A press inside the window is swallowed. The timer is per bind (table, combo and press or release), and a refused attempt does not extend it. Key and wheel binds only; not valid with `:hold`.

The default for key repeat on compositor binds is a design question left to Fi3w0: today only `:repeat` turns it on.

#### Wheel binds

A combo whose last part is `WheelUp`, `WheelDown`, `WheelLeft` or `WheelRight` (case-insensitive; `WheelScrollUp` and friends work too) is a wheel bind: `bind $mod+WheelDown:cooldown=150 { workspace-down }`. It needs at least one modifier and takes no helper keys; flags are `:locked` and `:cooldown=<ms>` only. A bare wheel, an unknown direction or flag, or a wheel bind inside `mode <name> { }` logs a warning and skips that bind.

One mouse notch (120 v120 units) is one step. A high-resolution wheel adds fractions up to whole steps, touchpad pixel scrolling counts 15 px as one notch, a change of direction or a pause of half a second drops a partial step, and one event yields at most 8 steps. Modifiers must match exactly (physically held). When a bind exists for the held modifiers and the direction the wheel moved, the event is consumed: the client does not scroll and the built-in Mod+wheel behaviours (Ocean zoom, Scroll stack panning) do not run for it. Other directions and modifier sets scroll as before. The action goes through the same path as keybinds and `tidectl action`. The binds are off while the rescue keybind table is active, and while the session is locked unless `:locked`; the compositor modal UI (picker, overview) keeps the wheel first.

- **Inspection**: `tidectl binds` lists them after the pointer binds as `<combo>[:flags] -> <action>`; the IPC entries have `trigger` `wheel` and `wheel` (`up`, `down`, `left`, `right`).

#### Pointer-button binds

A combo whose last part is a button name (`BTN_LEFT`, `BTN_RIGHT`, `BTN_MIDDLE`, `BTN_SIDE`, `BTN_EXTRA`, `BTN_FORWARD`, `BTN_BACK`, `BTN_TASK`, case-insensitive) is a pointer bind: `bind $mod+BTN_MIDDLE { toggle-floating }`. It needs at least one modifier (`super`/`logo`/`mod4`, `ctrl`/`control`, `alt`/`mod1`, `shift`) and takes no helper keys; a bare button, an unknown button or flag, or a pointer bind inside `mode <name> { }` logs a warning and skips that bind. Flags follow the `:hold` suffix style:

- `:click` (default): press and release without moving past `input { bind_drag_threshold }` (default `8` logical pixels).
- `:drag`: runs once when the pointer passes the threshold while the button is held. `begin-move` and `begin-resize` (valid only here, not in keybinds or `tidectl action`) start the `drag_modifier` move or resize grab with this button, so the release ends it; any other action runs once.
- `:release`: runs on release, moved or not. After a drag the click is dropped but the release still fires.

The bound press is consumed together with its release: the window under the pointer is focused and raised first, then the action goes through the same path as keybinds and `tidectl action`. Modifiers must match exactly (physically held, like `drag_modifier`). Unbound buttons and modifier sets reach clients unchanged. Binds stand down over layer surfaces (bars and launchers), while an exclusive layer is mapped, on a sleeping Depth `wake = click` window, for a pointer with an active client lock or confine (games), the rescue keybind table, a lock screen, a popup or client grab, and the overview, picker or minimap peek; a bind held when one of those starts is cancelled without firing, and its release is swallowed. `drag_modifier` left and right drags take precedence where they overlap: a bind on `BTN_LEFT` or `BTN_RIGHT` whose modifiers include `drag_modifier` only fires where no window grab starts (empty desktop, fullscreen or maximized windows, or right-drag on a tiled window with no resize handles). In Ocean, a pointer bind also wins over the canvas pan button. Several binds on one button and modifier set (click, drag and release) are tracked as one press. Pointer-button binds take no `:locked`, `:repeat` or `:cooldown` flags; wheel binds are described above.
- **Inspection**: `tidectl binds` lists them after the keybinds as `<combo>:<flag> -> <action>`; the IPC `binds` entries add `button` (`BTN_MIDDLE`) and `trigger` (`click`, `drag` or `release`), with `combo` leaving the flag off.

### `mode <name> { }`

A temporary alternate keybind table (sway/Hyprland's "mode" idea), same `bind` statements as the top level (no modifier prefix needed if the mode's own binds are unmodified, like the shipped `nav` example). Entered via a `mode:<name>` action, which **fully replaces** the base binds — not layered on top of them — until an explicit `exit-mode` bind. Not tied to focus; stays active until you explicitly leave it. A config reload that drops or renames the active mode auto-exits back to the base binds.

```
mode nav {
    bind h { focus-left }
    bind l { focus-right }
    bind k { focus-up }
    bind j { focus-down }
    bind Escape { exit-mode }
}
```

Query which mode (if any) is active via `tidectl active-mode` or the IPC `active-mode` request.

## Action strings

The same set of strings works after `bind ... { }` at the top level or inside a `mode { }`, in `switch_events { }`, and as `tidectl`'s action argument / the IPC `action` request — one dispatch mechanism, not four.

**Programs**
- `spawn:<command>`: run a command, with the arguments split like the `spawn` key (no shell); details under Process and session below
- `spawn-terminal`: open the `terminal` key's program, or the first installed terminal when it is unset (see [Top-level keys](#top-level-keys))

**Windows**
- `close-window`
- `close-app:<app_id>` — send a graceful close request to every window of that app ID that is mapped in the compositor's scene right now (a dock's "quit app"). Windows on hidden workspaces and parked tabs can be outside that set
- `toggle-floating`: switch the focused window between tiled and floating. Floating a tile keeps its current rectangle; tiling a floater inserts it into the layout of the output it is on (in Ocean, a reef tile detaches at its world rectangle when floated and can be tiled into a reef again). A pseudo-tiled window loses that state when it floats
- `toggle-fullscreen`: switch the focused window to real fullscreen and back. It takes the whole output, not just the usable area, and the client sees the xdg-shell fullscreen state exactly as if it had asked itself. Toggling again restores its tile or floating rectangle. Borders, shadows and rounding stay off while fullscreen unless their `fullscreen` keys are on. `toggle-border-fullscreen` and `toggle-windowed-fullscreen` below are different things
- `toggle-border-fullscreen` (alias `toggle-maximize`, the shipped `Super+M` bind) — toggle a floating window between its saved geometry and the output's usable area, after reserved layer-shell space and gaps, keeping borders and decoration, unlike `toggle-fullscreen`. A tiled window keeps its tile. In Ocean a maximized window ignores the camera. Same geometry as a client-requested maximize.
- `toggle-output-shader` / `toggle-output-shader:<name>` — turn the `scope = output` custom shaders on and off for the session; see [Output shaders](#output-shaders)
- `toggle-float-ambient` — toggle continuous ambient motion on the focused floating window (see `physics { }`)
- `toggle-windowed-fullscreen` — windowed (fake) fullscreen: the focused client believes it is fullscreen (its toplevel state carries `Fullscreen`, so toolkits hide toolbars and enter presentation mode) while TideWM keeps it in its tile or floating rect and keeps every other window visible. Works in all three engines, since it never touches placement; the `windows` query reports it as `windowed_fullscreen` while `fullscreen` stays `false`. A window that goes real fullscreen (by `toggle-fullscreen` or its own request) leaves windowed mode; a client's own `unset_fullscreen` request also exits it. Toggling again restores the exact previous state. Use it when an app should drop its own chrome but stay in its tile: a game or a video can sit next to a chat window, and a slide deck can be shared without taking the monitor.
- `toggle-pin`: pin or unpin the focused floating window. A pinned window stays on screen across workspace switches on its monitor (workspace-sticky), and a rule `pin` also implies floating. In Ocean a pin is a screen pin: the window keeps its place on the monitor's screen while the camera moves. `toggle-output-pin` below is the separate per-monitor pin
- `toggle-output-pin` — pin/unpin the focused window to whichever output it's currently on, the runtime counterpart to `rule { pin_output }`. Unlike `toggle-pin` (workspace-sticky, floating-only), this has nothing to do with tiling state.
- `toggle-pseudo-tile`: toggle pseudo-tiling for the focused tiled window (see [Pseudo-tiling](#pseudo-tiling)); nothing happens on a floating, pinned or Ocean window
- `toggle-scratchpad`
- `move-to-scratchpad`
- `toggle-scratchpad:<name>` / `move-to-scratchpad:<name>` — named scratchpads (Hyprland's named special workspaces), any number of them, independent of the unnamed one. A name is created the first time a window is moved to it; no declaration needed, and toggling a name nothing was moved to does nothing. Names are 1 to 64 bytes with no control characters; anything else is skipped with a warning. The IPC `workspaces` query reports these entries with a `scratchpad` field holding the name (`""` for the unnamed scratchpad) so bars can label or hide them.
- `raise-window` / `lower-window` — floating windows only, no-op on a tiled one
- `move-window-to-monitor-left` / `move-window-to-monitor-right` / `move-window-to-monitor-up` / `move-window-to-monitor-down` — move the focused window to the nearest monitor on that side, using the window's monitor and live logical output geometry. Stops at the edge; Classic/Scroll use the destination's active workspace. Focus and pointer follow. A Scroll row becomes its own column with the same width proportion; group tabs travel together. Floating logical size, pins and fullscreen/maximized return geometry survive. Lock, exclusive layers, pointer grabs and compositor gestures block the action
- `move-window-to-monitor:<name>` — the same transfer by exact connected monitor name; a missing or same monitor does nothing. A moved fullscreen window replaces the destination fullscreen owner. A normal arrival also leaves an existing destination fullscreen window in Classic/Ocean; Scroll retains its fullscreen column and reveals the arrival. Ocean preserves a visible destination tile's view, or reveals its reef with the configured camera animation if off-camera. No bindings are added automatically

**Focus and layout**
- `cycle-focus` — most-recently-used order, not z-order
- `focus-window-previous` — focus the window that had focus before the current one, even on another workspace and including windows reached with `cycle-focus`; pressing it again alternates between the two. No-op with one window or no history
- `focus-monitor-left` / `focus-monitor-right` / `focus-monitor-up` / `focus-monitor-down` — focus the nearest monitor on that side whose perpendicular span overlaps the current monitor. Uses live logical output positions and sizes; stops at the edge without wrapping. Restores the destination's most recently used mapped window (tiled or floating), or clears window focus on an empty monitor. Moves the pointer to the center of the restored window's visible portion, or to the monitor center when empty. Ocean cameras keep their view. No-op during lock, exclusive keyboard layers, pointer grabs or compositor gestures
- `focus-monitor:<name>` — the same focus and pointer handoff to a connected monitor by exact connector name; an unknown name does nothing. No shortcuts are added automatically
- `focus-monitor-next` / `focus-monitor-previous`: focus the next or previous physical monitor in screen order (left to right, then top to bottom, ties by connector name), wrapping at the ends. Virtual outputs are reached by name. Same focus and pointer handoff as `focus-monitor-left`; does nothing with one monitor
- `focus-monitor-last`: go back to the monitor that had focus before this one, like `focus-workspace-previous` for monitors; pressing it again alternates between the two. The history follows keyboard focus and every monitor-focus action. Does nothing without history or when that monitor is gone
- `create-virtual-output:<mode>` / `create-virtual-output:<name>:<mode>` — create a compositor-only monitor (see `virtual_output`), `<mode>` as `1920x1080` or `1920x1080@60`. Without a name it is called `VIRTUAL-1`, `VIRTUAL-2`, ... A taken name or an out-of-range mode is refused with a warning in the log. Lives until removed or TideWM exits
- `remove-virtual-output:<name>` — remove a virtual output; its windows move to a monitor you can see. Real monitors are never removed. Removing a config-defined one lasts until the next config reload recreates it
- `mirror-output:<target>:<source>`: show `<source>`'s picture on `<target>`, scaled to fit with black bars (see the `output` key `mirror`). Both are connector names or `make model serial` (at most 128 UTF-8 bytes, no control characters); the target is split from the source at the first colon, so a connector name with a colon cannot be a target. Refused with a warning (still returns `ok` over IPC) when a name is unknown, both are the same monitor, the target is a virtual output, the source is already a mirror target, or the target is already a mirror source (multiple targets may mirror the same source). Mirroring a target again with a different source switches it in place. Windows and workspaces on the target move away and return on `unmirror-output`; `tidectl outputs` shows `mirror_of=<source>` and emits an `output-changed` event
- `unmirror-output:<target>`: end the mirror on `<target>` and bring its workspaces back. A mirror from the config stays off until the next config reload
- `focus-column-or-monitor-left` / `focus-column-or-monitor-right` / `focus-window-or-monitor-up` / `focus-window-or-monitor-down` — the same as `focus-left/right/up/down`, but when focus cannot move that way (end of the Scroll strip, no neighbor, nothing focused) focus the monitor on that side as `focus-monitor-*` does. The side is measured from the focused window's monitor, or the pointer's monitor when nothing is focused. In Classic and Scroll the pointer also follows when ordinary directional focus lands on another monitor. Same no-op conditions as `focus-monitor-*`; no shortcuts are added automatically
- `focus-urgent` — jump to whichever window is currently marked urgent, if any
- `set-urgent[:<id>]` / `unset-urgent[:<id>]` / `toggle-urgent[:<id>]`: set, clear or flip a window's urgent mark by the numeric `window_id` the `windows` query reports, or on the focused window without an id. Setting and toggling go through the same path as a client's urgency hint: the `urgent` flag, `urgent-changed` event, rules keyed on `urgent` and the urgency ripple all follow. Focusing a window clears its mark, so setting it on the focused window is refused over IPC (`unset-urgent` on it is a no-op); name another window with its id. An unknown id is an error
- `focus-window:<ID>` — activate the window whose numeric `window_id` the `windows` query reports, navigating to wherever it lives (another workspace or Scroll position included); a window is never moved to a different monitor. A non-numeric or zero id is not a valid action, and an id that matches no window does nothing. IDs last only for the current mapping of the window. `tidectl focus-window <ID>` is the shorthand
- `focus-app:<app_id>` — activate the most recently focused live window of that app ID, including windows on hidden workspaces. `tidectl focus-app <app_id>` is the shorthand. Both are blocked while the session is locked or an exclusive layer holds the seat (see Window activation below)
- `focus-floating` / `focus-tiling` — focus the most recently used floating or tiled window on the focused output; `switch-focus-between-floating-and-tiling` toggles between the two layers
- `toggle-keyboard-shortcuts-inhibit` — turn the focused client's shortcuts inhibitor off or back on (VMs, remote desktops). While an inhibitor is active this is the only bind that still fires, so keep it bound
- `toggle-touchpad` — disable or re-enable every touchpad (physical touchpads only; the choice survives hotplug and config reloads, not a restart). A touchpad whose `input { device "<name>" { } }` block sets `enabled` is skipped, since that value always wins
- `load-config-file:<path>`: switch this session to another config file and reload it (`tidectl load-config <file>` resolves a relative path first). If the file does not exist, the current config stays and the IPC call returns an error (without changing `config_error` or showing the error overlay). If the file exists but fails to load, the current config stays, the error overlay says why, `config_error` records it, and the IPC call returns the error. Session-only: nothing is written, and a restart goes back to the normal path (or `-c`). It is as powerful as editing your config, so keep the IPC socket private
- `reload-config` — re-read the config files now (what the file watcher does automatically); `tidectl reload` is the shorthand. A reload that fails (a syntax error, a missing include) keeps the previous config, shows the on-screen error panel, and also answers the request with an error: `tidectl reload` prints `tidectl: in file <path> at line <n>: <message>` and exits 1 (so scripts and keybind wrappers can tell), and the same holds for `load-config-file` and `batch`. The failure stays in `tidectl diagnostics` as `config_error` until a later reload succeeds
- `focus-left` / `focus-right` / `focus-up` / `focus-down` — Classic selects by live screen geometry. Ocean compares the current camera projection and keeps the camera still for a neighbor that is fully on screen. A neighbor clipped by the screen edge scrolls into view by the smallest move, and an off-camera one is centred; the camera chases it at `ocean.camera_speed`. Screen pins use their viewport position.
- `swap-left` / `swap-right` / `swap-up` / `swap-down` — in Scroll, along the strip moves the whole column, across it reorders inside the column
- `consume-or-expel-left` / `consume-or-expel-right` — Scroll only: a window alone joins the neighbor column on that side; a window sharing a column leaves it for a new column on that side
- `consume-into-column` — Scroll only: pull the next column's first window into the focused column
- `expel-from-column` — Scroll only: move the focused window out of its shared column into a new column right after
- `focus-window-top` / `focus-window-bottom` — Scroll only: focus the first/last window of the focused column
- `focus-column-right-or-first` / `focus-column-left-or-last` — Scroll only: focus the next/previous column along the strip, wrapping to the other end (the window last focused in that column)
- `switch-preset-width` — Scroll only: set the column to the next wider `scroll.preset_widths` entry, wrapping to the narrowest
- `switch-preset-width-back` — Scroll only: the same, backwards: the next narrower entry, wrapping to the widest
- `maximize-column` — Scroll only: toggle the column between full width and the width it had before
- `expand-column` — Scroll only: widen the column into the space the other fully visible columns leave
- `center-column` — Scroll only: center the focused column once, even the first or last one (the strip may show empty space past its end until the next focus change)
- `focus-column-first` / `focus-column-last` — Scroll only: focus the first or last column, on its most recently focused window
- `move-column-first` / `move-column-last` — Scroll only: move the focused column to the start or end of the strip
- `set-window-height:<v>` — Scroll only: set or adjust the window's share of its column (`50%`, `+10%`, `-10%`, or pixels along the column); ignored for a window alone in its column. `reset-window-height` restores the equal weight; `switch-preset-height` / `switch-preset-height-back` step through `scroll.preset_heights`
- `move-column-to-workspace:<n|name>` — Scroll only: send the focused column, all its windows, to a workspace (not for grouped or fullscreen windows)
- `move-column-to-monitor-left` / `move-column-to-monitor-right` / `move-column-to-monitor-up` / `move-column-to-monitor-down` — Scroll only: move the whole focused column to the destination monitor's active workspace, after its most recently used column (or at the end when none is known). Uses live monitor directions from the focused window's monitor. Keeps row order, height shares, width proportion and selected row; tab groups and output pins travel together. Focus and pointer follow, and the selected row is revealed if the stack overflows. On a focused floater, moves that window instead
- `move-column-to-monitor:<name>` — the same column transfer by exact connected monitor name. An incoming fullscreen column replaces the destination fullscreen owner and retains its normal restore geometry. Same/missing monitor, lock/exclusive layers, pointer grabs/gestures and tiled scratchpad sources do nothing. These actions do nothing outside Scroll and add no default binds
- `move-workspace-to-monitor-left` / `move-workspace-to-monitor-right` / `move-workspace-to-monitor-up` / `move-workspace-to-monitor-down` — Classic/Scroll: move the action monitor's active workspace to another monitor. Keep its number if that slot has no residents; otherwise use the first free normal slot. Hidden tiles, ordinary floaters, tabs and deck entries count as residents. Focus and pointer follow; the source keeps its empty numbered slot
- `move-workspace-to-monitor:<name>` — the same workspace transfer by exact connected monitor name. Carries the layout, Scroll columns, tabs, parked deck entries and fullscreen/maximized restore state. Independent Scroll views retain their pan, subject to destination bounds; sectioned strips reveal the arriving section. Workspace-sticky floaters stay on their monitor (fullscreen suspends stickiness, so that window travels and restores its pin there). Workspace aliases and config remain attached to their numbers. Empty workspaces can move; scratchpads, Ocean, same/missing monitors and monitor-action guards do nothing. No default binds
- `center-visible-columns` — Scroll only: center all fully visible columns together in the viewport
- `move-column-to-index:<n>` — Scroll only: move the focused column to place `n` (1 is first; larger than the strip means last)
- `set-column-width:<v>` — Scroll only: set the focused column's width. `50%` or `33.3%` is a share of the usable viewport, `800` is logical pixels, and a leading `+`/`-` (`+10%`, `-10%`, `+100`) changes the current width. The result stays between 10% and 100% of the viewport
- `toggle-float-anchor` — Scroll only: switch `scroll.float_anchor` between `screen` and `strip` for the running session; a config reload restores the configured value
- `toggle-column-tabbed` — Scroll only: turn the focused column into one tab group (tabs in column order, the focused window stays visible), or a tab group back into a stacked column in tab order
- `resize-left` / `resize-right` / `resize-up` / `resize-down` — shrink/grow the focused floating window by 24 logical pixels, or resize its nearest BSP split and connected parallel ancestors
- `move-left` / `move-right` / `move-up` / `move-down` — step the focused floating window 24 logical pixels, no-op on a tiled one
- `center-window` — put the focused floating window in the middle of its output's usable area; no-op on a tiled, fullscreen or maximized window, and in Ocean
- `move-window-to:<x>,<y>` (or `move-window-to <x> <y>`, so `tidectl move-window-to 100 50` works): put the focused floating window's top-left corner `x`,`y` logical pixels from its output's top-left corner, the output that owns the window. Each value is within ±100000. Over IPC it answers an error when the window is tiled, fullscreen or maximized, when Ocean is the engine (its windows sit in canvas coordinates under a zoomable camera, so output pixels name no stable place there), or when no part of the window would stay on the output; a partly off-screen target is accepted. Keybinds do the same and only log the refusal
- `resize-window-to:<w>x<h>` (or `resize-window-to <w> <h>`): set the focused floating window's size in logical pixels, keeping its top-left corner. Each side is 1 to 16384. The window's own minimum and maximum size hints and `min_size`/`max_size` rules still clamp the result. Refused for a tiled, fullscreen or maximized window and in Ocean, with the same IPC errors as `move-window-to`
- `kill-window`: send SIGKILL to the focused window's client process. `signal-window[:<signal>]` sends another signal, `TERM` by default; the allowed names are `TERM`, `KILL`, `INT`, `HUP`, `QUIT`, `USR1`, `USR2`, `STOP`, `CONT` (with or without `SIG`, any case, or the matching number). The target is the process that opened the Wayland connection, held as a pidfd from accept time (`SO_PEERPIDFD`, else `pidfd_open`), so a pid number reused by another process is never hit, and an exited process answers an error. It is never an argument, and the whole client process gets the signal, so every window of that process goes with it. Refused for pid 1 and the compositor itself, and for X11 windows: they share one X11 bridge client, so signaling it would close every X11 app (use `close-window` for those). `close-window` is still the polite way to ask a window to close
- `snap:left` / `snap:right` / `snap:top` / `snap:bottom` / `snap:top-left` / `snap:top-right` / `snap:bottom-left` / `snap:bottom-right` — place the focused Classic floater with the same zone, usable-area, gap, and rule policy as pointer snapping; disabled zones no-op
- `snap:fullscreen` — resizes the focused Classic floater to fill the whole usable area, the same as the drag-to-snap top-center drop zone; not real fullscreen protocol state
- `layout:bsp` / `layout:master` / `layout:cascade` / `layout:floating` — switch the current workspace's tiling algorithm
- `master-grow` / `master-shrink` — move the master/stack split by 5 percentage points of the tiling area (master pane larger or smaller), kept between 5% and 95%. Every output and workspace starts at an even 50% and keeps its own ratio; no config key sets the starting value. Under `bsp` the ratio is stored but not visible until that workspace switches to `layout:master`; the action does nothing on an empty workspace
- `scroll-left` / `scroll-right` / `scroll-up` / `scroll-down` — Scroll only: pan the view. Left and right slide the strip half a viewport; up and down pan the focused column's vertical stack half a viewport in a horizontal strip (no effect with `stack = fit`). With `pages = true`, left and right flip to the previous or next page (up and down in a vertical strip). No default binds
- `engine:classic` / `engine:scroll` / `engine:ocean` — switch the running session to that spatial engine in place, without rewriting config (`tidectl engine <name>` is the shorthand). It is refused while the session is locked, an exclusive-keyboard layer (a launcher or switcher) is open, a drag or touchpad gesture runs, a pointer button or grab is held, or no output is live; over IPC the error names the one that applies, for example `engine switch refused: an exclusive-keyboard layer (abyssal-launcher) is open`

**Tags**
- `tag-window:<name>` — add a tag to the focused window, the runtime counterpart to `rule { add_tag = ... }`
- `untag-window:<name>` — remove a tag from the focused window
- `toggle-tag:<name>` — focus a window carrying `<name>`, cycling to the next one carrying it on repeated presses

**Groups (window tabbing)**
- `group-left` / `group-right` / `group-up` / `group-down`. Group the focused tile with its directional neighbor. In Scroll, these follow the strip, rows, and pages like directional focus. Grouping stays within the same workspace and output.
- `ungroup`
- `cycle-tab-next` / `cycle-tab-prev`

**Workspaces**
- `workspace:<N>` — Classic and Scroll switch to workspace `N`; Ocean jumps to app slot `N` (see the Ocean section) without creating a workspace
- `workspace-on:<output-name>:<N>` — the same switch on the named output instead of the focused one; meant for bars, where a click on one monitor's workspace strip must not switch the monitor that holds the focused window (`tidectl workspace-on DP-4 3`). Under Ocean a numbered ref jumps to that app slot on the named output, and a named ref does nothing
- `workspace-down` / `workspace-up` (aliases `focus-workspace-down` / `focus-workspace-up`) — step one numbered workspace on the focused output; in Scroll the step slides vertically as a camera move. Clamps at workspace 1 (workspace 0 is the scratchpad)
- `focus-workspace-previous` (alias `workspace-previous`) — go back to the workspace that was active on this output before the current one, like Alt+Tab for workspaces; pressing it again alternates between the two, except after a return into a scratchpad, where the next press does nothing. Does nothing without history, from a scratchpad, or in Ocean. Pressed twice before a workspace animation has run, the second press cancels the first
- `move-to-workspace:<N>` — move the focused window to workspace `N`. Under Ocean it warns and does nothing
- `move-to-workspace-follow:<N>` (or a `workspace_name` alias): `move-to-workspace`, then switch to that workspace and keep the moved window focused (Hyprland's `movetoworkspace`; the plain action leaves you where you are, like i3). The switch is immediate, as `focus-window` does it, and `focus-workspace-previous` returns to where you were. When a `workspace_rule { output }` sends the window to another monitor, the pointer moves there too, so focus-follows-mouse does not undo the focus. Under Ocean it is refused over IPC and warns on a keybind
- `swap-workspaces:<output-name>` — swap this output's and the named output's active-workspace content
- `workspace:<name>` / `move-to-workspace:<name>` — same two actions in Classic and Scroll, addressed by a `workspace_name` alias instead of a number (see below) — a workspace's real identity is always its number, this is just another way to spell it. Under Ocean, `workspace:<name>` opens the bookmark of that name and `move-to-workspace:<name>` warns and does nothing
- `set-workspace-name:<name>` / `set-workspace-name <name>` (or `set-workspace-name --workspace <ref> <name>`) - Classic and Scroll only: rename the focused workspace (or the referenced workspace on the focused output) for the current session. Names must be non-empty, at most 64 bytes, and contain no control characters. Config `workspace_name` stays the default and wins again on config reload. Updates `ext-workspace-v1` and emits `workspace-changed`. In Ocean, IPC returns `"Ocean has no workspaces"`
- `unset-workspace-name` (or `unset-workspace-name:<ref>` / `unset-workspace-name --workspace <ref>`) - Classic and Scroll only: clear a workspace's runtime or configured name for the rest of the session; config `workspace_name` returns on reload. In Ocean, IPC returns `"Ocean has no workspaces"`
- `move-workspace-up` / `move-workspace-down` / `move-workspace-to-index:<n>` (or `move-workspace-to-index <n>`) - Classic and Scroll only: swap the active workspace's contents and number with its neighbor or 1-based target index on the same output. Windows (tiled, floating, grouped, parked Depth Deck entries), workspace names, layout overrides, master ratios, cascade state and independent Scroll strip offsets move together, and active focus follows the moved workspace. Emits `workspace-changed` and `window-changed` events and re-advertises `ext-workspace-v1`. Clamps at workspace 1 and ignores scratchpads. In Ocean, IPC returns `"Ocean has no workspaces"`
- `hide-layer <namespace> [output]` / `show-layer <namespace> [output]` / `toggle-layer <namespace> [output]` (also `hide-layer:<namespace>`) - hide or show every layer-shell surface with that namespace (what `layers` reports), on one output by connector name or on all outputs when none is given. A hidden layer is not drawn, takes no pointer or keyboard input or focus, and releases its exclusive zone, so windows tile into the space; showing it restores all of that without the client having to remap. A surface created later with a hidden namespace (a shell restarting) starts hidden. The state lives for the session only and is never written to the config. A namespace is 1 to 128 bytes and an output 1 to 64 bytes, without spaces or control characters. `show-layer` without an output clears the namespace on every output; after a hide on all outputs, showing it for one output is refused. An unknown output is refused over IPC. Hiding a namespace nothing uses yet is allowed and applies when one appears

**Ocean camera.** The `ocean-*` camera binds (pan, zoom, center-focused, fit-all, frame-window, bookmark, save-bookmark, dredge and surface) are skipped while Classic or Scroll is live. Key matching then continues, so another bind can still take the press, and otherwise it goes to the focused client unless a helper key consumes it. `resize-to-monitor` is not skipped, so its bind can match outside Ocean even though the action does nothing there. `depth-down`/`depth-up`/`sink-window` are engine-scoped: each is one action string dispatched on whichever engine is live, so the same bind means this section's behavior under Ocean and the Classic Depth Deck section's behavior under Classic — see that section below, not two separately named actions.
- `ocean-pan-left` / `ocean-pan-right` / `ocean-pan-up` / `ocean-pan-down` — glide only the current output camera by `ocean.camera_step` screen pixels
- `ocean-zoom-in` / `ocean-zoom-out` / `ocean-zoom-reset` — scale the continuous world around the output center. Steps add up from where the zoom is heading, so a held key never stalls
- `ocean-center-focused` — center the camera on the focused window without moving that window in world space
- `ocean-overview` — toggle the zoomed-out find-a-window overview described under `ocean { overview { } }`; an error under Classic and Scroll
- `ocean-fit-all` — frame every window on this output's canvas (screen pins excluded) with `ocean.fit_padding` to spare. Shrinks to fit but never magnifies past 1:1, and stays inside `min_zoom`/`max_zoom`. Does nothing on an empty canvas
- `ocean-frame-window` — frame the focused window the same way, centred
- `resize-to-monitor` — size the focused Ocean floater to its current logical output minus gaps, bounded by client hints and floating rules, while preserving its world-space center. Sizing is independent of camera zoom; fullscreen/maximized windows are unchanged.
- `ocean-bookmark:<name>` — glide the current output camera to a configured or runtime bookmark
- `ocean-save-bookmark:<name>` — store the current camera position for this session without rewriting config
- `depth-down` / `depth-up` — travel to the next/previous meaningful world Y: a reef origin or explicitly floating/sunk window, never a local tile row
- `sink-window` — make the focused window a world floater (a reef tile is detached first) and place it immediately below the current viewport. Needs `ocean.depth_enabled`
- `ocean-dredge-window` (alias `dredge-window`) — pull the nearest window below the viewport into the center of the view. Any ordinary window counts, tiled or floating, if it is visible on this output and not screen-pinned; a tiled one becomes a floater. "Nearest" is the smallest vertical gap below the view's bottom edge, then the smallest horizontal distance from its center. Does nothing when no window lies below the viewport, and needs `ocean.depth_enabled`
- `ocean-surface-window` (alias `surface-window`) — place the focused window at world Y=0 and center the camera on it; a tiled window becomes a floater first and a screen pin is removed. Does nothing without a focused window, and needs `ocean.depth_enabled`

The shipped `keybinds.wave` binds the camera on `$mod+Alt`: the arrows pan,
`Equal` (also `plus` and `KP_Add`) zooms in, `Minus` (also `KP_Subtract`) out and `0` resets, `A` runs `ocean-fit-all`, `F`
`ocean-frame-window` and `C` `ocean-center-focused`. Outside Ocean they match nothing, so the key reaches the focused window as usual. They clash with no other shipped bind. Pointer-anchored wheel zoom and
canvas drag use `drag_modifier`. The depth examples stay commented out. These
are ordinary explicit `bind` lines: TideWM never synthesizes Ocean or Depth
bindings behind the config, and deleting or rewriting a line removes or
changes it completely.

**Ocean navigation without binds** (all on by default, each with its own
`ocean { }` key):

| Input | Does |
| --- | --- |
| 3-finger swipe, anywhere | Pans the canvas and keeps gliding on release (`swipe_pan_fingers`, `drift`) |
| Two-finger scroll over empty canvas | Pans (`scroll_pan`); over a window it scrolls the window |
| `drag_modifier` + two-finger scroll | Pans, over windows too |
| `drag_modifier` + left-drag | Pans, over windows too; add Shift to move the window (`modifier_drag_pans`) |
| Left-drag on empty canvas | Pans (`canvas_pan_button`) |
| Pinch over empty canvas, or with `drag_modifier` | Zooms around the pointer (`pinch_zoom`) |
| `drag_modifier` + mouse wheel | Zooms around the pointer (`modifier_zoom`) |
| Dragging a window into an output's edge band | Pans toward that edge (`edge_pan`) |

**Modes**
- `mode:<name>` — enter a `mode <name> { }` block. An unknown name warns and does nothing from a keybind; over IPC it answers with an error
- `exit-mode` — leave the active mode
- `toggle-overview`: with `overview { live = true }`, the live rows described under `overview { }`; otherwise (and always under Ocean) a read-only schematic grid of the current output's workspaces (not live thumbnails): one cell for each workspace that has held windows plus the active one, each tiled window drawn as a titled box at the layout's proportions. Floating windows and fullscreen, maximized and pseudo-tiled overrides are left out. The schematic grid takes no keyboard or pointer input of its own: run `toggle-overview` again to close it. Opening the Depth Deck overlay closes it, and the other way round
- `toggle-overview:spread` / `toggle-overview:rows`, `overview-open:spread` / `overview-open:rows`: the same actions with the mode named. `:rows` is exactly the bare form. `:spread` opens the flat grid of every window described under [The spread](#the-spread), with or without `overview { live = true }`, and under Ocean it opens the schematic overview like the bare toggle. Opening a mode while the other is up swaps to it; a toggle closes whichever is up. Keybinds and `tidectl overview open|toggle spread` run the same action
- `overview-open` / `overview-close`: open or close the overview without toggling, so a script cannot flip it the wrong way. `overview-open` over IPC answers with an error when the session is locked; with `live = false` it opens the schematic grid, and `overview-close` closes whichever overview is open

**Region**
- `pick-region`: runs the region drag (see [Pick requests](#pick-requests)) and reports the result as a `region-picked` or `region-pick-cancelled` event instead of a reply, so a keybind needs no requester. Over IPC it answers with an error while the session is locked or the screencast picker is open

**Depth Deck** (Classic and Scroll; all no-op while `depth_deck.enabled = false`)
- `depth-down` / `depth-up` — rotate the focused tile through its workspace's deck directly; Down on an empty deck parks the focused window first
- `sink-window` — park the focused ordinary tiled window in this workspace's deck
- `dive` — toggle the current workspace's deck overlay
- `depth-next` / `depth-prev` (alias `depth-previous`) — move the selected deck card, wrapping
- `depth-select` — exact-slot swap recall, or ordinary tiled restore with no compatible focus target
- `depth-cancel` — close the deck without changing windows

**Outputs**
- `toggle-dpms` — toggle every output's power together (all on, or all off), including mirrored outputs
- `power-off-monitors` / `power-on-monitors` — set every output's power (including mirrored outputs) to an explicit target. Repeating the same action skips outputs already in that state. See [Display power](#display-power) for input wake.

**Keyboard**
- `switch-layout:next` / `switch-layout:prev` — cycle the XKB layout group, wrapping at the ends. Bare `switch-layout` is `next`. This is the action a bar's layout widget uses; the same toggle a `grp:` xkb option performs can be driven from here instead of a key.
- `switch-layout:<index>` — select a zero-based layout index from the current keymap.
- `switch-layout:<code>` / `switch-layout:<name>` — select a layout by its configured `xkb_layout` code (`us`, `ru`, …) or its keymap name (`English (US)`, `Russian`, …), matched case-insensitively. An unknown index/code/name logs a warning and does nothing.

**Process and session**
- `spawn:<command>` — args split on whitespace with `'...'`/`"..."` quoting and `\` escapes (see the `spawn` key); no shell
- `screencast-forget` (shorthand `tidectl screencast forget`): invalidates every screencast restore token issued so far, for all apps. The next share that tries to restore shows the picker. See "Forgetting remembered shares" in the screencast section. In builds without the `screencast` feature, it logs a warning and does nothing.
- `screencast-stop:<id>` (also accepted as `screencast-stop <id>`, shorthand `tidectl screencast stop <id>`) : stops one live screencast session by its numeric id through the same teardown path the portal or Mutter client uses. Refused with an IPC error for unknown ids or builds without the `screencast` feature.
- `screencast-target <id> window <window-id>|focused` and `screencast-target <id> output <name>|focused` (also `screencast-target:<id> ...`, shorthand `tidectl screencast target <id> window|output <value>`): points a running cast at another window or output without restarting it. The PipeWire node and the consumer's connection stay. When the new source has another size, the stream offers its formats again and the consumer renegotiates (a short pause, then frames at the new size); frames of the old source that were still in flight are dropped. `focused` means the focused window or output. A window source keeps working while hidden, `block_capture` still blacks the target out, and the cursor mode of the stream does not change. `tidectl screencasts` shows the new target and a `screencast-changed` event fires. Errors: `unknown screencast id`, `unknown window id`, `unknown output`, `no focused window to cast`, `no focused output to cast`, `the window cannot be captured`, `the output has no mode to capture`, `screencast <id> cannot change its target`, `invalid output size`. Not covered: there is no action to clear the target, and the rate cap of the stream (`fps`) and its node name stay as they were at start.
- `global-shortcut:<app_id>:<shortcut_id>` (also `global-shortcut <app_id>:<shortcut_id>`, shorthand `tidectl global-shortcut <app_id>:<shortcut_id>`): as a bind, that chord becomes the portal shortcut's trigger, firing on press and ending on release (see [Global shortcuts](#global-shortcuts-portal)). Over IPC it fires the shortcut once (`Activated`, then `Deactivated`) in every live session that has it, and answers an error when none does.
- `screencast-answer <id> <response-json>` (shorthand `tidectl screencast answer <id> <response-json>`): answers the `screencast-choose` request `<id>` of `screencast { chooser_ipc }` with a chooser response object (see "IPC mode" under `screencast { }`). Refused with an IPC error for an unknown, expired or already answered id, or an invalid response (which also opens the built-in picker for that request).
- `quit`

### Window scopes

`on <criteria>: <action>` runs a window action on the windows the criteria pick instead of the focused one. It is an ordinary action string, so it works in binds, `tidectl`, the IPC `action` and `batch` requests and Wave's `action()`:

```wave
bind $mod+Shift+F { "on app=firefox: close-window" }
bind $mod+M { "on app=mpv: focus-window" }
bind $mod+Shift+K { "on app=kitty focused=no: close-window" }
```

```sh
tidectl on app=firefox: close-window
tidectl 'on title="Inbox: Mail": focus-window'
tidectl action 'on workspace=2 floating: center-window'
```

Criteria are separated by spaces and must all hold. Each key appears once:

| Criterion | Matches |
| --- | --- |
| `id=<n>` | the window with that `window_id` (the `windows` query) |
| `app=<id>` (also `app_id=`) | the app ID or X11 class, the whole string in any case, like the rule key `app_id` |
| `app_regex=<re>` | the app ID against a regular expression, like `app_id_regex` |
| `title=<text>` | the title contains the text, in any case, like the rule key `title` |
| `title_regex=<re>` | the title against a regular expression, like `title_regex` |
| `tag=<name>` | the window carries the tag (`tag-window`, `rule { add_tag }`) |
| `pid=<n>` | the window's client process |
| `output=<name>` | the window's monitor, by connector name (`DP-1`) or `make model serial` description, matched like `output { }` headers and `workspace_rule { output }`. Combine with `workspace=` to name one monitor's workspace |
| `workspace=<n\|name>` | the window's own workspace, by number or by a `workspace_name` of its monitor. Never matches in Ocean. Workspace numbers repeat per monitor, so add `output=` to pick one |
| `focused` | the focused window |
| `urgent` | the window carries the urgent mark |
| `floating` / `tiled` | the window floats, or is tiled |
| `xwayland` | the window is an X11 window |

The flags `focused`, `urgent`, `floating`, `tiled` and `xwayland` also take `=yes` or `=no` (or `true`/`false`, `on`/`off`): `focused=no` is every matching window except the focused one.

`pick=recent` narrows an action that runs on every match to the most recently focused match only (`on app=kitty pick=recent: close-window` closes one kitty, the last one you used). `pick=all`, the default, runs on every match.

The criteria end at the first `:` outside quotes, and the rest is the action with its usual syntax (`on app=kitty: move-window-to 100 50`). A value with spaces, a quote or a `:` goes in `"..."` or `'...'`; inside quotes, `\"` or `\'` is the quote and `\\` a backslash, and any other backslash stays, so `title_regex="^\d+ unread"` needs no doubling. In a Wave bind, quote the whole action and use single quotes inside: `bind $mod+X { "on title='Inbox: Mail': close-window" }`. Criterion names and values are at most 256 bytes and a scope has at most 16 criteria.

Hidden windows count: a scope finds windows on other workspaces and parked tabs, and does not move focus or the view unless the action itself does.

Which actions take a scope:

- On every matching window, in window id order: `close-window`, `toggle-floating`, `toggle-fullscreen`, `toggle-windowed-fullscreen`, `toggle-maximize`, `toggle-pin`, `toggle-output-pin`, `toggle-pseudo-tile`, `toggle-float-ambient`, `raise-window`, `lower-window`, `tag-window:<tag>`, `untag-window:<tag>`, `move-to-scratchpad[:<name>]`, `ungroup`, `center-window`, `move-to-workspace:<n|name>`, `move-window-to`, `resize-window-to`, `kill-window`, `signal-window`, `set-urgent`, `unset-urgent`, `toggle-urgent` (without an id).
- On one window, the most recently focused match (a window never focused: the lowest id): `focus-window` with no id, which is only valid after a scope, and `move-to-workspace-follow:<n|name>`. Any scoped action with `pick=recent`.
- Moving a window that does not hold focus (`move-to-workspace`, `move-to-scratchpad`) leaves focus where it is, on any monitor.
- `toggle-fullscreen`, `toggle-windowed-fullscreen` and `toggle-maximize` need the window on screen: a window on a hidden workspace, a parked tab or a deck entry is refused (`the window is not on screen ...`), as is any of them while an exclusive layer such as a lock screen holds the seat.
- Every other action (workspace, monitor, engine, overview, directional and Scroll column actions, spawn) does not act on a chosen window and is refused when scoped, as are a scope inside a scope and an urgency action that already names its window with `:<id>`.

`kill-window` and `signal-window` signal each matching client process once, however many of its windows match.

No matching window is an IPC error (`no window matches <criteria>`) and a bind does nothing (logged at debug level). When some windows refuse (say `move-window-to` on a tiled one), the others still run and IPC answers `<n> of <m> windows refused: <reason>`. A malformed scope answers what is wrong (unknown criterion, repeated key, unclosed quote, bad number or regular expression, missing `:`) over IPC, and a key, pointer or wheel bind with one is skipped with a config warning that carries the same reason (`Invalid window scope in keybind "Super+X": ...`).

## IPC and `tidectl`

`$XDG_RUNTIME_DIR/tidewm-<pid>.sock`: one JSON request line in, one JSON response line out, per connection. Read queries return structured data; `{"request": "action", "action": "<any string above>"}` runs any action string. `{"request":"batch","actions":["workspace:2","spawn:kitty"]}` validates the complete list first, then executes up to 128 actions in order, so an invalid later item cannot leave a half-run batch. This is genuinely the same path a keybind press uses (`config::parse_action` → `Tide::run_action`).
Normal process termination through SIGINT, SIGTERM, or SIGHUP exits through the compositor event loop and removes this socket. SIGKILL and machine/process failure cannot run cleanup; PID-scoped discovery and stale-socket handling cover that unavoidable case.

Queries: `outputs`, `workspaces`, `windows`, `focused-window`, `focused-output`, `pointer-output`, `cursor-position`, `window-rules`, `layers`, `hidden-layers`, `active-mode`, `keyboard-layouts`, `devices`, `diagnostics`, `version`, `binds`, `depth`, `perf`, `ebb-stats` (reply described in the Ebb section), `screencasts`, `global-shortcuts`, `overview`. `screencasts` (`tidectl screencasts`, `--json`) lists active portal and Mutter screencast streams; builds without the `screencast` feature answer `{"ok":false,"error":"screencast support not built"}`. `binds` returns every active bind as `{"mode": null | "<mode name>", "combo": "...", "action": "...", "hold": bool, "hold_ms": integer | null, "release": bool, "locked": bool, "repeat": bool, "cooldown_ms": integer | null}`: top-level binds have `mode: null`, mode binds carry their mode name, `combo` omits any `:hold` suffix, `hold_ms` is the effective threshold (per-bind override or `input.hold_delay`, or `null` for tap binds), and the list is sorted by mode, combo, then tap before hold; pointer-button binds follow, with `mode: null`, `hold: false`, `hold_ms: null` and the extra `button` and `trigger` fields; wheel binds come last with `trigger` `wheel` and a `wheel` direction (`up`, `down`, `left`, `right`). It reflects the config currently in effect after a reload, and entries disabled or dropped by the parser are absent. `cursor-position` returns `{"x": f64, "y": f64, "output": "<name>" | null}`, the pointer in global logical coordinates with the output under it (`null` when no output is under it); it is a read and never moves or warps the pointer, a locked pointer reports its frozen location, and a seat without a pointer answers `{"ok":false,"error":"no pointer on the seat"}`. `version` returns `{"version": "...", "commit": "..." | null, "dirty": bool, "ipc_version": N}`: the TideWM package version, the git commit the build came from (`null` when the build had no git information), whether the tree was dirty, and the IPC wire revision, which changes only for an incompatible request or response change. `window-rules` (`tidectl window-rules <ID>`, IPC `{"request":"window-rules","window_id":7}`) answers `{"window_id":7,"matched":[0,3],"total":7}` with the zero-based indexes, in config order, of every `rule { }` block that applies to that live window right now, including windows hidden on an inactive workspace or parked in a group tab; an unknown or closed window answers `{"ok":false,"error":"no matching live window"}`. Each `outputs` entry carries the connector `name` plus the monitor's `make`, `model` and `serial` and the `description` (`make - model - name`) that `wl_output`, xdg-output and wlr-output-management also report; the text form of `tidectl outputs` ends each line with them. On native DRM they come from the monitor's EDID: the make is the manufacturer name from the hwdata PNP ID list built into TideWM (the names libdisplay-info, wlroots compositors and niri report) and the three-letter PNP ID when the list lacks it, the model is the EDID product name (else the product code as `0x%04X`), and the serial is the EDID serial string (else the serial number as `0x%08X`). A monitor without a readable EDID reports make `Unknown` and the connector name as model. An unknown serial is `null` in `outputs`, left off the `tidectl outputs` line, and not sent to wlr-output-management clients (the event is optional, and wlroots and niri skip it too); the nested window reports `Smithay`, and virtual outputs `TideWM`/`Virtual`/their name. Each `windows` entry carries `pid`, `geometry` (`x`/`y`/`width`/`height` in global logical pixels, `null` while the window is not in the current scene), `windowed_fullscreen` (true while a window is in windowed fake fullscreen, where the client believes it is fullscreen but keeps its tile or floating rect), and, in Scroll, a `scroll` object with `column`, `row`, `column_width` and `row_weight`. `focused-output` returns the output keybinds land on, in the same shape as one `outputs` entry. `pointer-output` returns the output under the mouse in the same shape, regardless of keyboard focus or where windows are open (`null` without a pointer), for launchers and shell popups that should open on the monitor the user is looking at. `layers` lists every layer-shell surface with `namespace`, `layer` (`background`/`bottom`/`top`/`overlay`), `output`, `geometry`, `pid` and `hidden` (true for a surface `hide-layer` is holding out, which has no `geometry`). `hidden-layers` lists what `hide-layer` is hiding right now. `keyboard-layouts` returns `{"current_idx": N, "names": [...], "codes": [...]}` — the zero-based active layout, every keymap layout name, and the configured `xkb_layout` codes positionally (the same `current_idx`/`names` pair niri's `keyboard-layouts` request reports, so a client written for one needs no new parsing for the other). `{"request": "eval", "expression": "<wave expression>"}` evaluates on the live session Lua (config variables, section tables, and the refreshed `tide` table) and returns the value as JSON.

### Reply schemas

Every one-shot reply is `{"ok": true, "data": ...}` on success and
`{"ok": false, "error": "..."}` on failure, except that a successful `action`
is `{"ok": true}` with no `data` key. An action naming a workspace, Ocean bookmark or
mode that does not exist fails (`unknown workspace name: <name>`,
`unknown Ocean bookmark: <name>`, `unknown mode: <name>`) instead of
answering `ok` and doing nothing; in a batch it stops the batch at that step.
The tables below describe the `data` value. A key marked absent is left out entirely, which is different
from a key present with `null`.

**`outputs`**

`outputs` is an array of output entries (desktop outputs first, mirrored targets after). `focused-output` returns the entry
for the output keybinds land on, `pointer-output` the entry under the pointer,
and each `output-changed` event carries one in `info`; all three are `null`
when no output matches.

| Key | Type | Notes |
| --- | --- | --- |
| `name` | string | Connector name, for example `DP-1`; the nested window is `winit-0`, and virtual outputs use their configured name. |
| `make` | string | Monitor manufacturer from EDID; `Unknown` without one. |
| `model` | string | EDID product name, else the product code as `0x%04X`, else the connector name. |
| `serial` | string or null | EDID serial, else the serial number as `0x%08X`; `null` when unknown. |
| `description` | string | `make - model - name`, the same string `wl_output` and wlr-output-management see. |
| `position` | `[x, y]`, integers | Top-left in the global logical layout. |
| `size` | `[w, h]`, integers, or null | Current mode in physical pixels; `null` before a mode is set. |
| `refresh_mhz` | integer or null | Current mode refresh in millihertz; `null` before a mode is set. |
| `scale` | number | Current fractional scale. |
| `transform` | string | Smithay transform name: `Normal`, `_90`, `_180`, `_270`, `Flipped`, `Flipped90`, `Flipped180` or `Flipped270`. The leading underscore is part of the name. |
| `virtual` | bool | True for a compositor-only virtual output. |
| `mirror_of` | string or null | Connector name of the source monitor while this output is a mirror target; `null` otherwise. |
| `active_workspace` | integer or null | Active workspace number; `null` in Ocean (which has no workspaces) and for mirrored targets. |
| `scroll.offset` | number | Only inside the `scroll` object, which is absent outside Scroll and on mirrored targets. The strip's view offset along the scroll axis; `0` until the view has moved. |
| `scroll.orientation` | string | Only inside `scroll`. Active workspace's strip direction (`horizontal` or `vertical`, after `workspace_rule { orientation }`). |
| `scroll.workspaces` | string | Only inside `scroll`. `separate` or `sections`, from the `scroll` block. |
| `camera_origin` | `[x, y]`, numbers | Ocean only (absent on mirrored targets). Camera origin in world coordinates. |
| `camera_zoom` | number | Ocean only (absent on mirrored targets). Current camera zoom. |

The `outputs` query itself has no `native_render` key. `perf` adds one to
each of its output entries on the native DRM backend, described below.

**`workspaces`**

An array, empty in Ocean. It lists each output's advertised workspaces: the
ones with a window, the active one, and `1..=workspace_count` when that key is
set.

| Key | Type | Notes |
| --- | --- | --- |
| `output` | string | Connector name. |
| `workspace` | integer | Workspace number. |
| `active` | bool | True for the output's active workspace. |
| `window_count` | integer | Tiled windows in the workspace plus floating windows tagged to it. |
| `scroll_orientation` | string or null | Strip direction of the workspace under the Scroll engine (`horizontal` or `vertical`, after `workspace_rule { orientation }`); `null` under other engines. |
| `name` | string | Present when the workspace has a configured `workspace_name` or a session runtime name from `set-workspace-name`. |
| `scratchpad` | string | Only for scratchpad workspaces. The configured name, or `""` for the unnamed scratchpad. |
| `home_output` | string | Only while the workspace sits on a fallback monitor because its own monitor is unplugged: the connector name it returns to when that monitor reconnects. See Workspaces and monitor hotplug. |

**`layers`**

An array of every layer-shell surface, including the ones `hide-layer` is holding out.

| Key | Type | Notes |
| --- | --- | --- |
| `namespace` | string | Client namespace from the layer surface. |
| `layer` | string | `background`, `bottom`, `top` or `overlay`. |
| `output` | string | Connector the layer is mapped on. |
| `geometry` | object or null | `{x, y, width, height}` in logical pixels relative to the output; `null` if the map does not hold the layer. |
| `pid` | integer or null | Owning process; `null` when unknown. |
| `hidden` | bool | True while `hide-layer` holds the surface out of the output; its `geometry` is then `null`. |

**`hidden-layers`**

An array with one entry per active `hide-layer` rule.

| Key | Type | Notes |
| --- | --- | --- |
| `namespace` | string | The hidden namespace. |
| `output` | string or null | Connector the rule is limited to; `null` for every output. |
| `surfaces` | integer | Layer surfaces the rule is holding out right now; `0` while none exists. |

**`windows`**

`windows` is an array of window entries. `focused-window` returns one entry,
or `null` when nothing holds keyboard focus. The window-carrying events embed
the same object.

| Key | Type | Notes |
| --- | --- | --- |
| `window_id` | integer or null | Numeric foreign-toplevel id used by `focus-window` and `resolve-window`; `null` only if the surface has no tracked id. |
| `title` | string or null | Last committed title; `null` before the client set one. |
| `app_id` | string or null | Last committed app id; `null` before the client set one. |
| `toplevel_tag` | string or null | The tag the client set with `xdg-toplevel-tag-v1`; `null` when it never set one. `rule { toplevel_tag }` matches it. Compositor tags (`add_tag`, `tag-window`, `toggle-tag`) are not part of a `windows` entry. |
| `output` | string or null | Connector the window is on. Always `null` in Ocean; also `null` for a window with no placement yet. |
| `workspace` | integer or null | Workspace number. Always `null` in Ocean; also `null` for a window with no placement yet. Floating windows report their tag's workspace. |
| `floating` | bool | True for a floating window (in Ocean, a window with a floating rect). |
| `pinned` | bool | True for a pinned window (in Ocean, a screen pin). |
| `pseudo_tiled` | bool | True while the window is pseudo-tiled. |
| `fullscreen` | bool | True while the window is fullscreen. |
| `windowed_fullscreen` | bool | True while the window is in windowed (fake) fullscreen: the client believes it is fullscreen but keeps its tile or floating rect; `fullscreen` stays false. |
| `urgent` | bool | True while the urgent hint is set. |
| `maximized` | bool | True while maximized. Always false while `fullscreen` is true: the maximized state is then only the size to restore on exit. |
| `focused` | bool | True for the keyboard-focused window. |
| `focus_rank` | integer or null | Recent-use position, `0` first; `null` if never focused. |
| `focus_time_ms` | integer or null | When the window last took focus, in milliseconds on the compositor's monotonic clock since it started (the same ordering as `focus_rank`, usable to tell how long ago a focus change was); `null` if never focused. The `focus-changed` event carries it too. |
| `content_type` | string | The client's `wp-content-type-v1` hint: `none`, `photo`, `video` or `game`; `none` when it never bound the protocol. |
| `pid` | integer or null | Owning process; `null` when unknown. |
| `geometry` | object or null | `{x, y, width, height}` in global logical pixels; `null` while the window is not in the current scene (unmapped, or hidden on an inactive Classic workspace, as a parked group tab or as a Depth Deck entry). |
| `scroll.column` | integer | Only inside the `scroll` object, which is absent outside Scroll and for a Scroll window that is not in a strip column (a floating or parked window, or one with no placement yet). Zero-based column in the strip. |
| `scroll.row` | integer | Only inside `scroll`. Zero-based row inside the column. |
| `scroll.column_width` | number or null | Only inside `scroll`. Column width as a share of the viewport; `null` if the column is no longer in the strip. |
| `scroll.row_weight` | number | Only inside `scroll`. The window's row weight, `1.0` by default. |
| `entry_output` | string or null | Ocean only. Output the window entered through: monitor membership in independent mode, an input and focus hint in shared mode. |
| `scratchpad` | string | Only for a window on a scratchpad workspace. The configured name, or `""` for the unnamed scratchpad. |

An example entry in Scroll, with the optional `scroll` object and whitespace
added for reading:

```json
{
  "window_id": 42,
  "title": "fish",
  "app_id": "kitty",
  "toplevel_tag": null,
  "output": "DP-1",
  "workspace": 2,
  "floating": false,
  "pinned": false,
  "pseudo_tiled": false,
  "fullscreen": false,
  "urgent": false,
  "maximized": false,
  "focused": true,
  "pid": 2314,
  "geometry": { "x": 8, "y": 8, "width": 1904, "height": 1064 },
  "scroll": { "column": 0, "row": 0, "column_width": 0.5, "row_weight": 1.0 }
}
```

**`devices`**

`{"request":"devices"}` returns an array of devices on the compositor's
input seat. Under winit the array contains `winit keyboard` and
`winit pointer` with only `name` and `type`.

| Key | Value |
| --- | --- |
| `name` | Device name. Use this string in a Wave `input { device "<name>" { } }` block. |
| `type` | `keyboard`, `pointer`, `touchpad`, `touch`, `tablet`, `switch`, or `other`. |
| `id` | Libinput's kernel device name. Use it to distinguish identical devices while connected. The kernel can reuse it after removal. |
| `capabilities` | Array of libinput capabilities from `keyboard`, `pointer`, `touch`, `tablet-tool`, `tablet-pad`, `gesture`, and `switch`. |
| `vendor_id`, `product_id` | Numeric IDs from libinput. |
| `enabled` | Boolean. False when libinput's send-events mode disables the device. |
| `mapped_output` | The resolved output name, or `null` when no explicit mapping resolves to a live output. |
| `touchpad` | Present on touchpads only. Contains boolean `tap`, `natural_scroll`, and `disable_while_typing`, plus `accel_profile` (`flat`, `adaptive`, or `null`) and `accel_speed` (number or `null` if unsupported). These are libinput's current settings after configuration and per-device overrides. |

**`diagnostics`**

| Key | Type | Notes |
| --- | --- | --- |
| `version` | string | Package version of the running build. |
| `commit` | string or null | Git commit recorded at build time; `null` when the build recorded none. |
| `dirty` | bool | Whether the build recorded a dirty worktree. |
| `build_date` | string or null | Build timestamp recorded at build time; `null` when the build recorded none. |
| `profile` | string | `debug` or `release`. |
| `backend` | string | `udev` or `winit`. |
| `uptime_secs` | integer | Seconds since the compositor started. |
| `spatial_engine` | string | `classic`, `scroll` or `ocean`. |
| `water_effects` | bool | The `water_effects` config value. |
| `memory_tier` | string | `ocean/full-rice` when the Ocean engine owns the layout. Otherwise `decorated` when `water_effects`, frost, caustics, shadow, rounding, border, depth, classic_depth or animations is enabled, and `basic` when none is. |
| `depth` | object | The same object the `depth` query returns. |
| `config_path` | string | Path of the main config file. |
| `config_warnings` | array of strings | Warnings from the running config parse; empty when clean. |
| `config_error` | object or `null` | `null` while the running config loaded cleanly. After a failed startup load or reload (TideWM keeps the previous config): `{message, file, line}`, with `file` and `line` `null` when the loader gave no location. A successful reload clears it. |
| `xwayland_enabled` | bool | The `xwayland { enabled }` setting, not whether XWayland actually started. |
| `session_lock` | bool | True while the session is locking or locked. |
| `layer_surfaces` | integer | Mapped layer-shell surfaces across all outputs. |
| `keybind_count` | integer | Parsed keybinds. |
| `mode_count` | integer | Parsed `mode` blocks. |
| `screencast_feature` | bool | True when built with the `screencast` feature and the screencast manager is present. |

**`perf`**

A `perf` reply mixes process and session keys with an `outputs` array. It is
one point-in-time snapshot; `tidectl perf` takes two and derives CPU% from
the `cpu_user_us` / `cpu_system_us` delta.

| Key | Type | Notes |
| --- | --- | --- |
| `version` | string | Package version of the running build. |
| `backend` | string | `udev` or `winit`. |
| `native_drm` | object or null | Native DRM only: `atomic_modesetting` (bool), `legacy_async_page_flip` and `atomic_async_page_flip` (bool or null when the capability query failed). `null` on nested sessions. Described below. |
| `uptime_secs` | integer | Seconds since the compositor started. |
| `profile` | string | `debug` or `release`. |
| `spatial_engine` | string | `classic`, `scroll` or `ocean`. |
| `pss_bytes` | integer, bytes | Proportional set size from `/proc/self/smaps_rollup`. |
| `rss_bytes` | integer, bytes | Resident set size from the same file. |
| `cpu_user_us` | integer, microseconds | User CPU time from `getrusage(RUSAGE_SELF)`. |
| `cpu_system_us` | integer, microseconds | System CPU time from the same call. |
| `threads` | integer | Threads in the compositor process. |
| `animation_active` | bool | True while a compositor animation or the Depth artwork is animating. |
| `native_maintenance` | object or null | Native DRM only: `ticks`, `animation_active_ticks` and `animated_outputs`. `null` on nested sessions. Described below. |
| `depth` | object | The same object the `depth` query returns. |
| `water_effects` | bool | The `water_effects` config value. |
| `builtin_wallpaper` | bool | The `builtin_wallpaper` config value. |
| `screencast_feature` | bool | True when built with the `screencast` feature and the screencast manager is present. |
| `session_locked` | bool | True while the session is locking or locked. |
| `visible_windows` | integer | Windows in the current scene's `Space`, not every protocol-mapped toplevel. |
| `tide_texture_estimate` | object | See the table below. |
| `custom_shaders` | object | See the table below. |
| `outputs` | array | One entry per output, see the table below. |

`tide_texture_estimate`:

| Key | Type | Notes |
| --- | --- | --- |
| `bytes` | integer, bytes | Total TideWM-owned texture payload. It includes `custom_shaders.stage_bytes`, so the listed parts sum to it only when that key is added. |
| `backdrop_bytes` | integer, bytes | Backdrop captures for windows and layers. |
| `backdrop_count` | integer | Live backdrop captures. |
| `layer_alpha_mask_bytes` | integer, bytes | Layer alpha-mask captures. |
| `layer_alpha_mask_count` | integer | Live layer alpha-mask captures. |
| `wallpaper_bytes` | integer, bytes | Built-in wallpaper texture. |
| `depth_background_bytes` | integer, bytes | Shared Depth artwork texture. |
| `caustics_bytes` | integer, bytes | Caustics textures. |
| `workspace_transition_bytes` | integer, bytes | Active water and non-water workspace-transition textures. |
| `scope` | string | Plain-text statement of what the estimate includes and leaves out. |

`custom_shaders`:

| Key | Type | Notes |
| --- | --- | --- |
| `enabled` | bool | The `shaders { enabled }` setting. |
| `definitions` | integer | Configured shader definitions. |
| `programs` | integer | Compiled shader programs. |
| `compiles` | integer | Compile attempts. |
| `compile_failures` | integer | Failed compiles. |
| `instances` | integer | Live per-window shader instances. |
| `capture_bytes` | integer, bytes | Share of `backdrop_bytes` that feeds custom effects. |
| `stage_bytes` | integer, bytes | Offscreen stage outputs for chained effects; included in the estimate total. |
| `bypassed` | integer | Windows currently bypassing their shader. |
| `bypasses` | integer | Bypass transitions counted so far. |
| `updates` | integer | Redraws where a live instance received new content. |
| `output_shaders` | array | Active output-scope shaders: one `{output, shader, animated}` object per output currently running a `scope = output` shader. |
| `scope` | string | Plain-text statement of what the summary includes and leaves out. |

`outputs` entries:

| Key | Type | Notes |
| --- | --- | --- |
| `name` | string | Connector name. |
| `logical_width` | integer | Logical width; `0` when the output has no geometry yet. |
| `logical_height` | integer | Logical height; `0` when the output has no geometry yet. |
| `mode_width` | integer | Mode width in physical pixels; `0` before a mode is set. |
| `mode_height` | integer | Mode height in physical pixels; `0` before a mode is set. |
| `refresh_hz` | number | Mode refresh in hertz (millihertz divided by 1000); `0.0` before a mode is set. |
| `scale` | number | Current fractional scale. |
| `transform` | string | Smithay transform name, with the same values as an `outputs` entry. |
| `native_render` | object or null | Native DRM only. Cumulative per-output render counters; `null` on nested sessions and virtual outputs. Described below. |

**`global-shortcuts`**

An array of portal global shortcut sessions in the order they were created (empty without the `screencast` feature or when no app has a session). `tidectl global-shortcuts` prints one line per shortcut as `<app_id>:<id>  <trigger>  <description>`.

| Key | Type | Notes |
| --- | --- | --- |
| `session` | string | The portal's session object path. |
| `app_id` | string | The app id the portal reported, empty when it could not tell. |
| `shortcuts` | array | One object per shortcut: `id`, `description`, `preferred_trigger` (string or `null`, as the app sent it), `trigger` (the chord now firing it, or `null`), `source` (`preferred`, `wave` or `null`) and `unbound_reason` (string while `trigger` is `null`, else `null`). |

**`screencasts`**

An array of live screencast sessions, ordered by ascending `id` (empty when no cast is active). Requires `--features screencast`; default builds answer with the error `screencast support not built`. `screencast-started`, `screencast-stopped` and `screencast-changed` events carry one entry in the same shape.

| Key | Type | Notes |
| --- | --- | --- |
| `id` | integer | Monotonic positive id for this stream, passed to `screencast-stop:<id>` / `tidectl screencast stop <id>` and `screencast-target` / `tidectl screencast target <id>`. |
| `kind` | string | `output` or `window`. |
| `target` | object | `{"output": "<name>"}` for an output cast, or `{"window_id": N, "app_id": "..." \| null}` for a window cast. |
| `client` | object | `{"pid": N \| null, "app": "..." \| null}`; either field is `null` when the portal or D-Bus caller did not supply it. |
| `started_at` | integer | Unix timestamp in seconds when the stream started. |
| `size` | `[w, h]`, integers | Negotiated stream dimensions in pixels. |
| `fps` | integer or null | Highest frame rate the stream offers: the refresh rate of the output it shows, lowered by `screencast { max_fps }` (`30` when the refresh is unknown). A client may negotiate less. `null` when unknown. |
| `cursor_mode` | string | `hidden`, `embedded` or `metadata`. |
| `node_id` | integer or null | PipeWire node id, or `null` when none. |

**`overview`**

The live overview's state, also the payload of `overview-changed`. `tidectl overview` prints it as text, `--json` as is.

| Key | Type | Notes |
| --- | --- | --- |
| `open` | bool | True from the moment the overview opens until its close zoom has landed on the desktop. |
| `phase` | string | `closed`, `opening`, `open` or `closing`. |
| `mode` | string or null | `rows`, `spread` or `ocean`; `null` when the overview is closed. |
| `output` | string or null | The output the overview is on. |
| `workspace` | integer or null | The workspace the selection sits in. |
| `selected` | integer or null | The `window_id` Enter would pick. `null` when the selected row has no window. |
| `query` | string | `ocean` mode only: what was typed. |
| `matches` | array | `ocean` mode only: the `window_id`s that match the query, every window while nothing is typed. |
| `rows` | array | One `{workspace, windows: [window_id...], parked: [window_id...]}` per row, top to bottom, in the order the rows are drawn. `parked` lists the Depth Deck windows of that row, which `windows` includes too. |
| `live` | bool | Whether `overview { live = true }` is set. |
| `supported` | bool | False under Ocean, which keeps the schematic overview. |
| `schematic_open` | bool | Whether the old schematic overview is open. |

**Events (`subscribe`)**

After the ack, each matching change is one
`{"event": "<name>", "data": ...}` line. These are the channel names used in
the `events` filter and echoed in the ack: `window`, `workspace`, `focus`,
`urgent`, `depth`, `config`, `layout`, `device`, `output`, `mode`, `engine`,
`scroll`, `ebb`, `bell`, `screencast`, `screencast-choose`, `overview` and `region-pick`. A subscription with no names gets every
channel except `screencast-choose`, which only a subscriber that names it receives (see "IPC mode" under
`screencast { }`). One channel can carry several events: `window` carries three,
`depth` three, `ebb` two, `device` two, `screencast` three, `screencast-choose` two and `region-pick` two.

| Event | Channel | `data` payload |
| --- | --- | --- |
| `window-opened` | `window` | A `windows` entry, or `null` if the window is already gone. |
| `window-closed` | `window` | `{window_id, app_id, title}`, each the last known value; any of them can be `null`. |
| `window-changed` | `window` | A `windows` entry, or `null` if the window is already gone. |
| `workspace-changed` | `workspace` | `{output, from, to}`. |
| `focus-changed` | `focus` | A `windows` entry, or `null` when focus clears to nothing. The entry already holds the new `focus_rank` and `focus_time_ms`, so a switcher can keep its recent-use list from this event alone. |
| `urgent-changed` | `urgent` | A `windows` entry (or `{window_id}` if the window is already gone) plus `urgent`. |
| `depth-changed` | `depth` | A `windows` entry (or `{window_id}` if the window is already gone) plus `tier`: `1` asleep, `0` awake. |
| `depth-settings-changed` | `depth` | The `depth` query object. |
| `depth-background-changed` | `depth` | The `depth` query object. |
| `ebb-warning` | `ebb` | The serialized `ebb::Warning`: `code`, `message`, `active`, `first_seen_secs`, `last_seen_secs`, `last_notified_secs`. |
| `ebb-pressure` | `ebb` | `{source, system_available_bytes, pressure_some_avg10}`; the last two can be `null`. |
| `config-reloaded` | `config` | `{ok, error}`: `ok` is `false` when the reload failed (the previous config stays active) and `error` is the same `{message, file, line}` object as `config_error` in `diagnostics`; `null` when it worked. Fires after every reload, successful or not. |
| `layout-changed` | `layout` | `{current_idx, names, codes}`, the same object `keyboard-layouts` returns. |
| `device-added` | `device` | A `devices` entry after TideWM applies the device configuration. |
| `device-removed` | `device` | The last `devices` entry for the removed device. |
| `output-changed` | `output` | `{output, change, info}`; `change` is `added`, `removed` or `changed`, and `info` is an `outputs` entry or `null` after removal. |
| `mode-changed` | `mode` | `{mode}`: the mode name, or `null` back at the base binds. |
| `engine-changed` | `engine` | `{from, to}`. |
| `scroll-changed` | `scroll` | `{output, workspace, offset, columns}`, each column `{width, windows: [window_id...]}`. |
| `system-bell` | `bell` | A `windows` entry for the ringing window, or `null` when the client named no surface or it is no longer mapped; rings less than 50 ms apart are dropped. |
| `screencast-started` | `screencast` | A `screencasts` entry for the stream that just started. |
| `screencast-stopped` | `screencast` | A `screencasts` entry for the stream that just ended. |
| `screencast-changed` | `screencast` | A `screencasts` entry for the stream after `screencast-target` pointed it at another source, or after an automatic resize or mode-change renegotiation. |
| `screencast-choose` | `screencast-choose` | `{id, request}`: a portal screencast request waiting for the shell's picker, only with `screencast { chooser_ipc = true }`. `request` is the chooser request object; answer with `screencast-answer <id> <response-json>`. |
| `screencast-choose-closed` | `screencast-choose` | `{id, reason}`: that request ended without the shell's answer. `reason` is `superseded`, `timeout` or `rejected`. |
| `region-picked` | `region-pick` | The `pick-region` reply (`{output, x, y, width, height, layout_x, layout_y}`) for a drag the `pick-region` action started. |
| `region-pick-cancelled` | `region-pick` | `{reason}`: that drag ended without a rectangle. |
| `overview-changed` | `overview` | The `overview` query object. Sent when the overview opens, when its selection moves to another window, when it starts to close and when the close zoom has landed (`open` false, `phase` `closed`). The Ocean overview (`mode` `ocean`) has no closing phase: it sends one when it opens, one for each change of query or selection, and one when it closes. |

`output-changed`, `mode-changed`, `engine-changed` and `scroll-changed` are
detected once per event-loop dispatch, so every path that changes the state
reports it. While a pointer drag or touchpad swipe is in progress,
`scroll-changed` is held back and sent once with the final state when it ends.
`layout-changed` fires both for `switch-layout` and for a `grp:` xkb key that
changes the group, and for the focus-driven switch
`input { track_layout = window }` performs, so a bar never has to poll. Window-carrying events embed
the same object shape the `windows` query returns; XDG title and app-id
requests emit `window-changed` immediately and do not require a later surface
commit. A subscriber that falls behind (roughly a quarter-meg of unwritten
JSON) is disconnected outright rather than let its backlog grow unbounded.
Wave `on "window-opened" { }` handlers receive the same events.
The `device` channel follows native libinput seat changes. Query `devices`
for the initial list and to read settings after a reload or toggle. Winit's
virtual devices stay present for the nested session.

### Errors and limits

Failures answer `{"ok": false, "error": "<message>"}`. These are the messages
a client can see:

| Message | When |
| --- | --- |
| `unknown action: <action>` | `action` or `batch` names an action the parser does not know. A batch validates the complete list first, so no action has run. |
| `no window matches <criteria>` | A scoped action (`on <criteria>: <action>`, see [Window scopes](#window-scopes)) found no window. |
| `<n> of <m> windows refused: <reason>` | A scoped action ran on several windows and some refused; the others ran. |
| `invalid request: <serde message>` | The request line is not valid JSON for the request enum: an unknown `request` name, a wrong value type, a missing required field or, for `subscribe`, an unknown channel name. A truncated line ended by EOF is reported the same way. |
| `internal error` | The reply could not be serialized. |
| `batch must contain 1..=128 actions` | `batch` has zero actions or more than 128. |
| `no keyboard on the seat` | `keyboard-layouts` when the seat has no keyboard. |
| `no matching live window` | `focus-window`, `focus-app` or `resolve-window` matches no mapped toplevel. The `resolve-window` reply also carries `"candidates": []`. |
| `activation blocked by session lock or exclusive layer` | `focus-window` or `focus-app` while the session is locking or locked, or an exclusive layer has the seat. |
| `provide window_id, app_id, or pid` | `resolve-window` with none of the three selectors. |
| `pid and app_id must be nonempty valid selectors` | `resolve-window` with `pid` at or below zero, or an empty `app_id`. |
| `ambiguous source; provide an exact window_id` | `resolve-window` matches several windows. The reply also carries a `candidates` array of window ids. |
| `depth after must be within one day` | `set-depth` with `after_ms` or `sink_after_ms` above 86400000. |
| `depth color must be a hex color or none` | `set-depth` with a `color` that is neither a hex color nor `none`. |
| `Ebb is off; monitoring remains active but trimming is disabled` | `ebb-run` while `ebb { mode = off }`. |
| `engine switch refused: <reason>` | `action` or `batch` switches engines while the session is locked, an exclusive-keyboard layer is open, a drag or gesture runs, a pointer button or grab is held, or no output is live. The reason names which. |
| `failed to schedule compositor shutdown: <error>` | `action:quit`, or a batch containing it, when the shutdown timer cannot be registered. |
| `cancelled` | `pick-window` or `pick-region` answered with Escape or a button other than left. `pick-color` answers `null` instead. |
| `screencast support not built` | `screencasts`, `screencast-stop`, `screencast-target` or `screencast-answer` on a build compiled without `--features screencast`. |
| `unknown screencast id: <id>` | `screencast-stop` or `screencast-target` for an id that does not match any live screencast session. |
| `unknown window id: <id>`, `unknown output: <name>`, `no focused window to cast`, `no focused output to cast`, `the window cannot be captured`, `the output has no mode to capture`, `screencast <id> cannot change its target`, `invalid output size` | `screencast-target` when the requested source cannot be resolved or captured, or the stream cannot retarget. |
| `no chooser request <id> is waiting for an answer` | `screencast-answer` for an id that is unknown, expired, superseded or already answered. |
| `invalid chooser answer: <reason>` | `screencast-answer` with a response that fails the chooser protocol checks. The built-in picker opens for the request. |
| `timed out waiting for a click` | `pick-window` passed its timeout. `pick-color` answers `null` instead. |
| `timed out waiting for a region` | `pick-region` passed its timeout. |
| `the screencast picker is open` | `pick-region` while the built-in screencast picker is showing. |
| `the output changed during the pick` | `pick-region` when the output under the drag went away, moved or shrank before the region was accepted. |
| `pick-window must be its own request`, `pick-color must be its own request`, `pick-region must be its own request` | A pick inside a `batch`, or after another request on the same connection. |
| `replaced by a newer pick request` | A newer pick of either kind replaced this one. |
| `the session is locked` | A pick was requested while the session is locking or locked, or a `pick-color` click arrived after the session locked. |
| `the session was locked` | The session began locking while a `pick-window` or `pick-region` was waiting. `pick-color` answers `null` instead. |
| `client disconnected` | The pick's client closed its socket before the click. The compositor notices on the next click and has no peer left to receive the message, so a client rarely sees it. |
| `could not start the pick timer` | The pick timer could not be registered. |
| `could not read the pixel` | `pick-color` could not read the picked pixel back from the GPU. |

`eval` returns the Lua evaluator's error text, not a fixed message. A batch can
also return any error from the action it ran.

Limits:

- A request line is capped at 64 KiB (`MAX_REQUEST_BYTES`). A client that sends more before a newline is disconnected without a reply.
- At most 64 connections are open at once (`MAX_CONNECTIONS`); subscribers and waiting picks count against the limit.
- A request line must complete within 10 seconds (`REQUEST_TIMEOUT`), and a one-shot reply gets the same 10 seconds to be written; otherwise the connection is dropped.
- `batch` accepts 1 to 128 actions.
- `pick-window`, `pick-color` and `pick-region` default to 30 seconds (`PICK_DEFAULT_TIMEOUT`) and clamp `timeout_ms` to 1 through 120 seconds (`PICK_MAX_TIMEOUT`).

### Pick requests

`pick-window` (`tidectl pick-window [--timeout <seconds>]`, IPC `{"request":"pick-window","timeout_ms":30000}`) waits for the next left click and answers with that window's `windows` entry, or `null` over empty space. Escape or another mouse button answers `{"ok":false,"error":"cancelled"}`; the default timeout is 30 seconds (1–120). The click is consumed, one pick waits at a time (a newer one replaces it), and it is refused while the session is locked.

`pick-color` (`tidectl pick-color [--timeout <seconds>]`, IPC `{"request":"pick-color","timeout_ms":30000}`) waits for the next left click the same way and answers with the pixel on screen under the pointer: `{"output":"HDMI-A-2","x":987.2,"y":453.6,"physical_x":1234,"physical_y":567,"r":30,"g":32,"b":48,"a":255,"hex":"#1e2030"}`. `x`/`y` are the global logical pointer position; `physical_x`/`physical_y` are the pixel on that output at its real (possibly fractional) scale, upright as a screenshot of the output shows it on a rotated monitor. The color is read from the same composited frame a screenshot renders (effects included, the cursor left out), and only that one pixel is read back from the GPU. A layer surface with `block_capture` reads as opaque black wherever it is drawn, as it does in captures. A window with `block_capture` reads as opaque black where it shows, unless a surface on top of it (a bar, a menu, another window) is opaque at that point; then that surface is what gets sampled. A translucent surface on top still reads black, since the window would show through it. Escape, another mouse button or the timeout answer `null`, as does a click off every output. Same timeout range, lock refusal and one-pick-at-a-time rule as `pick-window`. `tidectl pick-color` prints `#1e2030  rgba(30, 32, 48, 255)  HDMI-A-2 @ 1234,567`; `--json`, before the command or after it, prints the reply.

`pick-region` (`tidectl pick-region [--timeout <seconds>]`, IPC `{"request":"pick-region","timeout_ms":30000}`) lets the user drag a rectangle and answers with it: `{"output":"HDMI-A-2","x":40,"y":30,"width":320,"height":200,"layout_x":2600,"layout_y":30}`. Every output dims and the pointer turns into the pick cursor. Press the left button where the rectangle should start and drag; the rectangle stays on the output where the drag started (dragging past its edge stops at the edge), the area inside it is clear, and its logical size shows next to it. Releasing the button accepts it, as in slurp, and so does Enter while dragging. A click without a drag starts over. Escape, another mouse button or the timeout answer `{"ok":false,"error":"cancelled"}` (or the timeout error). `x`, `y`, `width` and `height` are logical pixels from the output's top-left corner, the region a screencast chooser answers with; `layout_x`/`layout_y` are the same corner in the global layout, which `grim -g` takes. No client sees the pointer, buttons or keys while it runs. Same timeout range, lock refusal and one-pick-at-a-time rule as `pick-window`, and it is refused while the built-in screencast picker is open (its "Share part of a screen" button runs the same drag). The look follows `region_picker { }` (see [Region picker](#region-picker)). `tidectl pick-region` prints `HDMI-A-2 40 30 320 200` and exits 1 when cancelled; `--json` prints the reply. A finger on a touchscreen and a pen's tip drag the same way as the left button: touching down starts, moving drags, lifting accepts, and a tap without motion starts over. The first contact holds the drag, so a second finger is ignored until it lets go. The size label reads `464 × 288 (580 × 360 px)`: the logical size, then the pixels the region streams at on that output's scale.

The `pick-region` action starts the same drag from a keybind or `tidectl action pick-region` and answers with an event instead of a reply, since nobody waits: `region-picked` carries the reply's fields (`{output, x, y, width, height, layout_x, layout_y}`) and `region-pick-cancelled` carries `{reason}` (`cancelled`, `timed out waiting for a region`, `replaced by a newer pick request`, `the output changed during the pick`, `the session was locked`). The action returns at once; over IPC it answers with an error when the session is locked or the screencast picker is open, and it times out after 30 seconds. A newer pick replaces one that waits. Only drags the action started send these events, not the `pick-region` request or the picker's button. Bind it like any action (`bind Super+Shift+S { pick-region }`) and let a shell or a script read the result from `tidectl subscribe region-pick`.

### Other query notes

The `windows` query describes every protocol-mapped toplevel, including clients on inactive Classic workspaces, parked group tabs, and Depth Deck entries; visibility in the current output scene is not treated as mapping state. `focus_rank` is the recent-use position, 0 first, null if never focused. `content_type` is the client's `wp-content-type-v1` hint (`none`, `photo`, `video` or `game`; `none` when it never bound the protocol).
`tidectl` gives connection, request-write, one-shot-response, and subscription-handshake I/O 10 seconds to complete. One-shot replies are limited to 16 MiB and each newline-delimited subscription record to 256 KiB. After the subscribe acknowledgement, the read deadline is removed: an event stream may correctly remain quiet for any length of time, but no single peer-controlled record can grow memory without bound.
In Ocean, `outputs` reports `active_workspace: null`, the current two-axis
`camera_origin`, and `camera_zoom`; `workspaces` returns an empty list because bookmarks
are navigation targets rather than real workspaces. Ocean window entries use
`workspace: null` and `output: null` (the same world can be visible through
multiple outputs in shared mode). `entry_output` identifies monitor membership
in independent mode, and serves as an input/focus hint in shared mode.

`diagnostics` is the compositor-side half of `tidectl doctor`/`report`: version, git commit, build profile and date, backend (`winit`/`udev`), uptime, spatial engine, `water_effects`, config path, current parse warnings and `config_error` (the last failed reload, if any), XWayland enablement, session-lock state, layer-surface count, and keybind/mode counts. It exists so a bug report can state exactly which build ran without guessing from the host.

**Subscribe (event stream).** The same socket also supports a long-lived mode for reactive widgets (a waybar module, an eww `deflisten`, a QuickShell socket reader) that shouldn't have to poll the queries above. Send `{"request": "subscribe", "events": ["window", "workspace", "focus", "urgent", "depth", "config", "layout", "device"]}` as the first and only request on a fresh connection; omitting `events` (or sending an empty array) subscribes to every default channel (`window`, `workspace`, `focus`, `urgent`, `depth`, `config`, `layout`, `device`, `output`, `mode`, `engine`, `scroll`, `ebb`, `bell`, `screencast`, `overview`, `region-pick`; `screencast-choose` is opt-in and only sent when explicitly named). The server replies with one ack line (`{"ok": true, "data": {"subscription_id": <n>, "events": [...]}}` — the resolved channel list), then keeps the connection open and writes one `{"event": "<kind>", "data": ...}` line per matching change until the client disconnects. An unknown channel name rejects the whole request with `{"ok": false, "error": "invalid request: unknown variant ..."}`, which names the valid channels, and no subscription is created. The connection's lifetime is the subscription's lifetime.

Event kinds, channels, payloads and the delivery rules (per-dispatch detection, `scroll-changed` coalescing, immediate `window-changed` for title and app-id, slow-subscriber disconnect) are under **Events (`subscribe`)** in Reply schemas.

### The `tidectl` CLI

`tidectl` (built alongside the compositor: `cargo build --bin tidectl`) is a small CLI over this socket, auto-discovering the running instance:

```bash
tidectl outputs
tidectl workspaces
tidectl windows
tidectl focused-window
tidectl pick-window             # click a window to print it
tidectl pick-color --json       # click to print the pixel color under it
tidectl pick-region             # drag a rectangle: OUTPUT X Y W H
tidectl workspace 3            # shorthand for action workspace:3
tidectl move-to-workspace 2
tidectl spawn kitty
tidectl mode nav                # shorthand for action mode:nav
tidectl action toggle-floating  # explicit passthrough, works for any action string
tidectl action power-off-monitors   # for example display power; no dedicated subcommand exists
tidectl batch workspace:2 spawn:kitty
tidectl active-mode
tidectl keyboard-layouts                   # current_idx / names / codes (--json for scripting)
tidectl devices --json                     # list input devices and current settings
tidectl subscribe device                   # watch devices join or leave the native seat
tidectl diagnostics                        # build, backend, engine and config state
tidectl binds                              # active keybinds (hold delays, flags), pointer and wheel binds
tidectl reload                             # reload config; exits 1 with file/line on error
tidectl load-config path/to/config.wave    # switch session to another config file
tidectl screencasts                        # active screen shares (--json for scripting)
tidectl screencast stop <id>               # stop a live screencast
tidectl screencast target <id> window focused   # retarget a live screencast
tidectl screencast forget                  # forget all remembered portal shares
tidectl shader list                        # list built-in shader presets (no compositor needed)
tidectl shader new myfx --from acrylic     # create a starter shader file next to config.wave
tidectl global-shortcuts                   # portal shortcut sessions and their triggers
tidectl global-shortcut com.example.App:ptt  # fire one portal shortcut once
tidectl eval "tide.workspace"              # evaluate on the live session Lua; the tide table is refreshed first
tidectl eval "theme.primary"               # a section table, if your config defines `theme { }`
tidectl version                            # version, git commit and IPC revision
tidectl subscribe focus workspace window   # long-lived event stream, one JSON line per event
--json                          # before any command, or after a query (tidectl outputs --json)
--version, -V                   # print the tidectl version and exit, before any command
```

`tidectl completions bash|zsh|fish` prints a completion script on stdout. For fish, `tidectl completions fish > ~/.config/fish/completions/tidectl.fish`; for bash, `tidectl completions bash > ~/.local/share/bash-completion/completions/tidectl`; for zsh, `tidectl completions zsh > ~/.zfunc/_tidectl` with that directory in your `fpath`. An unknown shell name prints the usage line and exits 1.

`tidectl subscribe [event...]` is the one long-lived CLI command: it opens the subscribe mode above and prints each `{"event": "<kind>", "data": ...}` line verbatim until TideWM exits (socket EOF ends the process cleanly, so a supervisor can restart it). With no event names every default channel is subscribed (all channels except `screencast-choose`, which is opt-in). A name that is not a channel is refused with the list of known ones before any connection is made, so a typo fails the same way whether or not TideWM is running. A bar or panel runs it as a persistent process and parses stdout — instant, event-driven updates with no polling; the QuickShell Tide rice uses exactly this instead of its old fixed-rate `tidectl` polls.

`tidectl perf [--window <secs>] [--json]` takes two IPC `perf` snapshots spaced by the window (default 3s) and prints a compact PSS/RSS/thread-count/render-state summary. CPU% comes from the delta of the compositor's own `getrusage` microsecond counters between the two snapshots, so it's always about the right process and needs no `CLK_TCK` constant. It also reports open file descriptors against the soft limit (`fds` in `--json`, an `open fds` line in the summary). TideWM raises its soft `RLIMIT_NOFILE` to the hard limit at startup (capped at 1048576) so a hundred or more clients fit, and every program it spawns gets the original soft limit back, because many programs misbehave with a huge one. It also reports the ARGB pixel payload of TideWM-owned backdrop, custom shader stage, built-in-wallpaper, caustics, and active workspace-transition textures, derived from their live allocations, plus a `custom_shaders` summary while that feature is on. That estimate excludes client buffers and driver metadata, while GPU-busy% still requires a vendor-specific tool.

On the native DRM backend, each entry in the `perf` reply's `outputs` array also includes `native_render`: cumulative submitted/empty/failed frames, primary scanout and cursor-plane counts, synchronization/fence counts, backdrop renders/skips and shader-chain updates. Its `scene`, `backdrops`, `render`, `queue`, `fence_wait` and `total` objects contain `samples`, `total_ns` and `max_ns`. Subtract counters from two snapshots for a window; `max_ns` is the maximum since that output connected. These durations measure CPU-side preparation/submission and actual blocking waits, not GPU execution. A required-sync frame with no actual fence is not counted as a GPU wait. After an empty frame the output waits one estimated refresh before it may render again; `estimated_vblank_idle` counts those waits that ended with nothing to draw, so the output went idle instead of rendering another empty frame. Counters reset when an output disconnects; nested outputs report `null`.

The top-level `native_drm` object reports `atomic_modesetting` and the driver's
`legacy_async_page_flip` and `atomic_async_page_flip` capabilities. A failed
capability query reports `null` for that flag. Nested sessions report
`native_drm: null`. Each output's `native_render` also counts `async_flip`
frames submitted with `DRM_MODE_PAGE_FLIP_ASYNC` and `async_flip_failed`
rejections that fell back to vsync. When an armed tearing session falls back
to a vsync frame for another reason, it counts why: `async_exit_cursor_moved`
(same cursor image at a new position, and the cursor could not be moved
beside the flip), `async_exit_cursor_image` (cursor image, size or visibility
changed) and `async_exit_other` (scene, window, buffer or policy changes).
`cursor_move` and `cursor_move_failed` count legacy cursor moves made to keep
tearing (`async_cursor_move`), and `cursor_move_ioctl` holds the time spent in
that ioctl as `samples`, `total_ns` and `max_ns`. The fullscreen blocker
counters skip the cursor that Smithay assigned to the cursor plane and count
any composited cursors.

Each output paces its own animations. `animation_rearms` counts frames after
which something on that output still animated, so it asked for its next frame
itself, and `redraw_requests` counts redraw wakeups that named that output.
An output with no animation of its own keeps `animation_rearms` near 0 while
another output animates. The top-level `native_maintenance` object counts the
native maintenance timer's `ticks`, the `animation_active_ticks` among them,
and `animated_outputs` (outputs pacing their own animation, summed over
ticks). The timer wakes about once a second while every animation is on
screen, and at the slowest output's refresh only for animation no output
shows. Nested sessions report `native_maintenance: null`.

Redraw sources name what asked each output for frames. Every `perf` output has
`redraw_sources`, cumulative counts of redraw requests by source, on native
and nested sessions. A window commit is keyed by the app id (the title when
there is none, `unknown` when neither is set), a layer surface commit by
`layer:<namespace>`, any other surface by `role:<role>` (`cursor_image`,
`xdg_popup`, `dnd_icon`, lock surfaces, a subsurface by its root), and
TideWM's own redraw calls by `call:<file>:<line>`. A request that dirties every
output counts once for each. Each output keeps 32 keys; further sources count
under `other`. A commit counts once, and a window commit does not count while a
request for every output is already pending. `tidectl perf` prints each
output's frame, redraw request and empty frame rates and its busiest sources
per second over the window. `--json` adds `redraw_sources_window` (counts over
the window) to each output. To compare two snapshots taken some time apart:

```sh
tidectl perf --json -w 0.1 > a.json; sleep 60; tidectl perf --json -w 0.1 > b.json
jq -n --slurpfile a a.json --slurpfile b b.json '$b[0].outputs[] | . as $o
  | ($a[0].outputs[] | select(.name == $o.name) | .redraw_sources) as $before
  | {output: .name, delta: (.redraw_sources | with_entries(.value -= ($before[.key] // 0))
     | with_entries(select(.value > 0)))}'
```

**Diagnostics.** Two host-side commands run entirely outside the socket, so they work even when TideWM won't start:

- `tidectl doctor` runs a quick health check battery (compositor reachability, build profile, config errors and warnings, PipeWire, xdg-desktop-portal, GPU, XWayland, journal errors, core dumps, compositor memory, file descriptors) and prints one `PASS`/`WARN`/`FAIL`/`SKIP` line per check (a failed config reload fails the `config` check; the `file descriptors` check warns when the compositor uses 80% or more of its soft open-file limit, or when that limit is below 4096). Exit code 0 = nothing wrong, 1 = warnings, 2 = failures. `tidectl doctor --json` emits the same checks as machine-readable JSON.
- `tidectl report [--output <path>]` writes a plain-text diagnostic file (default `tidewm-report.txt`) for attaching to a GitHub issue: build provenance, system, GPU, the embedded doctor quick check, live compositor state (outputs/workspaces/windows, plus any `config_error` from a failed reload), services, and recent errors. The report stays compact (about 2-3 pages) when everything is healthy and only expands the log-heavy sections when problems were detected. A privacy note at the top reminds you the file includes window titles — review before attaching.

When TideWM panics, it appends a crash report (Unix timestamp, version, thread name, source location, message and backtrace) to `$XDG_STATE_HOME/tidewm/crash.log` (default `~/.local/state/tidewm/crash.log`) so it survives a relog. Once the file exceeds 256 KiB, the next panic rotates it to `crash.log.1`, keeping one older copy. Release builds are stripped, so backtrace frames show addresses rather than symbol names, while the panic source location and message are exact.

Full flag/command list: `tidectl --help`.

## Protocol matrix

Native DRM sessions advertise `linux-drm-syncobj-v1` when the selected device supports syncobj eventfd. Acquire points defer buffer commits; applied release points follow renderer/KMS buffer lifetime, and unused cancelled buffers release their points. Clients without explicit points retain implicit DMA-BUF readiness.

| Protocol | Purpose | Status |
| --- | --- | --- |
| `xdg-shell` | Core window protocol | Done |
| `wlr-layer-shell-unstable-v1` | Bars, launchers, lock screens | Done — verified live with `rofi`, `hyprlock` |
| `xdg-decoration` + `org_kde_kwin_server_decoration` | Server-side decoration negotiation | Done — both resolve to server-side, advertised once per request at most |
| `xdg-activation-v1` | Focus-stealing prevention / requested activation | Done |
| `xdg-system-bell-v1` | Clients (terminals) ringing the system bell | Done, forwarded as the IPC `system-bell` event (channel `bell`) so a shell decides how to show it; TideWM draws and plays nothing itself |
| `xdg-foreign-unstable-v2` | One client parents its window to another client's window (portal file choosers over the app that opened them) | Done. Exporter and importer (Smithay); an imported parent counts as a dialog parent for first-map floating and centering. Unknown or revoked handles import as inert objects, a parent whose window was destroyed is ignored, and parent cycles are a protocol error |
| `xdg-dialog-v1` | Dialog and modal hints on toplevels | Done. A modal toplevel floats at first map, centered over its parent when it has one |
| `wp-fractional-scale-v1` | Non-integer output scaling | Done |
| `wp-viewporter` | Surface scaling/cropping (needed by `xwayland-satellite`) | Done |
| `wp-presentation-time` | Frame timing feedback to clients | Done |
| `wp-alpha-modifier-v1` | Per-surface opacity multiplier | Done. The multiplier takes effect on surface commit. |
| `ext-background-effect-v1` | A client asks for blur behind part of its surface | Done for the `blur` capability. The region is double-buffered, clipped to the window geometry (or layer surface) and drawn with the `frost { }` look through the existing backdrop capture, only where requested and damage-tracked like frost windows. Switch: `background_effect`. Toplevels and layer surfaces only; the region is capped at 64 operations. |
| `wp-fifo-v1` | Pace commits against display refreshes | Done. Native uses page-flip completion or an estimated vblank for unchanged frames. Winit uses the nested frame tick. Hidden and unpowered surfaces can continue committing. |
| `wp-commit-timing-v1` | Set a target time for a surface commit | Done. Commits wait until the target in the monotonic presentation clock. A target more than one second ahead is ignored. |
| `wp-pointer-warp-v1` | Move the pointer within the focused surface | Done. Requests need the current pointer-enter serial and must land on the focused surface. Active pointer constraints take precedence. |
| `wp-single-pixel-buffer-v1` | Solid-color buffers without a real allocation | Done |
| `wl_fixes` | Explicit `wl_registry` teardown for newer GTK and Mesa clients | Done |
| `wp-tearing-control-v1` | Client hint that a surface's content may tear (games, drawing tablets) | Done. The global and the per-surface double-buffered hint are implemented (verified live, including the `tearing_control_exists` error path). On native DRM atomic outputs, a fullscreen direct-scanout window that asks for async presentation gets asynchronous page flips when `allow_tearing` permits it (the global key, an `output` override or `rule { allow_tearing }`), and falls back to vsync if DRM rejects a flip. `async_cursor_move` keeps the cursor moving while a window tears. Inert on the nested winit backend |
| `wp-content-type-v1` | Client hint that a surface shows photo, video or game content | Done as a protocol: the global is advertised and the committed value is exposed as `content_type` in `windows`. Not acted on yet: per-window VRR, tearing and scanout policy remain separate design items |
| `xdg-toplevel-icon-v1` | Client-provided application/window icons | Done — names and buffers are retained in committed surface state for launchers and future TideWM UI consumers |
| `xdg-toplevel-tag-v1` | Stable client-chosen toplevel tags that survive title and app-id changes | Done — the attached tag is stored on the surface, exposed as `toplevel_tag` in `windows`, and matched by `rule { toplevel_tag = ... }`; a window that never set one has `null` and never matches |
| `ext-session-lock-v1` | Screen lock (`swaylock`, `hyprlock`) | Done — a crashed lock client terminates the compositor session fail-closed so the login manager can recover; it never auto-unlocks |
| `ext-foreign-toplevel-list-v1` | Read-only toplevel list | Done |
| `wlr-foreign-toplevel-management-v1` | Bidirectional toplevel control (waybar's `wlr/taskbar`, ags v1) | Done. While the session is locking or locked, `close`, `set_maximized`/`unset_maximized` and `set_fullscreen`/`unset_fullscreen` are refused and `activate` does nothing. IPC actions stay allowed while locked: the IPC socket is `0600` and belongs to the session owner, the same trust niri gives its socket |
| `ext-workspace-v1` | Workspace listing and activation for bars (no compositor-specific TideWM waybar module exists, so this is the protocol-native alternative to polling `tidectl`) | Done for the scope this first pass covers — one group per output, `activate` request/capability only (`deactivate`/`assign`/`remove`/`create_workspace` are capability-gated off), `activate` requests queue on the manager that owns the workspace handle and apply on that manager's `commit` (a client that never commits never switches; a later `activate` for the same output replaces an earlier one in the batch; `stop` drops the batch), no `output_enter`/`output_leave` (harmless for a single monitor, a multi-output client can't yet tell groups apart) and no per-workspace `urgent` bit. Ocean has no workspaces, so while Ocean is the engine each group lists the open app slots instead (numbered from 1 in the order the `workspace:N` keys count them, named after the window title, then the app id, then the number, with the focused window's slot active) and an `activate` jumps to that slot exactly like `workspace-on` does; it never switches a Classic workspace or runs `on_created_empty`. The list updates when a window opens, closes, changes title or takes focus, and when the engine switches. An `activate` is also ignored while the session is locking or locked or an exclusive layer holds the keyboard, and otherwise runs through the same `workspace-on` action keybinds and IPC use. Covered by raw-protocol tests that bind the global (including a client holding two managers), list the workspaces, send `activate` and `commit`, and check the active workspace. Before activations were batched, a nested session with a throwaway `wayland-client` binary also received all 12 workspaces (`workspace_count = 12`) with correct `state`/`capabilities` |
| `wlr-screencopy-unstable-v1` + `ext-image-copy-capture-v1` | Screenshots (`grim`) | Done — output and per-window ext capture; SHM everywhere plus direct DMA-BUF rendering for full-output wlr capture on DRM sessions. Capture wakeups are scoped to their target output. |
| `hyprland-toplevel-export-v1` | Per-window capture by wlr toplevel handle (task-switcher and overview previews) | Done — version 2, SHM, source-output scale for both canvas and rendering, client subsurfaces/popups included, same queue/privacy/lock rules as the other capture protocols. The version-1 request addresses a Hyprland window address and fails its frame. |
| `wlr-data-control-unstable-v1` | Clipboard managers (`cliphist`, `wl-clip-persist`) | Done, including primary selection |
| `ext-data-control-v1` | Newer clipboard managers (`wl-clip-persist`, newer `cliphist`) | Done, including primary selection. Advertised next to the wlr variant, with the same privileged-client rule |
| `wp-security-context-v1` | Sandboxed Wayland listener and policy identity | Done — sandboxed clients are denied session-lock, IME/virtual-keyboard/virtual-pointer, global clipboard control, capture, output-control, and foreign-toplevel/workspace globals |
| `xdg-output-manager-v1` | Output geometry disclosure | Done |
| `idle-inhibit-unstable-v1` / `ext-idle-notify-v1` | Idle inhibition and notification | Done |
| `wp-pointer-constraints-v1` + `wp-relative-pointer-v1` | Pointer lock/confine, relative motion | Done — verified live (Minecraft camera-look) |
| `wp-pointer-gestures-v1` | Touchpad gesture events to clients | Done — unbound streams reach clients; configured swipe/pinch streams are consumed atomically by compositor actions |
| `zwp-keyboard-shortcuts-inhibit-v1` | Let a client (VM, remote desktop) capture all shortcuts | Done as a protocol. The `toggle-keyboard-shortcuts-inhibit` bind action is only parse-tested: it has not been exercised nested or on hardware |
| `wl_touch` (core Wayland) | Touchscreen input | Implemented on the native backend: touch down, motion and up go to the client under the finger, subject to the session lock, exclusive layers and compositor-owned UI such as the screencast picker. `input { device }` `map_to_output` and `calibration_matrix` apply to touch devices. Hardware verification is not recorded here |
| `zwlr-virtual-pointer-unstable-v1` | Remote pointer control (wayvnc, remote-input tools) | Done for trusted clients: motion, buttons and scroll go through the shared input path like a real mouse, so binds and the session lock apply. Absolute motion maps onto the output the client attached to its pointer, or onto the first physical output when it attached none, and, like other absolute devices, is not held back by pointer locks; relative motion from a pointer attached to an output stays on that output. Hidden from sandboxed clients. The global being advertised is tested; wire-level injection is not |
| `zwp-text-input-v3` + `zwp-input-method-v2` + `zwp-virtual-keyboard-v1` | IME support | Done — app-side activation verified live; see CHANGELOG for the exact verification bar per sub-protocol. A virtual keyboard (wtype, on-screen keyboards) is an input device: its keys trigger binds like a real keyboard's, with its own keymap swapped in while it types |
| `wp-cursor-shape-v1` | Named-cursor requests (Qt6/GTK4, QuickShell) | Done |
| `zwp-tablet-v2` | Drawing tablet/pen support (tools, pressure, tilt, proximity) | Done via Smithay's convenience module — global, per-device hotplug advertisement, and full axis/proximity/tip/button forwarding live in `tide_core/input/` (`devices.rs`, `tablet.rs`). Verified live nested that the global advertises and a real client's `get_tablet_seat` request completes cleanly with no crash; real tablet hardware to exercise actual `DeviceAdded`/axis/pressure/tilt events has not been available to test |
| `wlr-output-management-unstable-v1` | Runtime output reconfiguration (`wlr-randr`, `kanshi`, `wdisplays`) | Done. Every connected monitor is a head, disabled ones included, and lists every mode its connector reports, with the current and preferred mode marked. Heads carry the monitor's make, model and serial from its EDID (see the `outputs` query), so `kanshi` can match monitors by description. The preferred mode is the one the kernel flags preferred; when it flags none, the mode matching the EDID's preferred timing (its first detailed timing, which EDID 1.3 and older only mark preferred through a feature bit; same size and scan, refresh within 0.5 Hz); when that matches nothing either, the mode TideWM picks automatically (see `output` `mode`). The nested window and virtual outputs list their one current mode. `set_mode`, `set_custom_mode`, position, transform, scale, enable and disable apply as one transaction: `test` checks everything without changing anything, and a failed `apply` puts every output back and replies `failed`. On DRM a custom mode must match a mode the connector reports (size, and refresh within 0.5 Hz, or any refresh for `0`); virtual outputs take any size up to 16384 per edge; the nested window keeps its mode. At least one monitor must stay enabled, virtual outputs are removed with `remove-virtual-output` rather than disabled, and a configuration made before a hotplug or other output change is `cancelled`. Real modesets and hotplug while switching modes are verified on hardware separately |
| `wlr-output-power-management-unstable-v1` | Display on/off (DPMS) | Protocol + render-loop logic done; real CRTC power toggle unverified on hardware |
| `zwlr-gamma-control-manager-v1` | Night-light tools (`wlsunset`, `gammastep`) | Protocol + DRM gamma ioctls done; real color-change unverified on hardware |
| `org.freedesktop.a11y.KeyboardMonitor` (DBus, not a Wayland protocol) | Screen reader (Orca) grabbing/watching keys system-wide | Done, behind the `accessibility` Cargo feature (off by default, `cargo build --features accessibility`) — see CHANGELOG for the verification bar. The monitor keeps working while the session is locking or locked (as on GNOME and KDE), so the screen reader still hears the lock screen; only the screen reader's bus name may use it, so no other DBus client receives lock-screen keys. Control and Alt are never grabbed as bare modifiers, so Ctrl+Alt+F<N> always reaches XKB for VT switching. Only the current owner of the bus name `org.gnome.Orca.KeyboardMonitor` (the running screen reader) may call `GrabKeyboard`, `UngrabKeyboard`, `WatchKeyboard`, `UnwatchKeyboard` and `SetKeyGrabs`, checked on every call; any other caller gets `org.freedesktop.DBus.Error.AccessDenied` ("Only screen readers may use this interface"), as on GNOME and KDE. A client that disconnects or loses that name loses its grabs and watches. While the focused window holds an active keyboard-shortcuts inhibitor (a VM or remote desktop), the monitor neither grabs nor reports keys. Its bus name `org.freedesktop.a11y.Manager` uses the same single-owner queuing as screencast: a second TideWM on the same session bus queues behind the first and takes over only if the first exits |
| `org.gnome.Mutter.ScreenCast` + PipeWire | Monitor/window video streams for `xdg-desktop-portal-gnome`-based setups | Behind the `screencast` Cargo feature. DBus session lifecycle and the PipeWire MemFd/SHM frame path both work, verified end to end on a standalone TTY (udev/DRM) session through real OBS and real Discord (see TECHNICAL_REPORT.md's "Screen sharing" section and CHANGELOG). Streams also offer DMA-BUF in the render GPU's modifiers, allocated through GBM by the stream and rendered into directly, with MemFd as the fallback (see `screencast { }`). The bus names (`org.gnome.Mutter.ScreenCast` and the `org.freedesktop.impl.portal.desktop.tidewm` and `.TideWM` portal names) have one owner per session bus: a second TideWM on the same bus (a nested test session) queues behind the first, logs a warning for each occupied name and takes the names only if the first exits. Start a nested TideWM inside its own `dbus-run-session` to test sharing in it. |
| `org.freedesktop.impl.portal.ScreenCast` (DBus, the real `xdg-desktop-portal` backend interface) | Discord/OBS-style screen sharing | Behind the `screencast` Cargo feature, self-contained (no `xdg-desktop-portal-gnome` needed), with a compositor-owned source picker over monitor/window/virtual-source selection, chooser-supplied regions and several streams per session (`multiple`), interface version 6 (restore tokens `persist_mode`/`restore_data`, `mapping_id`, `pipewire-serial`), reusing the same PipeWire path as the row above. Virtual sources still mirror the selected desktop dimensions rather than creating a headless DRM connector. This is the exact entry point real OBS and Discord went through in the standalone verification above. |
| `org.freedesktop.impl.portal.GlobalShortcuts` (DBus portal backend, version 1) | Discord push-to-talk, OBS hotkeys while another window has focus | Behind the `screencast` Cargo feature, on the same DBus connection and name as the ScreenCast backend. No dialog: a free `preferred_trigger` is bound, anything else waits for a Wave `global-shortcut:` bind. `Activated` on press, `Deactivated` on release. See [Global shortcuts](#global-shortcuts-portal). Checked nested over `busctl`; real Discord and OBS not yet run. |
| `org.freedesktop.impl.portal.Screenshot` (DBus portal backend, version 2) | Flatpak screenshot apps, browser and editor colour pickers | Behind the `screencast` Cargo feature, on the same DBus connection and name as the ScreenCast backend. All outputs to a PNG in the cache directory; `PickColor` reuses `pick-color`. An `interactive` request runs the region drag and returns that rectangle; no other dialog. See [Screenshot portal](#screenshot-portal). Checked nested over `busctl`; a real Flatpak app and browser colour pick not yet run. |

Everything else on the original protocol/rice compatibility list is implemented. Screencasting's remaining loose end is multi-output capture (see the entries above) — the DBus/portal plumbing, PipeWire MemFd frame delivery, and a real portal-mediated client on the standalone udev/DRM backend are all confirmed working end to end.

## Window activation and notification sources

`tidectl focus-window <ID>` activates the exact `window_id` returned by `windows`.
`tidectl focus-app <app_id>` selects the most recently focused matching live
window, including hidden workspaces. Both navigate to the existing owner;
neither transfers a window to a different monitor. The equivalent bind actions
are `focus-window:<ID>` and `focus-app:<app_id>`. `close-app:<app_id>` sends a
graceful close request to every window of that app ID that is mapped in the
compositor's scene right now (a dock's "quit app"); windows on hidden
workspaces and parked tabs can be outside that set, and an app that confirms
before closing handles the request itself. IDs last only for the current
mapping lifetime; a closed/remapped window must be resolved again.

For notification producers, `tidectl --json resolve-window --pid <PID>` walks
from that process to its ancestors and returns the nearest uniquely matching
live window. Optional `--app-id <ID>` and `--window-id <ID>` selectors narrow the
match; selectors can also be used without a PID. PID resolution is best-effort
for terminal applications: shared terminal servers, multiplexers and XWayland
satellites may own several windows. Ambiguity fails with candidate IDs; callers
must supply an exact target rather than focus an arbitrary session. Resolve
while the source process is alive and preserve the returned ID with the
notification. Resolution itself never focuses anything.

Wire requests:

```json
{"request":"resolve-window","pid":12345}
{"request":"focus-window","window_id":42}
{"request":"focus-app","app_id":"org.example.App"}
```

The notification server remains an external shell component. It should invoke
the application-provided action, or its associated exact-window activation
callback, on a user click. Notification arrival alone must not focus a window.
Resolution is a target lookup, not authentication of a notification sender.
Session locks and exclusive layers block activation; standard XDG activation
continues requiring fresh user input for focus.

`xdg-activation-v1` tokens are single-use. A request moves focus when its token is under 10 seconds old and carries a serial that is still fresh. A token with a stale or missing serial only sets the window's urgent hint (what `focus-urgent` jumps to), and a token older than 10 seconds is ignored without even the hint. A token that names a serial from another seat is not created at all.

## Scroll spatial engine

The guide, with examples, is in [TECHNICAL_REPORT.md](TECHNICAL_REPORT.md#scroll-engine). This is the key reference.

`engine = scroll` selects Scroll at startup and on every reload; `tidectl engine scroll` (bind action `engine:scroll`) switches the running session without rewriting config. `classic` and `ocean` work the same way. A live switch lasts until the next reload: any reload (a saved edit or `tidectl reload`) moves the session back to the file's engine, so change the file when the choice should stick. When a switch is refused (see the refusal list under `engine:` in the actions section), a reload shows a toast naming the reason and keeps trying every 250 ms until the block clears, until you switch by hand, or for 60 seconds.

```wave
scroll {
    workspaces = separate
    orientation = horizontal
    tile_proportion = 0.5
    center_focused = never
    always_center_single = false
    preset_widths = [0.333, 0.5, 0.667]
    gesture_distance = 1200
    gesture_invert = false
    float_anchor = screen
    float_rescue = true
    stack = hybrid
    stack_height = 0.5
    stack_min_height = 0.33
    workspace_scroll = true
    workspace_scroll_duration = 220ms
}
```

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `workspaces` | `separate` \| `sections` | `separate` | One strip per workspace, or a monitor's workspaces laid end to end in one strip. |
| `orientation` | `horizontal` \| `vertical` | `horizontal` | Strip direction for every workspace without its own `workspace_rule { orientation }`. |
| `tile_proportion` | float, `0.1`–`1.0` | `0.5` | Share of the usable viewport a new app takes. `1.0` fills it; `0.94` leaves a narrow neighbor peek. |
| `center_focused` | `never` \| `always` \| `on-overflow` | `never` | `always` centers every revealed column, including the first, last and only one; `on-overflow` centers only a column that isn't fully visible; `never` moves only as far as needed. `true`/`false` mean `always`/`never`. |
| `always_center_single` | bool | `false` | Keep a workspace's only column centered whatever `center_focused` says. |
| `preset_heights` | list of 1–16 shares, `0.1`–`1.0` | `[0.333, 0.5, 0.667]` | Shares of a column's height `switch-preset-height` steps through. |
| `preset_widths` | list of 1–16 widths, `0.1`–`1.0` | `[0.333, 0.5, 0.667]` | Widths `switch-preset-width` steps through, narrowest first after the widest. |
| `gesture_distance` | positive float | `1200` | Touchpad travel per viewport. A sensitivity, not a monitor width. |
| `gesture_invert` | bool | `false` | Reverse the direction a `workspace_swipe_fingers` swipe pans the strip. |
| `float_anchor` | `screen` \| `strip` | `screen` | `screen` keeps floating windows fixed on the monitor while the strip scrolls under them. `strip` keeps each floating window at its place on the strip, so it scrolls away with the columns and comes back when you scroll back; it may sit off-screen along the strip and is drawn only on its own monitor. Pinned windows and scratchpads always stay on screen. `toggle-float-anchor` flips it until the next reload. |
| `float_rescue` | bool | `true` | With `float_anchor = strip`: when the columns around a floating window close and the strip can no longer scroll to it, move it onto the screen at the nearest edge. `false` leaves it where it was, off-screen. Keyboard focus, Alt+Tab, `focus-window` and notification activation on an off-screen strip floater scroll the strip just far enough to show it; pointer focus never does. |
| `stack` | `fit` \| `scroll` \| `hybrid` | `hybrid` | How a column's windows share the vertical axis. `fit` divides the height evenly (the column always fits); `scroll` gives every window `stack_height` of the column and lets it overflow; `hybrid` divides while each window keeps at least `stack_min_height`, then scrolls. Horizontal Scroll only. |
| `stack_height` | float, `0.1`–`1.0` | `0.5` | Share of the column area each window takes in `stack = scroll`. One window still fills the column. |
| `stack_min_height` | float, `0.1`–`1.0` | `0.33` | Minimum share kept by `stack = hybrid` before the column starts scrolling. |
| `workspace_scroll` | bool | `true` | Animate `workspace-up`/`workspace-down` as a vertical camera slide: the outgoing workspace stays live while the incoming one scrolls in from below/above. Columns keep their horizontal strip, so the two axes work together. Requires `workspaces = separate`; `false` switches instantly. |
| `workspace_scroll_duration` | duration, 1–10000ms | `220ms` | Vertical workspace-slide length. |
| `pages` | bool | `false` | Paged strip: every column is a page holding at most 2 windows, which sit side by side along the strip (top/bottom in a vertical strip) and fill it; the view always shows whole pages. See [Pages](#scroll-pages). |

With `workspace_scroll`, `workspace-down`/`workspace-up` slide vertically to the next/previous numbered workspace on the focused output. The logical switch happens at once (the bar and focus follow it), the outgoing workspace is rendered as a live preview during the slide, and pinned windows stay on screen. This is the vertical counterpart of the strip's horizontal camera; `workspaces = sections` keeps the single-strip section jump instead. Scratchpad workspaces and Ocean do not participate.

`stack` is a separate vertical camera **inside a column**. With `hybrid` (the default), a column divides its height while every window keeps at least 33%; once a fourth window would drop below that, the windows keep the readable minimum and the column becomes taller than the screen. Focusing a window (`focus-up`/`focus-down`) reveals it, `scroll-up`/`scroll-down` pans half a viewport, and `Super+wheel` up/down pans continuously over the column under the pointer (a mouse notch is a quarter of the visible column, a touchpad delta is continuous). Horizontal focus stays on `Super+←`/`→`; the vertical stack camera never switches workspaces, and the workspace slide above stays independent. `stack = fit` restores the old always-fits behavior; `stack = scroll` gives every window 50% of the column by default. `Super+Ctrl+↑`/`↓` resizes the focused window's height.

Spacing follows `gaps`. A column holds one window or several stacked ones. Along the strip, `focus-*` moves between columns (landing on the window last focused there), `swap-*` moves the whole column and `resize-*` changes the column width; across the strip, they move focus, reorder and resize inside the column. `consume-or-expel-left/right`, `consume-into-column` and `expel-from-column` edit columns (see [Action strings](#action-strings)). New windows open as a column after the focused column. Modifier+right-drag on a Scroll tile resizes its column along the strip and, in a shared column, the window across it. A modifier+left-drag drop lands by zone of the tile under the pointer: the outer quarters along the strip insert a new column before/after it, the outer quarters across it insert into its column above/below it, and the middle swaps. While dragging, a bar (or the whole tile, for a swap) previews the landing spot in the `snap` preview color and opacity. `scroll-left/right` slides the strip half a viewport; `scroll-up/down` pans the vertical stack half a viewport in horizontal Scroll (a no-op with `stack = fit`). No binds are added automatically. Pointer focus (hover, click, touch, tablet) never moves the strip; keyboard focus, `focus-window`/`focus-app` and notification activation reveal the target. A new window that slid the strip leaves no trace when it goes: closing it, or moving it out of the strip, before you scroll or focus anything else returns the strip to the view it had before the window opened.

<a id="scroll-pages"></a>**Pages.** With `pages = true` the strip is a row of pages. A page is a column, as wide as any Scroll column (`tile_proportion`, `preset_widths` and the column-width actions apply; `tile_proportion = 1.0` makes every page exactly one screen), holding one or two windows split along the strip: side by side in a horizontal strip, top and bottom in a vertical one. One window fills its page. With a width below 1.0 and `center_focused`, the page in view is centered and its neighbors peek in at the sides. A new window always opens as a new page after the focused one; closing one of two windows lets the other fill the page; nothing ever moves between pages by itself. The view always shows whole pages, placed by the usual `center_focused` setting, so moving focus between the two windows of a page never moves it; a view left between pages (an older remembered view, a strip-floater reveal) settles on the nearest page, while a touchpad swipe pans freely and settles when released. `scroll-left/right` (`scroll-up/down` in a vertical strip) flips to the previous/next page. Along the strip, `focus-*` steps through a page's windows and then to the nearest window of the neighbor page; `swap-*` swaps the two windows of a page, takes a window out of its page at the edge into a new page on that side, joins a neighbor page that has room, or trades places with a full one. `resize-*` along the strip and modifier+right-drag move the divider, and `set-window-height` sets the window's share of the page; every window keeps at least 20%. Across the strip these do nothing. `consume-or-expel-*` and `consume-into-column` refuse to put a third window on a page. A modifier+left-drag drop on the strip-direction quarters of a window joins its page beside it (or lands as a new page next to a full one), the cross-direction quarters drop a new page before/after it, and the middle swaps. A column that already holds more than two windows when pages are turned on shows them all side by side until they are moved out; turning pages off stacks a page's windows again.

In Scroll mode each `outputs` entry has a `scroll` object with `offset`, `orientation` and `workspaces`; with centering on, `offset` can be negative. `orientation` is the direction of the output's active workspace, so it follows `workspace_rule { orientation }`. Each `workspaces` entry also carries `scroll_orientation` (`horizontal` or `vertical`, `null` outside Scroll).


## Ebb

Ebb watches TideWM’s resource use, reports suspicious growth and frees only
rebuildable caches that are out of view. It never closes apps and never evicts
live client buffers, close snapshots or anything you can see. Resource owners
still clean up on destruction; Ebb is the safety net for caches that outlive
their usefulness.

```wave
# New configs get this as an included ebb.wave; existing ones can add it with
# `tidectl ebb init`.
ebb {
    mode = low                 # off | low | balanced | aggressive
    check_every = 60s           # clamped to 10s–10m, with a warning
    # ram_cap = 400MB
    # cache_cap = 256MiB
    # vram_cap = 512MiB
}
ebb_advanced {
    light_after = 5m
    away_after = 15m
    leak_window = 60m
    toast = true
    # pass_budget = 1ms         # clamped to 1–10ms
}
```

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `ebb { mode }` | `off` \| `low` \| `balanced` \| `aggressive` | `low` | How eager maintenance is; see below. `off` keeps monitoring but disables every trim. |
| `ebb { check_every }` | duration, `10s`-`10m` | `60s` | Sampling interval. An out-of-range value is clamped with a warning. |
| `ebb { ram_cap }`, `ebb { cache_cap }`, `ebb { vram_cap }` | size, for example `400MB` or `256MiB` | unset | Soft caps that gate trimming; not enforced limits. `vram_cap` uses TideWM's texture estimate. |
| `ebb_advanced { light_after }` | duration, `10s`-`24h` | `5m` | Idle time before a light pass may run at all. |
| `ebb_advanced { away_after }` | duration, `10s`-`24h` | `15m` | What counts as "away" when nothing else says so. |
| `ebb_advanced { pass_budget }` | duration, `1ms`-`10ms` | `1ms` | Time bound for one cache pass. |
| `ebb_advanced { leak_window }` | duration, `10m`-`24h` | `60m` | Window used for steady-growth findings. |
| `ebb_advanced { toast }` | bool | `true` | Show a popup for a finding, at most once per day per finding. |

`mode` sets how eager maintenance is. `off` keeps monitoring and reporting but
disables every trim. `low` (default) waits 30 minutes hidden before a light pass
and uses a three-hour deep interval while away; `balanced` uses 10 minutes and
one hour; `aggressive` uses two minutes and 30 minutes. `light_after` is the
idle delay before a light pass may run at all, `away_after` defines “away” when
nothing else does, and `pass_budget` bounds a cache pass. Passes run from the
backend’s maintenance tick, never inside a frame, IPC reply, grab, structural
animation, camera movement or active capture consumer.

Passes evict only TideWM-owned, rebuildable captures: window and layer backdrop
textures, layer dim buffers, cached depth schematics, unused custom-shader stage
targets and blank buffers for outputs that no longer exist. Windows currently
rendered on any output, every mapped layer surface, pinned windows and
fullscreen windows are protected; when visibility cannot be determined, every
cache is protected. Light passes respect a hidden delay per `mode`; deep passes
also shrink maps that are at least four times larger than needed. Close
snapshots, client buffers and live frames are never touched. An evicted cache
rebuilds on the next frame that needs it.

`tidectl ebb init` creates `ebb.wave` next to the main config and adds
`include "ebb.wave"`, backing up the main file first. It preserves symlinks and
permissions, never overwrites an existing `ebb.wave`, and refuses to add the
include when the main file already has inline `ebb { }` settings that the
included defaults could shadow. `tidectl ebb run [--deep]` queues a pass; the
backend runs it on its next maintenance tick, and `tidectl ebb stats` shows the
result. Manual passes share the same cooldown as automatic ones, so a burst of
requests coalesces into one pass.

`tidectl ebb stats` prints a short summary. `tidectl ebb stats --json` includes
the latest sample, history, findings, effective settings, cache-pass counters
and the pressure source. The IPC requests are `{"request":"ebb-stats"}` and
`{"request":"ebb-run","deep":false}`. Subscribe to channel `ebb` for
`ebb-warning` and `ebb-pressure`; Wave handlers may use `on "ebb-warning"` and
`on "ebb-pressure"`. Notifications are
limited to once per day per finding; an existing error panel or toast takes
precedence. No history is written to disk. History keeps 1,440 recent samples
(24 hours at the default interval, four hours at 10 seconds), plus up to 168
older hourly aggregates. A relog clears it.

Samples contain PSS, open files, TideWM’s texture estimate, system available
memory and system PSI `some avg10` when readable. Missing signals are `null`.
The estimate shares `tidectl perf`’s accounting: client buffers, driver pools
and some decoration/capture allocations are outside its scope. Per-process
VRAM remains unknown; `vram_cap` uses this texture estimate, explicitly reported
in stats. Neither the estimate nor PSS is a hard process-memory limit.

Checks prefer quiet moments. Continuous decorative animation may defer one
check interval, then sampling proceeds outside rendering. An active grab still
postpones it. The two costly reads of a sample, PSS from
`/proc/self/smaps_rollup` and the open-file count, run on one small thread
that sleeps between samples and hands the numbers back to the main loop; if
that thread cannot start, they run inline as before. A sample that keeps the
main loop busy for over 2 ms is reported for investigation. No systemd service
is required, and `tidectl ebb stats --json` shows where the reads ran and how
long they took under `kernel_reads`.

Steady-growth findings need at least six samples across `leak_window`, at least
80% nondecreasing steps and an hourly increase of at least 8 MiB (PSS/textures)
or 16 file descriptors. Away-growth checks cover at least 10 minutes of the same
away period (locked, all outputs off, or idle past `away_after`), or the configured
window if shorter. Gaps over 20 minutes, changed window counts and missing data
invalidate a trend. These are investigation signals, not proof of a leak or
attribution to a client. Very long configured windows need enough recent history.

On glibc, after native renderer-cache maintenance and at least `light_after`
without input, Ebb can call `malloc_trim(0)` to release already-free allocator
pages. It skips animation and grabs, and runs at most once per larger of
`light_after` and `check_every`. `off` disables Ebb trimming but keeps monitoring.
musl skips this operation. Stats record calls, calls that released pages and the
last duration; they do not claim a number of bytes saved. The libc call is
synchronous and cannot be interrupted at `pass_budget`.

On Linux, `balanced` and `aggressive` also watch the kernel’s memory-pressure
interface (`/proc/pressure/memory`, or this cgroup’s `memory.pressure`) and queue
a light pass when the kernel reports pressure. No polling thread, systemd
service or vendor tool is involved. When PSI is unavailable, Ebb falls back to
the sampled system-availability check.

With any cap configured, heap and cache trimming wait until a measured cap is
crossed. The gate stays active until that signal reaches 90% of the cap. If a
pass finds nothing releasable while over a cap, Ebb stops retrying until caps
clear or change and reports that finding. Caps never permit freeing visible or
client resources, and they are soft gates rather than enforced memory limits.

**Who holds what.** `tidectl ebb stats` ends with one line per app (and per
layer-shell namespace): the rebuildable caches TideWM holds for its surfaces,
an estimate of the buffers it currently has attached (4 bytes per pixel; the
app owns those, and its buffer pools and unmapped surfaces are not counted),
and the app's own memory. At most 32 apps are listed, largest first. The app's
memory (`client_pss_bytes`) is read by `tidectl` from `/proc/<pid>/smaps_rollup`
and is `null` when unreadable; a raw `ebb-stats` IPC reply does not contain it.
X11 apps share one process (xwayland-satellite), so they show the same number.

**Memory pressure for shells.** When the kernel reports memory pressure (or,
without PSI, when available memory drops below 10% of the total), TideWM sends
`ebb-pressure` on the `ebb` channel with `source`, `system_available_bytes` and
`pressure_some_avg10`. It is sent at most once per minute and in every `mode`,
including `off` and `low`; it never fires just because the session is idle. A
shell or widget can drop its own caches when it arrives. Apps can also watch
`/proc/pressure/memory` themselves; TideWM does not need to be in the path.

**Watchdog.** Each sample also records how many frames were drawn, how many of
them had nothing to draw, and what pointer motion cost. Two findings come from
it, reported like the others and never acted on: `idle-redraw` (20 or more
frames per second for a whole sample period with at least 90% of them empty)
and `pointer-cost` (600 or more pointer events averaging 300 µs or more).

## NVIDIA memory profile

TideWM packages include a process-specific NVIDIA OpenGL profile setting
`GLVidHeapReuseRatio = 0`, which limits the driver's pool of freed video memory.
It is optional, ignored by other drivers, and independent of Ebb. It does not
free live client buffers, enforce Ebb caps or fix RAM growth.

`tidectl doctor` checks its installation when the selected compositor has
proprietary NVIDIA OpenGL libraries mapped. It does not infer driver use from
other GPUs on a hybrid machine. A missing profile produces an advisory warning;
customized files and explicit application-profile disabling are skipped.
The check verifies the bundled data, not effective driver settings or arbitrary
custom NVIDIA profiles. See [packaging setup and rollback](packaging/README.md#nvidia-profile).
Changes take effect after logging out/back into TideWM.

Packaged installs place the profile at `/etc/nvidia/nvidia-application-profiles-rc.d/50-tidewm.json` with a copy under `/usr/share/tidewm/nvidia/`. `install.sh` copies it to `/usr/local/share/tidewm/nvidia/` and installs the `/etc` file only when nothing is there yet. The packaging README lists the paths for each distribution.
