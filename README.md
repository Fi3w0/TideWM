<div align="center">

<img src="share/media/readme/header.svg" width="960" alt="TideWM: modular by design, fast by default, yours to shape">

### A modular Wayland window manager that stays out of your way.

[![Docs & Sandbox](https://img.shields.io/badge/Docs_%26_Sandbox-tidewm.fiwlabs.dev-2ea3c8?style=for-the-badge)](https://tidewm.fiwlabs.dev)

[![License](https://img.shields.io/badge/license-GPL--3.0-5685bd?style=flat-square)](LICENSE)
[![Release](https://img.shields.io/github/v/release/Fi3w0/TideWM?include_prereleases&style=flat-square&label=release&color=607cbb)](https://github.com/Fi3w0/TideWM/releases)
![Rust](https://img.shields.io/badge/built%20with-Rust%20%2B%20Smithay-3a5ca9?style=flat-square)
[![Stars](https://img.shields.io/github/stars/Fi3w0/TideWM?style=flat-square&logo=github&label=stars&color=8EDDFF)](https://github.com/Fi3w0/TideWM/stargazers)
[![Discord](https://img.shields.io/badge/Discord-join-5865F2?style=flat-square&logo=discord&logoColor=white)](https://discord.gg/ZhkxA83cKk)
[![Discussions](https://img.shields.io/github/discussions/Fi3w0/TideWM?style=flat-square&logo=github&label=discussions&color=5685bd)](https://github.com/Fi3w0/TideWM/discussions)

[**Install**](#install) · [**Three ways to work**](#three-ways-to-work) · [**Wave config**](#wave-your-best-config) · [**Legacy Docs (md)**](DOCUMENTATION.md) · [**Changelog**](CHANGELOG.md)

</div>

> **Pick how your windows behave:** tiled workspaces, scrolling columns, or an endless canvas. Switch between them live without closing a single app.

<img src="share/media/demo-clasic.gif" width="100%" alt="TideWM showcase: Classic tabs and frosted glass, Depth Deck, water workspace transition, Spread, live switch to Scroll columns and Ocean canvas, and Wave hot reload">

<p align="center"><sub><a href="share/media/demo-clasic.mp4">Watch in full quality (mp4)</a></sub></p>

TideWM is built around **modular choice with guardrails**, combining proven workflows with original ideas like **Depth Deck**, **Ocean** reefs, **Wave**, and **Ebb**. Instead of locking you into one style or making you assemble a window manager from scratch, it ships polished, prebuilt options you can turn on or off without unnecessary runtime overhead. Start simple with a readable config and safe hot reload that keeps your session running if something goes wrong, then go deeper when you want to with Lua scripting, custom shaders, and an IPC layer that drives almost everything.

## Three ways to work

<table>
<tr>
<th width="33%">Classic</th>
<th width="33%">Scroll</th>
<th width="33%">Ocean</th>
</tr>
<tr>
<td><img src="share/media/readme/classic.svg" width="100%" alt="Classic: tiles fill the screen, numbered workspaces below"></td>
<td><img src="share/media/readme/scroll.svg" width="100%" alt="Scroll: a strip of columns longer than the screen"></td>
<td><img src="share/media/readme/ocean.svg" width="100%" alt="Ocean: a camera frame over a larger canvas of windows"></td>
</tr>
<tr>
<td valign="top"><b>Tiles and workspaces.</b> BSP, master/stack or cascade, numbered workspaces per monitor, floating when you want it.</td>
<td valign="top"><b>An endless strip of columns.</b> New windows open beside you instead of squeezing the rest. Stack or tab a column, cycle preset widths.</td>
<td valign="top"><b>An infinite canvas.</b> Group windows into reefs or drop them anywhere, then pan and zoom. One camera per monitor, or one shared view.</td>
</tr>
</table>

```sh
tidectl engine scroll   # every open window comes along
```

<details>
<summary><b>Coming from another window manager?</b></summary>

<br>

| You use… | Start with | What carries over |
| --- | --- | --- |
| Hyprland, Sway, i3 | **Classic** | Dwindle-style tiling, per-monitor workspaces, scratchpads, submaps (`mode`), window rules, gaps, a JSON IPC socket |
| niri, PaperWM | **Scroll** | Scrolling columns, consume/expel, stacked and tabbed columns, preset widths, center-focused column |
| driftwm, a canvas desktop | **Ocean** | Pan/zoom camera, bookmarks, free placement, a whole-world minimap |

These describe the workflow, not drop-in config compatibility. TideWM's own guide: [Spatial model](SPATIAL_MODEL.md).

</details>

## What you get

<table>
<tr>
<td width="50%" valign="top">

**🧩 Built from parts you choose**<br>
Waybar, Quickshell, eww, rofi, hyprlock, swww: standard Wayland protocols mean your tools just work. TideWM manages windows and leaves the desktop to you.

</td>
<td width="50%" valign="top">

**⚡ Light, and measured**<br>
About 50 MB for plain tiling and 60–70 MB with every effect on (AMD, PSS). With the defaults, an idle desktop renders nothing. `tidectl perf` and `tidectl doctor` show what your setup costs.

</td>
</tr>
<tr>
<td valign="top">

**🎨 Your look, down to the shader**<br>
Rounding, gradient borders, shadows, frost and water glass, open/close/move animations, custom GLSL. The water effects are a toggle each, or all off.

</td>
<td valign="top">

**🖥️ Real-desktop ready**<br>
Mixed-scale monitors, VRR and direct scanout, hotplug, X11 apps via xwayland-satellite, screenshots, OBS and Discord screen sharing, session lock, tablets and touch.

</td>
</tr>
<tr>
<td valign="top">

**🔌 Scriptable to the core**<br>
`tidectl` drives every action. `tidectl subscribe` streams window, workspace and focus events, so your bar never polls.

</td>
<td valign="top">

**🌊 A little water, if you want it**<br>
Ripples on open, wave workspace transitions, windows that sway when dragged. Personality, not a requirement.

</td>
</tr>
</table>

<details>
<summary><b>Real screenshots</b></summary>

<br>

| Classic | Ocean |
| --- | --- |
| ![Classic: tiled terminals and a frosted-glass floating window](share/media/showcase-classic.png) | ![Ocean: a water-glass window over the zoomed-out canvas](share/media/showcase-ocean.png) |

</details>

## Wave your best config!

**Wave reads like a settings file and grows into a programming language only if you ask it to.** Start with `key = value` and a few braces. It's as friendly as YAML, with no indentation traps and no quoting rules to memorize.

```text
# ~/.config/tidewm/config.wave (created with working defaults on first launch)
engine = scroll
gaps   = 10

border {
    width = 2
}

@mod = SUPER
bind $mod+Return { spawn:kitty }
bind $mod+Q      { close-window }
```

Save, and it's live. A typo shows you the file and line on screen while your last good config keeps running.

**Underneath, it is Lua.** The same file takes loops, functions, typed colors and durations, hardware checks and event handlers, so one config can follow you across every machine:

```text
for i = 1, 9 do                         # nine workspace binds, one loop
    bind $mod+$i { workspace:$i }
end

theme {
    primary = #8EDDFF
    deep    = primary.darken(0.35)      # colors are real values
}

if tide.gpu.vendor == "nvidia" then     # per-machine settings, same file
    gaps = 6
end

on "workspace-changed" {                # react to your session
    if tide.workspace == 3 then spawn("kitty --class notes") end
}
```

Split it with `include`, format it with `wavefmt`, ask the running session anything with `tidectl eval`. → [Live sandbox](https://tidewm.fiwlabs.dev) · [The Wave guide](WAVE.md) · [Legacy Docs (md)](DOCUMENTATION.md)

## Install

> [!NOTE]
> Daily-driven on Arch and Gentoo (AMD and NVIDIA). Other distros should work, and hardware reports are welcome ([what's verified where](TECHNICAL_REPORT.md)).
>
> **No systemd required.** TideWM gets its seat through libseat, so it runs on OpenRC, runit (Void), s6 and friends with seatd or elogind.

| Distro | Command |
| --- | --- |
| Arch and derivatives | `packaging/arch/install.sh` *(builds a tracked `pacman` package via `PKGBUILD` / `makepkg`)* |
| Gentoo | `packaging/gentoo/install.sh` *(installs via local Portage overlay)* |
| NixOS / Nix | `nix run github:Fi3w0/TideWM` |
| Anything else | `./install.sh` after the [build dependencies](TECHNICAL_REPORT.md#building) |

Then pick **TideWM** in your display manager. Details: [packaging guide](packaging/README.md).

> [!TIP]
> **Just looking?** Run it in a window inside your current desktop. Nothing on your system changes:
> ```sh
> git clone https://github.com/Fi3w0/TideWM && cd TideWM
> cargo run --locked --release
> ```

<details>
<summary><b>Build dependencies per distro</b></summary>

```sh
# Arch
sudo pacman -S pkg-config wayland systemd-libs libinput libxkbcommon mesa libdrm pixman seatd
# Fedora
sudo dnf install pkgconf-pkg-config wayland-devel systemd-devel libinput-devel libxkbcommon-devel mesa-libEGL-devel mesa-libgbm-devel libdrm-devel pixman-devel libseat-devel
# Debian / Ubuntu
sudo apt install pkg-config libwayland-dev libudev-dev libinput-dev libxkbcommon-dev libegl1-mesa-dev libgbm-dev libdrm-dev libpixman-1-dev libseat-dev
# Gentoo, systemd or OpenRC (skip sys-fs/eudev if systemd is installed)
sudo emerge --ask dev-util/pkgconf dev-libs/wayland dev-libs/libinput x11-libs/libxkbcommon media-libs/mesa x11-libs/libdrm x11-libs/pixman sys-auth/seatd sys-fs/eudev
# Void
sudo xbps-install -S pkg-config wayland-devel eudev-libudev-devel libinput-devel libxkbcommon-devel MesaLib-devel libdrm-devel pixman-devel libseat-devel seatd
```

Screen sharing (OBS, Discord, browsers) needs `--features screencast`, PipeWire development headers (`pipewire` / `pipewire-devel` / `libpipewire-0.3-dev`), and clang/libclang at build time.

**GL apps slow but TideWM smooth?** Your user can't reach `/dev/dri/renderD*`; add the `video` group or a `uaccess` rule.

</details>

<details>
<summary><b>Default shortcuts</b></summary>

<br>

| Keys | Action | Keys | Action |
| --- | --- | --- | --- |
| <kbd>Super</kbd> <kbd>Enter</kbd> | Terminal | <kbd>Super</kbd> <kbd>1</kbd>…<kbd>0</kbd> | Workspace |
| <kbd>Super</kbd> <kbd>Q</kbd> | Close window | <kbd>Super</kbd> <kbd>Shift</kbd> <kbd>1</kbd>…<kbd>0</kbd> | Move to workspace |
| <kbd>Super</kbd> <kbd>H</kbd><kbd>J</kbd><kbd>K</kbd><kbd>L</kbd> | Focus | <kbd>Super</kbd> <kbd>O</kbd> | Overview |
| <kbd>Super</kbd> <kbd>Shift</kbd> <kbd>H</kbd><kbd>J</kbd><kbd>K</kbd><kbd>L</kbd> | Swap window | <kbd>Super</kbd> <kbd>Tab</kbd> | Cycle focus |
| <kbd>Super</kbd> <kbd>V</kbd> | Float | <kbd>Super</kbd> <kbd>-</kbd> | Scratchpad |
| <kbd>Super</kbd> <kbd>F</kbd> | Fullscreen | <kbd>Super</kbd> <kbd>Shift</kbd> <kbd>Q</kbd> | Quit TideWM |

Every bind lives in your `keybinds.wave`; nothing is hidden or hardcoded.

</details>

## Join in

<div align="center">

**Like where TideWM is heading? [⭐ Give it a star](https://github.com/Fi3w0/TideWM)**<br>
<sub>It takes one click and helps more people discover TideWM.</sub>

</div>

<table>
<tr>
<td width="50%" valign="top">

**🤝 Contribute**<br>
Pull requests, ideas, and bug reports from new hardware are always welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) and [what's verified where](TECHNICAL_REPORT.md).

</td>
<td width="50%" valign="top">

**🛠️ How it's built**<br>
TideWM is developed with [AI coding agents](AI.md) and verified on real hardware, backed by `archcheck`, clippy, and strict PSS budgets.

</td>
</tr>
</table>

<div align="center">

[**Docs**](https://tidewm.fiwlabs.dev) · [**Legacy Docs (md)**](DOCUMENTATION.md) · [**Discord**](https://discord.gg/ZhkxA83cKk) · [**Discussions**](https://github.com/Fi3w0/TideWM/discussions) · [**Open an issue**](https://github.com/Fi3w0/TideWM/issues/new/choose)

</div>

<details>
<summary><b>License</b></summary>

- **TideWM code, including its bundled Wave configuration engine:** GPL-3.0-or-later, see [LICENSE](LICENSE).
- **TideWM icon (`share/icons/tidewm.png`):** [Creative Commons Attribution-ShareAlike 4.0 International](LICENSES/CC-BY-SA-4.0.txt). The faithful 4k logo stays [CC BY-NC-SA 4.0](LICENSES/CC-BY-NC-SA-4.0.txt) and is not packaged; see the [logo notice](share/icons/LICENSE).
- **Standalone Scorium:** a separate project with its own [custom source-available license](https://github.com/Scorium-lang/scorium-rs/blob/main/LICENSE), labelled PolyForm Strict 1.0.0. Its restrictions apply to that project; TideWM's bundled Wave code stays GPL.
- **Bundled Adwaita Sans font:** [SIL Open Font License 1.1](assets/fonts/OFL-LICENSE.txt).

Copyright (C) 2026 Fi3w0 and contributors. See [LICENSING.md](LICENSING.md) for scope, attribution and packaging details.

</details>

<br>

<div align="center">
<sub>Built on <a href="https://github.com/Smithay/smithay">Smithay</a>. Inspired by and borrows implementation patterns from <a href="https://github.com/YaLTeR/niri">niri</a>, <a href="https://github.com/malbiruk/driftwm">driftwm</a>, <a href="https://github.com/hyprwm/Hyprland">Hyprland</a>, and <a href="https://github.com/swaywm/sway">sway</a>.</sub>
</div>
