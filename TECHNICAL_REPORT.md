# TideWM: Technical Report

The quick technical picture: what TideWM is built from, what works, what's been tested on real hardware, and how to build it. For the overview, see [README.md](README.md). For every config key, action, and IPC request, see [tidewm.fiwlabs.dev](https://tidewm.fiwlabs.dev) or [DOCUMENTATION.md](DOCUMENTATION.md).

## What it is

A Wayland compositor written in Rust on [Smithay](https://github.com/Smithay/smithay). Underneath is a complete tiling window manager: BSP, master/stack and cascade layouts, workspaces, multi-monitor, layer shell, IPC, and XWayland. On top sits the water look (ripples, waves, glass, shadows, physics), and every piece of it is a config toggle.

Current version: **0.93.0**.

> [!NOTE]
> **Why is TideWM still in beta?**
> TideWM is usable as a daily driver and has established architectural foundations. The beta label reflects ongoing feature development, incomplete hardware coverage, and the need for long-term testing.
>
> A stable 1.0 release will mark the point where the planned core features are complete and development shifts towards reliability, compatibility, and refinement. Right now, Intel GPUs, hybrid-GPU laptops, and distros outside Arch and Gentoo are untested simply because there is no physical hardware on hand to run them on. Reports and issues from those setups are welcome, even when everything works fine.

## Architecture

- **Two backends.** `winit` runs TideWM nested inside your current desktop for quick testing. `udev`/DRM is the standalone session you log into.
- **Three spatial engines**, switchable live with `tidectl engine` or a config reload, carrying every open window across:
  - **Classic:** numbered workspaces per monitor, with the Depth Deck for parking tiles.
  - **Ocean:** one zoomable 2D canvas with a camera per monitor.
  - **Scroll:** a scrolling strip of columns per monitor, niri-style, with optional pages, stacked/tabbed columns, and vertical workspace scrolling. Full reference: [tidewm.fiwlabs.dev](https://tidewm.fiwlabs.dev) and [DOCUMENTATION.md](DOCUMENTATION.md#scroll-spatial-engine).
  How they relate: [SPATIAL_MODEL.md](SPATIAL_MODEL.md).
- **XWayland** runs through [`xwayland-satellite`](https://github.com/Supreeeme/xwayland-satellite), so X11 apps arrive as normal Wayland windows. Override-redirect overlays without an X11 parent use a read-only observer for placement, and `pin_x11_scale` pins `Xft.dpi` to the largest output scale. See the [XWayland reference](DOCUMENTATION.md#xwayland--).
- **One render pipeline.** Glass, shadows, rounding, borders, and animations are drawn once per frame from a shared window-placement snapshot feeding both backends, screenshots, screen sharing, and workspace transitions.
- **Monitor navigation.** Directional or named focus, window, column (Scroll), and whole-workspace transfers follow live logical output geometry and restore recent focus. Verified with multi-output protocol tests and natively on two monitors.
- **Config:** [Wave](WAVE.md), data on the surface and Lua underneath. Hot-reloaded on save, and a broken edit never half-applies.
- **Memory:** about 50 MB PSS for plain tiling and 60–70 MB with the full water stack on AMD; about 100 MB on NVIDIA (a third of which is the driver's own mappings). 200 MB is the hard ceiling for feature growth, not a target.
- **Depth (background-window screensaver):** unfocused windows sleep after `depth.after` by throttling frame callbacks to 1 Hz (and setting `xdg_toplevel.suspended` on deep looks), while skipping busy clients (audio/video streams via PipeWire, capture targets, fullscreen, idle inhibitors). It does not pause processes or free app memory. See [`depth { }`](DOCUMENTATION.md#depth--).

## Feature status

*Note: "pending" in the **Verified on** column does not mean a feature is broken. It means the feature is implemented and passes automated or nested checks, and is just waiting on a manual pass on that specific hardware or system setup. Reports from anyone testing those paths are welcome.*

| Area | Status | Verified on |
| --- | --- | --- |
| Tiling (BSP, master/stack, cascade, floating, snapping, dialogs, PiP) | Done | Daily on AMD & NVIDIA |
| Workspaces, scratchpads, pinning, groups (tabs), fullscreen, maximize | Done | Daily on AMD & NVIDIA |
| Classic, Ocean, and Scroll engines + live switching | Done | Daily on AMD & NVIDIA |
| Multi-monitor, hotplug, mixed scale, cross-monitor drags | Done | Daily on AMD & NVIDIA |
| Workspace return to home monitor on replug (Classic & Scroll) | Done | Automated, nested, native NVIDIA |
| Monitor mirroring (`output { mirror }`, `mirror-output`) | Done | Automated, nested, native NVIDIA (AMD pending) |
| Monitor identity (EDID) & preferred mode fallback | Done | Unit tests (native check pending) |
| Layer shell & runtime `hide-layer` / `show-layer` / `toggle-layer` | Done | Native (Abyssal bar) |
| Client blur (`ext-background-effect-v1`) | Done | Protocol tests & nested (native pending) |
| XWayland (`xwayland-satellite`, `pin_x11_scale`, RECORD owner moves) | Working | Daily on AMD & NVIDIA (late-record & Ocean/Scroll anchoring follow-ups) |
| Screenshots, per-window capture, clipboard, session lock | Done | Daily on AMD & NVIDIA |
| Screen sharing portal (OBS, Discord, DMA-BUF + MemFd, picker, restore tokens, region share) | Done (`--features screencast`) | Native NVIDIA with OBS & Discord (AMD & multi-stream pending) |
| Global shortcuts portal (Discord PTT, OBS hotkeys) | Done (`--features screencast`) | Unit tests & nested `busctl` (native Discord pending) |
| Screenshot portal (Flatpak screenshots, color picker, interactive region) | Done (`--features screencast`) | Unit tests & nested D-Bus (native Flatpak/browser pending) |
| Input binds (`:hold`, `BTN_*`, `:release`, `:locked`, `:repeat`, `:cooldown`, wheel, lid/DPMS) | Done | Hold & pointer binds native; extra flags & wheel nested/automated |
| Wave scripting (`tide.after`/`every`, `lua_memory_limit`, error lines) | Done | Native |
| IPC & `tidectl` (queries, actions, event stream, `doctor`, `report`, `crash.log`) | Done | Daily on AMD & NVIDIA |
| Window scopes (`on <criteria>: <action>`) | Done | Unit & protocol-fixture tests |
| Accessibility (`KeyboardMonitor`, AccessKit AT-SPI tree) | Done (`--features accessibility`) | Automated tests (native Orca pending) |
| System-font / CJK text fallback (`fontconfig` + `ttf-parser`) | Done | Native (overview CJK titles) |
| Water stack (ripples, wave transitions, glass, shadows, gradient borders, physics, caustics) | Done | Daily on AMD & NVIDIA |
| Animated border pacing (`border { animation_fps }`) & frame-only commit skipping | Done | Unit/fixture & nested (native retest pending) |
| Custom GLSL shaders (up to 4 passes, built-in presets) & output shaders | Done | Native NVIDIA (AMD output shaders pending) |
| Ocean canvas (chase camera, beside placement, overview, compass, minimap, physics) | Done | Native |
| Live workspace overview & spread (`toggle-overview:spread`, Classic & Scroll) | Done | Native NVIDIA |
| Hardware cursors, explicit sync, direct scanout, VRR, tearing (`allow_tearing`) | Done | Direct scanout & VRR native; async flips / cursor ioctl native retest pending |
| Open-file limit raising (`RLIMIT_NOFILE`) & accept backoff | Done | Nested (native ~100-client retest pending) |
| Multi-GPU client offload | Implemented | Unit tests (hybrid laptop run pending) |
| Community packages (AUR, Gentoo GURU, Copr, etc.) | Not yet (install scripts & Nix flake available) | — |

<details>
<summary><b>Detailed verification notes (screen sharing, portals, layout & rendering)</b></summary>

- **Classic BSP & clipping:** BSP fit search is bounded (`layout_fit.rs`) and subtree minimums are memoized (`layout_minimum.rs`), bringing 100-window Scroll→Classic switches down to ~0.5 ms in release fixtures (0.66 s before memoization, verified live). Classic ignores client minimum sizes and crops oversize surfaces/input at tile edges (`window_surface.rs`, `state/tile_clip.rs`); Ocean reefs still honor client minimums.
- **Screen sharing (`--features screencast`):** Built-in picker (live previews, Screens/Windows tabs, desktop-entry icons, Remember switch, "Share part of a screen" `pick-region` drag), external `chooser_cmd`, and shell `chooser_ipc`. Supports Portal ScreenCast v6 restore tokens (OBS verified across relog), `multiple` streams, `mapping_id`/`pipewire-serial`, region crops (MemFd, pixel-matched to `grim`), `tidectl screencast forget`, framerate pacing (`max_fps`), Hidden/Embedded/Metadata cursors (`SPA_META_Cursor` up to 256×256 BGRA), DMA-BUF first with MemFd fallback, hidden-window casts (other workspace and off-strip verified live with Discord), live retarget, resize renegotiation, and live-reloaded `rule { block_capture }` (clears to opaque black, verified live with Discord).
- **Portals:** `GlobalShortcuts` v1 and `Screenshot` v2 share the same D-Bus connection under `--features screencast`. `Screenshot` composes per-output captures into a private PNG; `PickColor` and interactive region screenshots reuse `pick-color` and `pick-region`.
- **Direct scanout & tearing:** Direct scanout verified natively on fractional-scale fullscreen (2,094/2,094 clear frames). Opt-in `allow_tearing` uses a raw `drm-rs` `FB_ID`-only commit beside `DrmCompositor`; `tidectl perf` reports async flip capabilities, counts, and fallback reasons. Position-only hardware cursor moves keep tearing via `async_cursor_move` (default on).
- **Frame-only commits:** Commits with no visual change (such as Firefox ticking its refresh driver) skip redraws and answer frame callbacks via the `max_fps` timer (nested Firefox dropped from 71 to 0 fps on desktop, 30 to 0 in overview).

</details>

## Ebb resource monitoring

Ebb tracks bounded in-memory PSS, open file descriptor, and GPU texture-estimate history, exposes `tidectl ebb stats` (including per-app resource holders), and emits `ebb-warning` / `ebb-pressure` IPC events. On idle or under optional kernel PSI pressure, it can evict rebuildable GPU caches, shrink maps, and return free glibc heap pages (skipped on musl), with per-app rules (`rule { ebb = ... }`) and manual `tidectl ebb run [--deep]` passes. Sampling runs on an idle worker thread so main-loop cost stays under 0.1 ms. Multi-day soak testing and native pressure/screens-off passes remain planned. See [the Ebb reference](DOCUMENTATION.md#ebb).

An optional NVIDIA driver profile is also packaged (checked by `tidectl doctor`), which reduced driver-reported compositor GPU memory from 109 MiB to 49 MiB in a live-desktop comparison (RAM unchanged). See [profile setup and rollback](packaging/README.md#nvidia-profile).

## Hardware

| Hardware | Status |
| --- | --- |
| **AMD** | Main development hardware. Standalone session, the whole water stack, touchpad gestures and Ocean are verified here. |
| **NVIDIA** | Daily driver on an RTX 3060 (proprietary driver, open kernel modules) with two monitors at mixed scale (1.0 and 1.25). Glass, shaders, screen sharing, XWayland, games and all three engines work. Idle: about 0.5% of one CPU core and 69 MB of compositor VRAM. |
| **Intel** | Untested. Reports welcome. |
| **Hybrid AMD + NVIDIA laptops** | GPU selection and offload are implemented and unit-tested, but not yet run end to end on a laptop. |

Untested setups are only untested because there is no physical hardware on hand to run them on. If you try TideWM on Intel, a hybrid laptop, or another distro, reports and issues are welcome, even if everything works fine. Feel free to open an issue with your specs, what you tested, and how it ran so we know it works and can mark that hardware as verified.

**Distros:** Arch and Gentoo are fully supported and tested. On Gentoo, both systemd and OpenRC work. Fedora, Debian/Ubuntu, openSUSE, Void and NixOS have build instructions or packages and should work, but they get less testing. TideWM needs no particular init system: libseat and libudev are enough, so it runs under OpenRC, runit, s6 or systemd alike.

## Building

**Toolchain:** Rust stable 1.88+ and a C compiler (`gcc` or `clang`, needed to compile vendored Lua 5.4 for Wave).

| Library | Notes |
| --- | --- |
| `pkg-config`, `cc` | Build only (`gcc` or `clang` for vendored Lua 5.4) |
| `wayland` | Client, server and EGL libraries |
| `libudev` | `systemd-libs` on systemd distros, `eudev` or `libudev-zero` elsewhere |
| `libinput`, `libxkbcommon`, `libdrm` | |
| `mesa` | `libEGL`, `libgbm` |
| `pixman` | Scales the hardware cursor on fractional-scale outputs |
| `libseat` | `seatd`, or systemd-logind |
| `libpipewire` | Only with `--features screencast` (`install.sh` always enables it) |
| `clang` / `libclang` | Build only, and only with `--features screencast` (`install.sh` always enables it) |

<details>
<summary><b>Install build dependencies by distro</b></summary>

```bash
# Arch (add clang and pipewire for screencast)
sudo pacman -S pkg-config wayland systemd-libs libinput libxkbcommon mesa libdrm pixman seatd

# Gentoo, systemd or OpenRC (skip sys-fs/eudev if systemd is installed; add llvm-core/clang and media-video/pipewire for screencast)
sudo emerge --ask dev-util/pkgconf dev-libs/wayland dev-libs/libinput \
    x11-libs/libxkbcommon media-libs/mesa x11-libs/libdrm x11-libs/pixman sys-auth/seatd sys-fs/eudev

# Fedora (add clang and pipewire-devel for screencast)
sudo dnf install pkgconf-pkg-config wayland-devel systemd-devel libinput-devel \
    libxkbcommon-devel mesa-libEGL-devel mesa-libgbm-devel libdrm-devel pixman-devel libseat-devel

# Debian / Ubuntu (add libclang-dev and libpipewire-0.3-dev for screencast)
sudo apt install pkg-config libwayland-dev libudev-dev libinput-dev \
    libxkbcommon-dev libegl1-mesa-dev libgbm-dev libdrm-dev libpixman-1-dev libseat-dev

# openSUSE (add clang and pipewire-devel for screencast)
sudo zypper install pkgconf-pkg-config wayland-devel libudev-devel libinput-devel \
    libxkbcommon-devel Mesa-libEGL-devel Mesa-libgbm-devel libdrm-devel libpixman-1-0-devel libseat-devel

# Void (add clang and pipewire-devel for screencast)
sudo xbps-install -S pkg-config wayland-devel eudev-libudev-devel libinput-devel \
    libxkbcommon-devel MesaLib-devel libdrm-devel pixman-devel libseat-devel seatd
```

If a package name is wrong on your distro, the library list above is what matters, and an [issue](https://github.com/Fi3w0/TideWM/issues/new/choose) helps everyone.

</details>

**Optional Cargo features** (off by default to keep minimal builds lean; `install.sh` enables `screencast`):
- `screencast`: PipeWire screen sharing plus the ScreenCast, GlobalShortcuts, and Screenshot portals.
- `accessibility`: Orca `KeyboardMonitor` and AccessKit AT-SPI tree.

**Optional runtime tools:** [`xwayland-satellite`](https://github.com/Supreeeme/xwayland-satellite) for X11 apps (`xwayland.enabled = false` turns it off), `fontconfig` (`fc-match`) for CJK/system-font fallback, and `xdg-desktop-portal-gtk` for non-screencast portals (file chooser, settings, printing).

**Without systemd** (Void, Artix, Gentoo OpenRC, ...), run `seatd` and add your user to its group (or use `elogind`), for example on Void:

```bash
sudo ln -s /etc/sv/seatd /var/service/
sudo usermod -aG _seatd "$USER"   # log out and back in
```

Start from a TTY with `dbus-run-session TideWM` if portals, screen sharing, or tray apps need a session bus. If GL apps are slow while TideWM itself is smooth, your user cannot reach `/dev/dri/renderD*`; add your user to the `video` group or a `uaccess` rule.

```bash
git clone https://github.com/Fi3w0/TideWM.git
cd TideWM
cargo build --release --locked --features screencast   # add `,accessibility` for Orca/AT-SPI support
cargo build --release --locked --bin wavefmt           # optional: Wave config formatter
```

Or skip manual building and install a package: [packaging/README.md](packaging/README.md).

### Running

```bash
cargo run --locked --features screencast
```

TideWM picks the backend automatically: nested when `WAYLAND_DISPLAY` or `DISPLAY` is set, standalone otherwise. To log in from a display manager (SDDM, GDM, greetd), run `./install.sh` (installs `TideWM`, `tidectl`, session entry, portal files, and the optional NVIDIA profile; re-run after pulling to update).

### Screen sharing & portals

Discord, OBS, and screenshot/global-shortcut apps use `xdg-desktop-portal`. TideWM ships its own ScreenCast, GlobalShortcuts, and Screenshot portal backends (built with `--features screencast`), so you don't need the GNOME portal stack:

```bash
cargo build --release --locked --features screencast
sudo cp share/xdg-desktop-portal/tidewm.portal /usr/share/xdg-desktop-portal/portals/
sudo cp share/xdg-desktop-portal/tidewm-portals.conf /usr/share/xdg-desktop-portal/
```

Install `xdg-desktop-portal-gtk` alongside it for everything else (file chooser, settings, printing), and log in through TideWM's session entry so `XDG_CURRENT_DESKTOP=tidewm` is set. For testing screen sharing inside a nested session, run it under its own `dbus-run-session` so it doesn't queue behind the host compositor's portal names.

## Docs map

- [tidewm.fiwlabs.dev](https://tidewm.fiwlabs.dev): documentation, guides, and live Wave sandbox
- [README.md](README.md): overview and quick start
- [DOCUMENTATION.md](DOCUMENTATION.md): full config, action, and IPC reference
- [WAVE.md](WAVE.md): the Wave config language
- [SPATIAL_MODEL.md](SPATIAL_MODEL.md): Classic, Ocean, and Scroll
- [AI.md](AI.md): how AI coding agents are used in TideWM
- [CHANGELOG.md](CHANGELOG.md) / [DEV_CHANGELOG.md](DEV_CHANGELOG.md): short and full change logs
- [packaging/README.md](packaging/README.md): distro packages
- [CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md), [LICENSING.md](LICENSING.md)
