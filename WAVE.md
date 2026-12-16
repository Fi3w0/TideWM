# Wave

**Make waves with Lua.**

Wave is TideWM's config format: declarative data on the surface, Lua underneath. This guide covers the language itself. For every TideWM config key, action, and IPC request, use [tidewm.fiwlabs.dev](https://tidewm.fiwlabs.dev) (which also has a live Wave sandbox) or [DOCUMENTATION.md](DOCUMENTATION.md).

> [!NOTE]
> Outside TideWM, the standalone, tool-agnostic version of this format is **[Scorium](https://github.com/Scorium-lang/scorium-rs)**. TideWM's bundled Wave implementation and `wavefmt` stay GPL-3.0-or-later with TideWM; standalone Scorium has its own license. See [LICENSING.md](LICENSING.md#wave-and-standalone-scorium).

## Why Wave

Every Wave file has two layers:

- **Surface (data):** `name { }` blocks group settings and `key = value` leaves set them. It reads like a regular config file.
- **Underneath (Lua):** Every value can be an expression, and `if`, `for`, `fn`, `on`, and `script { }` are first-class when you need logic.

```wave
theme {
    primary = #8EDDFF
    deep    = primary.darken(0.35)
}

border {
    width       = 2
    active_from = theme.primary
    active_to   = theme.deep
}
```

| Compared to | Why Wave is different |
| --- | --- |
| **Pure Lua** | Stays readable as a config file; you only drop into code when you want to |
| **YAML** | Braces instead of indentation, explicit types, loud errors on unknown keys |
| **TOML** | Clean nested blocks instead of dotted-key soup |
| **KDL** | Less quoting friction, plus real expressions and typed values |

## Syntax basics

Every line is one of three things:

1. **Block:** `name { ... }` (optionally with a header, like `output eDP-1 { ... }`). Blocks nest.
2. **Leaf:** `key = value`. One setting, one typed value.
3. **Statement:** `if`, `for`, `fn`, `include`, `bind`, `on`, `script`.

Comments start with `#` (unless it starts a `#RRGGBB` color literal), `--`, or `--[[ ... ]]`.

### Typed values

```wave
gaps          = 8                                                # number
water_effects = true                                             # bool (only true / false)
terminal      = "kitty"                                          # quoted string (literal)
color         = #8EDDFF                                          # color (.darken / .lighten / .alpha)
duration      = 600ms                                            # duration (ms, s, m; bare number = ms)
limit         = 256MiB                                           # memory size (B/KB/MB/GB or KiB/MiB/GiB)
spawn         = [waybar, "sh -c 'exec swaybg -i ~/wall.png'"]    # list
```

- **Bare tokens** without spaces are strings (`SUPER+Return`, `spawn:kitty`, `off`). Quote anything with spaces, commas, `;`, or braces (`"spawn:kitty --class term"`).
- **Expressions** need spaces around operators: `8 * scale` computes, `SUPER+Return` stays a string.
- **Colors, durations, and sizes** support arithmetic: `primary.darken(0.35)`, `600ms * 2`, `1GB + 500MB`.
- **Section globals:** A block exposes its fields as a Lua table (`theme.primary`), and sibling fields resolve inside the same block (`deep = primary.darken(0.35)`).

### Inline blocks & `wavefmt`

Short blocks can be written on one line, with entries separated by whitespace or `;`:

```wave
border { width = 2 }
rule { app_id = kitty max_fps = 30 }
output eDP-1 { scale = 2 mode = 1920x1080 }
input { repeat_rate = 25; touchpad { tap_to_click = true } }
```

- A nested block right after a leaf needs a `;` before it.
- Statements (`if`, `for`, `bind`, `fn`, `on`, `script`) require multi-line blocks.
- Comments must come after the closing `}` (`border { width = 2 } # note`).
- `wavefmt` expands inline blocks to the canonical multi-line format (empty `name { }` stays on one line).

## Variables, loops, and functions

Wave uses one marker per role:

- **`@name = value`** defines a variable (only on definition lines).
- **`$name`** interpolates it inside bare strings.
- **Plain `name`** is used in expressions (`gaps = 8 * extra`).
- **Quoted strings are literal:** `"$HOME"` is never expanded, so shell env vars never collide with Wave variables. An undefined bare `$name` is a compile error.

```wave
@mod = SUPER
@terminal = wave(kitty, alacritty, foot)    # first installed command, last as fallback

bind $mod+Return { spawn:$terminal }

if tide.gpu.vendor == "nvidia" then
    allow_tearing = false
end

for i = 1, 9 do
    bind $mod+$i { workspace:$i }
end

fn media(key, app) {
    bind $mod+$key { spawn:$app }
}
media(comma, spotify)
```

- `include "path.wave"` splits configs across files (supports relative paths, `~/`, and symlinks; variables are shared across includes and hot reload watches the whole include graph).
- `script { ... }` passes raw Lua through untouched when you need full Lua syntax.

## Binds

Keybinds, pointer binds, and wheel binds all use `bind <combo> { <action> }` (which desugars to the same `bind(...)` call as `script { }` and `tidectl action`). Quote actions that contain spaces, commas, or flags.

```wave
bind $mod+Q { close-window }
bind $mod+Q:hold { quit }
bind $mod+P:hold=800 { spawn:wlogout }
bind XF86AudioRaiseVolume:locked:repeat { "spawn:wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%+" }
bind Alt_L:release { "spawn:my-switcher commit" }
bind $mod+P:cooldown=1000 { spawn:wlogout }

# Pointer and wheel binds (require at least one modifier, top-level only)
bind $mod+BTN_MIDDLE { toggle-floating }           # :click (default)
bind $mod+BTN_SIDE:drag { begin-move }             # :drag (begin-move / begin-resize)
bind $mod+WheelUp { workspace-up }
bind $mod+WheelDown:cooldown=150 { workspace-down }
```

| Flag | Applies to | Behavior |
| --- | --- | --- |
| `:hold` / `:hold=<ms>` | Keys | Fires after holding (`input { hold_delay }`, default `400` ms; `100`–`5000`). Coexists with tap binds. |
| `:release` | Keys, Pointer | Fires on release instead of press. Cannot combine with `:hold` or `:repeat`. |
| `:locked` | Keys, Wheel | Also runs while the session is locked (off by default). Cannot combine with `:hold`. |
| `:repeat` | Keys | Repeats using `input { repeat_delay, repeat_rate }`. Cannot combine with `:hold` or `:release`. |
| `:cooldown=<ms>` | Keys, Wheel | Rate-limits fires (`1`–`10000` ms). Useful for touchpad wheel binds. |
| `:click` / `:drag` | Pointer (`BTN_*`) | Click vs drag past `input { bind_drag_threshold }` px (default `8`). |

### Window scopes

Prefix any window action with `on <criteria>:` to target matching windows instead of the focused one (same grammar as `tidectl`):

```wave
bind $mod+Shift+F { "on app=firefox: close-window" }
bind $mod+M { "on app=mpv: focus-window" }
bind $mod+Shift+K { "on app=kitty focused=no: close-window" }
bind $mod+X { "on title='Inbox: Mail': move-to-workspace:9" }
```

Supported criteria: `id`, `app`, `app_regex`, `title`, `title_regex`, `tag`, `pid`, `output`, `workspace`, and boolean flags `focused`, `urgent`, `floating`, `tiled`, `xwayland`, plus `pick=recent`. Full reference in [DOCUMENTATION.md](DOCUMENTATION.md).

## Events, timers, and live eval

Wave configs can react to compositor events (the same stream as `tidectl subscribe`) and schedule timers:

```wave
@settle = 2s

on "window-opened" {
    local id = tide.after(settle, function() action("focus-left") end)
    -- tide.cancel(id) stops it before it fires
}

script {
    tide.every(30000, function() spawn("refresh-bar") end)
}
```

- **`tide` query table:** Exposes live facts (`tide.backend`, `tide.gpu.vendor`, `tide.outputs`, `tide.workspace`, etc.). Inspect it live with `tidectl eval "tide"`.
- **`tide.after(delay, fn)` / `tide.every(interval, fn)`:** Takes milliseconds or a duration variable (`0`–`24h` for `after`, `16ms`–`24h` for `every`). Max 64 active timers; repeating timers stop after 3 consecutive errors; config reload resets timers.
- **Handler powers:** `spawn(cmd)` and `action(str)` queue actions on the compositor thread through the same path as binds and `tidectl`.

## Safety, hot reload, and limits

- **Safe hot reload:** Changes diff against the running config. Unknown keys, typos (with spelling hints), and syntax errors show `file:line` in the config panel and `tidectl diagnostics` while the last good config keeps running.
- **Clamped ranges:** Out-of-range numeric settings (such as `gaps` outside `-64`..`256`) are clamped to the nearest bound with a warning instead of failing silently.
- **Sandboxed Lua:** No `io`, `os`, `loadfile`, `dofile`, or `string.dump`. Config evaluation stays deterministic so hot reload diffs cleanly; external commands go through `spawn`.
- **Bounded execution:** Chunks, handlers, timers, and `tidectl eval` run with instruction/time budgets, a 256 MiB Lua heap cap (configurable via `lua_memory_limit`, `1MiB`–`4GiB`), bounded includes, max 256 queued actions per handler, and a bounded string pattern matcher (1,000,000 step limit, 256 KiB string / 256 B pattern / 4 MiB output caps).

<details>
<summary><b>Desugaring contract (for implementers)</b></summary>

Every surface construct maps to one Lua construct over a small host registration API:

| Surface | Emitted Lua | Host behavior |
| --- | --- | --- |
| `key = value` | `_leaf("key", value)` | Records an assignment entry |
| `@name = value` | `_vardef("name", value)` | Records variable and sets Lua global `name` |
| `name [hdr] { }` | `_block("name", "hdr", function() ... end)` | Captures nested entries; exposes headerless block as section table `name` |
| `bind X { a, b }` | `bind("X", {"a", "b"})` | Registers one bind per action |
| `include "path"` | `include("path")` | Resolves and watches include graph |
| `wave(a, b)` / `$wave(a, b)` | `wave("a", "b")` | First installed command, last-candidate fallback |
| `fn name(args) { }` | `local function name(args) ... end` | Params available for `$param` interpolation |
| `if` / `for` / `while` / ... | Passed through verbatim | Surface lines inside bodies are transpiled |
| `script { }` | Body passed through raw | No transpilation or comment stripping |
| `on "event" { }` | `_on("event", "function() ... end", ordinal)` | Compiles handler on session Lua under `_handlers[event]` |

**Value rule:** If the trimmed value contains whitespace, `(`, or `[`, it parses as a Lua expression; otherwise it is a single token (number, bool, `#RRGGBB[AA]` color, duration, memory size, or bare string). Lists `[a, b]` emit as Lua table constructors.

**Dispatch order** (after stripping comments): `}` / block opener / inline block → reserved keywords (`bind`, `include`, `fn`, `script`, `on`, Lua keywords) → `@name = value` → `key = value` → call expression `name(...)` (bare non-call words are compile errors).

</details>
