# Wave

**Make waves with Lua.**

Wave is a config format that is data on the surface and Lua underneath. This file explains what that means, why it exists, and where it has rough edges. It is not a reference manual: the exhaustive key-by-key reference lives in `DOCUMENTATION.md`. Read this first, reach for that when you need a key.

Wave is TideWM's config format.

The name "Wave" was already taken by another language, so the standalone, tool-agnostic version of this format is **[Scorium](https://github.com/Scorium-lang/scorium-rs)**: same grammar, its own parser crate, embeddable in any project that uses YAML or JSON today. TideWM keeps calling its config format Wave; outside TideWM it is Scorium.

TideWM's bundled Wave implementation and `wavefmt` remain GPL-licensed with
TideWM. Standalone Scorium has its own [custom source-available
license](https://github.com/Scorium-lang/scorium-rs/blob/main/LICENSE); those
terms do not change the license of this bundled implementation or of users'
configuration files. See [LICENSING.md](LICENSING.md#wave-and-standalone-scorium).

## What Wave is

Every Wave file has two layers.

The surface is data. `name { }` nodes group settings, `key = value` leaves set them, and the file reads the way a Hyprland or sway config reads:

```wave
border {
    width = 2
}
```

The inside is Lua. Every value is an expression, and statements are first-class: conditionals, loops, functions, and a `script { }` block when you want the full language.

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

A beginner's config never needs to know the second layer exists. A power user's config never needs to fight it.

## Why not just Lua

Hyprland moved its config to Lua in 0.55. The power is real, and so is the cost: a config that is all code reads as code, and newcomers who never asked to write a program now have to. The reaction to that switch shows both sides: long-time users love it, newcomers are the ones who suffer.

Wave takes the middle road. The surface stays declarative, so a config still reads like a config, and Lua is the engine under it, so the power is always one level down. You escalate to code when you need it, never because the format forces you to.

## Why not YAML, TOML, or KDL

Each one has a documented complaint against it, and those complaints are what matter in practice:

- **YAML** has three sins: meaningful indentation, implicit typing, and silent failures. All three are gone in Wave. Blocks use braces, values are explicit, and unknown keys are loud errors.
- **TOML** cannot nest comfortably. Configs that grow past a few sections turn into arrays-of-tables and dotted-key soup.
- **KDL** is picky about quoting, and its space-separated leaves make it hard to tell a setting from an argument without knowing the schema.

None of the three can compute. Wave can, because it is Lua underneath.

## How a Wave file works

### The three kinds of lines

1. A **node** opener: `name {` ... `}`. Groups settings. Nodes nest.
2. A **leaf**: `key = value`. One setting, one typed value.
3. A **statement**: `if`, `for`, `fn`, `include`, `on`, `script`.

That is the whole grammar. There is no "rest of the line is the value" rule, so nothing multi-piece can ever hide on one line. A node may also be written on one line (`border { width = 2 }`); see [Inline blocks](#inline-blocks).

### Values

Values are typed:

```wave
gaps          = 8                   # number (-64 to 256; outside that it is clamped with a warning)
water_effects = true                # bool
terminal      = "kitty"             # quoted string
color         = #8EDDFF             # color literal
duration      = 600ms               # duration literal (ms, s, m)
spawn         = [waybar, "sh -c 'exec swaybg -i ~/wallpaper.png'"]   # list
```

A bare token without spaces is a string, KDL-style: `SUPER+Return`, `spawn:kitty`, `water-drop`. Operators need spaces around them: `8 * scale` computes, `SUPER+Return` does not. Keys that take a number or a word say so in [DOCUMENTATION.md](DOCUMENTATION.md); for example `rule { max_fps = 30 }` caps a window's frame callbacks, and the bare word in `rule { max_fps = off }` cancels a cap an earlier rule set (it is a string, not a bool: only `true` and `false` are bools). `rule { is_cast_target = true opacity = 0.6 }` restyles a window while a screen share is capturing it. `bind $mod+F9 { "screencast-target 1 window focused" }` points screencast 1 at the focused window.

### Blocks and comments

A block is written over several lines, or on one line when it is short (see [Inline blocks](#inline-blocks)). `#` starts a comment, unless it starts a color literal. `--` and `--[[ ]]` also work, for people coming from Lua.

### Inline blocks

A block may be written on one line. It parses exactly like its multi-line form, and `wavefmt` rewrites it to that form.

```wave
border { width = 2 }
overview { live = true clip = true }
overview { live = true; clip = true }
rule { app_id = kitty max_fps = 30 }
output eDP-1 { scale = 2 mode = 1920x1080 }
output HDMI-A-2 { mirror = DP-4 }
input { touchpad { tap_to_click = true } }
input { repeat_rate = 25; touchpad { tap_to_click = true } }
```

The rules:

- **Separators.** Entries inside the braces are separated by whitespace or by `;`. A new entry starts at a `;`, at the `}` that ends a nested block, and in front of any bare `key =`, so `app_id = kitty max_fps = 30` is two leaves. A trailing `;` is allowed. Commas are not separators (they stay inside lists and calls). A value that must hold ` word=` unquoted, a `;`, or a brace needs quotes: `title = "a; b {c}"`.
- **Nesting.** Inline blocks nest: `input { touchpad { tap_to_click = true } }`. A nested block that comes right after a leaf needs a `;` in front of it (`input { repeat_rate = 25; touchpad { ... } }`), because `25 touchpad` could be one expression. After another block, or first, no separator is needed.
- **One block per line.** After the closing `}` only a comment may follow (a lone `;` is ignored). A block that opens with `{` on the line must close on the same line. A line such as `border { width = 2` is an error that says the block never closes; to span lines, end the opener line with `{` and put the entries below it. A stray `}` is an error at its own line.
- **What may be inside.** Leaves, `@name = value` definitions, calls, and nested blocks. Statements (`if`, `for`, `bind`, `fn`, `on`, `script`, ...) are an error inside an inline block: use the multi-line form. `script { }` bodies are raw Lua and are never expanded.
- **Strings.** Quoted strings may hold `{`, `}`, `#`, and `;`; none of them end an entry, a block, or the line.
- **Comments.** A comment ends the line, so it must come after the closing `}`: `border { width = 2 } # note`. A comment inside the braces swallows the `}` and is reported as an unclosed block. A color such as `#8EDDFF` is still a color when followed by `;`, `}`, whitespace, `,`, `]` or `)`.
- **Headers and match keys.** The header sits before the brace as in the multi-line form: `output eDP-1 { ... }`, `workspace "two words" { ... }`. Match keys are ordinary leaves: `rule { app_id = kitty max_fps = 30 }`.
- **Line numbers.** Errors and warnings from anywhere inside an inline block point at the line the block is on.
- **`wavefmt`.** Non-empty inline blocks expand to the canonical multi-line form, one entry per line, nested blocks expanded the same way; a trailing comment moves to the opening line (`border { # note`). An empty `name { }` stays on one line. A line that cannot be read as an inline block is left untouched for the parser to report.

### Variables

Wave separates the two roles a variable can play, with one marker each:

- **`@name = value` defines** a variable. `@` appears only on definition lines, never anywhere else.
- **`$name` references** it inside a bare string. `$` appears only in strings, never on a definition line.
- **Expressions use the plain name**: `gaps = 8 * extra`. The `$` and `@` markers are both errors in expressions, with a message pointing at the identifier form.

```wave
@mod = SUPER
@terminal = wave(kitty, alacritty, foot)

bind $mod+Return { spawn:$terminal }
```

A statically known definition (`@mod = SUPER`) substitutes its literal text into strings. A runtime definition (`@terminal = wave(...)`) splices through a concatenation, which is why `$terminal` works anywhere after its line.

**Quoted strings are literal.** No substitution, no `$` processing: `"$HOME"` in a spawn command is verbatim text, and an env var can never collide with a config variable. An unquoted `$name` that is not defined is a loud compile error telling you to define it (`@name = value`) or quote it.

Variables live in one shared environment, so a variable defined in an included file is visible to the includer and back. Loop variables and `fn` parameters are referenced the same way in strings: `$i`, `$key`, `$app`.

```wave
@mod = SUPER

for i = 1, 9 do
    bind $mod+$i { workspace:$i }
end

fn media(key, app) {
    bind $mod+$key { spawn:$app }
}
media(comma, spotify)
```

### Lua statements

```wave
@mod = SUPER

allow_tearing = true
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

`script { }` is raw Lua for the cases where the sugar does not go deep enough.

### One registry, two surfaces

Keybinds are the example that ties it together. The node form:

```wave
@mod = SUPER
bind $mod+Q { close-window }
```

desugars to the same registration the function form uses:

```wave
script {
    bind("SUPER+Q", "close-window")
}
```

Same function, same semantics, one registry. A raw `script { }` body is not expanded, so `bind` there takes a resolved combo string (`SUPER+Q`), not `$mod`; Lua can build that string itself. The node form is sugar, not a second mechanism, the same way TideWM's IPC socket is the keybind mechanism reachable over a socket, not a second dispatch.

### Hold keybinds

Append `:hold` or `:hold=<ms>` to a combo string to run an action only after the chord stays held for the threshold (case-insensitive keyword, integer milliseconds from `100` to `5000`, no spaces). `:hold` uses `input { hold_delay }` (default `400` ms). Tap and hold binds on the same combo have distinct keys so they coexist at the top level and inside `mode <name> { }` blocks:

```wave
input {
    hold_delay = 400
}

bind $mod+Q { close-window }
bind $mod+Q:hold { quit }
bind $mod+P:hold=800 { spawn:wlogout }
```

An unknown suffix or out-of-range delay pushes a config warning and skips that bind.

### Key bind flags: release, locked, repeat, cooldown

Key combos take more flags after the `:`, one per colon, in any order (case-insensitive). They stack with each other, and the same combo can carry a press bind and a release bind side by side:

```wave
-- Alt+Tab for a switcher: show it on press, commit when Alt comes up.
bind Alt+Tab { "spawn:my-switcher show" }
bind Alt_L:release { "spawn:my-switcher commit" }
bind Alt_R:release { "spawn:my-switcher commit" }

-- Volume keys that also work on the lock screen, repeating while held.
bind XF86AudioRaiseVolume:locked:repeat { "spawn:wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%+" }

-- No more than one run per second, however fast the key is hit.
bind $mod+P:cooldown=1000 { spawn:wlogout }
```

- `:release`: fires when the key comes up instead of when it goes down. The press arms it (the chord's modifiers must be exactly held then) and is swallowed, so a client sees neither half. The release fires even if a modifier was let go first. A modifier key as the trigger (`Alt_L:release`, `Super_L:release`) arms whatever else is held (Shift held before Alt+Tab still commits); name extra modifiers to require them (`Super+Alt_L:release`). Its press and release still reach clients, since they need the modifier state. A press bind on the same combo is independent. Cannot combine with `:hold` or `:repeat`.
- `:locked`: also fires while the session is locked (a lock screen is up). Off by default: with a lock, no bind runs unless it has this flag, and only binds that name it are considered. Use it for actions that are safe on a lock screen (volume, brightness, media); the action runs exactly as it would unlocked. Cannot combine with `:hold`.
- `:repeat`: while the key stays held, fires again after `input { repeat_delay }` and then at `input { repeat_rate }` per second (the keyboard repeat settings; a rate of `0` or less turns it off). Off by default, since a held compositor bind fires once. Letting go of the key or of a modifier of the chord stops it. Only one bind repeats at a time. Cannot combine with `:hold` or `:release`, and is dropped with a warning when a `:hold` bind shares the chord (the press is deferred then).
- `:cooldown=<ms>`: the bind may fire at most once per this many milliseconds (`1` to `10000`). A press during the cooldown is swallowed and does nothing. Cannot combine with `:hold`.

An unknown, repeated or clashing flag pushes a config warning and skips that bind.

### Window scopes in binds

A window action normally acts on the focused window. Prefix it with `on <criteria>:` to act on the windows the criteria pick instead, the same string `tidectl` and the IPC `action` request take:

```wave
bind $mod+Shift+F { "on app=firefox: close-window" }
bind $mod+M { "on app=mpv: focus-window" }
bind $mod+Shift+K { "on app=kitty focused=no: close-window" }
bind $mod+X { "on title='Inbox: Mail': move-to-workspace:9" }
```

`action("on app=mpv: focus-window")` in an `on "event"` handler or a timer callback works the same way. Quote the whole action (it has spaces) and use single quotes for a value with spaces or a `:` inside it. Criteria are `id`, `app`, `app_regex`, `title`, `title_regex`, `tag`, `pid`, `output`, `workspace` and the flags `focused`, `urgent`, `floating`, `tiled`, `xwayland`, all of which must hold. Most window actions run on every match; `focus-window` (no id), `move-to-workspace-follow` and any scope with `pick=recent` take the most recently focused match only. A bind with an invalid scope is skipped with a config warning that says what is wrong. Workspace, monitor and global actions take no scope. DOCUMENTATION.md, Window scopes, has the full grammar.

### Pointer binds

A combo can end in a pointer button instead of a key: `BTN_LEFT`, `BTN_RIGHT`, `BTN_MIDDLE`, `BTN_SIDE`, `BTN_EXTRA`, `BTN_FORWARD`, `BTN_BACK` or `BTN_TASK` (case-insensitive). At least one modifier is required, so a bind never takes ordinary clicks. A flag suffix, in the style of `:hold`, says when it fires:

```wave
input {
    bind_drag_threshold = 8
}

bind $mod+BTN_MIDDLE { toggle-floating }           -- :click, the default
bind $mod+BTN_SIDE:drag { begin-move }
bind $mod+BTN_EXTRA:drag { begin-resize }
bind $mod+Shift+BTN_MIDDLE:release { "spawn:notify-send done" }
```

- `:click` (or no suffix): press and release without the pointer moving more than `input { bind_drag_threshold }` logical pixels (default `8`, range `1` to `200`).
- `:drag`: fires once when the pointer passes that distance while the button is held. `begin-move` and `begin-resize` (only valid with `:drag`) start the same interactive grab `drag_modifier` does; any other action runs once.
- `:release`: fires on release, whether or not the pointer moved.

A matching press is consumed: the window under the pointer is focused and raised like a click, and the press and its release never reach the client. Modifiers must match exactly; buttons or modifier sets nothing binds behave as before. Pointer binds are top level only (not inside `mode` blocks), take the same actions as keybinds and `tidectl action`, and do not fire over layer surfaces, while an exclusive layer is mapped, on a sleeping Depth `wake = click` window, or while a client holds a pointer lock or confine (games), a lock screen, the rescue keybind table, the overview, the screencast picker, the minimap peek or another grab. `drag_modifier` left and right drags win where they overlap. Pointer-button binds take no `:locked`, `:repeat` or `:cooldown` flags; see below for wheel binds.

### Wheel binds

A combo can end in a wheel direction, `WheelUp`, `WheelDown`, `WheelLeft` or `WheelRight` (case-insensitive; niri's `WheelScrollUp` spelling works too). At least one modifier is required, so a bind never takes ordinary scrolling:

```wave
bind $mod+WheelUp { workspace-up }
bind $mod+WheelDown:cooldown=150 { workspace-down }
bind $mod+Shift+WheelRight:locked { "spawn:my-tool next" }
```

Flags: `:cooldown=<ms>` (once per that many milliseconds; recommended for touchpads) and `:locked` (also while the session is locked; off by default). A wheel notch is one step; a high-resolution wheel adds up to whole notches, and touchpad scrolling counts 15 pixels as a notch. Modifiers must match exactly (physically held). A step the bind owns is consumed: the client under the pointer does not scroll, and the built-in Mod+wheel behaviours (Ocean zoom, Scroll stack panning) stand down for that direction. Wheel binds are top level only (not inside `mode` blocks) and take the same actions as keybinds and `tidectl action`. They stand down while the rescue keybind table is active and, unless `:locked`, while the session is locked.

### Display power settings

```wave
lid_close_disables_panel = true
dpms_wake_on_input = true
```

Both settings are top-level booleans and default to `true`. On the native
backend, closing a lid with an external display enabled disables the built-in
panel, and opening it restores the configured mode. Keyboard, pointer or
touch input wakes monitors blanked by a TideWM power action. The waking
key press is consumed. See the [display power documentation](DOCUMENTATION.md#display-power).

### Screencast settings

```wave
screencast {
    dmabuf = true
    chooser_regions = false
}
```

`dmabuf` is a boolean and defaults to `true`. Setting `dmabuf = false` makes
new screencast streams offer shared memory (MemFd) only instead of DMA-BUF.
`chooser_regions` is a boolean and defaults to `false`. Set it to `true` when
your `chooser_cmd` program or `chooser_ipc` shell can answer with a region of
a monitor: its requests then offer regions, and it is asked even when one
monitor is the only source. Changes hot-reload and apply to the next cast. See the `screencast { }`
section of [DOCUMENTATION.md](DOCUMENTATION.md).

### Region picker settings

```wave
region_picker {
    dim = 0.55
    border_width = 2
    border_color = #EDEDED
    size_label = true
}
```

The look of the rectangle drag that `tidectl pick-region` and the screencast
picker's "Share part of a screen" button run. `dim` (0 to 1) darkens every
output outside the rectangle, `border_width` (0 to 16 logical pixels, 0 for
none) and `border_color` draw its outline, and `size_label` shows its logical
size and the pixels its stream gets (`464 × 288 (580 × 360 px)`). The defaults
match the screencast picker. Changes hot-reload. A finger or a pen can drag the
rectangle too. Bind the drag to a key with the `pick-region` action
(`bind Super+Shift+S { pick-region }`): it has no requester to answer, so it
reports `region-picked` or `region-pick-cancelled` on the event stream
(`tidectl subscribe region-pick`), and `on "region-picked" { }` handlers run
too. See the `Region picker` section of [DOCUMENTATION.md](DOCUMENTATION.md).

### Ocean overview settings

```wave
ocean {
    overview {
        dim = 0.6
        padding = 64
    }
}
bind $mod+Ctrl+G { ocean-overview }
```

`ocean-overview` zooms an Ocean output's camera out to every window on it, live,
and lets you type to find one: the best match by title or app id is selected,
the rest dim, arrow keys move among the matches, Enter focuses and frames the
window, Escape returns the camera. `dim` (0 to 1) is how dark the misses get
(`0` turns it off) and `padding` (0 to 512 logical pixels) is the margin around
the windows. The zoom is instant with animations off. Under Classic or Scroll
the action answers an error. It reports through `tidectl overview` and the
`overview-changed` event with `mode` `ocean`. See the `ocean { overview { } }`
section of [DOCUMENTATION.md](DOCUMENTATION.md).

### Custom shader settings (experimental)

```wave
shaders {
    enabled = true
}

shader soft {
    stage {
        file = "preset:gauss-h.frag"
        params {
            sigma = 2
        }
    }
}
```

A stage `file` is a path next to `config.wave`, or `preset:<name>.frag` for a
file embedded in TideWM (`acrylic`, `gradient-tint`, `prism`, `tint`, the
`gauss-h`/`gauss-v` blur pair and more). `tidectl shader new <name> [--from <preset>]` writes a
starter file and prints the blocks to paste; it never edits the config. The
feature is experimental and off by default. The ready-made blocks and their
parameters are in the [shader presets](DOCUMENTATION.md#shader-presets-experimental)
section of [DOCUMENTATION.md](DOCUMENTATION.md).

### Ocean navigation settings

```wave
engine = ocean

ocean {
    camera_speed = 12        # how fast the camera chases its target (1 to 60)
    drift = 0.5              # pan momentum half-life in seconds; 0 stops dead
    swipe_pan_fingers = 3    # this many fingers pan anywhere; 0 turns it off
    modifier_drag_pans = true
    edge_pan = true
    min_zoom = 0.1
    max_zoom = 4
}

bind $mod+Alt+A { ocean-fit-all }
bind $mod+Alt+F { ocean-frame-window }
```

The camera, momentum, touchpad, wheel and edge-pan keys all have defaults that
work as shipped; nothing here needs setting. The two framing actions
(`ocean-fit-all`, `ocean-frame-window`) are ordinary actions: a bind and
`tidectl action ocean-fit-all` run the same code. Zoom limits outside 0.05 to 8
are clamped with a config warning. Every key is in the `ocean { }` section of
[DOCUMENTATION.md](DOCUMENTATION.md#ocean--).

## The rules that keep it clean

1. A line is a node opener, a leaf, or a statement. Nothing else exists.
2. Commas are separators only. A comma-soup line cannot be written.
3. Anything with parts is a node or a list. No stringly-typed payloads.
4. Every key is checked against the schema of its node. Unknown keys, wrong types, and typos are `file:line` errors in the config panel, and the old config keeps running.
5. `wavefmt` reformats any file to the canonical tree. Mess does not accumulate, because formatting is a command, not a habit.

## What Wave can do

- **Hardware conditionals.** One config for every machine, via the `tide` query table: `tide.backend`, `tide.gpu.vendor`, `tide.outputs`.
- **One palette.** Colors are values: `primary.darken(0.35)` and `primary.lighten(0.15)` derive a whole theme from one line.
- **Loops and macros.** Nine workspace binds in three lines. Your own bind groups as `fn`.
- **Reactive config.** Wave runs handlers such as `on "workspace-changed" { }` from the same events as IPC subscriptions. The udev backend also fires `device-added` and `device-removed`. Use `tidectl devices --json` to inspect current input devices.
- **Timers.** `tide.after(delay, fn)` runs `fn` once after `delay`, `tide.every(interval, fn)` runs it repeatedly, and both return an id that `tide.cancel(id)` takes (it answers `true` if the timer was still live). `delay` and `interval` are a number of milliseconds or a duration variable such as `@delay = 500ms`. See [Timers](#timers).
- **Live everything.** Hot reload with a diff: the new file evaluates, only the changed sections apply, and a broken edit shows the error while the old config keeps running. `tidectl eval "tide.workspace"` evaluates an expression against the live session.

## Timers

```wave
script {
    -- Every 30 seconds, ask a script to refresh the bar.
    tide.every(30000, function() spawn("refresh-bar") end)
}

@settle = 2s

on "window-opened" {
    -- One-shot: act two seconds after a window opens.
    local id = tide.after(settle, function() action("focus-left") end)
    -- tide.cancel(id) would stop it before it fires.
}
```

- `delay` and `interval` are a plain number of milliseconds, or a duration value. Lua inside `script { }` and handler bodies is raw, so a `2s` literal does not parse there; write `2000`, or define `@settle = 2s` and pass `settle`.
- `tide.after(delay, fn)` returns an id. `fn` runs once, `delay` later. `delay` is `0` to `24h`; `0` runs on the next turn of the event loop.
- `tide.every(interval, fn)` returns an id. `fn` first runs `interval` later, then again every `interval`. `interval` is `16ms` to `24h`. A stalled compositor skips the ticks it missed instead of running them back to back.
- `tide.cancel(id)` stops a timer and answers `true`, or `false` if the id is an unknown or already finished non-negative integer (passing `nil` or a non-integer raises a Lua error). A timer can cancel itself from inside its own callback.
- A callback has the same powers as an `on "event"` handler: `spawn(cmd)` and `action(str)` queue actions through the same path as keybinds and `tidectl`, the `tide` table is refreshed first, and it runs on the compositor thread with the handler instruction and time budget and the `lua_memory_limit` heap cap. The callbacks never run on another thread.
- Limits. At most 64 timers live at once. An out-of-range or non-numeric delay, a missing function, or a 65th timer is an ordinary Lua error at the call, not a crash. When several callbacks are due at once, TideWM stops after about 25 ms and runs the rest on the next loop turn.
- A callback that errors is logged as a warning (at most one every 5 seconds). A one-shot `tide.after` timer is always removed after it runs; a repeating `tide.every` timer keeps running until its callback fails three times in a row, at which point it is stopped and logged once. A run that succeeds in between starts the count again.
- Reloading the config drops every timer, including the ones made with `tidectl eval`. Timers the new config creates (in a `script { }` block, for example) start with it. A reload that fails keeps the old timers running.
- Timers keep running while the session is locked, like `on` handlers; the lock screen gates keys and pointer input, not actions, so an action queued by a callback runs as it would from `tidectl`. Nothing is saved: a restart starts from the config.
- The `tide` table lists only facts: the timer functions are not keys of it, so `tidectl eval "tide"` still answers.

## Rough edges (honest notes)

- **`@` defines, `$` references.** One marker per role, and both are errors where they do not belong. `@mod` in an expression or `$mod` on a definition line tell you what to write instead. The error messages are the teaching tool.
- **Quotes are literal.** No `$` processing inside `"..."`, so `"$HOME"` is verbatim and env vars can never collide with config variables. A bare `$name` that is not defined is a compile error, never silent text.
- **Bare tokens are strings.** `spawn:rofi -show drun` needs quotes, because spaces end the token. The old grammar's "rest of the line" rule made that unnecessary; expressions made it impossible. Migration is one pass of quotes.
- **`#` is a comment unless it starts a color.** `color = #8EDDFF` works, `# hello` is a comment. This is the one place the lexer looks ahead.
- **One-line blocks have separator rules.** `border { width = 2 }` works, and entries are separated by whitespace or `;`. The cost is that a nested block after a leaf needs a `;`, and an unquoted value cannot contain a `;`, a brace, or ` word=`. See [Inline blocks](#inline-blocks). An empty one-liner (`vessels { }`, `output eDP-1 { }`) means "all defaults" for that block.
- **Config Lua is sandboxed.** No file, network, or process access from expressions: `io`, `os`, `loadfile`, `dofile` and `string.dump` are absent, and `load` takes source text only. Config evaluation is deterministic on purpose, because diffing the old and new configs is what makes hot reload safe. Anything that touches the machine goes through TideWM actions (`spawn:...`), never through Lua IO.
- **Execution and output are bounded.** Each config chunk, event handler, timer callback, and `tidectl eval` runs with its own instruction and wall-clock budget on the compositor thread, and the config Lua state has a heap cap of 256 MiB (change it with the top-level `lua_memory_limit = 512MiB`, a size from `1MiB` to just under `4GiB`; it applies once the config has loaded, so the file itself is read under the default), so one huge allocation, such as a loop that keeps doubling a string, fails with a memory error instead of taking the compositor's memory, and the compositor logs the first such script once per process (a large real config uses about 120 KiB). Includes are bounded by nesting depth, file count, aggregate source bytes, and generated entries. A handler can queue at most 256 actions, and `spawn()`/`action()` are unavailable outside an active handler. Eval results reject table cycles and stop at 64 levels, 10,000 values, or a 1 MiB JSON response instead of exhausting the compositor's stack or memory.
- **String patterns are bounded.** The instruction budget cannot interrupt Lua's own `string.find`, `match`, `gmatch` and `gsub`, so the sandbox runs TideWM's own copy of Lua's pattern matcher (same results and error messages) and counts its work. A call that spends more than 1,000,000 match steps stops with an ordinary config error at the file and line: `pattern too complex`. That takes a pattern that backtracks badly, such as `string.find(string.rep("a", 50000), string.rep("a*", 40) .. "b")`; everyday patterns cost a few steps per byte, so `^(%w+)%s*=%s*(.*)$` on a 10 KiB string, trimming, splitting and `gsub` with a table or function all work. Strings over 256 KiB (`string too long`), patterns over 256 bytes (`pattern too long`) and results over 4 MiB from `gsub` or `string.rep` are refused too. Inside a handler or `tidectl eval` the call also stops at that execution's deadline. Nothing in the shipped examples uses these functions, and a config that hits a limit keeps the previous config on reload like any other error.
- **Out-of-range numbers are clamped, with a warning.** Numeric settings with a documented range (`gaps` and `workspace_gaps` -64 to 256, `viscosity` 0 to 4, `backdrop_capture_scale` 1 to 4, `border.width` 0 to 64, `rounding` radii 0 to 512, `shadow.softness` 0 to 256, and the like) are moved to the nearest bound, and every such move shows up in `tidectl diagnostics`, the warning panel and the reload toast with the key, the value you gave and the value used (for example `Value is outside the supported range, using -64 (key=gaps, value=-99999, min=-64, max=256)`). A value inside its range gives no warning. Non-numbers are ignored with a warning, as before.
- **A bare duration number is milliseconds.** `duration = 600` and `duration = 600ms` are the same value; the unit suffix is optional on a leaf assignment (it just isn't inferred inside an expression — see "Durations are values" below).
- **Loops use `$i`.** A loop variable references through the same `$` in strings. It looks like a config variable and is not one, which is exactly why it uses the same marker.
- **Misspelled settings and blocks produce warnings.** A close match gets a spelling hint in the config panel, `tidectl diagnostics`, and `TideWM --validate`. The warning names the source file and line when available, including for entries from an include. A block such as `theme { }` stays silent when it only defines computation fields and its name is far from known TideWM blocks. A renamed block such as `corners` gives its replacement name.

## The desugaring contract (for implementers)

This section is the exact surface-to-Lua mapping. The rule of thumb: the surface is sugar over a small registration API, and every surface construct maps to exactly one Lua construct. Implementations must follow this table, not invent a second translation.

### The registration API (provided by the host environment)

| Surface | Emitted Lua | Host behavior |
| --- | --- | --- |
| `key = value` (leaf) | `_leaf("key", value)` | Records an assignment entry; value serialized back to its textual form |
| `@name = value` (variable) | `_vardef("name", value)` | Records a variable entry AND sets the Lua global `name` |
| `name { }` (block) | `_block("name", "header", function() ... end)` | Runs the builder, captures produced entries into the block body |
| `bind X { a, b }` | `bind("X", {"a", "b"})` | One binding entry per action |
| `include "path"` | `include("path")` | Records an include entry, resolved later by the existing include machinery |
| `$wave(a, b)` in a string | `.. wave("a", "b")` spliced | First installed candidate, last-candidate fallback. A candidate may be a command with arguments; its first word is the program checked |
| `wave(a, b)` in an expression | `wave("a", "b")` | Same function, now callable anywhere |
| `if` / `for` / `while` / `do` / `end` / `else` / `elseif` / `local` / `function` / `return` | passed through verbatim | Lua statements; surface lines inside their bodies are still transpiled |
| `fn name(args) { }` | `local function name(args) ... end` | Macro sugar; params are in scope for `$param` concatenation |
| `script { }` | body passed through raw | No transpilation, no comment stripping |
| `on "event" { }` | `_on("event", "function() ... end", ordinal)` | Compiles the body on the session Lua, registers it under `_handlers[event]`; the compositor runs it when that event fires. `spawn(cmd)` / `action(str)` inside a handler queue an action that runs after the dispatch |

The environment also exposes `math`, `string`, `table`, and the live `tide` query table (with `tide.after`, `tide.every` and `tide.cancel` on its metatable `__index` so `pairs(tide)` and `tidectl eval "tide"` stay JSON-clean).

Include paths may be relative to the including file, absolute, `~/`-expanded, or symlinked. Hot reload watches the resolved graph itself—including external and currently missing targets—and reacts to creation, modification, atomic replacement, and removal. A successful reload replaces the watched graph; an invalid candidate leaves both the active runtime and its previous graph intact.

### Statement dispatch

A line, after comment stripping, is dispatched on its first word:

1. `}` alone closes a block. A line ending in `{` (trimmed) opens one: first word is the keyword, the rest is the header (one quoted string or one bare word). A line of the form `keyword [header] { entries }` is an inline block: it is expanded to the opener, one line per entry, and the closer, and those lines are dispatched as if written out (see Inline blocks).
2. A reserved first word: `bind`, `include`, `fn`, `script`, `on`, `if`, `elseif`, `else`, `for`, `while`, `do`, `end`, `local`, `function`, `return`.
3. `@name = value`: a variable definition. `@` is the definition marker and appears nowhere else.
4. `key = value`: key is a bare identifier, `=` follows, the value is parsed as a value (see below).
5. Anything else: an expression statement, which must be a call (`name(...)`). A bare word that is not a call is an error, so a typo reads as an error instead of a silent no-op.

A block may be written on one line, `keyword [header] { entries }`, and means exactly its multi-line form. Entries are split on `;`, after a nested block's `}`, and in front of every bare `key =` (an identifier, optional spaces, a single `=`) outside quotes, parentheses, and brackets. `bind X { a, b }` is its own one-line form, with actions split on commas. A nested block after a leaf needs a `;`; an unclosed block, trailing text after the `}`, or a second block on the line is a compile error at that line.

### Values

A value is one of two things, decided by a single rule: if the trimmed text contains whitespace or `(` or `[`, it is parsed as a Lua expression; otherwise it is a single token.

Single token: a number, `true`/`false`, a color (`#RRGGBB` or `#RRGGBBAA`, serialized back as `RRGGBB`), a duration (`500ms`, `1.5s`, `90m`), or anything else is a bare string (`SUPER+Return`, `spawn:kitty`, `water-drop`).

**Colors are values.** `#8EDDFF` carries real channels, so `primary.darken(0.35)`, `primary.lighten(0.15)`, and `alpha(a)` (accepted, currently dropped) work in expressions.

**Memory sizes are values.** `400MB * 2` is `800MB`; `1GB + 500MB` is `1.5GB`. `B`, `KB`, `MB`, and `GB` use decimal bytes (1 MB = 1,000,000 B); `KiB`, `MiB`, and `GiB` use powers of 1024. Size arithmetic keeps the left operand’s unit and requires nonnegative whole bytes, at most 9,007,199,254,740,991 B. Variables, lists and `tidectl eval` support sizes. Quoted sizes remain strings. Sizes do not add size support to unrelated numeric configuration keys.

**Durations are values.** `600ms * 2` is `1200ms`, `1.5s * 2` is `3s`, `90m / 2` is `45m`, `1s + 500ms` keeps the first operand's unit. A bare `600` still parses as milliseconds.

**Section globals.** A `name { }` block exposes its body as a Lua table under `name`, so `theme.primary` reads as an expression outside the block, and sibling fields resolve inside the block: `deep = primary.darken(0.35)` reads the `primary` leaf defined above it. A block never clobbers an existing non-section global (the `math` library, the registration functions). When the same header-less section is defined more than once (for example by two includes), the later block's fields update the section table: later fields win and fields only an earlier block set stay, so `border.active_from` reads what the compositor applies.

Expression: tokenized on whitespace and the operator/separator characters `( ) [ ] { } , + - * / % .. == ~= < > <= >= =`. Dots are part of word tokens, so `theme.primary` is one token. Tokens are then classified:

- a six- or eight-character hex color that Lua would read as a different number (a leading zero like `00000000`, or an `E` like `1E0000`): a quoted string, so the color keeps every digit. Other numbers, `08` included, stay numbers
- numbers and quoted strings: as-is
- `true` / `false` / `nil`: as-is
- Lua keywords (`and`, `or`, `not`, `then`, ...): as-is
- a word followed by `(` or a known identifier (a defined `@name` variable, `fn` name, loop variable, `fn` parameter): as-is
- a word containing a dot, whose base is a known identifier, block global, or sibling field: as-is (`theme.primary`), or `_field("primary").rest` for a sibling method
- a color token: `_color("RRGGBB")`, a value with `darken`/`lighten`/`alpha`
- a duration token: `_dur(600, "ms")`, a value with arithmetic
- `$wave(`: `wave(` with the arguments rewritten
- anything else: a quoted string. This is what makes `wave(kitty, alacritty)` and `media(comma, spotify)` work without quotes.

The markers have one role each, enforced with errors: `@` only defines (`@name = value` on its own line), `$` only references in bare strings, and both are compile errors in expressions with a message pointing at the identifier form. A `$name` that is not defined (not a `@name` variable, loop variable, or `fn` parameter) is a compile error, never silent text. A fully quoted string is literal: no `$` processing at all, so `"$HOME"` in a spawn command is verbatim.

Surface `[a, b]` lists emit as Lua table constructors and serialize back as the `[a, b]` entry form.

### Strings inside binds

A bind action line is a bare token, a quoted string, or a full expression that evaluates to a string. `$wave(...)` splice works in all three. Actions with spaces, commas or flags (such as `"set-workspace-name --workspace 2 web"`, `"move-workspace-to-index 3"`, `"move-window-to 100 50"` (a comma would split `bind X { a, b }`, so quote `"move-window-to:100,50"` too), or `"spawn:kitty --class term"`, `"hide-layer panel DP-1"`) should be quoted so spaces do not split the token; single-token forms like `move-workspace-up`, `unset-workspace-name`, `move-workspace-to-index:3`, `resize-window-to:800x600` and `kill-window` work unquoted. The layer actions `hide-layer`, `show-layer` and `toggle-layer` take a layer namespace and an optional output (`bind $mod+B { toggle-layer:panel }`); the state lasts for the session and is not a config key. `toggle-output-shader` and `toggle-output-shader:<name>` turn the full-screen custom shaders (a `shader "<name>" { scope = output }` definition) on and off the same way (`bind $mod+G { toggle-output-shader:gray }`). The overview's mode is a colon form too: `bind $mod+O { toggle-overview:spread }` opens the flat window grid, `toggle-overview:rows` the workspace rows; keys for them live in an `overview { }` block (`spread_scope`, `spread_padding`, `spread_max_upscale`, `spread_titles`, `spread_fade`, listed in DOCUMENTATION.md). Inside `workspace_rule { }`, `orientation = vertical` (or `horizontal`) sets the Scroll strip direction of that workspace number, overriding `scroll { orientation }`. Also inside it, quote `output = "Dell Inc. DELL U2720Q 8YJ0Q13"` when matching a monitor description with spaces. A bind can also become an app's portal global shortcut: `bind Super+F9 { "global-shortcut:com.discordapp.Discord:push-to-talk" }` fires that shortcut on press and ends it on release (quote it, since the target holds colons and dots; `tidectl global-shortcuts` lists the ids).

### Comments

`#` starts a comment unless it starts a color token (six or eight hex digits followed by end of line, whitespace, `,`, `;`, `]`, `)`, or `}`). `--` starts a comment. `--[[ ]]` is a block comment removed in a pre-pass. Quoted strings protect all three.

### Deprecated forms

The old `bind X = rest-of-line` form is removed: it no longer parses, and is a compile error rather than a deprecated alias (`bind <combo> { ... }` is the only accepted form now).

### Deferred

Duration keys still carrying `_ms` spellings parse unit values (`settle = 400ms`) but keep their names until the W8 rename pass, which also converts the remaining key renames and the shipped default config. Config-level list semantics exist for `spawn = [...]`; other list keys land with their W8 renames. `tidectl eval` exposes the live session: config globals, section tables, and the refreshed `tide` table.

## Scorium (the format outside TideWM)

Nothing about the grammar is TideWM-shaped. It knows nodes, leaves, statements, and typed values; it does not know workspaces. A config schema is just the set of node and key names an application accepts, so the parser is meant to lift into its own crate as **Scorium** and embed anywhere YAML or JSON is used today, with two things those formats do not give you: computation in the file, and typed values your application defines, like colors and durations. `wavefmt` and the error conventions come with it. The grammar stays engine-agnostic from the start so the extraction is a move, not a rewrite.

That is the point of the slogan. The surface is a configuration file. Underneath, it is Lua. Make waves with Lua.
