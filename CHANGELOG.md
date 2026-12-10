# Changelog

What changed in TideWM, in plain words, newest first. Releases are grouped by the stretch of work they came from. Every release in full technical detail lives in [DEV_CHANGELOG.md](DEV_CHANGELOG.md).

## Unreleased

- Ocean overview with type-to-find: the `ocean-overview` action zooms out to show every window on the canvas, live. Type to filter by title or app (non-matches dim), arrows or Tab move between matches, Enter jumps to the window and Escape returns to where you were. `ocean { overview { dim padding } }` tunes it.
- New Ocean windows open beside the focused window at their own size instead of squeezing into tiles, building rows: when a row would leave the view, the next window starts a new row below. They behave like floating windows, and switching to Classic or Scroll tiles them (windows you floated stay floating). `ocean { placement = "reef" }` brings back tiling. A window can no longer ask for a size beyond 16384 px.
- Ocean moves like a canvas now: the camera chases where you send it, so repeated pans and zooms never stall (`ocean { camera_speed }`), and panning keeps gliding after you let go (`ocean { drift }`, 0 turns it off). A 3-finger swipe, Super+scroll or Super+drag pans from anywhere, even over windows (Shift+Super+drag moves a window); pinch or Super+wheel zooms around the pointer, now also past 1:1. Dragging a window into the screen edge pans the canvas. New `ocean-fit-all` and `ocean-frame-window` actions and default camera binds on Super+Alt (arrows, `+`/`-`/`0`, A, F, C). Focusing a window that is already visible no longer moves the camera, and directional focus reaches partly visible windows.
- Classic no longer shrinks new windows into slivers: when the focused tile is too small to split, a new window splits the largest tile instead, so a dozen windows form a grid, and tiles never overlap however many windows are open. `tidectl subscribe region-pick` works.
- Screenshot drags requested by an app now say which app asked ("Screenshot requested by Firefox"), an app cannot start one while another pick is running, and it must wait a few seconds after you cancel before asking again. Lifting a pen away, a scale change or a replaced share picker now end a region drag cleanly, and touchpad gestures no longer leak through it.
- Region sharing and picking: the screen share picker has a "Share part of a screen" button (it now opens even with one monitor) that dims every monitor and lets you drag a rectangle with the mouse, a finger or a pen; only that area is shared and remembered like other shares. The size label shows both sizes, e.g. `464 × 288 (580 × 360 px)`. `tidectl pick-region` runs the same drag for scripts and shells, a `pick-region` bind sends the result as a `region-picked` or `region-pick-cancelled` event (`tidectl subscribe region-pick`), and `region_picker { }` sets the dim, outline and label. Screenshot tools that ask for an interactive pick (Flatpak apps) now get the same drag: the rectangle you pick is the shot and is your consent; Escape cancels.
- Classic tiles no longer grow or reshuffle for a window's minimum size: every tile gets its fair share, as in sway, i3 and Hyprland. A window that wants to be larger than its tile is clipped to it, so it never covers its neighbours or takes their clicks, also while it moves or fades out. Crowded workspaces settle at once. Capturing or sharing that window still shows it whole, and floating windows keep their minimum size.
- Numbers outside a setting's allowed range are still moved to the nearest limit, but now each one shows a config warning naming the key, the value you wrote and the value used (effects, animations, shadows, frost, ripple, physics, overview and window rules). Ranges are unchanged.
- Window scopes: `on <criteria>: <action>` runs a window action on windows other than the focused one, from binds, `tidectl` and Wave alike, e.g. `on app=firefox: close-window` or `on app=mpv: focus-window`. Criteria: `id`, `app`, `app_regex`, `title`, `title_regex`, `tag`, `pid`, `output`, `workspace`, `focused`, `urgent`, `floating`, `tiled`, `xwayland`; `pick=recent` acts on the most recently used match only. A scoped move never steals focus from another monitor.
- TideWM no longer runs out of file descriptors with around a hundred clients open (which dropped clients and disconnected the shell and wallpapers): it raises its open-file limit at startup, programs it starts keep the usual limit, and `tidectl perf` and `tidectl doctor` show descriptor usage.
- Classic no longer keeps resizing windows forever when their minimum sizes cannot all fit on the workspace; crowded workspaces settle in a couple of rounds.
- Idle Firefox tabs and the live overview no longer make TideWM draw empty frames, an animated border wakes TideWM once per border step instead of twice, and an animated Depth artwork repaints only the outputs that show it.
- Screen sharing can stream several sources at once when an app asks, and a chooser can share a region of a monitor (`screencast { chooser_regions = true }`, off by default so single-monitor shares still pick the monitor without asking). The portal backend now speaks ScreenCast version 6.
- Switching to Classic (or between Classic and Ocean) with many windows on one workspace no longer stalls: 100 windows switch in well under a millisecond of layout time.
- Key binds gain flags: `:release` fires when the key comes up (for Alt+Tab style switchers; a modifier trigger like `Alt_L:release` ignores other held modifiers), `:locked` works on the lock screen (off unless set), `:repeat` repeats while held, and `:cooldown=<ms>` limits how often a bind fires. New wheel binds (`$mod+WheelUp` and friends). Windows report `focus_time_ms`.
- New actions: `move-window-to` and `resize-window-to` place a floating window at exact pixels, `kill-window` and `signal-window` signal a window's own process, `set-urgent`, `unset-urgent` and `toggle-urgent` mark a window urgent by id, `focus-monitor-next`, `focus-monitor-previous` and `focus-monitor-last` step through monitors, and `move-to-workspace-follow` moves a window and follows it (the pointer comes along to another monitor). All work from binds and `tidectl`, and over IPC they say why they refused.
- TideWM now answers Screenshot and colour-picker portal requests itself (`screencast` feature): screenshots join all outputs into one PNG, and the colour picker returns the pixel under a left click. Sandboxed apps get a screenshot only when the portal permission store already allowed it; interactive requests from them are refused until a confirmation dialog exists.
- Config values outside their supported range (gaps, border width, viscosity, backdrop capture scale and similar) are now clamped with a config warning instead of silently; gaps are limited to -64 to 256. Saving the config and then running `tidectl reload` no longer reloads twice, and turning caustics off frees its textures.
- Switching to Classic with many windows (about 30 or more on one workspace) no longer freezes TideWM at 100% CPU. Found by the 2026-12-10 hardware audit at 100 windows.
- A window share of a window blocked by `block_capture` is now opaque black instead of transparent, like blocked layers in a monitor share, so apps that ignore alpha or keep the last picture show nothing of the window.
- Config Lua no longer has `loadfile` or `dofile`, matching the documented sandbox: config Lua has no file access.
- `tidectl shader list --json` and `tidectl shader new ... --json` accept `--json` after the subcommand.
- `tidectl action screencast-forget` reports "screencast support not built" in builds without screencast instead of success.
- `tidectl engine <current>` cancels a config-reload engine switch that is still waiting for a better moment.
- Ocean windows no longer shift by one pixel when the zoomed camera sits on a half pixel.
- A half-done pointer bind drag is dropped on config reload and when the nested window loses focus, and `begin-move`/`begin-resize` grab the window under the press, not the one under the pointer when the drag threshold is crossed.
- `tidectl screencast forget` (or a bind with `screencast-forget`) makes TideWM forget every remembered screen share. Discord and other apps that once got "Remember" restore the same screen or window silently and may have no way to pick again; after a forget their next share shows TideWM's picker, and ticking Remember there works again. It survives a relog.
- A config reload that fails is no longer reported as `ok`. `tidectl reload` (and `load-config-file`) now print the parse error with its file and line and exit with status 1, so scripts can tell that the previous config is still active. `tidectl diagnostics` has a `config_error` field with the last failure until a reload succeeds, `tidectl doctor` reports it as a failed config check, and the `config-reloaded` event says whether it worked. The on-screen error panel is unchanged.
- A second TideWM on the same D-Bus session (a nested test session, for example) no longer steals screen sharing from the running one. The screencast and portal bus names stay with the first TideWM, the second logs a warning for each occupied name and keeps running, and it takes the names over only if the first exits. Before, a nested session took them and, once it closed, nobody owned them, so Discord and OBS sharing stopped working until you logged in again. The same applies to the screen reader keyboard monitor name with `accessibility`.
- Shader presets look cleaner and clearer. The experimental `acrylic`, `tinted-frost` and `gradient-tint` presets now use new built-in Gaussian blur stages (`preset:gauss-h.frag` and `preset:gauss-v.frag`, no more streaks or ghosted grid lines) and are retuned to show more of the desktop: `acrylic` is a light blur with a faint neutral tint and grain, `tinted-frost` a stronger frost with a clear teal cast, `gradient-tint` an almost sharp backdrop under a pink to blue wash. The older `preset:blur-h.frag` and `preset:blur-v.frag` stages are unchanged.
- Smoother `physics { tier = full }` motion at high and mixed refresh rates. The bounce after a fling is now drawn at each frame's own moment instead of in fixed 120 Hz steps, which stuttered on 144 Hz and 180 Hz monitors, and a zoomed-out Ocean drag no longer jitters by a pixel. No setting changes and nothing looks different at rest.
- A config reload that asks for another engine while a launcher or switcher holds the keyboard (or a drag or button is down) no longer drops the request with a misleading "needs a live output" warning in the warning panel. A toast now says what it waits for, and the switch lands as soon as the block clears; switching by hand with `tidectl engine` cancels the wait. `tidectl engine` errors name the real reason too. A reload still moves the session back to the engine in the config file.
- Experimental shader presets. A few ready-made window materials ship inside TideWM: `acrylic` (light blur, faint tint, fine grain), `tinted-frost`, `gradient-tint` and `prism` (a clear middle with a lens-like, color-fringed edge). Use one with a `shader` block that names files like `file = "preset:acrylic.frag"`, no copying needed; the ready-to-paste blocks are in [DOCUMENTATION.md](DOCUMENTATION.md). `tidectl shader new <name> [--from <preset>]` writes a starter `shaders/<name>.frag` next to your config (refusing to overwrite) and prints the `shader` and `rule` blocks to paste; `tidectl shader list` lists the presets. They cost more GPU than frost and nothing changes unless you turn on `shaders { enabled = true }` and assign one to a window.
- A window cast of a hidden window now keeps the window painting at the output's rate (or its `max_fps` cap) while the cast reads it, instead of one repaint per captured frame, so the cast shows fresher pictures and fewer repeated frames. It still falls quiet a quarter of a second after the cast stops, and `block_capture` windows stay untouched.
- Mouse-button binds with click, drag and release flags. `bind $mod+BTN_MIDDLE { toggle-floating }` runs when you click middle with the modifier held; `:drag` runs once when you start dragging (`begin-move` and `begin-resize` start a window move or resize with any button) and `:release` runs on release. Bound clicks are not sent to the app, every other click is untouched, and games with a locked or confined pointer never see a difference. `input { bind_drag_threshold = 8 }` sets how far the pointer may move before a click becomes a drag. `tidectl binds` lists them. `drag_modifier` moving and resizing keep working and win where they overlap.
- Apps can now ask TideWM to blur the desktop behind them (`ext-background-effect-v1`). A shell bar or a translucent terminal that asks gets the existing frost blur behind just the part it marks, with no per-app rule needed. It is on by default and turns off with `background_effect = false`; the look is the `frost { }` block and nothing changes for apps that do not ask.
- Monitor mirroring. `output HDMI-A-2 { mirror = DP-4 }` shows DP-4's picture on HDMI-A-2, scaled to fit with black bars, for presentations. The mirrored monitor leaves the desktop like an unplugged one (its workspaces move to another monitor and return when the mirror ends, and the pointer cannot enter it). Different sizes, refresh rates and scales work. Switch it live with `tidectl action mirror-output:HDMI-A-2:DP-4` and `unmirror-output:HDMI-A-2`; `tidectl outputs` shows `mirror_of`. Nothing changes unless you ask for a mirror.
- Custom shaders can now post-process a whole monitor. Give a `shader` definition `scope = output` (and optionally `output = "DP-4"` or a monitor description to pick one monitor, and `enabled = false` to start it off) and your `.frag` file runs over the finished picture: grayscale, colour grading, a CRT look. `toggle-output-shader` and `toggle-output-shader:<name>` turn the effects on and off from a bind or `tidectl`, for the session. Nothing changes unless you define one. While an effect is on, that monitor skips direct scanout and tearing (it needs the composited frame); it goes back to normal when the effect is off. A shader that does not read `u_time` or `u_delta` costs nothing while the screen is still, and one that does redraws the monitor every refresh. Screenshots and screencasts of the monitor show the effect (except while a `block_capture` layer is on it). A broken shader shows a warning on the config panel and leaves the picture alone. Built-in `preset:grayscale.frag` and `preset:crt.frag` effects are ready to use without copying files.
- A running screen share can be pointed at another window or monitor without restarting it. `tidectl screencast target <id> window <window-id>|focused` or `output <name>|focused` (or the `screencast-target` bind action) switches the stream on the same PipeWire node; if the size differs the stream renegotiates and carries on, and `tidectl screencasts` and the `screencast-changed` event show the new target. A shared window that is resized, or a monitor that changes mode, now renegotiates too instead of ending the share.
- `rule { is_cast_target = true }` matches a window that a window share is capturing, live, so a rule can restyle it while it is shared, for example `rule { is_cast_target = true opacity = 0.6 }`. Nothing is drawn by default.
- Scroll can run a different direction on each workspace. `workspace_rule { workspace = 2  orientation = vertical }` makes workspace 2 scroll top to bottom while the others keep the global `scroll { orientation }`. Focus, moving columns, panning, the mouse wheel, touchpad swipes and dragging a tile all follow the direction of the workspace you are on, and moving a window to a workspace with the other direction keeps the order (columns become rows). Reloading the config applies a changed rule at once. With `scroll { workspaces = sections }` the workspaces share one strip, so the key is ignored there with a warning (except on scratchpad workspaces). `tidectl outputs --json` reports the active workspace's direction and `tidectl workspaces --json` adds `scroll_orientation` to each workspace.
- Long-press (hold) keybinds: add `:hold` or `:hold=<ms>` (100 to 5000 ms) to any keybind combo to fire an action only when held past the threshold (`input { hold_delay = 400 }` sets the default). A tap bind and a hold bind can share the same combo: releasing early runs the tap action, holding runs the hold action once, and releasing a modifier early or locking/switching focus cancels without firing. `tidectl binds` and IPC `binds` show hold binds and their effective delay.
- Wave can now run code on a timer. `tide.after(delay, fn)` runs a function once, `tide.every(interval, fn)` repeats it, and `tide.cancel(id)` stops either. Delays take milliseconds or a duration variable like `@settle = 2s`; the callbacks can use `spawn()` and `action()` like an `on "event"` handler. At most 64 timers live at once, a repeating timer shorter than `16ms` or a delay over `24h` is refused with a Lua error, a callback that keeps failing is stopped after three tries, and a config reload clears every timer. Nothing to configure.
- Discord, Chromium and other apps that ask for the pointer as separate data now show it when you share a screen or window. TideWM advertises the portal's Metadata cursor mode (besides Hidden and Embedded), sending the pointer position and image with the stream instead of drawing it into the picture. `tidectl screencasts` shows `cursor=metadata` for these casts.
- Workspaces now go back to their own monitor when it comes back. Unplug a monitor and its workspaces move to another one without merging into the workspaces already there (the other monitor keeps showing what it was showing). Plug it back, even into another port, and each workspace returns under its old number with the same layout, window order and Scroll view, and the monitor shows what it showed before. A workspace you created meanwhile or moved yourself stays where it is, and `workspace_rule { output }` still wins. `tidectl workspaces` shows `home=<monitor>` for a workspace waiting to go home. Ocean is unchanged.
- A window share keeps running when the window is not on screen. Sharing a window from Discord or OBS and then switching workspace, scrolling the window off the Scroll strip or panning it off camera in Ocean used to end the stream (and an app that waits to be told when to draw froze). Now the stream follows the window and keeps updating, so a video or terminal keeps moving in the share. A window set to `block_capture` stays blank and asleep, and a hidden window is woken only while something is sharing it. The window picker also lists windows on other workspaces.
- The `ocean { smart_tiling_snap_distance }` setting is gone. It did nothing: a floating window reattaches when the pointer is inside the tile it is released over, whatever the value. A config that still sets it loads as before and logs a warning for the unknown key; delete the line to silence it.
- Switching from Classic or Scroll to Ocean while windows are open now counts those windows as apps too. Before, an `ext-workspace` bar and the number keys under Ocean only saw windows opened after the switch.
- Fixed a crash when sharing a single window through the screencast picker to an app using DMA-BUF, and added `screencast { dmabuf = false }` to force shared-memory casts.
- When TideWM panics, it now appends a crash report and backtrace to `$XDG_STATE_HOME/tidewm/crash.log` (default `~/.local/state/tidewm/crash.log`, rotated at 256 KiB) so it survives a relog.
- With the `accessibility` feature, the screen reader hears and can grab keys on the lock screen again, as on GNOME and KDE, so a blind user can unlock the session. Only the screen reader itself can use the keyboard monitor, so no other program receives those keys. The Ctrl and Alt protection for VT switching stays.
- Security, with the `accessibility` feature: only the running screen reader (the owner of the bus name `org.gnome.Orca.KeyboardMonitor`) can now grab or watch keys through the keyboard monitor, as on GNOME and KDE. Any other program on the session bus is refused with an access-denied error, so it can no longer read what you type. A screen reader that quits or loses that name loses its grabs.
- With the `accessibility` feature, the screen reader no longer grabs or sees keys while the focused window holds a keyboard-shortcuts inhibitor, such as a virtual machine or remote desktop, so those keys reach the window.
- The Lua memory cap for Wave scripts is now 256 MiB (it was 64 MiB) and has a setting: `lua_memory_limit = 512MiB` (from `1MiB` to just under `4GiB`). A script that goes past it gets a Lua error, the compositor keeps running and logs a warning once.
- Under Ocean, a bar that speaks `ext-workspace-v1` (waybar's workspaces module, for example) now shows the open apps as its workspaces, and clicking one centres the camera on that app, like the number keys. Before, it showed an empty list. Clicking never switches a hidden Classic workspace or runs a `workspace_rule` command.
- Global shortcuts through the portal. Discord push-to-talk, OBS hotkeys and other apps that use the GlobalShortcuts portal now work while another window has focus: holding the key keeps the shortcut active and releasing it ends it, and the key never reaches the focused window. An app gets the trigger it asks for when no Wave bind or other app uses it; otherwise give it one with `bind <chord> { "global-shortcut:<app_id>:<id>" }`. `tidectl global-shortcuts` lists every shortcut, its trigger and why one has none, and `tidectl global-shortcut <app_id>:<id>` fires one once. Needs the `screencast` build and the updated portal files.
- Window titles and other compositor-drawn text show CJK characters (and any other script the bundled font lacks) instead of empty boxes, using a system font found through fontconfig. Latin text looks the same, nothing is loaded when no such character is on screen, and a machine without fontconfig or the font keeps the old boxes.
- New `hide-layer`, `show-layer` and `toggle-layer <namespace> [output]` actions (keybinds and `tidectl`) hide a layer-shell surface such as a bar or wallpaper by namespace, on one monitor or all of them, without editing the shell's config. A hidden layer is not drawn, takes no input or focus, and gives its reserved space back to windows; showing it restores everything. `tidectl hidden-layers` lists what is hidden, and `tidectl layers` marks hidden surfaces. Nothing is saved: a restart shows everything again.
- `set-workspace-name` with a control character in the name now answers "invalid workspace name" instead of "unknown action".
- Screencasts can now hand frames to the app on the GPU (DMA-BUF) instead of copying every frame through system memory. OBS and other apps that import DMA-BUF get the frame rendered straight into their buffer, which saves a GPU readback and a full-frame copy per frame. Apps that cannot take DMA-BUF, and output casts while a layer rule sets `block_capture`, keep getting shared memory as before. On by default; set `screencast { dmabuf = false }` to force shared memory.
- A shell that is already running can now pick the screen-share source over IPC instead of TideWM spawning a program per request: set `screencast { chooser_ipc = true }`, subscribe to `screencast-choose` (`tidectl subscribe screencast-choose`) and answer with `tidectl screencast answer <id> '<response-json>'`. The request and answer are the same JSON as `chooser_cmd`. With no shell subscribed, no answer in `chooser_timeout`, or an invalid answer, TideWM shows its built-in picker. A working `ipc-chooser.py` example is included with the chooser files. Monitors in the request now also carry `refresh_mhz`.
- The screen-sharing picker is redesigned. It names the app that is asking, with its real icon, and dims every screen behind it. Screens and Windows get their own tabs. The Screens tab draws your monitors where they really sit, each with a live preview, its make and model and its resolution and refresh rate, plus a "Share a new virtual screen instead" button when the app allows it. The Windows tab shows each window as a card with a live preview, its app icon, title and app name. A switch at the bottom lets the app remember your choice when it supports that, and the Share button names what you picked and stays off until you pick something. Nothing is shared until you press Share, Enter or double-click a source. With animations on, the picker fades in and out. The mouse wheel and absolute pointer motion (a nested session or a virtual machine) no longer reach the window under the picker.

## 0.92.29 · 2026-12-09: Live overview, spread, portal restore, refresh-rate casts and Wave upgrades

- The spread no longer pops its cards of other workspaces out when it closes (or in when it opens). They fade with the zoom, on the same motion as the cards that fly back to their windows, so nothing is left drawn over the desktop at the end. With animations off nothing changes.
- Screencasts now run at the refresh rate of the output they show instead of a fixed 30 fps, so OBS on a 180 Hz monitor can record at 60, 144 or 180. A client that asks for a lower rate gets it, and a cast never sends faster than the output repaints. `screencast { max_fps = N }` (1 to 1000) caps it; without it there is no cap. `tidectl screencasts` shows the highest rate offered.
- Fix a crash when a window needed more than 95% of a tiling split, for example Firefox on a very small output or at a fractional scale. TideWM now keeps that window's minimum size and never panics.
- Screen sharing can now remember what you picked across logins. Apps that ask the portal to persist their choice (OBS, browsers and others) get their monitor, window or virtual display back without the picker. A monitor is found again by its make, model and serial even if its connector name changed, and a window by its app id when only one is open. `screencast { restore = false }` turns it off, and `remember_default` sets whether "remember" starts on.
- A second overview mode, the spread: `toggle-overview:spread` (or `overview-open:spread`, `tidectl overview open spread`) lays every window of the output out as a live card in one flat grid, like Exposé. Windows of other workspaces are faded, and picking one switches to its workspace. Each card has its title under it, middle click on a card closes that window, arrows or `hjkl` and Tab move around the grid, Enter or Space or a click picks, Escape or a click on the background closes. Cards never overlap and never grow past their window's real size. New `overview { }` keys: `spread_scope`, `spread_padding`, `spread_max_upscale`, `spread_titles` and `spread_fade`. The bare `toggle-overview` still opens the rows.
- Lua errors in a Wave config now name the right line. Syntax and runtime errors, tracebacks and `on` handler failures used to point one or more lines off whenever the file had comments, blank lines, blocks or `script { }` above the error.
- Wave accepts one-line blocks: `border { width = 2 }` works like the multi-line form. Separate several settings with spaces or `;`, nest blocks (`input { touchpad { tap_to_click = true } }`), and put a `;` before a nested block that follows a setting. `wavefmt` rewrites one-line blocks to the multi-line form.
- A Wave config that runs a badly backtracking pattern, such as `string.find(string.rep("a", 50000), string.rep("a*", 40) .. "b")`, no longer freezes TideWM for minutes. Wave's `string.find`, `match`, `gmatch` and `gsub` now stop a call that does too much work with a normal config error (`pattern too complex`) at the file and line, and a reload that hits it keeps the previous config. `string.rep` and oversized strings are bounded too. Ordinary patterns, including parsing `key = value` lines in long strings, are unaffected, and real configs do not use these functions.
- A live workspace overview for Classic and Scroll, off by default. Set `overview { live = true }` and `toggle-overview` zooms the desktop out into one row per workspace, drawn from the real windows, so a video or terminal on another workspace keeps moving. Click a card, or use the arrow keys, Tab and Enter, to switch to that workspace and focus the window; Escape closes it. The selected card wears your active border and the one under the pointer a faint version of it. Scroll rows can be cut at the screen edge (the default) or spill sideways with `overview { clip = false }`. `tidectl overview`, `overview-open`, `overview-close` and an `overview-changed` event let scripts and shells follow it. With `live = false`, and under Ocean, `toggle-overview` keeps opening the schematic grid as before.
- The live overview got three changes, all under `overview { live = true }`. A Scroll card cut by the row edge keeps its border, shadow and rounded corners and ends in a straight cut, instead of losing all three. Windows parked in the Depth Deck show at the end of their workspace's row, after the last window, as small cards dimmed by `overview.dim` with the same rounded corners; the arrow keys and Tab reach them after the windows, and picking one brings it back and focuses it. While the overview is open it takes the keyboard even from a bar or launcher, and gives it back when it closes (to the launcher if it is still there, to the picked window if you picked one, even over a launcher that asked for the keyboard exclusively). `overview-open` no longer refuses when a layer surface holds the keyboard; it still refuses while the session is locked.
- Fix the portal and Mutter ScreenCast D-Bus objects failing to introspect in strict clients (dbus-python, gdbus). Their XML was ill-formed, so clients had to skip introspection.
- `screencast { chooser_cmd = ... }` lets a shell or script pick the screen-share source instead of TideWM's own picker. The program gets the monitors and windows as JSON and answers with one JSON line. If it fails, times out or answers nonsense, TideWM logs it, shows a toast and opens its built-in picker, so sharing never gets stuck. Nothing changes unless you set the key. `tidectl chooser-test` checks a chooser without a compositor and `tidectl chooser-schema` prints the protocol schemas.
- `rule { max_fps = N }` caps how often an unfocused window gets frame callbacks, from 1 to 1000 a second, so an app that redraws on every callback (a video, a music app, a browser) stops driving the output at full refresh rate. It is off unless you set it, and the focused window is never limited. Apps that pace themselves only through FIFO are not limited.
- `rule { max_fps = off }` cancels a cap an earlier matching rule set. While a bar, launcher or on-screen display holds the keyboard, the window you were using stays the focused one and keeps its full frame rate.
- Limit native pointer-motion redraws to outputs the cursor can touch.
- Skip offscreen framebuffer setup when a window or layer backdrop has no damage.
- Trackpoints and trackballs can have their own libinput settings in `input { trackpoint { } }` and `input { trackball { } }` (same keys as `mouse { }`, applied on top of it). `input { device "<name>" { } }` also takes `scroll_method`. Nothing changes unless you set these keys.
- `cursor { theme = "...", size = N }` sets the cursor theme and size for TideWM and every program it starts, without writing `XCURSOR_*` into `env { }`.
- Classic and Scroll workspaces can now be renamed at runtime (`set-workspace-name`, `unset-workspace-name`, optionally targeting `--workspace <ref>`) for the current session; configured `workspace_name` entries stay the defaults and return on config reload.
- Classic and Scroll workspaces can now be reordered on the same monitor with `move-workspace-up`, `move-workspace-down` and `move-workspace-to-index <n>`, moving windows, names, layouts, Depth Deck entries and Scroll offsets together while updating IPC and `ext-workspace-v1`. In Ocean, all workspace rename and reorder actions return an IPC error (`Ocean has no workspaces`).
- `workspace_rule { }` now accepts `output = "<name or description>"` (matching connector names or `make model serial` monitor descriptions like `output { }` blocks): the workspace opens on that output when connected and falls back to the focused output otherwise.
- Config warnings show the source file and line when available. Misspelled
  settings and blocks suggest the closest valid name in the warning panel,
  `tidectl diagnostics`, and `TideWM --validate`.
- Closing a laptop lid with an external display enabled moves windows and
  workspaces off the built-in panel. Opening the lid brings the panel back.
- Keyboard, pointer, or touch input wakes monitors put to sleep by a TideWM
  power action. The waking key press is consumed.
- The Depth artwork decoder reuses one thread when you change the image
  instead of starting a new one each time, so it leaves less memory behind.
- Apps can use the Wayland alpha modifier to set surface opacity.
- Focused apps can request pointer warps within their own surface.
- Wayland clients can schedule when a surface commit takes effect.
- Wayland games can pace FIFO updates against display refreshes.
- With Depth on, a window whose dialog has focus (a Save dialog, a file
  picker) no longer falls asleep behind it.
- In Ocean, bars that use ext-workspace (waybar's `ext/workspaces`) show no
  workspaces, since Ocean has none, and clicking a stale one does nothing.
  Bars can no longer switch workspaces while the screen is locked.
- Taskbars can no longer close, maximize or fullscreen windows while the
  screen is locked.
- Wave config scripts are capped at 64 MiB of Lua memory, so a runaway
  script fails with an error instead of eating the compositor's memory.
- On a real session the Wayland seat now carries the system seat's name
  (`seat0`) instead of `winit`.
- With the `accessibility` feature, a screen reader no longer hears keys
  typed on the lock screen, and it can no longer hold Ctrl or Alt back
  from Ctrl+Alt+F<N> VT switching.
- List input devices with `tidectl devices` and watch for additions and
  removals with `tidectl subscribe device`.
- Shells and scripts can now inspect and stop live screencasts over IPC:
  `tidectl screencasts` (`--json`) lists active output and window casts with
  target, client, start time, size, frame rate and cursor mode;
  `tidectl screencast stop <id>` (action `screencast-stop:<id>`) stops a cast
  cleanly through the same portal/Mutter teardown path; and
  `tidectl subscribe screencast` streams `screencast-started` and
  `screencast-stopped` events. Builds without `--features screencast` answer
  `screencast support not built`.
- `tidectl perf` now names what makes each output draw frames. Under every
  output it prints the frame, redraw request and empty frame rates and the
  busiest sources per second: a window by its app id, a layer surface as
  `layer:<namespace>`, other surfaces as `role:<name>`, and TideWM's own
  code as `call:<file>:<line>`. `tidectl perf --json` carries the same
  counts, so a busy output with nothing on screen can be traced to the
  client or code behind it. Works in nested sessions too.
- An animated border no longer makes its monitor redraw on every refresh.
  The new `border { animation_fps }` option (default 60, `0` follows the
  monitor's refresh rate as before) draws the border animation at that
  rate. On a 180 Hz monitor with only a focused animated border on screen
  this cuts the redraws to about a third. The gradient and pulse keep the
  same speed. Anything else animating on that monitor still draws at full
  rate, and client updates and input still show up at once.
- The animated border no longer adds frames next to a busy monitor. When
  a video wallpaper or another client already redraws the monitor at its
  own rate, the border moves on those frames instead of waking the monitor
  for its own step, so the two no longer interleave into about twice the
  frames. The border speed and look are unchanged, and a monitor with only
  the border still draws one frame per step.

## 0.92.0 · 2026-12-02: Config diagnostics, monitor identity, IPC queries and new actions

- Showing a scratchpad now moves keyboard focus to its window, and hiding
  it gives focus back to the workspace underneath. Before, in Scroll the
  keyboard stayed on a window of the workspace you had just left, so
  typing went into a window you could not see.
- `tidectl` now answers with an error for a workspace name, Ocean bookmark
  or mode that does not exist (`tidectl workspace web` without a
  `workspace_name` for it, `tidectl mode typo`), instead of saying `ok`
  and doing nothing. Keybinds behave as before.
- A flood of `tidectl` connections no longer writes one log line per
  refused client; TideWM logs once every 10 seconds with a count.
- The `workspace_name` and `workspace_gaps` examples in the documentation
  now show the quoted form (`workspace_name = "3 web"`) that actually
  parses.
- An `output` block can now address a monitor by its `make model serial`
  description (as `tidectl outputs` prints them) as well as by connector
  name, so the same block follows the monitor to whichever port it is
  plugged into.
- Misspelled keys and unusable values inside `rule { }`, `layer_rule { }`
  and `workspace_rule { }` blocks now show up in the error panel and
  `tidectl diagnostics`, with a "did you mean" suggestion when the key
  name is close to a real one.
- Unknown top-level config keys and blocks now show up in the error panel
  and `tidectl diagnostics` with a "did you mean" suggestion, and blocks
  that moved to a new name (like `corners`) are told the replacement.
- Colors written without letters or with an `E`, like `00000000` (fully
  transparent), `00112233` or `1E0000`, now work in the config. Before,
  they were read as numbers: `00000000` was rejected, `00112233` quietly
  became a different, opaque color and `1E0000` became `1`. Abyssal's
  transparent shadow theme hit this. (#27)
- Every config warning now shows up in `tidectl diagnostics`,
  `tidectl doctor`, `TideWM --validate` and the on-screen warning panel,
  not just in the session log. Before, only shader and Ebb warnings did.
  This includes unknown actions in `switch_events` and touchpad gestures,
  and `--validate` prints each warning once. (#28)
- `tidectl eval` and config expressions now read the merged section when a
  config defines the same section more than once, for example `border { }`
  in two included files. Before, `border.active_from` could answer the
  earlier block's value while the later one was the one applied. The
  `tidectl --help` and docs examples for `eval` now use `tide.workspace`,
  which works on any config.
- A window's water ripple now stays on its window when the view moves: a
  workspace slide or switch, a Scroll camera move or an Ocean canvas pan no
  longer leaves the ripple behind above or below the window. A window on a
  hidden workspace no longer ripples over the workspace you are looking
  at. Ripples with `anchor = cursor` stay where the pointer was.
- `tidectl pick-color` over an opaque menu that a bar opens on top of a
  `block_capture` window now returns the menu's color instead of black.
- A window that asks for fullscreen before it first appears now gets the
  full screen size from its first configure instead of a tile size first,
  and one that cancels the request before appearing no longer opens with
  the fullscreen size.
- Turning `adaptive_sync` on or off on a still screen, for example in a
  paused fullscreen game, now reaches the monitor right away instead of
  waiting for something on screen to change.
- Screencasting a single window no longer stops on its first frame when
  the window has shadow margins or an open menu. Windows too large to
  capture are left out of the screencast window list instead of offering a
  stream that never shows a frame.
- An Ocean camera glide over a settling floating window no longer makes
  TideWM spin the CPU between frames until the glide ends.
- Switching engines no longer leaves a fullscreen window claiming a monitor
  it is not on. A fullscreen window moved from an unplugged monitor stays
  fullscreen where it lands, and when two fullscreen windows from one
  shared Ocean reef end up on the same monitor, the second leaves
  fullscreen.
- Locking the screen with a finger or pen on a window no longer lets that
  finger's release or the pen's next tap reach the window behind the lock;
  the next touch goes to the lock screen. Opening the screencast picker or
  the minimap mid-touch no longer leaves the window waiting for a release.
- Reattaching a floating window with an enormous remembered size now stops
  reef growth at a sane limit instead of overflowing its coordinates.
- An Ocean reef declared with an out-of-range coordinate or size now ignores
  just that value with a warning and keeps the rest of the reef, instead of
  breaking the tiling and split maths.
- Opening the screen-share source picker on a very small output no longer
  crashes TideWM.
- Apps spawned by TideWM no longer inherit the host's `DISPLAY` when
  xwayland-satellite is disabled or failed to start, so a nested session
  no longer hands X11 apps the host's X server. An explicit
  `env { DISPLAY = ... }` still wins.
- Removing a key from `env { }` now also clears it from the D-Bus activation
  environment, not only from the systemd user manager, so apps launched by
  D-Bus stop seeing the removed value after a reload. Environment updates
  from quick successive reloads are now applied in order.
- A hung xwayland-satellite no longer holds up startup for minutes: X11 is
  disabled after one timed-out attempt instead of retrying every display
  number.
- `tidectl --help` now lists the `layout` alias, `eval`, the `reload`
  shorthand and the short `-w` / `-o` flags.
- `tidectl --help` now lists the `ebb` event channel and calls the list
  channel names, matching what `tidectl subscribe` accepts.
- `tidectl --help` now says to give `--socket` before the command, for
  example `tidectl --socket <path> outputs`, and that `-h` is global help
  only before the command.
- `tidectl perf --window` now rejects values over 86,400 seconds with an
  error before sampling, instead of crashing.
- A new `focus-window-previous` action focuses the window you were on
  before this one, even on another workspace, and pressing it again
  alternates between the two.
- A new `focus-workspace-previous` action jumps back to the workspace you
  were on before, and pressing it again alternates between the two.
- New `power-off-monitors` and `power-on-monitors` actions set every monitor
  on or off directly instead of toggling, so a script or idle daemon can ask
  for the state it wants.
- A new `center-window` action puts the focused floating window in the middle
  of its monitor.
- `tidectl subscribe` rejects an unknown channel name before connecting,
  and its help lists every channel including `ebb`.
- `tidectl completions bash|zsh|fish` prints a shell completion script for
  every command and subscribe channel.
- `tidectl --version` (or `-V`) prints the client's own version and exits
  without contacting the compositor.
- `TideWM --validate` checks a config file from a shell, a packaging
  script or CI without starting a session; `--strict` makes warnings fail
  the check too.
- The docs now list `drag_modifier` instead of the removed
  `pointer_modifier`, state that `welcome_hint` is off unless the config
  sets it, and give the real default ripple and caustics colors.

- The animation docs now quote `cubic-bezier(...)` curves and show multi-line
  blocks, the ripple example uses a real list, and the depth example uses
  `app_id_regex` in a multi-line rule, so all of them parse as written.

- The docs now name the Depth Deck block `depth_deck`, say that Classic and
  Scroll share it, say that `corners { }` is only a rule alias, and no longer
  offer the removed `rgb(...)` color form for `snap.preview_color`.
- The docs now cover the `physics { }` block and the per-app `float_physics`
  rule key, the caustics idle frame-rate decay (`idle_fps`, `idle_after`),
  and the Wave examples that did not load now do.

- Newer GTK and Mesa clients can destroy their registry object explicitly
  (`wl_fixes`) instead of keeping it until they disconnect.
- A bar switching workspaces through `ext-workspace-v1` now sees the switch
  happen when it commits its batch, as the protocol says, instead of
  instantly on each request.
- Remote-desktop tools such as wayvnc can move the pointer, click and
  scroll through the virtual-pointer protocol, handled like a real mouse.
- Newer clipboard managers that speak the newer `ext-data-control-v1`
  protocol (recent `wl-clip-persist` and `cliphist`) now work next to the
  existing `wlr-data-control` support.
- Terminals and other apps can ring the system bell: TideWM reports it as a
  `system-bell` event (channel `bell`) so a shell can flash or play a sound,
  and rapid rings are throttled.
- New `input { track_layout = window }` option: each window remembers its
  own keyboard layout, so switching focus between a Russian and an English
  window no longer needs a manual layout switch. The default `global` keeps
  today's behaviour.
- New `toggle-windowed-fullscreen` action (and `tidectl` action): the
  focused window believes it is fullscreen, so presentations hide their
  toolbars, while TideWM keeps it in its tile or floating rect and keeps
  every other window visible. The `windows` query reports it as
  `windowed_fullscreen`.
- A specific mouse or touchpad can now be tuned or turned off with
  per-device acceleration, scrolling, button and `enabled` settings in
  `input { device "<name>" { } }`. A device with `enabled` set is skipped
  by `toggle-touchpad`.
- `input { numlock = true }` turns Num Lock on when the session starts.
- Mice and trackpoints can now be configured with an `input { mouse { } }`
  block for acceleration, natural scrolling, left-handed buttons, middle
  emulation and scroll method.
- TideWM now advertises `wp-content-type-v1`, so games and video players
  can say what they show. Window listings report the value as
  `content_type`; nothing about how windows are drawn or paced changes
  yet.
- `tidectl binds` (IPC `binds`) lists every active keybind, including
  mode binds, so a shell can draw a cheat sheet without parsing the
  config file itself.
- Window listings, including the `windows` query, now carry `focus_rank`
  so a task switcher can order windows by recent use without polling the
  compositor's own Alt+Tab state.
- `tidectl cursor-position` (IPC `cursor-position`) reports where the
  pointer is and which monitor holds it, so a shell can open launchers
  where the user is looking.
- `tidectl version` reports the running TideWM's version, git commit and
  IPC revision without pulling the full diagnostics.
- Setting a duration to zero now means immediate for `buoyancy.settle`,
  `swim.snap_duration_ms`, `animations.interactive.half_life` and
  `depth_deck.animation_duration_ms`, as the docs already said, instead of
  the value being ignored.
- Window rules can match `xdg-toplevel-tag-v1` tags with `toplevel_tag`, which
  apps keep stable across title and app-id changes, and `windows` now reports
  that tag.
- `tidectl window-rules <ID>` now shows which `rule { }` blocks apply to a
  window, so a rule that never fires is easy to find.
- Window rules can now exclude apps by pattern too: `app_id_regex_not` and
  `title_regex_not`.
- Window rules can now exclude apps: `app_id_not` and `title_not` match every
  window except the listed ones.

- Changing a monitor's mode while a tearing game is fullscreen no longer
  risks a black screen or a stuck frame, and a failed change that is undone
  no longer leaves the cursor or the picture out of date.
- Turning `adaptive_sync` on or off while a tearing game runs now takes
  effect right away instead of when tearing stops.
- Leaving tearing mode no longer slowly leaks kernel memory, and with VRR
  on it no longer stalls one frame each time.
- Tearing now works in a fullscreen game while the pointer is on another
  monitor, and no longer drops to vsync when something redraws before the
  game sends a new frame.
- A tearing game that uses only two buffers no longer freezes waiting for
  one of them back. Games with three or more buffers, including slow ones,
  keep tearing without extra vsync frames.
- Turning a monitor off is refused while you are switched to another
  console, so a failed change can still be undone.
- Turning a monitor on and moving or turning off another in one change
  (for example with `wlr-randr` or `kanshi`) now puts the new monitor where
  you asked.
- An animation on one monitor no longer makes TideWM wake at that monitor's
  refresh rate for the others: an animated border, a ripple or floating
  physics now only paces the monitor that shows it, which saves CPU on
  multi-monitor setups. Animations look the same.
- `tidectl pick-color` over a bar or menu that sits on top of a
  `block_capture` window now returns the bar's color instead of black.
  Anything translucent on top still reads black, so the window never shows
  through.
- Clicking with the move modifier on a window in a zoomed Ocean view, without
  moving the mouse, no longer makes the app see the pointer jump to the
  wrong spot.
- In the nested session, a window animating on the workspace you switch to
  keeps animating instead of stalling until something else redraws.
- Window screencasts and screenshots refuse a window that grew past the
  size limit after the capture started, instead of allocating it.
- Remembered floating sizes (`persistent_size`) keep at most 256 apps, with app
  ids cut to 128 bytes. Past 256, an arbitrary older app is forgotten.
- Named scratchpads must now be 1 to 64 bytes long with no control characters;
  anything else is skipped with a warning. Toggling a name nothing was moved to
  does nothing instead of creating an empty scratchpad.
- A Wave `include` that points at a pipe or device is refused with a warning
  instead of freezing config loading.
- Switching engine during a Scroll workspace slide no longer leaves a stale camera
  animation behind.
- Switching to Ocean after every monitor was unplugged and a virtual output added
  no longer loses the windows of the unplugged monitors. They land on the first
  live output.
- Switching from Ocean to Classic or Scroll keeps a fullscreen or maximized window
  on the monitor it was fullscreen on, even with a shared canvas.
- Swapping workspaces between monitors now also moves parked Depth Deck windows
  and keeps monitor pins attached to their windows.
- Moving a tab group's window to another workspace keeps the group there, so
  jumping to a hidden tab goes to the right workspace.
- Floating or pinning a tile that is part of a tab group no longer strands the
  other tabs. The group breaks up and the next tab takes the tile.
- Ocean currents now push floating windows in the Ocean engine. They used to run
  only for Classic and Scroll floaters, so Ocean windows never felt them.
- Monitors now report their real make, model and serial (read from the
  monitor itself) to `wlr-randr`, kanshi and `tidectl outputs`, so kanshi
  can match a monitor by its description. Every monitor also lists a
  preferred mode, even when its connector does not mark one.
- Monitors without an `output` block now come up at their highest refresh
  rate at native size, instead of the 60 Hz mode many high refresh monitors
  flag as preferred. On laptops this can use a bit more power; set `mode`
  to choose.
- Monitors without a `scale` now get one from their physical size: HiDPI
  laptops and 4K monitors scale up (a 14 inch 2880x1800 laptop gets 1.75, a
  32 inch 4K monitor 1.25), while common 1080p and 1440p desktop monitors
  stay at 1. A `scale` in your config still wins.
- On monitors with fractional scaling, a window's border no longer looks
  thicker along one edge or flickers while a terminal keeps updating its
  text. The border width is rounded to whole screen pixels.
- File pickers and dialogs now float over their window without rules,
  including portal file choosers that open from another process. Firefox
  and Chromium Picture-in-Picture players float by default too.
  `rule { tile = true }` keeps a window tiled.
- The welcome card is new: a wide card with a greeting, your keys for a
  terminal and an app launcher (with the tool it found, or what to install
  when there is none), the main window and workspace keys, where the docs
  are, and a four-step first config edit. It always shows your own keys
  and stays sharp on scaled monitors.
- New configs are much shorter. `config.wave` now holds only what people
  usually change, each part with a short note and a link to the full docs.
  Lines that only repeated a default are gone. Your existing config is
  never rewritten.
- Java apps no longer open as blank windows, and Qt apps run as Wayland
  apps (falling back to X11), without any `env { }` lines. TideWM only sets
  these when you have not; an empty value in `env { }` turns one off.
- Touchpads now have tap to click, tap and drag, and disable while typing
  turned on out of the box. Set any of them to `false` in
  `input { touchpad { } }` to turn it off. Natural scrolling is unchanged.
- TideWM now uses the cursor theme and size from your GTK or KDE settings
  when you have not set `XCURSOR_THEME`/`XCURSOR_SIZE`, and passes them on
  to the apps it starts, X11 apps included. `env { }` still wins.
- New configs come with working keys for a terminal (`Super+Return`), an app
  launcher (`Super+D`), volume, screen brightness and screenshots (`Print`
  saves the screen, `Shift+Print` copies an area). Each one uses the first
  matching tool you have installed and does nothing if you have none. The
  `terminal` setting now really picks what `Super+Return` opens; leave it out
  and TideWM finds a terminal for you.
- Depth is now a screensaver for apps you leave in the background, like a
  chat or music app. After `after` without focus the window falls asleep:
  it is drawn dimmed, grey, as its last frame, or covered with a color or
  image, and the app stops spending CPU and GPU on drawing while music,
  calls, downloads and notifications keep going. Apps playing or recording
  audio, using the camera, sharing or being shared, fullscreen, or keeping
  the screen awake never fall asleep. The first click wakes a window without
  reaching the app (`wake = hover` wakes on hover instead), and keyboard
  focus always wakes it. Sleeping windows keep their rounded corners and
  border. The config is now `enabled`, `after`, `wake`, `look`, `color` and
  `image`; old keys still load (an old `background` becomes `look = image`)
  and the retired tier keys are ignored with one warning.
- `wlr-randr`, `kanshi` and `wdisplays` can now list every mode a monitor
  offers, switch modes, and turn monitors off and on. A change that fails
  puts every monitor back the way it was. Reloading the config applies
  `output { mode, enabled }` live too.
- Ebb's periodic memory check no longer holds up the compositor for about a
  millisecond each time: its slowest reads now happen on a small background
  thread. NVIDIA setups that saw the "sample-cost" finding should no longer
  get it.
- X11 apps (Steam, Chromium and Electron apps, Qt 6) now draw at the largest
  monitor scale, so on a 1.25 monitor they match Wayland apps instead of
  looking 20% smaller. Apps that read the scale at startup need a restart
  after a scale change. `xwayland { pin_x11_scale = false }` turns it off.
- Fullscreen windows scanning out directly on native DRM atomic outputs can
  now present with tearing (async page flips). Opt in globally with
  `allow_tearing = true`, per monitor in `output { allow_tearing = ... }`, or
  per app in `rule { allow_tearing = true | false | force }`.
- While a fullscreen game tears, moving the mouse no longer drops it back to
  vsync. Only cursor image changes still cost one vsync frame. Turn this off
  with `async_cursor_move = false` if the cursor misbehaves on your GPU.
- Mouse-wheel scrolling in X11 apps built on Chromium (the Steam client,
  Electron apps) no longer loses steps after the mouse moves. It had felt
  slow and jerky in every engine.
- On fractional-scale monitors the mouse cursor now uses the GPU's hardware
  cursor plane, as it already did at whole-number scales. A visible cursor no
  longer stops fullscreen games from scanning out directly or tearing.
- Updated Smithay to its latest upstream version. Building TideWM now needs
  Rust 1.88 or newer.
- New `tidectl pick-color [--timeout <seconds>]` (IPC
  `{"request":"pick-color"}`): your next left click prints the color on
  screen under the pointer, like `#1e2030  rgba(30, 32, 48, 255)  HDMI-A-2 @
  1234,567`, read at the monitor's real scale. Escape, another button or the
  timeout print nothing. Windows and layers with `block_capture` read as
  black.
- A config or `tidectl eval` value that refers to itself, or nests very
  deeply, is now an error instead of crashing TideWM. Config Lua only loads
  source text, never precompiled bytecode.
- A terminal hidden by window swallowing no longer disappears when you
  switch to Ocean: it comes back beside the app it launched, since Ocean has
  no swallowing.
- `tidectl outputs --json` and every other query now print JSON when
  `--json` comes after the command, as the docs said. New
  `tidectl diagnostics` shows the running build, backend, engine and config.
- X11 apps and games on a fractional-scale monitor receive clicks where the
  cursor is. They could get coordinates at another scale (clicks missing
  buttons) until the window was re-entered, for example by toggling
  fullscreen.
- X11 games that still clicked off-target on a fractional-scale monitor
  (Dota 2 in fullscreen) now get the right scale on their own, without a
  windowed and fullscreen toggle.
- Switching from Ocean back to Classic can no longer make windows vanish
  when a Classic workspace already held windows. Ocean's windows now move to
  the next empty workspace on that monitor instead.
- A color setting that contains an emoji or other non-ASCII text, for
  example from `tidectl depth set --color`, no longer crashes the
  compositor. It is rejected like any other bad color.
- A wallpaper or desktop widget on the background or bottom layer that
  asks for exclusive keyboard focus no longer locks every window out of
  focus. Only top and overlay layers can hold it.
- A new window that asks for fullscreen before it appears no longer pulls
  another fullscreen window out of fullscreen. The hand-over now happens
  when the new window really maps.
- Taskbars and docks that connect after a window exists now see right away
  whether it is active, fullscreen or maximized, instead of an empty
  state.
- Depth's media detection no longer drops its PipeWire connection for 30
  seconds on routine harmless errors, so a video that just started is not
  treated as idle.
- Windows no longer stay frozen (asleep under a deep Depth look) after a
  config reload that changes the Depth look, or after being swallowed and
  restored.
- While the session is locked, a panel can no longer open a grabbing popup
  menu, Super+scroll no longer zooms Ocean or pans a Scroll column,
  focus-follows-mouse and its Depth wake stay off, a waiting `pick-window`
  or `pick-color` is cancelled, and a running Scroll swipe or swim gesture
  is ended. Touch and tablet taps no longer reach windows behind the
  screencast picker or the minimap peek.
- A monitor scale far outside the normal range no longer makes the welcome
  card allocate huge memory or crash.
- A monitor that reports a zero or negative refresh rate no longer crashes
  the compositor when a frame flips.
- A virtual output can no longer take the name of a physical monitor that
  is turned off, so the monitor comes back under its own name.
- Screen sharing a window no longer offers a window that is already
  closed, and keeps its size right when the window moves to another
  monitor.
- A font file that was missing when the config loaded is now picked up on
  the next config reload.
- `buoyancy.settle`, `swim.snap_duration_ms`,
  `animations.interactive.half_life` and `depth_deck.animation_duration_ms`
  now accept `0` and act immediately, instead of quietly keeping the
  default.
- A color that fails to parse no longer gets a warning suggesting an
  `rgb(...)` form that Wave does not support. The warning now names the
  accepted `#RRGGBB` or `RRGGBB` spellings.
- A bad `caustics.idle_fps` or `caustics.idle_after` value now gets a
  warning that shows the list form the key expects, with the correct key
  name.

## 0.91.42 · 2026-11-30: Direct scanout, group-tab effects, and Scroll fixes

- In Scroll, pointer coordinates stay aligned with a resizing window while its
  size animation plays, instead of drifting away from the drawn frame.
- The DRM backend lets eligible fullscreen DMA-BUF buffers reach the
  direct scanout test.
- `tidectl perf` reports async flip support and counts a cursor as a
  fullscreen scanout blocker when it falls back to composition.
- Group tabs can crossfade the active highlight and draw a shadow. You can
  enable either effect in `tabs { }`.
- Translucent tabs can show frosted glass. Enable it with `tabs { frost = true }`.
- In Scroll, you can group neighboring tiles even with a floating window
  between them.

## 0.91.41 · 2026-11-26 — The pointer stays above the minimap

- On outputs using the compositor's software cursor, the mouse pointer could
  disappear behind a full-screen minimap or another compositor overlay. The
  pointer is now drawn in front of every overlay.
- The minimap's optional marker can be turned off with `cursor_shape = none`;
  the real cursor is visible over the map, so there is no second pointer.

## 0.91.40 · 2026-11-26 — New Ocean windows appear where you are looking

- A new window that takes focus in Ocean is brought into view, even when the
  camera had been panned or travelled away first. Before, it opened beside the
  focused window off-camera and nothing seemed to happen until you switched
  engines or travelled back.
- With a virtual monitor attached, a new window no longer falls back to an
  output nobody can see when neither a window nor the pointer reports one.

## 0.91.39 · 2026-11-26 — Softer compass and minimap glow

- Compass cues no longer show a hard square around their light when the glow is wide; the light fades out in a circle.
- Minimap glows fade with distance instead of looking like a second solid border, small panels have clean rounded corners, and window boxes lost the dark notches at their corners.

## 0.91.38 · 2026-11-26 — Customizable Ocean minimap and compass

- The Ocean minimap can be restyled piece by piece (backgrounds, boxes, glow, labels, font, pointer marker), made smaller and placed in a corner, and is sharp at fractional scale.
- The compass cues ordinary off-screen windows separately from deep and urgent ones, each with its own color and on/off switch, and can shrink with distance, sit further from the edge, pulse for urgent windows and show titles. Screenshots and screencasts now include the compass.

## 0.91.37 · 2026-11-26 — Customizable group tabs

- Grouped-window tabs follow your theme now: border colors and gradients, rounded corners, and sharp text at fractional scale. A new `tabs { }` block picks a title bar or a slim indicator on any edge, and sets colors, sizes, font and gaps. By default the tabs take their own space instead of covering the window's first line, and they no longer draw over floating windows.

## 0.91.36 · 2026-11-25 — Virtual monitors

- New `virtual_output <name> { mode = 1920x1080@60 }` blocks and `create-virtual-output` / `remove-virtual-output` actions add monitors with no screen behind them: a real output with its own workspaces, for streaming to another device or parking windows. They draw only while something captures them, the cursor never wanders onto them, and removing one brings its windows back to a monitor you can see.

## 0.91.35 · 2026-11-25 — Say what keeps a fullscreen window off direct scanout

- `tidectl perf --json` now names what is drawn above a fullscreen window (`fullscreen_above_by`: a layer namespace, a window app_id or a TideWM element), and no longer counts the hardware cursor as a blocker.

## 0.91.34 · 2026-11-25 — Locked-pointer games keep their aim in Scroll

- In Scroll, clicking in a game that captures the mouse (Minecraft, CS2) could snap the camera straight down. Before each click, after any window opened or closed, and on similar refreshes, TideWM re-sent the pointer's frozen position to the game, which read it as the cursor jumping. A captured pointer now gets only relative movement while the game stays under it. Classic was not affected.

## 0.91.33 · 2026-11-10 — Follow X11 overlay moves after mapping

- X11 overlays can choose their position after opening and animate toward it. TideWM now follows moves requested by the window's owning X11 client when the server supports RECORD, while ignoring satellite's placement feedback. This fixes the late-move case that 0.91.32 froze at its initial position.

## 0.91.32 · 2026-11-10 — X11 popup matching and reuse

- Ordinary X11 windows no longer inherit an unmapped popup's position or lose focus just because their sizes match. Conflicting identities and ambiguous matches are left alone.
- Reused X11 popups keep their placement after unmapping and reopening. Short-lived popups no longer stop the position observer, and non-ASCII titles survive split pipe reads.
- Popup placement uses the X11 geometry events up to mapping, so a later move cannot overwrite the recorded map position.

## 0.91.31 · 2026-11-10 — X11 overlays use their position at map time

- X11 override-redirect windows can move between being created and being mapped; Steam's friend-playing toast is created centered on its main window and only moves to the bottom-right just before it maps. TideWM now reads the X11 rect at `MapNotify`, not `CreateNotify`, so the toast lands at the side like other desktops instead of staying in the middle. No app-specific rule; any OR window that sets its position before mapping gets the same treatment.

## 0.91.30 · 2026-11-10 — X11 overlays keep their position

- X11 override-redirect windows that arrive without an X11 parent (Steam's friend-playing toasts, screen-recorder overlays) now open where the X11 app asked for them, floating and without taking focus or getting TideWM borders, shadows, rounding, glass or depth. Before, xwayland-satellite mapped them as ordinary toplevels and TideWM centered them. No config rule is needed.

## 0.91.29 · 2026-11-10 — No repeated pointer position before every wheel step in Scroll

- Scroll: TideWM no longer re-sends the pointer position to the app before every wheel step and click. It is sent only when the strip moved the app under a still pointer. This removes a difference from Classic that may be why the Steam client ignores the wheel (#6); that part is not confirmed yet.

## 0.91.28 · 2026-11-10 — Pick a window with a click

- New `tidectl pick-window [--timeout <seconds>]` (IPC `{"request":"pick-window"}`): the pointer becomes a crosshair, and your next left click prints that window, the same entry `tidectl windows` shows. Clicking empty space answers with nothing; Escape or any other mouse button cancels; it gives up after 30 seconds by default. The click is not passed to the app. Useful for scripts and shells that need you to choose a window.

## 0.91.27 · 2026-11-10 — `tidectl perf` says why a fullscreen app is not scanned out

- `tidectl perf --json` now counts, per monitor, the frames that had a fullscreen window and what kept that window from being handed straight to the display: something drawn above it, a buffer that is not opaque, a surface that does not cover the monitor, or the graphics driver refusing it. Report only; nothing about rendering changes.

## 0.91.26 · 2026-11-10 — Shells hear when an app goes fullscreen by itself

- Fixed: `window-changed` was only sent when you toggled fullscreen or maximize with a keybind. An app that goes fullscreen or maximizes on its own (every game, a video player's fullscreen button) now sends it too, so bars and shells can react, for example by stopping a video wallpaper under a fullscreen game.

## 0.91.25 · 2026-11-10 — Closing a new window puts the strip back

- Scroll: when a new window slides the strip and you close it (or move it out of the strip) without scrolling or focusing anything else, the strip returns to where it was before the window opened, like niri. If you moved the view in between, it stays where you left it.

## 0.91.24 · 2026-11-10 — Ebb names apps and tells shells about memory pressure

- `tidectl ebb stats` now lists each app with the caches TideWM holds for it, an estimate of the buffers it has on screen, and the app's own memory, so you can see who is holding what.
- New `ebb-pressure` event on the `ebb` channel (and `on "ebb-pressure"` in Wave) when the system runs short of memory, at most once a minute, so a shell can drop its own caches. It is sent in every Ebb mode; only `balanced` and `aggressive` also trim, as before.
- Ebb now reports two more findings, without changing anything itself: redrawing constantly with nothing to draw, and pointer motion that costs too much.
- Fixed: Ebb never actually received the kernel's memory-pressure notifications, so `balanced` and `aggressive` did not trim under pressure.

## 0.91.23 · 2026-11-02 — Pages keep your width and centering

- Pages now use your normal column width and centering: with `tile_proportion = 0.94` and `center_focused`, the page in view is centered and the pages beside it peek in. `tile_proportion = 1.0` still gives full-screen pages.
- Fixed: a strip that was already scrolled when pages were turned on (or a workspace that remembered a scrolled view) could show half of two pages until focus moved. The view now always settles on a whole page; a touchpad swipe still pans freely and settles when you let go.

## 0.91.22 · 2026-11-02 — Paged Scroll

- New `scroll { pages = true }` turns the strip into pages: each page holds one or two windows that always fill it (side by side, or top and bottom in a vertical strip). New windows open on a new page, the camera shows whole pages, and windows only change pages when you move or drag them. Off by default.

## 0.91.21 · 2026-11-02 — Focus past the strip end onto the next monitor

- New `focus-column-or-monitor-left/right` and `focus-window-or-monitor-up/down` actions move focus like `focus-left/right/up/down`, and when there is nothing more on that side (end of the Scroll strip, no neighbor, empty workspace) they focus the monitor on that side instead. Works in every engine; the pointer follows whenever focus lands on another monitor.

## 0.91.20 · 2026-10-30 — Move a workspace to another monitor

- New `move-workspace-to-monitor-left/right/up/down` and `move-workspace-to-monitor:<name>` actions move the active workspace in Classic or Scroll. Keep its number when free; otherwise use the first free slot. Layout, windows and parked tabs travel together; focus and pointer follow. Sticky floaters stay on their monitor.

## 0.91.19 · 2026-10-30 — Move a Scroll column to another monitor

- New `move-column-to-monitor-left/right/up/down` and `move-column-to-monitor:<name>` actions send the whole Scroll column to another monitor's active workspace, keeping its rows, height shares, width proportion and selected window. Focus and pointer follow. Tabbed columns travel together; on a floater, the action moves that window.

## 0.91.18 · 2026-10-30 — Move a window to another monitor

- New `move-window-to-monitor-left/right/up/down` and `move-window-to-monitor:<name>` actions send the focused window to the destination's active workspace, with focus and pointer following. Floating size, fullscreen/maximized return geometry, groups and pins carry across.

## 0.91.17 · 2026-10-30 — Focus another monitor

- New `focus-monitor-left/right/up/down` and `focus-monitor:<name>` actions restore the most recently used window on another monitor and move the pointer there. Directions follow your live monitor arrangement and stop at the edge.

## 0.91.16 · 2026-10-30 — `load-config` with a symlinked config

- Fixed: loading a symlinked `config.wave` with `load-config-file` / `tidectl load-config` looked for its includes and shaders next to the link's target instead of next to the link, dropping them.

## 0.91.15 · 2026-10-30 — Switch config files live

- New `load-config-file:<path>` action and `tidectl load-config <file>` switch the running session to another config file. The file watcher follows it; a missing or broken file leaves the current config running. Nothing is written: a restart goes back to your normal config.

## 0.91.14 · 2026-10-30 — Panned strips stay panned

- A Scroll strip you panned away from the focused window no longer snaps back to it on a config reload or after a trip through Ocean and back.

## 0.91.13 · 2026-10-30 — Release a captured keyboard, switch off the touchpad

- `toggle-keyboard-shortcuts-inhibit` turns the focused client's shortcut capture (VMs, remote desktops) off or on. While a client captures shortcuts, this is the only bind that still works.
- `toggle-touchpad` disables or re-enables every touchpad until restart.

## 0.91.12 · 2026-10-30 — Jump between floating and tiled windows

- New `focus-floating`, `focus-tiling` and `switch-focus-between-floating-and-tiling` actions focus the most recently used floating or tiled window on the focused monitor.

## 0.91.11 · 2026-10-30 — Send a column to another workspace

- Scroll: `move-column-to-workspace:<n|name>` sends the focused column, with all its windows, their order, widths and heights, to another workspace.

## 0.91.10 · 2026-10-30 — Window heights in Scroll columns

- Scroll: `set-window-height:<v>` (`50%`, `+10%`, pixels), `reset-window-height`, and `switch-preset-height` / `switch-preset-height-back` with the new `scroll.preset_heights` list change how a column's height is split between its windows.

## 0.91.9 · 2026-10-30 — Center what you see

- Scroll: `center-visible-columns` centers all fully visible columns together in the viewport.

## 0.91.8 · 2026-10-30 — Move a column to a place

- Scroll: `move-column-to-index:<n>` moves the focused column to place `n` (1 is first; a number past the end means last).

## 0.91.7 · 2026-10-30 — Reload on demand

- New `reload-config` action and `tidectl reload` re-read the config files immediately, for setups where the file watcher misses a change.

## 0.91.6 · 2026-10-30 — Closing returns to your last window

- Closing a window now focuses the window you used before it on that monitor (like niri), not whichever happens to be on top. In Scroll the strip follows that window.

## 0.91.5 · 2026-10-29 — Reversible strip swipe

- `scroll { gesture_invert = true }` reverses the direction a touchpad swipe pans the Scroll strip. Default unchanged.

## 0.91.4 · 2026-10-29 — Ebb frees hidden caches

- Ebb now frees only TideWM's rebuildable caches (window and layer backdrops, layer dimming, depth schematics, unused custom-shader stages, dead-output buffers) after their window has been off screen for a while. Visible windows, layers, pinned and fullscreen windows are never touched.
- `ebb { mode = ... }` selects how long hidden caches wait (`off`, `low`, `balanced`, `aggressive`); the existing caps gate every trim, and `balanced`/`aggressive` also react to kernel memory pressure without a daemon.
- `tidectl ebb run [--deep]` queues a pass, `tidectl ebb init` creates `ebb.wave` and adds its include safely, and `rule { ebb = ... }` exempts or adjusts one app.

## 0.91.3 · 2026-10-28 — NVIDIA memory profile

- Packages now provide a TideWM-only NVIDIA OpenGL profile that reduces the driver’s pool of freed video memory. Other drivers ignore it.
- `tidectl doctor` checks the optional profile when the selected compositor uses NVIDIA OpenGL. Custom profiles and explicit disabling are respected. See the packaging guide for setup and rollback.

## 0.91.2 · 2026-10-28 — Ebb watches resource use

- `tidectl ebb stats` shows TideWM’s memory, open files, texture estimates and bounded session history. Ebb reports sustained growth, growth while away and references retained for destroyed resources.
- Configure checks with `ebb { check_every = 60s }` (10s–10m). Rare findings appear in stats, the log, an `ebb-warning` event and an optional daily toast.
- On glibc, native idle maintenance can return already-free heap pages, respecting `off` and optional caps. Hidden-cache trimming remains the next Ebb phase.

## 0.91.1 · 2026-10-28 — Wave memory sizes

- Wave understands memory sizes such as `400MB` and `1GiB`, including arithmetic, variables and `tidectl eval`. This prepares the size values for Ebb caps.

## 0.91.0 · 2026-10-28 — Configuration code split by area

- Internal cleanup that completes the architecture refactor: the configuration code is now split into one file per area (decoration, animation, spatial, rules, devices, actions, shaders and so on). Config files, keys and behavior stay exactly the same.

## 0.90.211 · 2026-10-28 — Grouped input and render state

- Internal cleanup: focus, keyboard, pointer and input-device state, and the render side (shader programs and GPU textures, per-window render settings, animations and redraw scheduling) now each live in their own named group. Nothing changes for users.

## 0.90.210 · 2026-10-28 — Grouped compositor state

- Internal cleanup: IPC subscribers, floating-window motion, and the workspace and Ocean window data now each live in their own named group inside the compositor state. Nothing changes for users.

## 0.90.209 · 2026-10-28 — Spatial engine bookkeeping

- Internal cleanup of how TideWM tracks the running engine versus the one your config asks for. Engine switches, reloads and window behavior stay the same.

## 0.90.208 · 2026-10-28 — Engine switches keep scratchpads and window stacking

- Switching to Ocean and back no longer turns scratchpads into normal workspaces or reshuffles workspace numbers. Scratchpad windows stay hidden in Ocean and come back where they were.
- Floating windows keep their stacking order when you switch engines.

## 0.90.207 · 2026-10-28 — Explicit state imports

- Each state module now lists exactly what it uses instead of importing everything from the shared parent. Nothing changes for users.

## 0.90.206 · 2026-10-28 — Complete state method extraction

- Moved the remaining effects, physics, Ocean, groups/depth and spatial methods into dedicated state modules. Shared state stays centralized; window behavior, rendering and configuration stay the same.

## 0.90.205 · 2026-10-28 — Focus, Scroll and session organization

- Separated focus/input routing, Scroll coordination and session lifecycle into dedicated state modules. Window behavior, input handling, protocol handling and configuration stay the same.

## 0.90.204 · 2026-10-28 — State module organization

- Separated config reload, workspace coordination, and rendering into dedicated state modules. Window behavior, rendering policy, IPC, and configuration stay the same.

## 0.90.203 · 2026-10-28 — IPC code organization

- Moved state-change event and subscriber coordination into a dedicated state module. IPC behavior and configuration stay the same.

## 0.90.202 · 2026-10-28 — Initialization code organization

- Moved compositor initialization into its own module as the first step in splitting the central state file. Behavior and configuration stay the same.

## 0.90.201 · 2026-10-28 — Leaving fullscreen keeps responding

- Fixed a compositor freeze when leaving fullscreen on a tiled window in a split Classic layout. Restoring the tile now reads its size before locking the window's pending state.

## 0.90.200 · 2026-10-28 — GPU memory freed while idle

- Textures and copied buffers that TideWM no longer needs are now freed every few seconds, on every GPU, even when nothing on screen is changing. Before, they could wait for the next drawn frame, and on a second GPU they were never swept. GPUs with nothing to free are not woken up.

## 0.90.199 · 2026-10-28 — Screen sharing survives a monitor switching off

- Turning off or unplugging a monitor you are sharing no longer kills the share. OBS, Discord and other apps keep the last picture while it is gone, and the live picture comes back by itself when the monitor returns. If it comes back at a different resolution, the share ends as before and you pick it again.

## 0.90.198 · 2026-10-28 — Current Smithay

- TideWM now builds on current upstream Smithay instead of a revision from April. That brings upstream's memory-leak fixes for multi-GPU texture caches, failed imports and screen-capture error paths.
- Virtual keyboards (wtype, on-screen keyboards, input methods) now act like a real keyboard: their keys can trigger your binds, wake the idle timer and move focus. Each one's own keyboard layout is used while it types, and yours comes back as soon as you touch the real keyboard.

## 0.90.197 · 2026-10-27 — Fewer GPU sync objects per frame

- On the standalone session, TideWM no longer creates a GPU sync object every time it draws or uploads a texture. Its rendering contexts are never shared, so those objects ordered nothing, and some drivers (NVIDIA in particular) keep memory for each one even after it is deleted. Frame-level sync for the display and for copies between GPUs is unchanged.

## 0.90.196 · 2026-10-27 — KDE decoration requests stop looping

- Apps using KDE's older server-decoration protocol no longer get a fresh answer to every decoration request. TideWM announces server-side once when the decoration object is created and ignores repeat requests, so clients that re-request client-side decoration on every event can no longer keep a CPU core busy.

## 0.90.195 · 2026-10-27 — Workspace switch returns to your window

- Switching back to a workspace focuses the window you last used there instead of the last column of a Scroll strip.
- A new app in Scroll opens next to the last window you used on that monitor, like niri, even when keyboard focus was on a launcher or the other monitor. Before, it was added at the end of the strip.

## 0.90.194 · 2026-10-27 — Scroll apps stay on their own monitor

- In Scroll, a column scrolled past the edge of its monitor overlapped the neighbouring monitor's area, so TideWM told the app it was on that monitor too. Apps like Firefox then reported the other monitor's size, and GTK apps could pick up its scale. Apps on a Scroll strip are now only ever told about the monitor whose strip they are on. Classic floating windows that really span two monitors still count as being on both.

## 0.90.193 · 2026-10-24 — Focused windows stay on the surface

- Automatic depth no longer sinks the window you are using: a window that holds keyboard focus stays at tier 0 no matter how long it has had focus.

## 0.90.192 · 2026-10-24 — Minimum-size tiles wrap instead of leaving the screen

- Classic BSP now uses each tile's XDG minimum size when choosing split directions. If a horizontal row would push a minimum-width window off the output, the affected subtree splits vertically instead; when neither direction fits, the old overflow behavior remains.
- This keeps the three-window Spotify/Firefox/Discord case on-screen without floating any of them. Explicit `split_bias` overrides still win.

## 0.90.191 · 2026-10-24 — Client minimum sizes stay tiled

- Classic no longer ejects a tiled window into floating when its XDG minimum size is larger than the slot the layout proposed. The BSP split surrounding the window grows to fit, and the window stays tiled. The old floating fallback remains only for clients that refuse a tile size without a minimum-size reason (for example a video player locked to its own aspect).

## 0.90.190 · 2026-10-24 — Ocean zoom keeps clicks under the pointer

- Ocean camera zoom scales windows visually, but pointer delivery still used the unscaled compositor coordinate. At any zoom other than 1, clicks and hover landed away from the cursor in every client; returning to zoom 1 or switching back to Scroll made it disappear. Pointer events now apply the inverse camera scale, and Ocean re-resolves the pointer target after zoom/pan and when an empty-canvas drag ends. Restored the GTK/Firefox geometry-offset mapping under camera scaling as well.

## 0.90.189 · 2026-10-24 — Window previews fill their capture

- Per-window previews at scaled outputs now render at the same scale as their capture canvas. Previously the client appeared smaller inside a larger image, leaving transparent/black fields or exposed glass backdrop in Alt+Tab and other window-capture consumers. This affected both tiled and floating windows; client popups and decorations remain included.

## 0.90.188 · 2026-10-24 — Floating windows open on screen

- New floating windows open centered in their chosen monitor's usable area instead of inheriting an off-screen Scroll tile. Explicit positions and sizes remain exact where they fit; oversized windows shrink as far as their minimum size allows. Dialogs follow their parent unless a rule chooses another output.
- `rule { output = focused }` (aliases `camera` and `current`) opens on the focused window/camera's monitor rather than whichever monitor holds the pointer. Persistent output pins still use connector names. Interactive floating toggles keep visible geometry.

## 0.90.187 · 2026-10-24 — Shared backgrounds for inactive windows

- Automatic depth can show a chosen image or looping GIF instead of its deep-window card. Windows share the source and animation; GPU imports are cached per renderer context. Optional titles use small strips, with cover/contain fitting and urgent borders retained.
- `tidectl depth` reads settings/resource state; `tidectl depth set` changes artwork, fitting, titles, enablement and timings live. The same settings live in `depth { }` for persistence. Failed files fall back to cards, hidden views pause GIF, and depth replacements respect window stacking. This does not suspend applications; resource savings depend on the workload.

## 0.90.186 · 2026-10-24 — Keybinds survive a layout switch

- Keybinds now match the active layout first, then the Latin keysym the same physical key produces in your other configured layouts. `Super+V` keeps working while `ru` is active even though XKB reports `Cyrillic_em` for that key; shifted variants, helper chords and the minimap trigger get the same treatment.
- A bind written for a non-Latin keysym still wins while that layout is active. Pressing a helper key before switching layouts no longer leaves its old keysym stuck down.

## 0.90.185 · 2026-10-23 — Height resize for a lone Scroll window

- With `scroll.stack = hybrid` or `scroll`, modifier+right-drag on a lone Scroll window now changes its height as well as the column width. Previously the vertical part was skipped unless the column had at least two windows, so a single window only resized sideways. `stack = fit` keeps a lone window filling the column, and `Super+Ctrl+↑/↓` already did this from the keyboard.

## 0.90.184 · 2026-10-23 — Mouse wheel reaches the stack camera

- A mouse wheel sends only discrete v120 counts, but the Mod+wheel stack handler required a continuous axis amount; the event fell through to the client. It now accepts either form, so a wheel notch pans the column instead of scrolling the app.

## 0.90.183 · 2026-10-23 — Scroll stacks that scroll

- A Scroll column can now be taller than the screen. `scroll.stack = hybrid` (the default) divides the height while every window keeps at least `stack_min_height` (33%); below that the windows keep a readable height and the column scrolls. `stack = scroll` uses a fixed `stack_height` (50% by default); `stack = fit` keeps the old always-fits layout.
- `focus-up`/`focus-down` (bound to `Super+↑/↓` in this setup) walk the column and reveal the window; `Super+wheel` up/down pans the stack under the pointer, mouse notch or continuous touchpad. Horizontal columns and the separate niri-style workspace slide are untouched.
- `Super+Ctrl+↑/↓` resizes the focused window's height.

## 0.90.182 · 2026-10-23 — Vertical scroll stays on its monitor

- `workspace-up` after stepping onto an empty workspace keeps using the monitor that received the step instead of falling back to the pointer's monitor. This was visible on two monitors: Down switched one screen, Up scrolled the other.

## 0.90.181 · 2026-10-23 — Vertical workspace scroll

- New `workspace-down` / `workspace-up` actions (also niri's `focus-workspace-down` / `focus-workspace-up`) step one workspace on the focused output.
- In Scroll the step now slides the camera vertically: the outgoing workspace stays live while the incoming one scrolls in, so columns keep moving left/right and workspaces move up/down. `scroll { workspace_scroll = false }` restores the instant switch, and `workspace_scroll_duration` sets the slide length (default 220ms).

## 0.90.180 · 2026-10-22 — No half-visible floaters after a drop

- With `float_anchor = strip`, dropping a floating window across two monitors slides it fully onto the monitor it belongs to instead of leaving half of it cut off.

## 0.90.179 · 2026-10-22 — Dragging floaters between monitors

- With `float_anchor = strip`, a floating window you drag onto the other monitor stays visible there during the drag instead of vanishing until you let go.

## 0.90.178 · 2026-10-22 — Alt+Tab finds floating windows

- With `float_anchor = strip`, switching to a floating window that is off-screen (Alt+Tab, keyboard focus, notifications) scrolls the strip to it.

## 0.90.177 · 2026-10-22 — No more lost floating windows

- With `float_anchor = strip`, closing the apps around a floating window could leave it off-screen where the strip can no longer scroll. It now comes back onto the screen. `scroll { float_rescue = false }` keeps the old behavior.

## 0.90.176 · 2026-10-22 — Floating windows stay on their monitor

- With `float_anchor = strip`, a floating window could jump to the other monitor after the strip scrolled it toward that side. It now stays on its own monitor until you drag it to another one.

## 0.90.175 · 2026-10-22 — Less idle work

- Moving the mouse with focus-follows-mouse does less hit-testing per motion.
- Wave event handlers, float physics and currents skip their per-event or per-frame work when there is nothing for them to do.

## 0.90.174 · 2026-10-22 — Column top and bottom

- `focus-window-top` and `focus-window-bottom` jump to the first or last window of a stacked Scroll column.

## 0.90.173 · 2026-10-22 — Monitor under the mouse

- New `tidectl pointer-output` (IPC `pointer-output`): the monitor under the mouse, even with nothing focused, so launchers and shell popups can open where you are.

## 0.90.172 · 2026-10-22 — Wrap-around column focus

- `focus-column-right-or-first` and `focus-column-left-or-last` move focus along the strip and wrap at the ends.

## 0.90.171 · 2026-10-22 — Preset widths backwards

- `switch-preset-width-back` steps through `preset_widths` the other way.

## 0.90.170 · 2026-10-22 — Exact column widths

- `set-column-width:<v>` sets a Scroll column to `50%`, `800` pixels, or grows/shrinks it with `+10%`, `-10%`, `+100`.

## 0.90.169 · 2026-10-22 — Floating windows that stay on the strip

- New `scroll { float_anchor = strip }`: floating windows stay where you left them on the strip and scroll away with it instead of following the camera. The default `screen` keeps the old behavior.
- `toggle-float-anchor` switches between the two without editing config.

## 0.90.168 · 2026-10-22 — Scroll fixes

- Switching workspaces in Scroll plays your workspace animation again.
- `scroll-changed` events wait until a drag or swipe ends instead of firing on every mouse movement.

## 0.90.167 · 2026-10-22 — Tabbed columns and drag-to-insert

- `toggle-column-tabbed` turns a Scroll column into tabs and back.
- Dragging a tile in Scroll can drop it as a new column or into another column, not just swap, with a highlight showing where it lands.
- Tab bars line up with their window on scaled monitors (they drifted left at 125%).

## 0.90.166 · 2026-10-22 — More IPC

- `tidectl windows` reports each window's pid, position and size, and its Scroll column and row.
- New `tidectl focused-output` and `tidectl layers`.
- `tidectl subscribe` gains `output`, `mode`, `engine` and `scroll` events, so bars and scripts never need to poll for them.

## 0.90.165 · 2026-10-22 — Scroll mouse resize and column actions

- Mod + right-drag resizes a Scroll column, and an app's height in a shared column.
- niri's column actions: `switch-preset-width` (with `preset_widths`), `maximize-column`, `expand-column`, `center-column`, `focus-column-first/last` and `move-column-first/last`.
- `center_focused` can be `on-overflow`, and `always_center_single` keeps a lone column centered.

## 0.90.164 · 2026-10-22 — Stacked Scroll columns

- Scroll columns can hold several apps stacked on top of each other, niri-style. `consume-or-expel-left/right`, `consume-into-column` and `expel-from-column` build and split them.
- Left/right moves between columns and lands on the app you last used there; up/down moves inside a column. `swap-*` and `resize-*` work on columns along the strip and on apps inside a column across it.
- New apps open after the focused column instead of splitting it.

## 0.90.163 · 2026-10-22 — Config cleanup

- Old pre-Wave spellings are gone: `spatial_engine`/`wm_mode` (use `engine`), `pointer_modifier`/`mouse_modifier` (use `drag_modifier`), `submap:` (use `mode:`), `float_physics enabled` (use `tier`), `0x` colors and space-separated lists (use `[a, b]`). A config still using one gets an "unknown key" warning and keeps the default.
- `tidectl active-submap` and `tidectl submap` are now `active-mode` and `mode`.

## 0.90.157 – 0.90.162 · 2026-10-22 — Scroll

- **New Scroll engine.** Each monitor gets its own scrolling strip of apps, niri-style, next to Classic and Ocean. Switch live with `tidectl engine scroll|classic|ocean`, no relog. See the [Scroll guide](TECHNICAL_REPORT.md#scroll-engine).
- App width, neighbor peeks, centering and gaps are all config values (`tile_proportion`, `center_focused`, `gaps`), and `resize-*` actions change the focused app's width live.
- Fullscreen apps move with their column instead of covering the neighbors.
- Moving the mouse focuses what's under it without scrolling the strip, so crossing monitors or clicking a peek never slides things away.
- Clicks land exactly under the cursor in GTK apps like Firefox (their shadow margin is accounted for).
- `tidectl focus-window` / `focus-app` reveal a window wherever it is, and notification tools can find the window that sent a notification (`tidectl resolve-window --pid`).

## 0.90.149 – 0.90.156 · 2026-10-21 — Sessions and portals

- Quick relogs no longer stall for ~40 seconds: portals stop with the session and start in the right order, on any init system.
- Session environment reaches portals and autostarted apps before they need it.
- Live per-window capture for tools that use `hyprland-toplevel-export-v1` (live window previews in switchers and docks).
- Keyboard layouts readable and switchable over IPC.
- Switch workspaces on a named monitor from IPC or binds.
- Apps that keep re-asking for their decoration mode are no longer sent a fresh configure every time.

## 0.90.144 – 0.90.148 · 2026-10-13 — Native performance

- Hardware cursor planes, with automatic software fallback (`hardware_cursor = false` to force it).
- Explicit sync (`linux-drm-syncobj-v1`) when the kernel and driver support it.
- Better DMA-BUF feedback, so fullscreen apps and games can be scanned out directly.
- Drag tiled windows between monitors in Classic and Ocean.
- `tidectl perf --json` shows per-monitor render timings and scanout decisions.

## 0.90.118 – 0.90.143 · 2026-10-06 to 2026-10-07 — NVIDIA pass, packages and popups

- Real-hardware NVIDIA fixes: floating windows open at their natural size, keyboard resizes no longer get lost, captures and glass use the monitor's real scale, new windows no longer flash on the wrong monitor.
- **Distro packages:** Gentoo overlay, Arch `PKGBUILD`, NixOS flake and module.
- Coming back from a TTY no longer leaves a black or frozen screen.
- `env { }` and the cursor theme reload live.
- TideWM's own popups got style options: `outline`, `underline`, a Hyprland-like slide, adjustable duration and size.
- Video wallpapers pause while fully covered, and their frames no longer reset tiled drags.
- Ocean can keep each monitor's windows separate (`shared_canvas` to turn the shared world back on).
- Clients no longer crash when a monitor disconnects.
- The welcome card shows your real binds and config path.

## 0.90.1 – 0.90.117 · 2026-08-07 to 2026-10-06 — Wave, shaders and a full audit

- **Wave**, the new config format: data on the surface, Lua underneath, hot-reloaded and transactional (a broken edit never half-applies). See [WAVE.md](WAVE.md).
- **Custom shaders:** your own GLSL effects on a window's backdrop, up to four chained passes, per window or workspace.
- Liquid frost with real optical depth, glass on tiled windows, ambient caustics, animated water refraction.
- Ocean currents, weighted buoyancy and two tiers of floating-window physics, all opt-in.
- Cascade pours new windows in and drains closing ones out.
- Five non-water motion presets (`animations.preset`) for people who want smooth but not wet.
- Classic edge/corner snapping and a `floating` layout.
- Ocean freeform canvas: detach any window and place it anywhere, with a compass for off-screen windows and a whole-world minimap.
- Live engine switching: changing the engine in config migrates every open window in place.
- Many more window/layer/workspace rules: tags, `persistent_size`, `scroll_factor`, `on_workspace`, `pin_output`, layer blur and more.
- Multi-GPU client offload, adaptive sync (VRR) and per-device input settings.
- Drawing tablets, tearing control and `ext-workspace-v1` (workspace widgets in bars).
- `tidectl doctor`, `tidectl report` and `tidectl perf` for quick bug triage.
- Drag and drop between apps works.
- A full repository audit closed every critical and high finding: lock-screen leaks, compositor freezes from bad clients, crashes on hotplug, unbounded memory growth and more.

## 0.90.0 · 2026-08-01 — The water desktop

- **Ocean**, a zoomable 2D canvas with per-monitor cameras, as an alternative to numbered workspaces.
- The full water look: ripples on open, wave workspace transitions, water and frost glass, shadows, rounded corners, animated gradient borders, viscous drags, floating sway, depth and buoyancy.
- Classic Depth Deck: park a tile out of the way and swap it back in.
- Cascade, a third tiling layout.
- Swim between workspaces with a touchpad swipe.
- An IPC event stream (`tidectl subscribe`).

## 0.60.0 · 2026-07-24 — Screen sharing

- Screen sharing to OBS and Discord through TideWM's own portal, with a source picker for monitors and windows.
- Touchpad gestures can run any action.
- Per-window opacity, named scratchpads, per-workspace gaps and window swallowing.

## 0.29.0 – 0.58.0 · 2026-07-20 to 2026-07-22 — Daily-driver protocols

- Screen lock, idle, clipboard managers, screenshots, taskbars, output management (kanshi, wlr-randr), night light, DPMS, IME and screen-reader support.
- `tidectl`, multi-file config, keybind modes, master/stack layout and the workspace overview (`Super+O`).
- Window rules, keyboard and touchpad settings, first-run welcome hint.

## 0.1.0 – 0.28.0 · 2026-07-17 to 2026-07-19 — Foundations

- From a nested window to a real standalone session: tiling, floating, fullscreen, workspaces, multi-monitor and hotplug, layer shell, XWayland, config hot reload and keybinds.
- First real-hardware runs on AMD at about 60 MB of memory and 1% CPU at idle.
